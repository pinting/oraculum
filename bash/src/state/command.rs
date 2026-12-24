//! The simple command being written.

use super::flow::{Copied, Reach};
use super::sum::Sum;
use super::test::Test;
use super::word::{Last, Source, Word};
use crate::model::counts::Match;
use crate::model::{Kind, Printed, Value};

/// The end of a here-document, and whether what stands before it is text and
/// nothing else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delimiter {
    pub word: String,
    pub is_quoted: bool,
}

/// What a variable is given.
#[derive(Clone, Copy, Debug)]
pub struct Given {
    pub kind: Kind,
    /// What is in it. Of an array only whether there is anything.
    pub value: Value,
    pub copied: Option<Copied>,
    /// Whether it is no more negative than what it takes the place of.
    pub grows: bool,
}

impl From<Kind> for Given {
    fn from(kind: Kind) -> Self {
        Self {
            kind,
            value: match kind {
                Kind::Scalar(value) => value,
                _ => Value::TEXT,
            },
            copied: None,
            grows: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Command {
    /// The variable being assigned, or the function being called. There are
    /// more where one is assigned in the middle of that, as `x` is in
    /// `y=$((++x))`.
    pub targets: Vec<String>,
    /// What the variable being expanded holds, and whose value that is.
    pub subject: (Value, Option<Source>),
    pub word: Word,
    /// Every word of the list being written: of an array, or a `for`.
    pub words: Option<Value>,
    /// The variable of its own it is going to give a value.
    pub fills: Option<&'static str>,
    /// How many words have been written, and how many of them are sure to be
    /// there.
    pub count: usize,
    pub arguments: usize,
    /// What the command gives a value once it runs.
    pub promises: Vec<(String, Given)>,
    /// What holds in the body of a `for ((...))` being written, and after it.
    pub before: (Reach, Reach),
    /// The arithmetic being written, innermost last.
    pub sums: Vec<Sum>,
    /// The `[ ]` or `[[ ]]` being written.
    pub test: Test,
    /// How far it goes along with the commands that print a number.
    pub matches: Vec<Match>,
    /// The numbers it prints and nothing else, if it does.
    pub prints: Option<Printed>,
    /// Whether it always succeeds or always fails, if either.
    pub verdict: Option<bool>,
    pub delimiter: Delimiter,
    /// What the last part of the `word` in `${name:-word}` was.
    pub after: Last,
    /// The command around the `$(< file)` being written.
    pub outer: Option<Box<Command>>,
}

impl Command {
    /// The innermost target.
    pub fn target(&self) -> &str {
        self.targets.last().map_or("", String::as_str)
    }

    pub fn take_target(&mut self) -> String {
        let target = self.targets.pop();
        debug_assert!(target.is_some(), "a value for no variable");

        target.unwrap_or_default()
    }
}
