//! Checking a finished query against the rules PostgreSQL adds to SQL's.
//!
//! SQLite runs a good deal that means nothing: it compares a number with a
//! text, and answers an ungrouped column out of some row or other. PostgreSQL
//! refuses both, and so does the engine. This parses a query in PostgreSQL's
//! dialect, resolves every name against the schema, and checks on the way that
//!
//! * a bare column is supplied by exactly one table of its scope;
//! * the two sides of a comparison are of one type class;
//! * the members of a set operation have as many columns, of the same classes;
//! * a query that aggregates names no column it has not grouped on.
//!
//! It shares no code with the engine, which is the point of it. Syntax it does
//! not know is an error rather than a pass.

use std::collections::{HashMap, HashSet};

use sqlparser::ast::{
    BinaryOperator, CastKind, DataType, Expr, FunctionArg, FunctionArgExpr, FunctionArguments,
    GroupByExpr, Ident, JoinConstraint, JoinOperator, OrderByExpr, Query, Select, SelectItem,
    SetExpr, Statement, TableFactor, UnaryOperator, Value, WindowType,
};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;

type Checked<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Numeric,
    Text,
    Temporal,
    Boolean,
    Binary,
    /// A quoted literal, which reads as a text or as a date.
    Quoted,
}

impl Kind {
    fn meets(self, other: Kind) -> bool {
        let reads =
            |literal, kind| literal == Kind::Quoted && matches!(kind, Kind::Text | Kind::Temporal);

        self == other || reads(self, other) || reads(other, self)
    }
}

type Columns = Vec<(String, Kind)>;

/// The tables a FROM clause named, and the query around it.
struct Scope<'a> {
    sources: Vec<(String, Columns)>,
    /// What the query groups on, once that is known to matter.
    grouped: Option<HashSet<String>>,
    outer: Option<&'a Scope<'a>>,
}

/// An expression, checked.
struct Checkee {
    kind: Kind,
    /// The expression with every column qualified, so that `id` and `users.id`
    /// are one value.
    text: String,
    /// A column of this scope that is neither grouped nor inside an aggregate.
    loose: Option<String>,
}

#[derive(Clone)]
pub struct Postgres {
    tables: HashMap<String, Columns>,
}

impl Postgres {
    pub fn new(schema: &str) -> Checked<Self> {
        let mut tables = HashMap::new();

        for statement in parse(schema)? {
            let Statement::CreateTable(table) = statement else {
                continue;
            };

            let columns = table
                .columns
                .iter()
                .map(|column| Ok((column.name.value.clone(), declared(&column.data_type)?)))
                .collect::<Checked<_>>()?;

            tables.insert(table.name.to_string(), columns);
        }

        Ok(Self { tables })
    }

    pub fn check(&self, query: &str) -> Checked<()> {
        match parse(query)?.as_slice() {
            [Statement::Query(query)] => self.query(query, None).map(|_| ()),
            _ => Err("not one query".to_string()),
        }
    }

    /// The columns a query produces. Nameless ones go by the empty string.
    fn query(&self, query: &Query, outer: Option<&Scope>) -> Checked<Columns> {
        let mut inner = self.clone();

        if let Some(with) = &query.with {
            for definition in &with.cte_tables {
                let name = definition.alias.name.value.clone();
                let renamed = &definition.alias.columns;

                let rename = |columns: Columns| -> Checked<Columns> {
                    if renamed.is_empty() {
                        return Ok(columns);
                    }

                    if renamed.len() != columns.len() {
                        return Err(format!("{name} lists {} columns", renamed.len()));
                    }

                    let names = renamed.iter().map(|column| column.name.value.clone());
                    Ok(names
                        .zip(columns.into_iter().map(|(_, kind)| kind))
                        .collect())
                };

                // The first member is written without the definition, and says
                // what the others see of it.
                let mut reading = inner.clone();

                if with.recursive {
                    if let Some(first) = first_member(&definition.query.body) {
                        let columns = rename(inner.set(first, None)?.0)?;
                        reading.tables.insert(name.clone(), columns);
                    }
                }

                let columns = rename(reading.query(&definition.query, None)?)?;
                inner.tables.insert(name, columns);
            }
        }

        let (columns, scope) = inner.set_in(&query.body, outer)?;

        for key in query.order_by.iter().flat_map(|order| &order.exprs) {
            inner.sort_key(key, &columns, scope.as_ref(), &query.body)?;
        }

        Ok(columns)
    }

    fn set(&self, body: &SetExpr, outer: Option<&Scope>) -> Checked<(Columns, ())> {
        self.set_in(body, outer).map(|(columns, _)| (columns, ()))
    }

    /// A body, with its scope where it is a single SELECT.
    fn set_in<'a>(
        &self,
        body: &SetExpr,
        outer: Option<&'a Scope<'a>>,
    ) -> Checked<(Columns, Option<Scope<'a>>)> {
        match body {
            SetExpr::Select(select) => {
                let (columns, scope) = self.select(select, outer)?;
                Ok((columns, Some(scope)))
            }
            SetExpr::SetOperation { left, right, .. } => {
                let (left, _) = self.set_in(left, outer)?;
                let (right, _) = self.set_in(right, outer)?;

                if left.len() != right.len() {
                    return Err(format!("{} columns against {}", left.len(), right.len()));
                }

                for (a, b) in left.iter().zip(&right) {
                    if !a.1.meets(b.1) {
                        return Err(format!("a set operation over {:?} and {:?}", a.1, b.1));
                    }
                }

                Ok((left, None))
            }
            other => Err(format!("unknown body: {other}")),
        }
    }

    fn select<'a>(
        &self,
        select: &Select,
        outer: Option<&'a Scope<'a>>,
    ) -> Checked<(Columns, Scope<'a>)> {
        let mut scope = Scope {
            sources: Vec::new(),
            grouped: None,
            outer,
        };

        for entry in &select.from {
            self.source(&entry.relation, &mut scope)?;

            for join in &entry.joins {
                self.source(&join.relation, &mut scope)?;

                let (JoinOperator::Inner(JoinConstraint::On(on))
                | JoinOperator::LeftOuter(JoinConstraint::On(on))
                | JoinOperator::RightOuter(JoinConstraint::On(on))
                | JoinOperator::FullOuter(JoinConstraint::On(on))) = &join.join_operator
                else {
                    return Err(format!("unknown join: {join}"));
                };

                self.condition(on, &scope)?;
            }
        }

        if let Some(filter) = &select.selection {
            self.condition(filter, &scope)?;

            if aggregates(filter) {
                return Err(format!("an aggregate in WHERE {filter}"));
            }
        }

        let GroupByExpr::Expressions(keys, _) = &select.group_by else {
            return Err("GROUP BY ALL".to_string());
        };

        let items: Vec<(&Expr, Option<&Ident>)> = select
            .projection
            .iter()
            .map(|item| match item {
                SelectItem::UnnamedExpr(expr) => Ok((expr, None)),
                SelectItem::ExprWithAlias { expr, alias } => Ok((expr, Some(alias))),
                other => Err(format!("unknown item: {other}")),
            })
            .collect::<Checked<_>>()?;

        let folds = !keys.is_empty()
            || select.having.is_some()
            || items.iter().any(|(expr, _)| aggregates(expr));

        if folds {
            let keys = keys
                .iter()
                .map(|key| Ok(self.value(key, &scope)?.text))
                .collect::<Checked<_>>()?;

            scope.grouped = Some(keys);
        }

        if let Some(having) = &select.having {
            self.condition(having, &scope)?;
        }

        let columns = items
            .into_iter()
            .map(|(expr, alias)| {
                let value = self.grouped(expr, &scope)?;

                let name = match (alias, expr) {
                    (Some(alias), _) => alias.value.clone(),
                    (None, Expr::Identifier(column)) => column.value.clone(),
                    (None, Expr::CompoundIdentifier(path)) => path[path.len() - 1].value.clone(),
                    _ => String::new(),
                };

                Ok((name, value.kind))
            })
            .collect::<Checked<_>>()?;

        Ok((columns, scope))
    }

    fn source(&self, factor: &TableFactor, scope: &mut Scope) -> Checked<()> {
        let (name, columns) = match factor {
            TableFactor::Table { name, alias, .. } => {
                let columns = self
                    .tables
                    .get(&name.to_string())
                    .ok_or_else(|| format!("no table {name}"))?;

                let alias = alias.as_ref().map(|alias| alias.name.value.clone());
                (alias.unwrap_or(name.to_string()), columns.clone())
            }
            TableFactor::Derived {
                subquery,
                alias: Some(alias),
                ..
            } => (alias.name.value.clone(), self.query(subquery, None)?),
            other => return Err(format!("unknown source: {other}")),
        };

        if scope.sources.iter().any(|(other, _)| *other == name) {
            return Err(format!("{name} is in the FROM clause twice"));
        }

        scope.sources.push((name, columns));

        Ok(())
    }

    /// A sort key: a column of the result, or a value of the scope behind it.
    fn sort_key(
        &self,
        key: &OrderByExpr,
        columns: &Columns,
        scope: Option<&Scope>,
        body: &SetExpr,
    ) -> Checked<()> {
        if let Expr::Identifier(name) = &key.expr {
            match columns
                .iter()
                .filter(|(column, _)| *column == name.value)
                .count()
            {
                0 => {}
                1 => return Ok(()),
                _ => return Err(format!("ORDER BY {name} is ambiguous")),
            }
        }

        let Some(scope) = scope else {
            return Err(format!("ORDER BY {} over a set operation", key.expr));
        };

        if matches!(body, SetExpr::Select(select) if select.distinct.is_some()) {
            return Err(format!("ORDER BY {} is not in the DISTINCT list", key.expr));
        }

        self.grouped(&key.expr, scope).map(|_| ())
    }

    fn condition(&self, expr: &Expr, scope: &Scope) -> Checked<()> {
        match self.grouped(expr, scope)?.kind {
            Kind::Boolean => Ok(()),
            kind => Err(format!("{expr} is a condition of {kind:?}")),
        }
    }

    /// A value that is single valued per group, where there are groups.
    fn grouped(&self, expr: &Expr, scope: &Scope) -> Checked<Checkee> {
        let value = self.value(expr, scope)?;

        match &value.loose {
            Some(column) if scope.grouped.is_some() => {
                Err(format!("{column} is not grouped in {expr}"))
            }
            _ => Ok(value),
        }
    }

    fn value(&self, expr: &Expr, scope: &Scope) -> Checked<Checkee> {
        let mut value = self.shape(expr, scope)?;

        if let Some(grouped) = &scope.grouped {
            if grouped.contains(&value.text) {
                value.loose = None;
            }
        }

        Ok(value)
    }

    fn shape(&self, expr: &Expr, scope: &Scope) -> Checked<Checkee> {
        let constant = |kind, text: String| Checkee {
            kind,
            text,
            loose: None,
        };

        match expr {
            Expr::Identifier(name) => column(None, &name.value, scope),
            Expr::CompoundIdentifier(path) => match path.as_slice() {
                [table, name] => column(Some(&table.value), &name.value, scope),
                _ => Err(format!("unknown name: {expr}")),
            },
            Expr::Value(value) => match value {
                Value::Number(..) => Ok(constant(Kind::Numeric, value.to_string())),
                Value::SingleQuotedString(_) => Ok(constant(Kind::Quoted, value.to_string())),
                Value::Boolean(_) => Ok(constant(Kind::Boolean, value.to_string())),
                _ => Err(format!("unknown literal: {value}")),
            },
            Expr::Nested(inner) => self.value(inner, scope),
            Expr::UnaryOp { op, expr: inner } => {
                let kind = match op {
                    UnaryOperator::Not => Kind::Boolean,
                    UnaryOperator::Minus => Kind::Numeric,
                    _ => return Err(format!("unknown operator: {op}")),
                };

                let parts = self.parts(&[inner], scope)?;
                expect(expr, &parts, kind)?;

                Ok(built(kind, op.to_string(), parts))
            }
            Expr::BinaryOp { left, op, right } => {
                let parts = self.parts(&[left, right], scope)?;

                let kind = match op {
                    BinaryOperator::And | BinaryOperator::Or => {
                        expect(expr, &parts, Kind::Boolean)?;
                        Kind::Boolean
                    }
                    BinaryOperator::Plus
                    | BinaryOperator::Minus
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide => {
                        expect(expr, &parts, Kind::Numeric)?;
                        Kind::Numeric
                    }
                    BinaryOperator::Eq
                    | BinaryOperator::NotEq
                    | BinaryOperator::Lt
                    | BinaryOperator::LtEq
                    | BinaryOperator::Gt
                    | BinaryOperator::GtEq => {
                        agree(expr, &parts)?;
                        Kind::Boolean
                    }
                    _ => return Err(format!("unknown operator: {op}")),
                };

                Ok(built(kind, op.to_string(), parts))
            }
            Expr::IsNull(inner) => Ok(built(
                Kind::Boolean,
                "IS NULL".into(),
                self.parts(&[inner], scope)?,
            )),
            Expr::IsNotNull(inner) => Ok(built(
                Kind::Boolean,
                "IS NOT NULL".into(),
                self.parts(&[inner], scope)?,
            )),
            Expr::Like {
                negated,
                expr: inner,
                pattern,
                ..
            } => {
                let parts = self.parts(&[inner, pattern], scope)?;
                expect(expr, &parts, Kind::Text)?;

                Ok(built(Kind::Boolean, format!("LIKE {negated}"), parts))
            }
            Expr::Between {
                expr: inner,
                negated,
                low,
                high,
            } => {
                let parts = self.parts(&[inner, low, high], scope)?;
                agree(expr, &parts)?;

                Ok(built(Kind::Boolean, format!("BETWEEN {negated}"), parts))
            }
            Expr::InList {
                expr: inner,
                list,
                negated,
            } => {
                let all: Vec<&Expr> = std::iter::once(&**inner).chain(list).collect();
                let parts = self.parts(&all, scope)?;
                agree(expr, &parts)?;

                Ok(built(Kind::Boolean, format!("IN {negated}"), parts))
            }
            Expr::InSubquery {
                expr: inner,
                subquery,
                ..
            } => {
                let value = self.value(inner, scope)?;
                let kind = self.scalar(subquery, scope)?;

                if !value.kind.meets(kind) {
                    return Err(format!("{:?} against {kind:?} in {expr}", value.kind));
                }

                Ok(built(
                    Kind::Boolean,
                    format!("IN ({subquery})"),
                    vec![value],
                ))
            }
            Expr::Exists { subquery, .. } => {
                self.query(subquery, Some(scope))?;
                Ok(constant(Kind::Boolean, expr.to_string()))
            }
            Expr::Subquery(subquery) => {
                Ok(constant(self.scalar(subquery, scope)?, expr.to_string()))
            }
            Expr::Cast {
                kind: CastKind::Cast,
                expr: inner,
                data_type,
                ..
            } => Ok(built(
                declared(data_type)?,
                format!("CAST {data_type}"),
                self.parts(&[inner], scope)?,
            )),
            Expr::Trim { expr: inner, .. } => {
                let parts = self.parts(&[inner], scope)?;
                expect(expr, &parts, Kind::Text)?;

                Ok(built(Kind::Text, "TRIM".into(), parts))
            }
            Expr::Case {
                operand: None,
                conditions,
                results,
                else_result,
            } => {
                let conditions: Vec<&Expr> = conditions.iter().collect();
                let results: Vec<&Expr> = results.iter().chain(else_result.as_deref()).collect();

                let mut parts = self.parts(&conditions, scope)?;
                expect(expr, &parts, Kind::Boolean)?;

                let results = self.parts(&results, scope)?;
                agree(expr, &results)?;

                let kind = results[0].kind;
                parts.extend(results);

                Ok(built(kind, "CASE".into(), parts))
            }
            Expr::Function(_) => self.function(expr, scope),
            other => Err(format!("unknown expression: {other}")),
        }
    }

    fn function(&self, expr: &Expr, scope: &Scope) -> Checked<Checkee> {
        let Expr::Function(function) = expr else {
            unreachable!()
        };

        let name = function.name.to_string();
        let mut distinct = "";

        let mut arguments: Vec<&Expr> = Vec::new();
        let mut star = false;

        if let FunctionArguments::List(list) = &function.args {
            if list.duplicate_treatment.is_some() {
                distinct = " DISTINCT";
            }

            for argument in &list.args {
                match argument {
                    FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => arguments.push(expr),
                    FunctionArg::Unnamed(FunctionArgExpr::Wildcard) => star = true,
                    other => return Err(format!("unknown argument: {other}")),
                }
            }
        }

        let mut parts = self.parts(&arguments, scope)?;
        let first = parts.first().map(|part| part.kind);

        let wanted = match name.as_str() {
            "SUM" | "AVG" | "ABS" | "ROUND" => Some(Kind::Numeric),
            "LOWER" | "UPPER" | "LENGTH" => Some(Kind::Text),
            _ => None,
        };

        if let Some(kind) = wanted {
            expect(expr, &parts, kind)?;
        }

        let kind = match (name.as_str(), parts.len(), first) {
            ("COUNT", 0, _) if star => Kind::Numeric,
            ("COUNT" | "SUM" | "AVG" | "ABS" | "ROUND" | "LENGTH", 1, _) => Kind::Numeric,
            ("LOWER" | "UPPER", 1, _) => Kind::Text,
            // PostgreSQL orders neither of the two.
            ("MIN" | "MAX", 1, Some(Kind::Boolean | Kind::Binary)) => {
                return Err(format!("no order to {expr}"));
            }
            ("MIN" | "MAX", 1, Some(kind)) => kind,
            ("COALESCE", 2.., Some(kind)) => {
                agree(expr, &parts)?;
                kind
            }
            ("RANK" | "DENSE_RANK" | "ROW_NUMBER", 0, _) if function.over.is_some() => {
                Kind::Numeric
            }
            _ => return Err(format!("unknown function: {expr}")),
        };

        let Some(over) = &function.over else {
            let folds = AGGREGATES.contains(&name.as_str());

            if folds && arguments.iter().any(|argument| aggregates(argument)) {
                return Err(format!("an aggregate of an aggregate: {expr}"));
            }

            let star = if star { "*" } else { "" };
            let mut value = built(kind, format!("{name}{distinct}{star}"), parts);

            if folds {
                value.loose = None;
            }

            return Ok(value);
        };

        let WindowType::WindowSpec(window) = over else {
            return Err(format!("unknown window: {over}"));
        };

        let partition: Vec<&Expr> = window.partition_by.iter().collect();
        let order: Vec<&Expr> = window.order_by.iter().map(|key| &key.expr).collect();

        parts.extend(self.parts(&partition, scope)?);
        parts.extend(self.parts(&order, scope)?);

        Ok(built(
            kind,
            format!("{name}{distinct} OVER {window}"),
            parts,
        ))
    }

    fn parts(&self, exprs: &[&Expr], scope: &Scope) -> Checked<Vec<Checkee>> {
        exprs.iter().map(|expr| self.value(expr, scope)).collect()
    }

    /// The class of a subquery that has to be of one column.
    fn scalar(&self, query: &Query, scope: &Scope) -> Checked<Kind> {
        match self.query(query, Some(scope))?.as_slice() {
            [(_, kind)] => Ok(*kind),
            columns => Err(format!("{} columns where one belongs", columns.len())),
        }
    }
}

const AGGREGATES: [&str; 5] = ["AVG", "COUNT", "MAX", "MIN", "SUM"];

fn parse(sql: &str) -> Checked<Vec<Statement>> {
    Parser::parse_sql(&PostgreSqlDialect {}, sql).map_err(|error| error.to_string())
}

/// The member of a set operation written first.
fn first_member(body: &SetExpr) -> Option<&SetExpr> {
    let SetExpr::SetOperation { left, .. } = body else {
        return None;
    };

    Some(first_member(left).unwrap_or(left))
}

/// Whether a group is folded in the expression itself, not in a subquery.
fn aggregates(expr: &Expr) -> bool {
    match expr {
        Expr::Function(function) => {
            let folds =
                function.over.is_none() && AGGREGATES.contains(&function.name.to_string().as_str());

            let FunctionArguments::List(list) = &function.args else {
                return folds;
            };

            folds
                || list.args.iter().any(|argument| {
                    matches!(argument, FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) if aggregates(expr))
                })
        }
        Expr::Nested(inner)
        | Expr::UnaryOp { expr: inner, .. }
        | Expr::IsNull(inner)
        | Expr::IsNotNull(inner)
        | Expr::Cast { expr: inner, .. }
        | Expr::Trim { expr: inner, .. }
        | Expr::InSubquery { expr: inner, .. } => aggregates(inner),
        Expr::BinaryOp { left, right, .. } => aggregates(left) || aggregates(right),
        Expr::Like { expr, pattern, .. } => aggregates(expr) || aggregates(pattern),
        Expr::Between {
            expr, low, high, ..
        } => aggregates(expr) || aggregates(low) || aggregates(high),
        Expr::InList { expr, list, .. } => aggregates(expr) || list.iter().any(aggregates),
        Expr::Case {
            conditions,
            results,
            else_result,
            ..
        } => conditions
            .iter()
            .chain(results)
            .chain(else_result.as_deref())
            .any(aggregates),
        _ => false,
    }
}

/// The column `name`, in this scope or the nearest one around it.
fn column(table: Option<&str>, name: &str, scope: &Scope) -> Checked<Checkee> {
    let found: Vec<(&str, Kind)> = scope
        .sources
        .iter()
        .filter(|(source, _)| table.is_none_or(|table| table == source))
        .flat_map(|(source, columns)| {
            columns
                .iter()
                .filter(|(column, _)| column == name)
                .map(|(_, kind)| (source.as_str(), *kind))
        })
        .collect();

    match (found.as_slice(), scope.outer) {
        ([(source, kind)], _) => {
            let text = format!("{source}.{name}");

            Ok(Checkee {
                kind: *kind,
                loose: Some(text.clone()),
                text,
            })
        }
        ([], Some(outer)) => {
            let mut value = column(table, name, outer)?;

            // One value for the whole of the subquery, unless the query around
            // it has folded that column away.
            if let (Some(loose), Some(grouped)) = (&value.loose, &outer.grouped) {
                if !grouped.contains(loose) {
                    return Err(format!("{loose} is not grouped outside the subquery"));
                }
            }

            value.loose = None;

            Ok(value)
        }
        ([], None) => Err(format!("no column {name}")),
        _ => Err(format!("{name} is ambiguous")),
    }
}

/// A value made of `parts`, which has whatever loose column one of them has.
fn built(kind: Kind, operation: String, parts: Vec<Checkee>) -> Checkee {
    let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();

    Checkee {
        kind,
        text: format!("{operation}({})", texts.join(", ")),
        loose: parts.into_iter().find_map(|part| part.loose),
    }
}

fn expect(expr: &Expr, parts: &[Checkee], kind: Kind) -> Checked<()> {
    match parts.iter().find(|part| !part.kind.meets(kind)) {
        Some(part) => Err(format!("{:?} where {kind:?} belongs in {expr}", part.kind)),
        None => Ok(()),
    }
}

/// Every part has to be of the first one's class.
fn agree(expr: &Expr, parts: &[Checkee]) -> Checked<()> {
    expect(expr, &parts[1..], parts[0].kind)
}

fn declared(data_type: &DataType) -> Checked<Kind> {
    match data_type {
        DataType::BigInt(_) | DataType::Int(_) | DataType::Integer(_) | DataType::Numeric(_) => {
            Ok(Kind::Numeric)
        }
        DataType::Varchar(_) | DataType::Text => Ok(Kind::Text),
        DataType::Timestamp(..) | DataType::Date => Ok(Kind::Temporal),
        DataType::Boolean => Ok(Kind::Boolean),
        DataType::Bytea => Ok(Kind::Binary),
        other => Err(format!("unknown type: {other}")),
    }
}

/// The checker is only worth running if it refuses what it is there to refuse.
#[test]
fn it_refuses_what_postgres_does() {
    let postgres = Postgres::new(include_str!("../../schema.sql")).unwrap();

    for query in [
        "SELECT nothing FROM users",
        "SELECT id FROM users, posts",
        "SELECT email FROM users WHERE id = 'a'",
        "SELECT email FROM users WHERE email BETWEEN 'a' AND 1",
        "SELECT email FROM users WHERE id IN (SELECT title FROM posts)",
        "SELECT email FROM users WHERE COUNT(*) > 1",
        "SELECT email, COUNT(*) FROM users",
        "SELECT id - SUM(id) FROM users",
        "SELECT LOWER(email) FROM users GROUP BY first_name",
        "SELECT email FROM users GROUP BY email HAVING first_name = 'a'",
        "SELECT email FROM users GROUP BY email ORDER BY first_name",
        "SELECT RANK() OVER (ORDER BY id) FROM users GROUP BY email",
        "SELECT SUM(COUNT(*)) FROM users",
        "SELECT MAX(verified) FROM users",
        "SELECT id FROM users UNION SELECT title FROM posts",
        "SELECT id, email FROM users UNION SELECT id FROM posts",
        "WITH a (x, y) AS (SELECT id FROM users) SELECT x FROM a",
    ] {
        assert!(postgres.check(query).is_err(), "{query}");
    }

    for query in [
        "SELECT users.id, title FROM users, posts",
        "SELECT LOWER(users.email), COUNT(*) FROM users GROUP BY LOWER(email)",
        "SELECT email FROM users WHERE created_at > '2020-01-01'",
        "SELECT email FROM users WHERE EXISTS (SELECT id FROM posts WHERE user_id = users.id)",
    ] {
        assert_eq!(postgres.check(query), Ok(()), "{query}");
    }
}
