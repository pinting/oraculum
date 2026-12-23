//! What a script has established so far, apart from the grammar that writes it.
//!
//! * `flow.rs` - what is declared at the point being written
//! * `list.rs` - how that changes along `a && b || c | d`
//! * `block.rs` - the compound commands that are open, and what each owes the
//!   text after it
//! * `command.rs` - the simple command being written

pub mod block;
pub mod command;
pub mod flow;
pub mod list;

pub use block::{Block, Branch, Frame, Stage};
pub use command::{Command, Last, Shape};
pub use flow::{Flow, Function, Names};
pub use list::List;
