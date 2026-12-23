//! `sqlp` - an SQL syntax graph generator built on the `kernel` library.
//!
//! `sqlp` owns the modelling and the syntax graph; `kernel` owns the indexes,
//! the active heads walking them, and the worker pool that drives them; `common`
//! is the engine between the two. The kernel reports a head that reached the end
//! of its index, and the grammar answers with the indexes that may follow.
//!
//! - [`language`]: SQL behind the interface every language shares
//! - [`config`]: the JSON a schema is configured with
//! - [`model`]: the schema, names, type classes, operators, and functions
//! - [`resolution`]: projection -> required tables -> join graph
//! - [`query`]: the virtual table: the data structure of a query, and its stack
//! - [`state`]: the state machines, apart from the work they trigger
//! - [`context`]: the generation state a node is resolved against
//! - [`graph`]: the shared graph types, over that state
//! - [`grammar`]: the SQL SELECT language, clause by clause

pub mod config;
mod context;
mod grammar;
mod graph;
mod language;
pub mod model;
mod query;
mod resolution;
mod state;

pub use language::Sql;
