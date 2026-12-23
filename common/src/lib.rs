//! What the language engines have in common.
//!
//! `kernel` walks token indexes and knows nothing about languages. `sqlp` and
//! `bashp` each know one language and nothing about indexes. What is left over
//! is the same for both, and lives here:
//!
//! - [`language`]: the interface a driver talks to, whichever language is
//!   behind it: configure it with JSON, ask what may follow, feed what was
//!   chosen
//! - [`runtime`]: the graph a grammar is written as, and the engine that walks
//!   it through the kernel
//! - [`grammar`]: the combinators a clause is built from
//! - [`suggest`]: the permitted tokens, cut down to what a person can read
//! - [`trace`]: printing the semantic state as it changes
//! - [`testing`]: the corpus format and the character feeder of the test suites
//!
//! A language supplies a context - its semantic state - and a grammar over it.
//! Everything here is generic over that context and never looks inside it.

pub mod grammar;
pub mod language;
pub mod runtime;
pub mod session;
pub mod suggest;
#[cfg(feature = "testing")]
pub mod testing;
pub mod trace;

pub use kernel::Vocabulary;
pub use language::{ConfigError, Hint, Language, Parser, TokenId};
pub use runtime::{Context, Engine, IndexDraft, IndexFactory, Node, Selector, Step, Thunk};
pub use session::Session;
