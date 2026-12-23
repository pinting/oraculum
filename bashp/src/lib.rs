//! `bashp` - a Bash syntax graph generator built on the `kernel` library.
//!
//! It is to Bash what `sqlp` is to SQL: `bashp` owns the modelling and the
//! syntax graph, `kernel` owns the indexes and the heads walking them, and
//! `common` is the engine between the two.
//!
//! What a schema is to a query, the system is to a script: the variables that
//! exist before it starts, and the commands the user running it may run.
//!
//! - [`language`]: Bash behind the interface every language shares
//! - [`config`]: the JSON a system is described with
//! - [`system`]: finding out what this one has
//! - [`model`]: the kinds of variables, Bash's own names, the outer world
//! - [`state`]: definite assignment, lists, blocks, and the command being written
//! - [`context`]: the generation state a node is resolved against
//! - [`graph`]: the shared graph types, over that state
//! - [`grammar`]: the language, from a word up to a script

pub mod config;
mod context;
mod grammar;
mod graph;
mod language;
mod model;
mod state;
#[cfg(not(target_family = "wasm"))]
pub mod system;

pub use language::Bash;
