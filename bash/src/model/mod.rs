//! What Bash has before a script says anything.
//!
//! * `kind.rs` - what a variable may hold
//! * `words.rs` - the names Bash itself has taken
//! * `directory.rs` - the files around the script
//! * `world.rs` - the variables and commands of the system the script is for
//! * `danger.rs` - which of those commands are known to only read

pub mod danger;
pub mod directory;
pub mod kind;
pub mod words;
pub mod world;

pub use danger::Argument;
pub use directory::Directory;
pub use kind::Kind;
pub use world::World;
