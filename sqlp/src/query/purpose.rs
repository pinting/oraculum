//! Purpose: what a subquery is written for, which decides what it has to produce.
//!
//! A subquery is a query of its own, written inside another one, and where it
//! stands decides its contract (`contract.rs`) the way a definition's frame does:
//!
//! * **Scalar** - a value - `x = (SELECT MAX(id) FROM posts)` - so one column,
//!   and one row: an aggregate over the whole query, never grouped
//! * **Membership** - the list of an `IN` - one column, as many rows as it likes
//! * **Existence** - the query of an `EXISTS` - anything at all
//! * **Derivation** - a table of the FROM clause - `(SELECT ...) AS d` - so every
//!   column named, the ones the projection already read off `d`
//!   among them, and none named like a column the projection
//!   names bare, which `d` would make ambiguous
//!
//! Subqueries nest, but not without end: `NESTING` is how many may be open at
//! once, counting from the statement's own queries.

use rustc_hash::FxHashSet as HashSet;

use crate::model::Kinds;

/// Maximum number of nested subqueries allowed.
pub const NESTING: usize = 2;

/// Scalar subquery producing a single row and column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scalar {
    pub kinds: Kinds,
}

/// Membership test subquery for `IN (...)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Membership {
    pub kinds: Kinds,
}

/// Existence test subquery for `EXISTS (...)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Existence;

/// Derived table subquery in FROM clause: `(SELECT ...) AS alias`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Derivation {
    pub alias: Option<String>,
    pub required: Vec<(String, Option<Kinds>)>,
    pub forbidden: HashSet<String>,
}

impl Derivation {
    /// Create a new derivation subquery purpose.
    pub fn new(
        alias: Option<impl Into<String>>,
        required: Vec<(String, Option<Kinds>)>,
        forbidden: HashSet<String>,
    ) -> Self {
        Self {
            alias: alias.map(|a| a.into()),
            required,
            forbidden,
        }
    }
}

/// Purpose distinguishing how a subquery is used in its outer context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    Scalar(Scalar),
    Membership(Membership),
    Existence(Existence),
    Derivation(Derivation),
}
