//! The simple command being written.

use super::flow::Names;
use crate::model::{Argument, Kind};

/// What a word is known to be worth, as far as that can be told by reading it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Nothing written yet.
    #[default]
    Empty,
    /// One integer and nothing around it.
    Integer,
    /// Text that is sure to have something in it.
    Filled,
    Text,
}

impl Shape {
    /// The shape of this followed by `part`: two integers side by side are not
    /// one any more.
    pub fn followed_by(self, part: Shape) -> Shape {
        match (self, part) {
            (Self::Empty, _) => part,
            (Self::Text, _) | (_, Self::Text) => Self::Text,
            _ => Self::Filled,
        }
    }

    /// The shape of a list holding words of both.
    pub fn beside(self, other: Shape) -> Shape {
        match (self, other) {
            (Self::Integer, Self::Integer) => Self::Integer,
            _ => self.followed_by(other),
        }
    }

    /// The kind of a scalar assigned such a word.
    pub fn scalar(self) -> Kind {
        match self {
            Self::Integer => Kind::Integer,
            _ => Kind::String,
        }
    }

    /// The kind of an array holding such words.
    pub fn array(self) -> Kind {
        Kind::Array {
            integers: self == Self::Integer,
        }
    }
}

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

#[derive(Clone, Debug, Default)]
pub struct Command {
    /// The variable being assigned.
    pub target: String,
    /// The word being written.
    pub word: Shape,
    pub last: Last,
    /// Every word of the list being written: of an array, or a `for`.
    pub words: Shape,
    /// Whether the word is sure to be there once it is expanded: an unquoted
    /// variable with nothing in it is no word at all.
    pub solid: bool,
    /// Whether the quoted part being written holds a `"$@"`, which may be no
    /// word either.
    pub spread: bool,
    /// Whether the word is `/dev/null` and nothing else.
    pub null: bool,
    /// What the variable being expanded holds.
    pub subject: Option<Kind>,
    /// Whether a brace has been written into the word. What is put in it after
    /// that may end up next to other text than it is written next to.
    pub braced: bool,
    /// The command that is run, unless it is one of the grammar's own.
    pub name: String,
    /// What the word says, as far as that is known.
    pub said: Argument,
    /// The words that are finished.
    pub line: Vec<Argument>,
    /// Whether the redirection being written is one into a file.
    pub writes: bool,
    /// How many arguments have been written that are sure to be there.
    pub arguments: usize,
    /// For each specifier of a `printf` format, whether it takes a number.
    pub format: Vec<bool>,
    /// What holds once the command has run, while one of its redirections is
    /// written.
    pub outcome: Names,
    /// What the command declares once it runs.
    pub declares: Vec<String>,
}
