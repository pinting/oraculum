//! The comparison operators each type class admits, and how its literals are spelled.
//!
//! `schema.rs` has always parsed a column's `Type`, its nullability and its keys;
//! the condition grammar is what reads them. A condition is offered only when its
//! sides agree on a class, so the class is what decides which operators a column
//! may take and what may stand opposite one.
//!
//! An operator also has a shape, which is how many values stand on its right:
//!
//! ```text
//!     UNARY    x IS NULL                      nothing
//!     BINARY   x = y                          one value
//!     RANGE    x BETWEEN y AND z              two values
//!     LIST     x IN (y, z, ...)               one literal or more
//! ```
//!
//! Values are out of scope. A literal is spelled by the pattern its class names,
//! and whatever it says inside that pattern is its own business.

use std::fmt;

use super::schema::{Field, Type};
use super::types::{classify, TypeClass};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arity {
    Unary,
    Binary,
    Range,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Operator {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Like,
    NotLike,
    Between,
    NotBetween,
    In,
    NotIn,
    IsNull,
    IsNotNull,
}

impl Operator {
    pub fn arity(&self) -> Arity {
        match self {
            Self::IsNull | Self::IsNotNull => Arity::Unary,
            Self::Between | Self::NotBetween => Arity::Range,
            Self::In | Self::NotIn => Arity::List,
            _ => Arity::Binary,
        }
    }

    /// Whether the operator is the last token of its condition.
    pub fn is_unary(&self) -> bool {
        self.arity() == Arity::Unary
    }
}

impl fmt::Display for Operator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Eq => "=",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Like => "LIKE",
            Self::NotLike => "NOT LIKE",
            Self::Between => "BETWEEN",
            Self::NotBetween => "NOT BETWEEN",
            Self::In => "IN",
            Self::NotIn => "NOT IN",
            Self::IsNull => "IS NULL",
            Self::IsNotNull => "IS NOT NULL",
        };
        write!(f, "{s}")
    }
}

pub const EQUALITY: [Operator; 2] = [Operator::Eq, Operator::Ne];
pub const ORDERING: [Operator; 4] = [Operator::Lt, Operator::Le, Operator::Gt, Operator::Ge];
pub const NULLITY: [Operator; 2] = [Operator::IsNull, Operator::IsNotNull];

/// The classes a value can be written in without naming a column, in the order
/// a branch over classes expands in.
pub const LITERAL_CLASSES: [TypeClass; 4] = [
    TypeClass::Numeric,
    TypeClass::Text,
    TypeClass::Temporal,
    TypeClass::Boolean,
];

/// The pattern a literal of `kind` is written by, if it has one.
///
/// The pattern fixes the shape and says nothing about the value, which is the
/// whole of what "typed" means here. A class with no entry takes column operands only.
pub fn literal_for(kind: TypeClass) -> Option<&'static str> {
    match kind {
        TypeClass::Numeric => Some(r"-?[0-9]+(\.[0-9]+)?"),
        TypeClass::Text => Some(r"'[^']*'"),
        TypeClass::Temporal => Some(r"'[0-9]{4}-[0-9]{2}-[0-9]{2}( [0-9]{2}:[0-9]{2}:[0-9]{2})?'"),
        TypeClass::Boolean => Some(r"TRUE|FALSE"),
        _ => None,
    }
}

/// What a literal is typed as once it stands in a result column.
pub fn literal_type(kind: TypeClass) -> Option<Type> {
    match kind {
        TypeClass::Numeric => Some(Type::new("NUMERIC")),
        TypeClass::Text => Some(Type::new("TEXT")),
        TypeClass::Temporal => Some(Type::new("TIMESTAMP")),
        TypeClass::Boolean => Some(Type::new("BOOLEAN")),
        _ => None,
    }
}

/// Whether the column can actually hold NULL.
///
/// A primary key cannot, whether or not it was written `NOT NULL` - and it
/// usually is not, so the parser leaves `is_nullable` at its `True` default
/// there and this is the only thing that catches it.
pub fn is_nullable(field: &Field) -> bool {
    field.is_nullable && !field.is_primary_key
}

/// The operators that compare a value of `kind` with others, in a stable order.
///
/// Every class may be compared for equality. Only a class with an order may be
/// ranged over, only text may be matched against a pattern, and only a class
/// with literals may be tested against a list of them.
pub fn comparisons(kind: TypeClass) -> &'static [Operator] {
    match kind {
        TypeClass::Numeric => &[
            Operator::Eq,
            Operator::Ne,
            Operator::Lt,
            Operator::Le,
            Operator::Gt,
            Operator::Ge,
            Operator::Between,
            Operator::NotBetween,
            Operator::In,
            Operator::NotIn,
        ],
        TypeClass::Temporal => &[
            Operator::Eq,
            Operator::Ne,
            Operator::Lt,
            Operator::Le,
            Operator::Gt,
            Operator::Ge,
            Operator::Between,
            Operator::NotBetween,
            Operator::In,
            Operator::NotIn,
        ],
        TypeClass::Text => &[
            Operator::Eq,
            Operator::Ne,
            Operator::Lt,
            Operator::Le,
            Operator::Gt,
            Operator::Ge,
            Operator::Like,
            Operator::NotLike,
            Operator::Between,
            Operator::NotBetween,
            Operator::In,
            Operator::NotIn,
        ],
        TypeClass::Boolean | TypeClass::Binary | TypeClass::Unknown => {
            &[Operator::Eq, Operator::Ne]
        }
    }
}

/// Every operator `field` may stand on the left of, in a stable order.
pub fn operators_for(field: &Field) -> Vec<Operator> {
    let mut ops = comparisons(classify(&field.r#type)).to_vec();
    if is_nullable(field) {
        ops.extend(NULLITY);
    }
    ops
}
