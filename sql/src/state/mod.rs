//! The state machines, kept apart from the work their transitions trigger.
//!
//! * `machine.rs` - a finite state machine as an immutable value
//! * `statement.rs` - the lifecycle of a statement: definitions, then the main query
//! * `clause.rs` - the lifecycle of one `SELECT`, clause by clause

pub mod clause;
pub mod machine;
pub mod statement;

pub use clause::*;
pub use machine::*;
pub use statement::*;
