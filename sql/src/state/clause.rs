//! The lifecycle of one SELECT, clause by clause.
//!
//! A query is written in a fixed order and each clause is resolved against a
//! different structure, so which clause is open decides what may be asked:
//!
//! ```text
//! PROJECTION -> SOURCE -> [FILTER] -> [GROUPING -> [HAVING]]      the body
//!            -> [ORDERING] -> [LIMITING] -> CLOSED                the presentation
//! ```
//!
//! * **PROJECTION** - items are being selected; the conflicts narrow the tables.
//! * **SOURCE** - the `FROM` keyword has been taken; the join graph is built over
//!   whatever the projection ended up requiring, and entries and joins are placed.
//! * **FILTER** - `WHERE`; the FROM clause is closed and conditions are written
//!   against the relation it produced.
//! * **GROUPING** - `GROUP BY`; values of that relation are grouped on.
//! * **HAVING** - conditions over the grouped values and aggregates.
//! * **ORDERING** - `ORDER BY`; the result is complete, and is sorted.
//! * **LIMITING** - `LIMIT [OFFSET]`.
//! * **CLOSED** - the query has ended: at its terminator, its closing bracket, or
//!   the set operator that starts the next member of a compound.
//!
//! Every clause after SOURCE reads the closed relation, so leaving SOURCE - for
//! whichever of them - is where it is built. Leaving the body - for ORDERING,
//! LIMITING or CLOSED - is where the result has to be complete, which is the one
//! rule that spans clauses and is the virtual table's to check. Each boundary
//! falls on a token, and a boundary is the only place a structure is built.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::fmt;

use super::machine::{Machine, Transitions};

/// A clause in the lifecycle of one SELECT statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Clause {
    Projection,
    Source,
    Filter,
    Grouping,
    Having,
    Ordering,
    Limiting,
    Closed,
}

impl fmt::Display for Clause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Projection => write!(f, "projection"),
            Self::Source => write!(f, "source"),
            Self::Filter => write!(f, "filter"),
            Self::Grouping => write!(f, "grouping"),
            Self::Having => write!(f, "having"),
            Self::Ordering => write!(f, "ordering"),
            Self::Limiting => write!(f, "limiting"),
            Self::Closed => write!(f, "closed"),
        }
    }
}

/// The clauses a query may end its body in.
pub const BODY: [Clause; 4] = [
    Clause::Source,
    Clause::Filter,
    Clause::Grouping,
    Clause::Having,
];

/// The clauses following the query body.
pub const PRESENTATION: [Clause; 3] = [Clause::Ordering, Clause::Limiting, Clause::Closed];

/// Build a fresh clause lifecycle machine starting at [`Clause::Projection`].
pub fn clause_machine() -> Machine<Clause> {
    let mut table: Transitions<Clause> = HashMap::default();

    let mut pres_set = HashSet::default();
    pres_set.extend(PRESENTATION);

    // Projection -> Source
    let mut s = HashSet::default();
    s.insert(Clause::Source);
    table.insert(Clause::Projection, s);

    // Source -> Filter, Grouping | PRESENTATION
    let mut s = pres_set.clone();
    s.insert(Clause::Filter);
    s.insert(Clause::Grouping);
    table.insert(Clause::Source, s);

    // Filter -> Grouping | PRESENTATION
    let mut s = pres_set.clone();
    s.insert(Clause::Grouping);
    table.insert(Clause::Filter, s);

    // Grouping -> Having | PRESENTATION
    let mut s = pres_set.clone();
    s.insert(Clause::Having);
    table.insert(Clause::Grouping, s);

    // Having -> PRESENTATION
    table.insert(Clause::Having, pres_set.clone());

    // Ordering -> Limiting, Closed
    let mut s = HashSet::default();
    s.insert(Clause::Limiting);
    s.insert(Clause::Closed);
    table.insert(Clause::Ordering, s);

    // Limiting -> Closed
    let mut s = HashSet::default();
    s.insert(Clause::Closed);
    table.insert(Clause::Limiting, s);

    // Closed -> empty
    table.insert(Clause::Closed, HashSet::default());

    Machine::new(table, Clause::Projection)
}
