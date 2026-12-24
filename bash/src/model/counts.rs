//! The commands that print numbers.
//!
//! What a command prints is text to a script, unless the configuration says
//! otherwise. It names those that print one integer and nothing else, and those
//! that print one to a line, by what is written after them:
//!
//! ```text
//! wc -l        grep -c PATTERN FILE        seq NUMBER NUMBER
//! ```

use std::collections::BTreeMap;

use super::kind::{Number, Value};

/// A part of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// A word that is written like this.
    Word(String),
    /// `PATTERN`: any word that is not an option.
    Pattern,
    /// `FILE`: the name of a file, which has to be there for a number to come
    /// out.
    File,
    /// `NUMBER`
    Number,
}

#[derive(Debug)]
struct Pattern {
    parts: Vec<Part>,
    is_many: bool,
}

/// What a command prints, where that is nothing but numbers.
#[derive(Clone, Copy, Debug)]
pub struct Printed {
    pub value: Value,
    /// Whether it is any number of them, each on a line of its own.
    pub is_many: bool,
}

/// A command being compared with one of these.
#[derive(Clone, Debug)]
pub struct Match {
    /// Which of the ones of its name.
    pattern: usize,
    /// How many of its parts have been written.
    parts: usize,
    /// Whether the options have been ended by a `--`.
    is_past_options: bool,
    /// Whether it is sure to print anything.
    is_sure: bool,
}

/// What is known about a word of a command.
#[derive(Clone, Copy, Debug)]
pub struct Argument<'a> {
    /// All of it, if it is written out.
    pub text: Option<&'a str>,
    /// Whether it is exactly one word.
    pub is_single: bool,
    /// Whether it starts with something other than a dash.
    pub is_plain: bool,
    pub value: Value,
}

/// All of them, by their first word.
#[derive(Debug, Default)]
pub struct Counts {
    patterns: BTreeMap<String, Vec<Pattern>>,
}

impl Counts {
    /// `counts` print one number, `sequences` any number of them.
    pub fn new(counts: &[String], sequences: &[String]) -> Self {
        let mut patterns: BTreeMap<String, Vec<Pattern>> = BTreeMap::new();

        let counts = counts.iter().map(|command| (command, false));
        let sequences = sequences.iter().map(|command| (command, true));

        for (command, is_many) in counts.chain(sequences) {
            let mut words = command.split_whitespace();

            let Some(name) = words.next() else {
                continue;
            };

            let parts = words.map(|word| match word {
                "PATTERN" => Part::Pattern,
                "FILE" => Part::File,
                "NUMBER" => Part::Number,
                word => Part::Word(word.to_string()),
            });

            patterns.entry(name.to_string()).or_default().push(Pattern {
                parts: parts.collect(),
                is_many,
            });
        }

        Self { patterns }
    }

    /// Leave out the ones that cannot be run.
    pub fn retain(&mut self, exists: impl Fn(&str) -> bool) {
        self.patterns.retain(|name, _| exists(name));
    }

    /// Whether there is one that prints a number whatever it is given to read.
    pub fn can_end_anything(&self) -> bool {
        self.patterns
            .values()
            .flatten()
            .any(|pattern| !pattern.is_many && !pattern.parts.contains(&Part::File))
    }

    /// What the command `name` could turn out to be.
    pub fn begin(&self, name: &str) -> Vec<Match> {
        let count = self.patterns.get(name).map_or(0, Vec::len);

        (0..count)
            .map(|pattern| Match {
                pattern,
                parts: 0,
                is_past_options: false,
                is_sure: true,
            })
            .collect()
    }

    /// Keep those of `matches` that the command `name` still is with
    /// `argument` after it.
    pub fn go_on(
        &self,
        name: &str,
        matches: &mut Vec<Match>,
        argument: Argument<'_>,
        is_there: impl Fn(&str) -> bool,
    ) {
        let Some(patterns) = self.patterns.get(name) else {
            return;
        };

        let Argument { text, value, .. } = argument;

        matches.retain_mut(|one| {
            let is_operand = argument.is_single && (one.is_past_options || argument.is_plain);

            one.is_sure &= match patterns[one.pattern].parts.get(one.parts) {
                Some(Part::Word(wanted)) if text == Some(wanted) => true,
                Some(Part::Pattern | Part::File) if text == Some("--") && !one.is_past_options => {
                    one.is_past_options = true;

                    return true;
                }
                // Some patterns are none, such as a lone bracket.
                Some(Part::Pattern) if is_operand => text.is_some_and(is_ordinary),
                Some(Part::File) if is_operand => text.is_some_and(&is_there),
                Some(Part::Number) if argument.is_single && value.is_at_least(Value::INTEGER) => {
                    true
                }
                _ => return false,
            };

            one.parts += 1;

            true
        });
    }

    /// What the command `name` prints, if one of `matches` is all of it.
    pub fn end(&self, name: &str, matches: &[Match]) -> Option<Printed> {
        let patterns = self.patterns.get(name)?;

        matches
            .iter()
            .find(|one| patterns[one.pattern].parts.len() == one.parts)
            .map(|one| Printed {
                value: Value::new(Number::Integer, one.is_sure),
                is_many: patterns[one.pattern].is_many,
            })
    }
}

/// Whether a text is a regular expression that matches itself.
fn is_ordinary(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || " _,:/=@%-".contains(c))
}
