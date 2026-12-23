//! The permitted tokens, cut down to what a person can read.
//!
//! A regular expression that takes any name offers most of the vocabulary, so
//! the keywords and columns among the permitted tokens are buried under every
//! token that starts with a lowercase letter. This is the list an autocomplete
//! would show instead.

use crate::language::{Hint, Parser, TokenId};
use crate::Vocabulary;

/// How many tokens are worth listing before the list is narrowed.
pub const ROUTE_LIMIT: usize = 100;

/// What [`narrow`] keeps on offer even though no word is spelled with it: the
/// separators a word is reached through, brackets, and the characters a
/// literal opens with. Those are matched by expressions, so narrowing to words
/// alone would leave nothing to go on with.
const SEPARATORS: &[&str] = &[
    "\n", " ", "\t", "!", "\"", "#", "$", "&", "'", "(", ")", "*", "+", ",", "-", ".", "/", "0",
    "1", "2", "3", "4", "5", "6", "7", "8", "9", ":", ";", "<", "=", ">", "?", "@", "[", "\\", "]",
    "^", "`", "{", "|", "}", "~",
];

/// A token and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub id: TokenId,
    pub text: String,
}

/// The permitted tokens of one position, readable and typeable ones only.
#[derive(Clone, Debug, Default)]
pub struct Routes {
    routes: Vec<Route>,
    words: Vec<String>,
}

/// One screenful of routes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    pub routes: Vec<Route>,
    /// How many routes answer the filter; all that survived without one.
    pub matching: usize,
    /// How many permitted routes exist that are not shown.
    pub hidden: usize,
    /// How many permitted routes there are.
    pub total: usize,
}

impl Routes {
    /// Read the position `parser` stands at.
    pub fn read(parser: &dyn Parser, vocabulary: &Vocabulary<TokenId>) -> Self {
        let mut routes: Vec<Route> = parser
            .permitted()
            .into_iter()
            .filter_map(|id| {
                let text = vocabulary.get_token_by_id(id)?;

                is_readable(text).then(|| Route {
                    id,
                    text: text.to_string(),
                })
            })
            .collect();

        routes.sort_by(|a, b| a.text.cmp(&b.text));
        routes.dedup_by(|a, b| a.text == b.text);

        let words = parser
            .hints()
            .into_iter()
            .filter_map(|hint| match hint {
                Hint::Word(word) => Some(word),
                Hint::Pattern(_) => None,
            })
            .collect();

        Self { routes, words }
    }

    pub fn len(&self) -> usize {
        self.routes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// The token spelled exactly `text`, if it may come next.
    pub fn exact(&self, text: &str) -> Option<TokenId> {
        self.routes
            .binary_search_by(|route| route.text.as_str().cmp(text))
            .ok()
            .map(|position| self.routes[position].id)
    }

    /// At most `limit` routes starting with `prefix`.
    ///
    /// With nothing typed, a long list is narrowed to the tokens that start a
    /// word the engine is waiting for. With something typed it is not, because
    /// reaching what was hidden is the reason for typing; shorter tokens come
    /// first, so a single letter offers itself before the long words that
    /// happen to begin with it.
    pub fn suggest(&self, prefix: &str, limit: usize) -> Suggestions {
        let mut found: Vec<&Route> = self
            .routes
            .iter()
            .filter(|route| route.text.starts_with(prefix))
            .collect();

        if !prefix.is_empty() {
            found.sort_by_key(|route| route.text.len());
        } else if found.len() > ROUTE_LIMIT {
            found = self.narrow(found);
        }

        let matching = found.len();
        let pool = if prefix.is_empty() {
            self.routes.len()
        } else {
            matching
        };

        found.truncate(limit);

        Suggestions {
            hidden: pool - found.len(),
            routes: found.into_iter().cloned().collect(),
            matching,
            total: self.routes.len(),
        }
    }

    /// The routes a word in progress starts with, or all of them if that leaves
    /// nothing.
    fn narrow<'a>(&self, routes: Vec<&'a Route>) -> Vec<&'a Route> {
        let narrowed: Vec<&Route> = routes
            .iter()
            .copied()
            .filter(|route| {
                SEPARATORS.contains(&route.text.as_str())
                    || self.words.iter().any(|word| word.starts_with(&route.text))
            })
            .collect();

        if narrowed.is_empty() {
            routes
        } else {
            narrowed
        }
    }
}

/// Whether a token can be shown in a list and typed back.
///
/// Control characters would corrupt the line, and a run of whitespace cannot
/// be told from any other once printed. A line break on its own is kept: it is
/// what separates the commands of a script.
fn is_readable(token: &str) -> bool {
    if token == "\n" || token == "\t" {
        return true;
    }

    if token.chars().count() > 1 && token.chars().all(char::is_whitespace) {
        return false;
    }

    !token.chars().any(char::is_control)
}

/// Feed `text` one character at a time.
///
/// Answers how many bytes were taken; less than the whole means the character
/// there is not permitted, or not a token of its own. The parser is left in
/// front of it, not ended by it.
pub fn write(parser: &mut dyn Parser, vocabulary: &Vocabulary<TokenId>, text: &str) -> usize {
    for (position, character) in text.char_indices() {
        let mut buffer = [0; 4];

        let taken = vocabulary
            .get_id_by_token(character.encode_utf8(&mut buffer))
            .filter(|id| parser.permitted().binary_search(id).is_ok())
            .is_some_and(|id| parser.feed(id));

        if !taken {
            return position;
        }
    }

    text.len()
}
