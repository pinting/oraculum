//! The lifecycle of a statement: definitions first, then the main query.
//!
//! ```text
//! PREAMBLE -> DECLARATION -> DEFINITION -> PREAMBLE -> ... -> MAIN
//! ```
//!
//! * **PREAMBLE** - no query is open. What comes next is either another `WITH`
//!   definition or the main `SELECT`.
//! * **DECLARATION** - a definition has been named and is being declared: its
//!   column list, if it has one, up to the `SELECT` that opens its body.
//! * **DEFINITION** - a definition's query is open. Closing it pushes it onto the
//!   stack and goes back to the preamble.
//! * **MAIN** - the main query is open, and the statement ends with it.
//!
//! The clause machine of `clause.rs` runs inside each open query, and a compound
//! query runs one per member; this machine only says which query is open, and
//! whether one may be opened at all.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::fmt;

use super::machine::{Machine, Transitions};

/// Phase of statement lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Phase {
    Preamble,
    Declaration,
    Definition,
    Main,
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preamble => write!(f, "preamble"),
            Self::Declaration => write!(f, "declaration"),
            Self::Definition => write!(f, "definition"),
            Self::Main => write!(f, "main"),
        }
    }
}

/// Build a fresh statement lifecycle machine starting at [`Phase::Preamble`].
pub fn statement_machine() -> Machine<Phase> {
    let mut table: Transitions<Phase> = HashMap::default();

    let mut s = HashSet::default();
    s.insert(Phase::Declaration);
    s.insert(Phase::Main);
    table.insert(Phase::Preamble, s);

    let mut s = HashSet::default();
    s.insert(Phase::Definition);
    table.insert(Phase::Declaration, s);

    let mut s = HashSet::default();
    s.insert(Phase::Preamble);
    table.insert(Phase::Definition, s);

    table.insert(Phase::Main, HashSet::default());

    Machine::new(table, Phase::Preamble)
}
