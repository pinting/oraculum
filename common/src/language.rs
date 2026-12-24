//! The interface between a language engine and whatever drives it.
//!
//! A driver holds a [`Language`] and never needs to know which one. It opens a
//! [`Parser`] with a JSON object describing the world the language is written
//! against - the schema of a database, the binaries and variables of a system -
//! and from there on there are two questions: what may follow, and here is what
//! was chosen.
//!
//! ```text
//! language.open(config, indexes) -> parser
//! loop:
//!     parser.permitted()           -> token ids
//!     parser.permitted_among(ids)  -> those of them that may follow
//!     parser.feed(id)              -> whether it was permitted
//! ```
//!
//! Token ids are those of the vocabulary the [`IndexFactory`] was built over.

use std::fmt;
use std::sync::Arc;

use serde_json::Value;

use crate::runtime::IndexFactory;

/// A token of the vocabulary, as the model numbers it.
pub type TokenId = u32;

/// A language something can be generated in.
pub trait Language: Send + Sync {
    /// What a command line calls it: `sql`, `bash`.
    fn name(&self) -> &'static str;

    /// The configuration of the system this runs on, where the language can
    /// find one out. A database schema has to be supplied; the binaries on the
    /// `PATH` can be looked up.
    fn discover(&self) -> Option<Result<Value, ConfigError>> {
        None
    }

    /// Start a generation in the world `config` describes.
    ///
    /// `indexes` may be shared between any number of parsers over the same
    /// vocabulary, of this language or another, and should be: building it
    /// scans the whole vocabulary.
    fn open(
        &self,
        config: &Value,
        indexes: Arc<IndexFactory>,
    ) -> Result<Box<dyn Parser>, ConfigError>;
}

/// One generation in progress.
pub trait Parser: Send {
    /// The tokens that may come next, ascending.
    ///
    /// Every character that may come next is among them, and every longer token
    /// that stays within one piece of the grammar. One that spans several, such
    /// as ` email` with the blank before the column, is only answered for by
    /// [`permitted_among`](Parser::permitted_among): there are too many to list.
    ///
    /// The end of sequence token is among them exactly when [`is_complete`]
    /// says the text may end here, so a sampler can be masked with this and
    /// nothing else.
    ///
    /// [`is_complete`]: Parser::is_complete
    fn permitted(&self) -> Vec<TokenId>;

    /// The tokens among `candidates` that may come next, in the order given,
    /// whether [`permitted`](Parser::permitted) lists them or not.
    ///
    /// Models write most words with the blank in front of them, so a sampler
    /// should ask this about the tokens its model likes best.
    fn permitted_among(&self, candidates: &[TokenId]) -> Vec<TokenId>;

    /// Take a token. Answers whether it was permitted.
    ///
    /// A refused token ends the generation: nothing is permitted after it, and
    /// only [`reset`](Parser::reset) starts another.
    fn feed(&mut self, token: TokenId) -> bool;

    /// Whether the text is whole as it stands.
    fn is_complete(&self) -> bool;

    /// Whether running the text could delete or change something. Where the
    /// language cannot tell, it says that it could.
    fn is_dangerous(&self) -> bool;

    /// The text written so far.
    fn text(&self) -> String;

    /// What the engine is waiting for, for showing to a person.
    fn hints(&self) -> Vec<Hint>;

    /// Go back to the beginning, over the same configuration.
    fn reset(&mut self);
}

/// Something the engine is part way through matching.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hint {
    /// A fixed word, as far as it is still unwritten.
    Word(String),
    /// Whatever matches a regular expression.
    Pattern(String),
}

/// Why a configuration was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}
