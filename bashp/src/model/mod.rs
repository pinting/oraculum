//! What Bash has before a script says anything.
//!
//! * `kind.rs` - what a variable may hold
//! * `words.rs` - the names Bash itself has taken
//! * `world.rs` - the variables and commands of the system the script is for

pub mod kind;
pub mod words;
pub mod world;

pub use kind::Kind;
pub use world::World;
