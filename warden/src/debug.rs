//! The generation loop with a person in place of the model.
//!
//! Each line that is entered is added to the text if all of it is permitted,
//! and changes nothing if any of it is not; then the answer says how far it
//! would have got and what could have stood there instead. Either way the list
//! of what may come next follows, the way an autocomplete would show it.
//!
//! A line ending in a tab is completed as far as there is only one way to go
//! on. What cannot be typed on a line, and everything that is not text, is a
//! command that starts with a colon.

use std::io::{self, BufRead, Write};
use std::sync::Arc;

use common::suggest::{self, Routes, Suggestions};
use common::{Hint, Parser, TokenId, Vocabulary};

/// How many suggestions a position is shown with.
const SHOWN: usize = 40;

const HELP: &str = "\
Enter text to add it. End it with a tab to have it completed.

  :1, :2, ...   take that suggestion
  :find TEXT    suggestions that start with TEXT
  :waiting      what the engine is waiting for
  :nl           add a line break
  :undo         take back the last step
  :reset        start over
  :help         this
  :quit         leave";

/// Something that was added, as it has to be added again after an undo.
enum Entry {
    Text(String),
    Token(TokenId),
}

pub struct Debugger {
    parser: Box<dyn Parser>,
    vocabulary: Arc<Vocabulary<TokenId>>,
    entries: Vec<Entry>,
    /// The numbered list on the screen.
    shown: Suggestions,
}

/// Whether to go on after a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Continue,
    Quit,
}

impl Debugger {
    pub fn new(parser: Box<dyn Parser>, vocabulary: Arc<Vocabulary<TokenId>>) -> Self {
        let mut debugger = Self {
            parser,
            vocabulary,
            entries: Vec::new(),
            shown: Suggestions::default(),
        };

        debugger.suggest("");

        debugger
    }

    /// Read lines from `input` until it ends or says to stop.
    pub fn run(&mut self, input: impl BufRead, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "Enter text, or :help.\n\n{}", self.position())?;
        write!(output, "> ")?;
        output.flush()?;

        for line in input.lines() {
            let (answer, next) = self.enter(&line?);

            writeln!(output, "{answer}")?;

            if next == Next::Quit {
                return Ok(());
            }

            write!(output, "> ")?;
            output.flush()?;
        }

        writeln!(output)
    }

    pub fn text(&self) -> String {
        self.parser.text()
    }

    /// Act on one line, and answer what to show for it.
    pub fn enter(&mut self, line: &str) -> (String, Next) {
        let answer = match line.split_once(' ').unwrap_or((line, "")) {
            (":quit", _) => return (self.parser.text(), Next::Quit),
            (":help", _) => HELP.to_string(),
            (":waiting", _) => self.waiting(),
            (":find", prefix) => {
                self.suggest(prefix);
                self.list()
            }
            (":nl", _) => self.write("\n"),
            (":undo", _) => {
                self.entries.pop();
                self.replay();
                self.position()
            }
            (":reset", _) => {
                self.entries.clear();
                self.replay();
                self.position()
            }
            (command, "") if number(command).is_some() => {
                self.take(number(command).unwrap_or_default())
            }
            _ => match line.strip_suffix('\t') {
                Some(start) => self.complete(start),
                None => self.write(line),
            },
        };

        (answer, Next::Continue)
    }

    /// Add `text`, or say why not.
    fn write(&mut self, text: &str) -> String {
        if let Err(refusal) = self.add(text) {
            return refusal;
        }

        self.position()
    }

    fn add(&mut self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }

        let taken = suggest::write(self.parser.as_mut(), &self.vocabulary, text);

        if taken == text.len() {
            self.entries.push(Entry::Text(text.to_string()));
            self.suggest("");

            return Ok(());
        }

        // Stand where it went wrong for as long as it takes to look around.
        let refused: String = text[taken..].chars().take(1).collect();
        let before = self.parser.text().to_string();

        self.suggest("");

        let expected = self.list();

        self.replay();

        Err(format!(
            "Refused {refused:?} after {before:?}. Nothing was added; there it could go on with\n{expected}"
        ))
    }

    /// Add `start` and whatever is the only way to go on from there.
    fn complete(&mut self, start: &str) -> String {
        if let Err(refusal) = self.add(start) {
            return refusal;
        }

        let rest = self.only_way();

        match rest.is_empty() {
            true => self.position(),
            false => self.write(&rest),
        }
    }

    /// The beginning every word the engine is waiting for has in common.
    /// Nothing, if anything but a fixed word may follow.
    fn only_way(&self) -> String {
        let mut common: Option<String> = None;

        for hint in self.parser.hints() {
            let Hint::Word(word) = hint else {
                return String::new();
            };

            common = Some(match common {
                None => word,
                Some(common) => common
                    .chars()
                    .zip(word.chars())
                    .take_while(|(a, b)| a == b)
                    .map(|(a, _)| a)
                    .collect(),
            });
        }

        common.unwrap_or_default()
    }

    /// Take the suggestion shown under `number`.
    fn take(&mut self, number: usize) -> String {
        let Some(route) = number
            .checked_sub(1)
            .and_then(|index| self.shown.routes.get(index))
        else {
            return format!("There is no suggestion {number}.");
        };

        let id = route.id;

        self.parser.feed(id);
        self.entries.push(Entry::Token(id));
        self.suggest("");

        self.position()
    }

    /// Go through every entry again, from the beginning.
    fn replay(&mut self) {
        self.parser.reset();

        for entry in &self.entries {
            match entry {
                Entry::Text(text) => {
                    suggest::write(self.parser.as_mut(), &self.vocabulary, text);
                }
                Entry::Token(id) => {
                    self.parser.feed(*id);
                }
            }
        }

        self.suggest("");
    }

    fn suggest(&mut self, prefix: &str) {
        self.shown = Routes::read(self.parser.as_ref(), &self.vocabulary).suggest(prefix, SHOWN);
    }

    /// The text so far, whether it is whole, and what may follow.
    fn position(&self) -> String {
        let state = match (self.parser.is_complete(), self.parser.is_dangerous()) {
            (true, true) => "complete, dangerous",
            (true, false) => "complete",
            (false, _) => "unfinished",
        };

        format!("[{state}] {}\n{}", self.parser.text(), self.list())
    }

    fn list(&self) -> String {
        if self.shown.routes.is_empty() {
            return "  nothing".to_string();
        }

        let mut line = String::from(" ");

        for (index, route) in self.shown.routes.iter().enumerate() {
            line += &format!(" {}:{}", index + 1, visible(&route.text));
        }

        if self.shown.hidden > 0 {
            line += &format!("  ... and {} more", self.shown.hidden);
        }

        line
    }

    fn waiting(&self) -> String {
        let hints: Vec<String> = self
            .parser
            .hints()
            .iter()
            .map(|hint| match hint {
                Hint::Word(word) => format!("  {word:?}"),
                Hint::Pattern(pattern) => format!("  /{pattern}/"),
            })
            .collect();

        match hints.is_empty() {
            true => "  nothing".to_string(),
            false => hints.join("\n"),
        }
    }
}

fn number(command: &str) -> Option<usize> {
    command.strip_prefix(':')?.parse().ok()
}

/// A token with its blanks made visible.
fn visible(token: &str) -> String {
    token
        .replace(' ', "␣")
        .replace('\t', "⇥")
        .replace('\n', "⏎")
}
