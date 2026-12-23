//! Shape: what a projection has to produce, where something outside it decides.
//!
//! Usually nothing does, and a query selects as many items of whatever classes it
//! likes. Two things take that freedom away:
//!
//! * a definition with a column list, `WITH t(a, b) AS (...)`, has to produce
//!   exactly as many columns as the list names;
//! * a later member of a compound, `... UNION SELECT ...`, has to produce the
//!   columns the first member did - as many, and each of the class it had.
//!
//! A shape is the arity and, per position, the classes allowed there.

use std::collections::BTreeSet;

use crate::model::{classify, Field, Kinds};

/// Expected positional structure and types of a projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub kinds: Vec<Option<Kinds>>,
}

impl Shape {
    /// Create a shape from an explicit vector of positional kind constraints.
    pub fn new(kinds: Vec<Option<Kinds>>) -> Self {
        Self { kinds }
    }

    /// Any `count` columns without type restrictions.
    pub fn arity(count: usize) -> Self {
        Self {
            kinds: vec![None; count],
        }
    }

    /// Columns of the classes `fields`'s have.
    pub fn of(fields: &[Field]) -> Self {
        let kinds = fields
            .iter()
            .map(|f| {
                let mut set = BTreeSet::new();
                set.insert(classify(&f.r#type));
                Some(set)
            })
            .collect();
        Self { kinds }
    }

    /// Arity of this shape.
    pub fn len(&self) -> usize {
        self.kinds.len()
    }

    /// Positional kind constraint at index `position`.
    pub fn at(&self, position: usize) -> Option<&Kinds> {
        self.kinds.get(position).and_then(|k| k.as_ref())
    }
}
