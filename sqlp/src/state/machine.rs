//! A finite state machine as a value.
//!
//! A machine is its transition table plus the state it stands in. It never
//! changes: `advance` answers with the machine one step on, or with `None` when the
//! table has no such edge, so a branch of the syntax graph can hold one and copy
//! it for nothing.
//!
//! Standing still is always allowed. The engine may resolve the same boundary
//! twice while it expands a branch, and taking a keyword a second time must not
//! read as an illegal move.
//!
//! What happens *on* a transition is deliberately not here. The machine says
//! whether a move is legal; the object that owns it decides what entering or
//! leaving a state means, so the shape of the lifecycle can be read in one table
//! without the work it triggers getting in the way.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::fmt;
use std::hash::Hash;
use std::sync::Arc;

/// Mapping from a state to the set of valid successor states.
pub type Transitions<S> = HashMap<S, HashSet<S>>;

/// An immutable finite state machine value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine<S: Copy + Eq + Hash> {
    table: Arc<Transitions<S>>,
    pub state: S,
}

impl<S: Copy + Eq + Hash + fmt::Display> fmt::Display for Machine<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.state)
    }
}

impl<S: Copy + Eq + Hash + fmt::Debug> Machine<S> {
    /// Create a new machine with the given transition table standing at `initial`.
    pub fn new(table: Transitions<S>, initial: S) -> Self {
        Self {
            table: Arc::new(table),
            state: initial,
        }
    }

    /// Whether the machine currently stands at `target`.
    pub fn is_at(&self, target: S) -> bool {
        self.state == target
    }

    /// Whether the machine can legally transition to `target` (including standing still).
    pub fn can_advance(&self, target: S) -> bool {
        if target == self.state {
            return true;
        }
        if let Some(next_states) = self.table.get(&self.state) {
            next_states.contains(&target)
        } else {
            false
        }
    }

    /// The machine standing at `target`, or `None` if that is no legal move.
    pub fn advance(&self, target: S) -> Option<Self> {
        if target == self.state {
            return Some(self.clone());
        }
        if !self.can_advance(target) {
            return None;
        }
        Some(Self {
            table: Arc::clone(&self.table),
            state: target,
        })
    }
}
