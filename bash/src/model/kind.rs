//! What a variable may hold.
//!
//! Bash has strings, indexed arrays and associative arrays, and reads a string
//! as a number wherever arithmetic asks for one. Whether that works depends on
//! what the string says, and a string that says something else ends the script.
//! So a text only counts as a number if the script can tell that it is one: it
//! has written it, has looked at it with a test, or has it from a command that
//! prints nothing else. What anybody else wrote is text.
//!
//! ```text
//!             positive
//!                |
//!             natural
//!            /       \
//!       integer     digits
//!            \       /
//!              text
//! ```

use std::fmt;

/// What is known about a text as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Number {
    /// Nothing.
    Text,
    /// Nothing but digits, any number of them. Arithmetic takes `08` for octal,
    /// and only reads it as `10#08`.
    Digits,
    /// An integer the way arithmetic reads one.
    Integer,
    /// The same, and not negative.
    Natural,
    /// The same, and not zero.
    Positive,
}

impl Number {
    /// Whether this will do where `wanted` is asked for.
    pub fn is_at_least(self, wanted: Number) -> bool {
        match wanted {
            Self::Text => true,
            Self::Digits => matches!(self, Self::Digits | Self::Natural | Self::Positive),
            Self::Integer => matches!(self, Self::Integer | Self::Natural | Self::Positive),
            Self::Natural => matches!(self, Self::Natural | Self::Positive),
            Self::Positive => self == Self::Positive,
        }
    }

    pub fn is_integer(self) -> bool {
        self.is_at_least(Self::Integer)
    }

    /// What is true of either of the two.
    pub fn or(self, other: Number) -> Number {
        match () {
            () if self.is_at_least(other) => other,
            () if other.is_at_least(self) => self,
            () => Self::Text,
        }
    }

    /// What is true of something both are true of.
    pub fn and(self, other: Number) -> Number {
        match () {
            () if self.is_at_least(other) => self,
            () if other.is_at_least(self) => other,
            () => Self::Natural,
        }
    }

    /// Whether `text` is an integer arithmetic reads the way it is written, and
    /// which kind: a leading zero would make it octal, and more digits would
    /// not fit.
    pub fn of(text: &str) -> Number {
        let digits = text.strip_prefix('-').unwrap_or(text);

        let is_integer = digits.len() <= 18
            && digits.starts_with(|digit: char| ('1'..='9').contains(&digit))
            && digits.bytes().all(|digit| digit.is_ascii_digit());

        match () {
            () if text == "0" => Self::Natural,
            () if !is_integer => Self::Text,
            () if text.starts_with('-') => Self::Integer,
            () => Self::Positive,
        }
    }

    /// What is known about a number for which `number <operator> constant` is
    /// true.
    pub fn compared(self, operator: &str, constant: i64) -> Number {
        let learned = match (operator, constant) {
            (">", 0..) | (">=" | "==", 1..) => Self::Positive,
            (">", -1) | (">=" | "==", 0) => Self::Natural,
            ("!=", 0) if self.is_at_least(Self::Natural) => Self::Positive,
            _ => return self,
        };

        self.and(learned)
    }
}

/// What is known about a text that is not there yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub number: Number,
    /// Whether it is sure to have something in it. One that is not may be a
    /// number or nothing.
    pub is_filled: bool,
}

impl Default for Value {
    fn default() -> Self {
        Self::TEXT
    }
}

impl Value {
    /// Any text there is.
    pub const TEXT: Value = Value::new(Number::Text, false);
    /// Any text but an empty one.
    pub const FILLED: Value = Value::new(Number::Text, true);
    pub const DIGITS: Value = Value::new(Number::Digits, true);
    /// An integer, or nothing, which arithmetic takes for a zero where it is
    /// asked for by name.
    pub const COUNT: Value = Value::new(Number::Integer, false);
    pub const INTEGER: Value = Value::new(Number::Integer, true);
    pub const NATURAL: Value = Value::new(Number::Natural, true);
    pub const POSITIVE: Value = Value::new(Number::Positive, true);

    /// What a number may be asked to be.
    pub const NUMBERS: [Value; 4] = [Self::COUNT, Self::INTEGER, Self::NATURAL, Self::POSITIVE];

    pub const fn new(number: Number, is_filled: bool) -> Value {
        Value { number, is_filled }
    }

    /// What `text` is worth.
    pub fn of(text: &str) -> Value {
        Value::new(Number::of(text), !text.is_empty())
    }

    /// The same with something in it.
    pub fn filled(self) -> Value {
        Value::new(self.number, true)
    }

    /// The same with perhaps nothing in it.
    pub fn unsure(self) -> Value {
        Value::new(self.number, false)
    }

    /// Whether this will do where `wanted` is asked for.
    pub fn is_at_least(self, wanted: Value) -> bool {
        self.number.is_at_least(wanted.number) && (self.is_filled || !wanted.is_filled)
    }

    /// This with `next` written right after it. Two integers side by side are
    /// not taken for one.
    pub fn followed_by(self, next: Value) -> Value {
        Value::new(Number::Text, self.is_filled || next.is_filled)
    }

    /// What is true of either of the two.
    pub fn or(self, other: Value) -> Value {
        Value::new(
            self.number.or(other.number),
            self.is_filled && other.is_filled,
        )
    }

    /// What is true of something both are true of.
    pub fn and(self, other: Value) -> Value {
        Value::new(
            self.number.and(other.number),
            self.is_filled || other.is_filled,
        )
    }
}

/// What a variable is, on every path through the script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scalar(Value),
    /// An array, by what its elements are. One that has none yet is taken for
    /// an array of whatever is asked for first.
    Array(Number),
    Map,
}

impl Kind {
    /// An array nothing has been put into.
    pub const EMPTY: Kind = Kind::Array(Number::Positive);

    pub fn is_scalar(self) -> bool {
        matches!(self, Self::Scalar(_))
    }

    /// Whether it is an array or a map of any text.
    pub fn is_array(self) -> bool {
        matches!(self, Self::Array(_))
    }

    /// What is left of this for a variable that may be given something else
    /// later. An integer is only ever given integers, so it stays one, but
    /// which of them it is depends on when it is looked at.
    pub fn settled(self) -> Kind {
        match self {
            Self::Scalar(value) if value.number.is_integer() => {
                Self::Scalar(Value::new(Number::Integer, value.is_filled))
            }
            Self::Scalar(_) => Self::Scalar(Value::TEXT),
            Self::EMPTY => self,
            Self::Array(elements) if elements.is_integer() => Self::Array(Number::Integer),
            Self::Array(_) => Self::Array(Number::Text),
            Self::Map => self,
        }
    }

    /// What a variable is that has been given values of both kinds. The two
    /// are alike: the grammar sees to that.
    pub fn or(self, other: Kind) -> Kind {
        match (self, other) {
            (Self::Scalar(one), Self::Scalar(other)) => Self::Scalar(one.or(other)),
            (Self::Array(one), Self::Array(other)) => Self::Array(one.or(other)),
            _ => self,
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Text => "text",
            Self::Digits => "digits",
            Self::Integer => "integer",
            Self::Natural => "natural",
            Self::Positive => "positive",
        })
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.number, self.is_filled) {
            (Number::Text, true) => write!(f, "filled text"),
            (Number::Text, false) | (_, true) => write!(f, "{}", self.number),
            (_, false) => write!(f, "{} or nothing", self.number),
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Scalar(value) => write!(f, "{value}"),
            Self::EMPTY => write!(f, "array"),
            Self::Array(elements) => write!(f, "array of {elements}"),
            Self::Map => write!(f, "map"),
        }
    }
}
