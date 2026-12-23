//! Where a value is written, which decides what it may be.

use std::sync::Arc;

use crate::grammar::tokens::EXPRESSION_DEPTH;
use crate::graph::Thunk;
use crate::model::{Kinds, TypeClass, AGGREGATED, LITERAL_CLASSES, NUMERIC};
use crate::query::expression::Expr;

/// Continuation taking an expression and producing a thunk.
pub type Then = Arc<dyn Fn(Expr) -> Thunk + Send + Sync>;

/// The classes both allow; `None` allows every class.
pub fn meet(first: Option<Kinds>, second: Option<Kinds>) -> Option<Kinds> {
    match (first, second) {
        (None, s) => s,
        (f, None) => f,
        (Some(f), Some(s)) => Some(f.intersection(&s).copied().collect()),
    }
}

/// What a value has to be made of, beyond its class.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Need {
    /// Anything of the row: columns, and whatever is built from them.
    Row,
    /// Nothing of the row, outside an aggregate: the same value for every row.
    Constant,
    /// A constant that aggregates somewhere, which is what keeps a query to one row.
    Aggregate,
}

/// Where a value is written, which decides what it may be.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Position {
    /// The classes the value may have; `None` for every class.
    pub kinds: Option<Kinds>,
    /// How many calls and CASEs may still nest.
    pub depth: usize,
    /// Whether aggregates are permitted in this position.
    pub aggregates: bool,
    /// Whether window functions are permitted in this position.
    pub windows: bool,
    /// Structural need (Row, Constant, or Aggregate).
    pub need: Need,
}

impl Default for Position {
    fn default() -> Self {
        Self {
            kinds: None,
            depth: EXPRESSION_DEPTH,
            aggregates: true,
            windows: true,
            need: Need::Row,
        }
    }
}

impl Position {
    /// Construct a new `Position`.
    pub fn new(
        kinds: Option<Kinds>,
        depth: usize,
        aggregates: bool,
        windows: bool,
        need: Need,
    ) -> Self {
        Self {
            kinds,
            depth,
            aggregates,
            windows,
            need,
        }
    }

    /// Whether this position reads row columns directly.
    pub fn reads_row(&self) -> bool {
        self.need == Need::Row
    }

    /// Whether any value can be written here at all.
    ///
    /// Only a position that needs an aggregate can be closed off: it needs
    /// room for one more call, and to allow a class an aggregate can have.
    pub fn is_open(&self) -> bool {
        if self.need != Need::Aggregate {
            return true;
        }
        self.depth > 0
            && self.aggregates
            && (self.kinds.is_none() || !self.kinds.as_ref().unwrap().is_disjoint(&AGGREGATED))
    }

    /// Whether `kind` is admitted by this position.
    pub fn allows(&self, kind: TypeClass) -> bool {
        self.kinds.as_ref().is_none_or(|k| k.contains(&kind))
    }

    /// The classes with a literal the value may have, in a stable order.
    pub fn classes(&self) -> Vec<TypeClass> {
        LITERAL_CLASSES
            .iter()
            .copied()
            .filter(|&k| self.allows(k))
            .collect()
    }

    /// An argument of a call, or a part of a CASE, written here.
    ///
    /// It reads the row where this one does, and is constant otherwise - the
    /// aggregate a position needs is carried by one argument only.
    pub fn within(&self, kinds: Option<Kinds>, aggregates: Option<bool>) -> Self {
        Self {
            kinds,
            depth: self.depth.saturating_sub(1),
            aggregates: aggregates.unwrap_or(self.aggregates),
            windows: false,
            need: if self.reads_row() {
                Need::Row
            } else {
                Need::Constant
            },
        }
    }

    /// The argument of a call that carries what this position needs.
    pub fn carrying(&self, kinds: Option<Kinds>) -> Self {
        let mut p = self.within(kinds, None);
        p.need = self.need;
        p
    }

    /// The right side of an arithmetic operator written here.
    ///
    /// The left side already holds whatever aggregate was needed.
    pub fn beside(&self) -> Self {
        Self {
            kinds: Some(NUMERIC.clone()),
            depth: self.depth,
            aggregates: self.aggregates,
            windows: self.windows,
            need: if self.reads_row() {
                Need::Row
            } else {
                Need::Constant
            },
        }
    }
}
