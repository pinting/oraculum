//! Generation state shared by the nodes of the syntax graph.
//!
//! A context is what a node of the graph carries: the script as far as it has
//! been written. That is
//!
//! * the **world** the script is for, which never changes;
//! * the **flow**: which variables and functions are declared at this point;
//! * the **frames**: the compound commands that are open, innermost last, each
//!   with what it interrupted and where the grammar goes on after it;
//! * the **list** and the **command** being written, inside the innermost.
//!
//! Every operation here answers whether it was possible. One that was not ends
//! the branch of the graph it was tried on.
//!
//! * `variables.rs` - names, and giving them a value
//! * `values.rs` - what may be relied on about that value
//! * `commands.rs` - what a command does besides that: calls, directories,
//!   arguments, redirections, and leaving a block
//! * `blocks.rs` - opening and closing the compound commands

mod blocks;
mod commands;
mod values;
mod variables;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::graph::Thunk;
use crate::model::{Number, Printed, World};
use crate::state::{Command, Flow, Frame, List, Scope};

#[derive(Clone)]
pub struct Context {
    pub world: Arc<World>,
    pub flow: Flow,
    pub frames: Vec<Arc<Frame>>,
    pub list: List,
    pub command: Command,
    /// The loops and functions that are open, innermost last.
    scopes: Vec<Arc<Scope>>,
    /// What the function being written takes its arguments for.
    claims: BTreeMap<usize, Number>,
    /// The numbers the command substitution that closed last leaves behind, if
    /// that is all it does.
    pub printed: Option<Printed>,
    /// The outermost block a `break` or `return` written in this one leaves.
    jump: Option<usize>,
    /// How many arguments the function being written reads by number.
    arity: usize,
    /// Where the grammar goes on after the block that closed last.
    resume: Option<Thunk>,
    /// Whether the function being written runs a program of the directory.
    needs_directory: bool,
    /// Whether a loop that is open does, which will have to find it again on
    /// the next round. No `cd` can be allowed in it after that.
    anchored: bool,
}

impl Context {
    pub fn new(world: Arc<World>) -> Self {
        Self {
            world,
            flow: Flow::default(),
            frames: Vec::new(),
            list: List::default(),
            command: Command::default(),
            scopes: Vec::new(),
            claims: BTreeMap::new(),
            printed: None,
            jump: None,
            arity: 0,
            resume: None,
            needs_directory: false,
            anchored: false,
        }
    }
}

impl common::Context for Context {}

/// The block `common::trace` prints after every selector.
impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let blocks: Vec<String> = self
            .frames
            .iter()
            .map(|frame| frame.block.to_string())
            .collect();

        let variables: Vec<String> = self
            .flow
            .kinds
            .iter()
            .map(|(name, kind)| {
                let set = if self.flow.is_set(name) { "" } else { "?" };

                match kind.is_scalar() {
                    true => format!("{name}{set}: {}", self.value(name)),
                    false => format!("{name}{set}: {kind}"),
                }
            })
            .collect();

        let functions: Vec<String> = self
            .flow
            .functions
            .iter()
            .map(|(name, function)| format!("{name}/{}", function.arity))
            .collect();

        write!(
            f,
            "Outer            = {} variables, {} commands\n\
             Open             = {}\n\
             Variables        = {}\n\
             Functions        = {}\n\
             Reached          = {}",
            self.world.variables.len(),
            self.world.commands.len(),
            blocks.join(" > "),
            variables.join(", "),
            functions.join(", "),
            self.flow.reach().is_some()
        )
    }
}
