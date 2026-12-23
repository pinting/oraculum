//! Expressions: the values a projection writes, as a tree.
//!
//! An item of the projection is no longer only a column or an aggregate over one;
//! it is any value SQL computes per row or per group:
//!
//! * `Column` - `email`, `u.email`
//! * `Literal` - `1`, `'a'`, `TRUE`
//! * `Star` - the `*` of `COUNT(*)`
//! * `Call` - `LOWER(email)`, `COUNT(DISTINCT email)`, `CAST(id AS TEXT)`
//! * `Arithmetic` - `id + 1`
//! * `Case` - `CASE WHEN ... THEN ... ELSE ... END`, whose tests are
//!   predicates, `email LIKE 'a%'` or `created_at IS NULL`
//! * `Window` - `ROW_NUMBER() OVER (PARTITION BY ... ORDER BY ...)`
//! * `Subquery` - `(SELECT MAX(id) FROM posts)`
//!
//! The tree is written before the FROM clause exists, so a column is a name and
//! nothing more: which table supplies it, and so which type it has, is the
//! resolvers' question until the relation is closed.

use crate::model::{
    classify, column_name, is_nullable, literal_type, Field, Function, Kinds, Operator, Type,
    TypeClass,
};

/// A column reference in an expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Column {
    pub qualifier: String,
    pub name: String,
}

impl Column {
    /// Create a new column reference with given qualifier and column name.
    pub fn new(qualifier: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            qualifier: qualifier.into(),
            name: name.into(),
        }
    }

    /// Render column to text format (`qualifier.name` or `name`).
    pub fn text(&self) -> String {
        column_name(&self.qualifier, &self.name)
    }
}

impl std::fmt::Display for Column {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text())
    }
}

/// A literal scalar value with its classified type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Literal {
    pub value: String,
    pub kind: TypeClass,
}

/// A comparison or predicate expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PredicateExpr {
    pub left: Box<Expr>,
    pub operator: Operator,
    pub right: Option<Box<Expr>>,
}

/// A function invocation expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CallExpr {
    pub function: Function,
    pub arguments: Vec<Expr>,
    pub distinct: bool,
}

/// An analytic / window function call over partition and order specifications.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WindowExpr {
    pub call: CallExpr,
    pub partition: Vec<Expr>,
    pub order: Vec<(Expr, String)>,
}

/// A value expression tree.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Expr {
    Column(Column),
    Literal(Literal),
    Star,
    Call(CallExpr),
    Arithmetic {
        left: Box<Expr>,
        operator: String,
        right: Box<Expr>,
    },
    Case {
        of: TypeClass,
        branches: Vec<(PredicateExpr, Expr)>,
        otherwise: Option<Box<Expr>>,
    },
    Subquery {
        result: Field,
        serial: usize,
    },
    Window(WindowExpr),
}

impl Expr {
    /// The class the shape of the value fixes, or `None` if it follows another.
    pub fn kind(&self) -> Option<TypeClass> {
        match self {
            Self::Column(_) => None,
            Self::Literal(lit) => Some(lit.kind),
            Self::Star => None,
            Self::Call(c) => c.function.kind(),
            Self::Arithmetic { .. } => Some(TypeClass::Numeric),
            Self::Case { of, .. } => Some(*of),
            Self::Subquery { result, .. } => Some(classify(&result.r#type)),
            Self::Window(w) => w.call.function.kind(),
        }
    }

    /// Whether the value folds a group: an aggregate call outside any window.
    pub fn is_aggregate(&self) -> bool {
        match self {
            Self::Call(c) => c.function.is_aggregate(),
            _ => false,
        }
    }

    /// Direct children expressions.
    pub fn children(&self) -> Vec<&Expr> {
        match self {
            Self::Call(c) => c.arguments.iter().collect(),
            Self::Arithmetic { left, right, .. } => vec![left.as_ref(), right.as_ref()],
            Self::Case {
                branches,
                otherwise,
                ..
            } => {
                let mut list = Vec::new();
                for (pred, val) in branches {
                    list.push(pred.left.as_ref());
                    if let Some(ref r) = pred.right {
                        list.push(r.as_ref());
                    }
                    list.push(val);
                }
                if let Some(ref o) = otherwise {
                    list.push(o.as_ref());
                }
                list
            }
            Self::Window(w) => {
                let mut list: Vec<&Expr> = w.call.arguments.iter().collect();
                list.extend(w.partition.iter());
                list.extend(w.order.iter().map(|(e, _)| e));
                list
            }
            _ => Vec::new(),
        }
    }

    /// The values whose class this one has, where its own shape does not fix one.
    pub fn follows(&self) -> Vec<&Expr> {
        match self {
            Self::Call(c) => {
                if c.function.kind().is_some() || c.arguments.is_empty() {
                    Vec::new()
                } else if c.function.uniform {
                    c.arguments.iter().collect()
                } else {
                    vec![&c.arguments[0]]
                }
            }
            Self::Window(w) => {
                if w.call.function.kind().is_some() || w.call.arguments.is_empty() {
                    Vec::new()
                } else if w.call.function.uniform {
                    w.call.arguments.iter().collect()
                } else {
                    vec![&w.call.arguments[0]]
                }
            }
            _ => Vec::new(),
        }
    }

    /// Traverse this value and all descendants, outermost first.
    pub fn walk(&self) -> Vec<&Expr> {
        let mut list = vec![self];
        let mut i = 0;
        while i < list.len() {
            let ch = list[i].children();
            list.extend(ch);
            i += 1;
        }
        list
    }

    /// Whether this expression contains any aggregate functions.
    pub fn aggregates(&self) -> bool {
        self.walk().into_iter().any(|e| e.is_aggregate())
    }

    /// Whether this expression contains any window functions.
    pub fn windows(&self) -> bool {
        self.walk()
            .into_iter()
            .any(|e| matches!(e, Self::Window(..)))
    }

    /// Render expression to string using `leaf` to format column references.
    pub fn render(&self, leaf: &dyn Fn(&Column) -> String) -> String {
        match self {
            Self::Column(col) => leaf(col),
            Self::Literal(lit) => lit.value.clone(),
            Self::Star => "*".to_string(),
            Self::Call(c) => {
                let args: Vec<String> = c.arguments.iter().map(|a| a.render(leaf)).collect();
                let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                c.function.spell(&arg_refs, c.distinct)
            }
            Self::Arithmetic {
                left,
                operator,
                right,
            } => {
                format!("{} {} {}", left.render(leaf), operator, right.render(leaf))
            }
            Self::Case {
                branches,
                otherwise,
                ..
            } => {
                let mut text = "CASE".to_string();
                for (cond, val) in branches {
                    let cond_str = if let Some(ref r) = cond.right {
                        format!(
                            "{} {} {}",
                            cond.left.render(leaf),
                            cond.operator,
                            r.render(leaf)
                        )
                    } else {
                        format!("{} {}", cond.left.render(leaf), cond.operator)
                    };
                    text.push_str(&format!(" WHEN {cond_str} THEN {}", val.render(leaf)));
                }
                if let Some(ref o) = otherwise {
                    text.push_str(&format!(" ELSE {}", o.render(leaf)));
                }
                text.push_str(" END");
                text
            }
            Self::Subquery { serial, .. } => format!("(SELECT … #{serial})"),
            Self::Window(w) => {
                let mut clauses = Vec::new();
                if !w.partition.is_empty() {
                    let parts: Vec<String> = w.partition.iter().map(|p| p.render(leaf)).collect();
                    clauses.push(format!("PARTITION BY {}", parts.join(", ")));
                }
                if !w.order.is_empty() {
                    let ords: Vec<String> = w
                        .order
                        .iter()
                        .map(|(k, dir)| format!("{} {dir}", k.render(leaf)).trim_end().to_string())
                        .collect();
                    clauses.push(format!("ORDER BY {}", ords.join(", ")));
                }
                let call_str = {
                    let args: Vec<String> =
                        w.call.arguments.iter().map(|a| a.render(leaf)).collect();
                    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                    w.call.function.spell(&arg_refs, w.call.distinct)
                };
                format!("{call_str} OVER ({})", clauses.join(" "))
            }
        }
    }

    /// The column the value is, once `resolve` types its columns.
    pub fn field(&self, resolve: &dyn Fn(&str, &str) -> Field) -> Field {
        match self {
            Self::Column(col) => resolve(&col.qualifier, &col.name),
            Self::Literal(lit) => Field {
                name: lit.value.clone(),
                r#type: literal_type(lit.kind).unwrap_or_else(|| Type::new("UNKNOWN")),
                is_nullable: false,
                is_unique: false,
                is_primary_key: false,
                reference: None,
                origin: None,
            },
            Self::Star => Field::new("*", Type::new("UNKNOWN")),
            Self::Call(c) => {
                let args: Vec<Option<Field>> = c
                    .arguments
                    .iter()
                    .map(|a| {
                        if matches!(a, Self::Star) {
                            None
                        } else {
                            Some(a.field(resolve))
                        }
                    })
                    .collect();
                let arg_refs: Vec<Option<&Field>> = args.iter().map(|a| a.as_ref()).collect();
                c.function.apply(&arg_refs, &self.to_string())
            }
            Self::Arithmetic { left, right, .. } => {
                let lf = left.field(resolve);
                let rf = right.field(resolve);
                let nullable = is_nullable(&lf) || is_nullable(&rf);
                Field {
                    name: self.to_string(),
                    r#type: Type::new("NUMERIC"),
                    is_nullable: nullable,
                    is_unique: false,
                    is_primary_key: false,
                    reference: None,
                    origin: None,
                }
            }
            Self::Case {
                branches,
                otherwise,
                ..
            } => {
                let mut vals: Vec<Field> = branches.iter().map(|(_, v)| v.field(resolve)).collect();
                if let Some(ref o) = otherwise {
                    vals.push(o.field(resolve));
                }
                let first_type = vals
                    .first()
                    .map(|f| f.r#type.clone())
                    .unwrap_or_else(|| Type::new("UNKNOWN"));
                let nullable = otherwise.is_none() || vals.iter().any(is_nullable);
                Field {
                    name: self.to_string(),
                    r#type: first_type,
                    is_nullable: nullable,
                    is_unique: false,
                    is_primary_key: false,
                    reference: None,
                    origin: None,
                }
            }
            Self::Subquery { result, .. } => Field {
                name: self.to_string(),
                r#type: result.r#type.clone(),
                is_nullable: true,
                is_unique: false,
                is_primary_key: false,
                reference: None,
                origin: None,
            },
            Self::Window(w) => {
                let args: Vec<Option<Field>> = w
                    .call
                    .arguments
                    .iter()
                    .map(|a| {
                        if matches!(a, Self::Star) {
                            None
                        } else {
                            Some(a.field(resolve))
                        }
                    })
                    .collect();
                let arg_refs: Vec<Option<&Field>> = args.iter().map(|a| a.as_ref()).collect();
                w.call.function.apply(&arg_refs, &self.to_string())
            }
        }
    }
}

impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.render(&|c| c.text()))
    }
}

/// Infer the leaf columns to narrow given an expression and desired type kinds.
pub fn narrowing(expr: &Expr, kinds: Kinds) -> Option<Vec<Column>> {
    if let Some(kind) = expr.kind() {
        return if kinds.contains(&kind) {
            Some(Vec::new())
        } else {
            None
        };
    }

    if let Expr::Column(col) = expr {
        return Some(vec![col.clone()]);
    }

    let mut cols = Vec::new();
    for child in expr.follows() {
        let narrowed = narrowing(child, kinds.clone())?;
        cols.extend(narrowed);
    }
    Some(cols)
}
