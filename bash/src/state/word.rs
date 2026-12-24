//! The word being written.

use super::flow::Copied;
use crate::model::Value;

/// What the last part of a word was, which is what may come after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Last {
    #[default]
    Nothing,
    /// Plain text, which goes on in one piece or not at all.
    Literal,
    /// `$name` without braces, which a letter would make another name.
    Name,
    /// A quoted part, or an expansion that ends by itself.
    Closed,
}

/// Whose value something is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Variable(String),
    /// An argument, by the number it has here.
    Argument(usize),
}

#[derive(Clone, Debug)]
pub struct Word {
    /// What it is known to be worth. `None` before anything is written.
    pub value: Option<Value>,
    pub last: Last,
    /// All of it, if it is written out in one piece.
    pub text: Option<String>,
    /// Whether it is sure to be there once it is expanded: an unquoted
    /// variable with nothing in it is no word at all.
    pub is_solid: bool,
    /// Whether the quoted part being written holds a `"$@"`, which may be no
    /// word either.
    is_spread: bool,
    /// Whether a brace has been written into it. What is put in it after that
    /// may end up next to other text than it is written next to.
    pub is_braced: bool,
    /// Whether it is exactly one word whatever its variables hold.
    pub is_single: bool,
    /// Whether it starts with something other than the dash of an option, once
    /// it has started.
    pub is_plain: Option<bool>,
    /// What it is the value of, if there is nothing else in it.
    pub source: Option<Source>,
    /// The argument it is a copy of.
    pub copied: Option<Copied>,
    /// Whether it is a sum that is no more negative than its target was before.
    pub grows: bool,
}

impl Default for Word {
    fn default() -> Self {
        Self {
            value: None,
            last: Last::default(),
            text: None,
            is_solid: false,
            is_spread: false,
            is_braced: false,
            is_single: true,
            is_plain: None,
            source: None,
            copied: None,
            grows: false,
        }
    }
}

impl Word {
    /// What it is worth as it stands. One with nothing in it is empty text.
    pub fn worth(&self) -> Value {
        self.value.unwrap_or(Value::TEXT)
    }

    /// Add the value of an expansion.
    pub fn add(&mut self, value: Value, last: Last) {
        self.value = Some(match self.value {
            Some(before) => before.followed_by(value),
            None => value,
        });

        self.last = last;
        self.text = None;
        self.source = None;
        self.copied = None;
        self.grows = false;
        self.is_solid |= value.is_at_least(Value::INTEGER);

        // `-` or nothing may come out of anything else.
        self.is_plain
            .get_or_insert(value.is_at_least(Value::NATURAL));
    }

    /// Add a piece of text written out in the script, outside of quotes.
    pub fn add_literal(&mut self, text: &str) {
        self.is_braced |= text.contains('{');
        self.is_single &= !text.contains(['*', '?', '[', '{']) && !text.starts_with('~');
        // `{,}` is no word at all.
        self.is_solid |= text.contains(|c| !"{},".contains(c));
        self.add_text(text);
    }

    /// Add a piece of text written out between double quotes.
    pub fn add_quoted(&mut self, text: &str) {
        self.is_solid = true;
        self.add_text(text);
    }

    /// Add quotes nothing is read inside of, with what is between them.
    pub fn add_verbatim(&mut self, matched: &str) {
        let text = matched
            .split_once('\'')
            .and_then(|(_, rest)| rest.strip_suffix('\''))
            .unwrap_or_default();

        self.is_solid = true;
        self.add_text(text);
        self.last = Last::Closed;

        // `$'\x61'` says something else than it reads.
        if text.contains('\\') {
            self.text = None;
        }
    }

    /// Add `{a,b}` or `{1..5}`.
    pub fn add_braces(&mut self, value: Value) {
        self.add(value, Last::Closed);
        self.is_solid = true;
        self.is_single = false;
    }

    /// Add a `"$@"` or anything else that may be any number of words.
    pub fn add_spread(&mut self, value: Value) {
        let solid = self.is_solid;

        self.add(value, Last::Closed);
        self.is_solid = solid;
        self.is_single = false;
        self.is_spread = true;
    }

    fn add_text(&mut self, text: &str) {
        let is_first = self.value.is_none();

        if !text.is_empty() {
            self.is_plain
                .get_or_insert(!text.starts_with(['-', '\\', '$']));
        }

        let is_plain = self.is_plain;

        self.add(Value::of(text), Last::Literal);
        self.is_plain = is_plain;
        self.text = is_first.then(|| text.to_string());
    }

    pub fn open_quote(&mut self) {
        self.last = Last::Nothing;
        self.is_spread = false;
    }

    /// Quotes with nothing in them are a word all the same.
    pub fn close_quote(&mut self) {
        if self.last == Last::Nothing {
            self.add_text("");
        }

        self.last = Last::Closed;
        self.is_solid |= !self.is_spread;
    }
}
