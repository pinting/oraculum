//! The compound commands that are open.
//!
//! A block is a call: opening one suspends the command around it, and closing
//! it goes on where that one left off. A [`Frame`] is the return address - what
//! follows the block and the state it interrupted - so that one grammar for a
//! list of commands serves the body of every loop, branch, function, subshell
//! and command substitution there is.

use std::fmt;

use super::command::Command;
use super::flow::{Flow, Reach};
use super::list::List;
use crate::graph::Thunk;
use crate::model::Value;

/// What is being written, and what it has to remember.
#[derive(Clone, Debug)]
pub enum Block {
    /// `{ ...; }`
    Group,
    /// `( ... )`
    Subshell,
    /// `$( ... )`
    Substitution {
        /// Whether it stands in arithmetic or in a here-document, which take
        /// some of what is in it for their own.
        is_confined: bool,
        /// What the text it leaves behind has to be. Only one pipeline can be a
        /// number.
        wanted: Value,
    },
    If {
        branch: Branch,
        /// What holds once every condition so far has failed.
        refused: Reach,
        /// What holds after the finished branches. `None` if there are none, or
        /// none that gets to its end.
        joined: Reach,
    },
    Loop {
        stage: Stage,
        /// Whether the body runs when the condition fails.
        until: bool,
        /// What holds once the loop is over, by its condition or a `break`.
        after: Reach,
        /// The variable to forget with the loop.
        variable: Option<String>,
    },
    Case {
        /// What holds before any pattern was tried.
        before: Reach,
        joined: Reach,
        /// Whether some pattern takes everything.
        exhaustive: bool,
    },
    Function {
        name: String,
        /// What every `return` so far left established.
        returned: Reach,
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

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group => write!(f, "{{ }}"),
            Self::Subshell => write!(f, "( )"),
            Self::Substitution { .. } => write!(f, "$( )"),
            Self::If { .. } => write!(f, "if"),
            Self::Loop { .. } => write!(f, "loop"),
            Self::Case { .. } => write!(f, "case"),
            Self::Function { name, .. } => write!(f, "{name}()"),
        }
    }
}
