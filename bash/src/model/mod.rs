//! What Bash has before a script says anything.
//!
//! * `kind.rs` - what a variable may hold
//! * `words.rs` - the names that mean something to Bash itself
//! * `counts.rs` - the commands that print numbers
//! * `directory.rs` - the files around the script
//! * `world.rs` - the variables and commands of the system the script is for

pub mod counts;
pub mod directory;
pub mod kind;
pub mod words;
pub mod world;

pub use counts::{Argument, Counts, Printed};
pub use directory::Directory;
pub use kind::{Kind, Number, Value};
pub use world::World;
