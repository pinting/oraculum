//! The compound commands that are open.
//!
//! A block is a call: opening one suspends the command around it, and closing
//! it goes on where that one left off. A [`Frame`] is the return address - what
//! follows the block and the state it interrupted - so that one grammar for a
//! list of commands serves the body of every loop, branch, function, subshell
//! and command substitution there is.
//!
//! What a block establishes for the text after it is worked out here: the
//! branches of an `if` meet at its `fi`, the body of a loop may never have run,
//! and a subshell leaves nothing behind.

use super::command::Command;
use super::flow::{meet, Flow, Names};
use super::list::List;
use crate::graph::Thunk;

/// What is being written, and what it has to remember.
#[derive(Clone, Debug)]
pub enum Block {
    /// `{ ...; }`
    Group,
    /// `( ... )`
    Subshell,
    /// `$( ... )`
    Substitution,
    If {
        branch: Branch,
        /// What holds once every condition so far has failed.
        refused: Names,
        /// What every finished branch established.
        joined: Option<Names>,
    },
    Loop {
        stage: Stage,
        /// Whether the body runs when the condition fails.
        until: bool,
        /// What holds once the loop is over.
        after: Names,
        /// The variable to forget with the loop.
        variable: Option<String>,
    },
    Case {
        /// What holds before any pattern was tried.
        before: Names,
        joined: Option<Names>,
        /// Whether some pattern takes everything.
        exhaustive: bool,
    },
    Function {
        name: String,
        /// What every `return` so far left established.
        returned: Option<Names>,
        /// The arguments read by number, of the script around it.
        arity: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Condition,
    Then,
    Else,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Condition,
    Body,
}

/// An open block, and everything it interrupted.
#[derive(Clone)]
pub struct Frame {
    pub block: Block,
    /// Where the grammar goes on once the block is closed.
    pub resume: Thunk,
    /// The state before the block.
    pub flow: Flow,
    pub command: Command,
    pub list: List,
    pub jump: Option<usize>,
}

/// What holds after a branch, given what held after the ones before it.
pub fn join(joined: &Option<Names>, live: &Names) -> Names {
    match joined {
        Some(joined) => meet(joined, live),
        None => live.clone(),
    }
}
