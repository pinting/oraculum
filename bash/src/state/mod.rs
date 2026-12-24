//! What a script has established so far, apart from the grammar that writes it.
//!
//! * `flow.rs` - what is declared at the point being written
//! * `list.rs` - how that changes along `a && b || c | d`
//! * `scope.rs` - what the loops that are open do to the variables around them
//! * `block.rs` - the compound commands that are open
//! * `command.rs` - the simple command being written
//! * `word.rs` - the word of it being written
//! * `sum.rs` - the arithmetic being written
//! * `test.rs` - what a test says about the variables in it

pub mod block;
pub mod command;
pub mod flow;
pub mod list;
pub mod scope;
pub mod sum;
pub mod test;
pub mod word;

pub use block::{Block, Branch, Frame, Stage};
pub use command::{Command, Delimiter, Given};
pub use flow::{Copied, Flow, Function, Known, Reach, Status};
pub use list::{Connector, List};
pub use scope::Scope;
pub use sum::Sum;
pub use test::Lesson;
pub use word::{Last, Source, Word};
