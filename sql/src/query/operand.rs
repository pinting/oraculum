//! Operands: the values of a closed relation, and the keys they share.
//!
//! An operand is a column of a node of the FROM clause, together with how it is
//! written and the `Field` it is, or a function applied to operands, which is an
//! operand too - what a condition compares, what a GROUP BY keys on and what an
//! ORDER BY sorts by. Every one has a **key**, the value it is regardless of
//! spelling: a column is keyed by its node, so `email` and `users.email` share one
//! where `users` supplies it; a call by its function and its arguments' keys.

use std::fmt;

use crate::model::{classify, Field, Function, TypeClass};

/// Compute unique column identity key: `node.name`.
pub fn column_key(node: &str, name: &str) -> String {
    format!("{node}.{name}")
}

/// One value of the virtual table, and how a condition names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Operand {
    /// The FROM node it came from, `"users"` or `"users u"`; `""` for a computed value.
    pub node: String,
    /// The column name, unqualified; the text itself for a computed value.
    pub name: String,
    /// How it is written: `"email"` bare, `"u.email"` qualified, `"LOWER(email)"`.
    pub text: String,
    /// The column, or the column the value would be, which carries the type.
    pub field: Field,
    /// What two spellings of one value share: `email` and `u.email` where `u`
    /// is the only node supplying it, `LOWER(email)` and `LOWER(u.email)` too.
    pub key: String,
}

impl Operand {
    /// Create a new operand.
    pub fn new(
        node: impl Into<String>,
        name: impl Into<String>,
        text: impl Into<String>,
        field: Field,
        key: impl Into<String>,
    ) -> Self {
        Self {
            node: node.into(),
            name: name.into(),
            text: text.into(),
            field,
            key: key.into(),
        }
    }

    /// Construct a column operand from node, column name, display text, and field metadata.
    pub fn column(
        node: impl Into<String>,
        name: impl Into<String>,
        text: impl Into<String>,
        field: Field,
    ) -> Self {
        let node = node.into();
        let name = name.into();
        let text = text.into();
        let key = column_key(&node, &name);
        Self {
            node,
            name,
            text,
            field,
            key,
        }
    }

    /// Whether both operands name the same value, however each is spelled.
    pub fn same_value(&self, other: &Operand) -> bool {
        self.key == other.key
    }

    /// The type class of this operand.
    pub fn kind(&self) -> TypeClass {
        classify(&self.field.r#type)
    }

    /// Whether this operand originates from a FROM clause table node.
    pub fn is_column(&self) -> bool {
        !self.node.is_empty()
    }

    /// Create an operand representing a function call over child operands.
    pub fn call(function: &Function, arguments: &[Operand], distinct: bool) -> Self {
        let texts: Vec<&str> = arguments.iter().map(|a| a.text.as_str()).collect();
        let keys: Vec<&str> = arguments.iter().map(|a| a.key.as_str()).collect();
        let text = function.spell(&texts, distinct);
        let key = function.spell(&keys, distinct);
        let fields: Vec<Option<&Field>> = arguments.iter().map(|a| Some(&a.field)).collect();
        let field = function.apply(&fields, &text);

        Self {
            node: String::new(),
            name: text.clone(),
            text,
            field,
            key,
        }
    }

    /// Create an operand representing `FN(*)`.
    pub fn star(function: &Function) -> Self {
        let text = function.spell(&["*"], false);
        let field = function.apply(&[None], &text);

        Self {
            node: String::new(),
            name: text.clone(),
            text: text.clone(),
            field,
            key: text,
        }
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.text)
    }
}
