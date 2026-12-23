//! Feeding one text into a parser, one character at a time.
//!
//! Every single character of the text has to be a token of its own, which the
//! Gemma vocabulary does supply for the whole of printable ASCII.

use std::sync::Arc;

use crate::language::{Parser, TokenId};
use crate::suggest;
use crate::Vocabulary;

/// What happened when a text was fed in.
///
/// `consumed` is how many bytes the parser took before it stopped, so a stuck
/// feed points at exactly the character the graph refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub completed: bool,
    pub consumed: usize,
}

impl Outcome {
    /// Where the feed stopped, as the text taken and the character refused.
    pub fn describe(&self, text: &str) -> String {
        if self.completed {
            return "completed".to_string();
        }

        let (taken, rest) = text.split_at(self.consumed);

        match rest.chars().next() {
            Some(refused) => format!("took {taken:?}, then was refused {refused:?}"),
            None => format!("took {taken:?}, which is unfinished"),
        }
    }
}

/// A parser reused across texts, reset before each.
pub struct Feeder {
    parser: Box<dyn Parser>,
    vocabulary: Arc<Vocabulary<TokenId>>,
}

impl Feeder {
    pub fn new(parser: Box<dyn Parser>, vocabulary: Arc<Vocabulary<TokenId>>) -> Self {
        Self { parser, vocabulary }
    }

    /// Walk `text` from the beginning.
    pub fn feed(&mut self, text: &str) -> Outcome {
        self.parser.reset();

        let consumed = suggest::write(self.parser.as_mut(), &self.vocabulary, text);

        Outcome {
            completed: consumed == text.len() && self.parser.is_complete(),
            consumed,
        }
    }

    pub fn parser(&mut self) -> &mut dyn Parser {
        self.parser.as_mut()
    }
}
