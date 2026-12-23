//! What a variable may hold.
//!
//! Bash has strings, indexed arrays and associative arrays, and reads a string
//! as a number wherever arithmetic asks for one. Whether that works depends on
//! what the string says, so integers are a kind of their own here: only a
//! variable that never held anything else may stand in an expression.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Integer,
    String,
    /// The variable of a loop over words that all have something in them. It
    /// reads as a string, and may be the key of a map, which an empty string
    /// may not. Only its loop assigns it.
    Filled,
    Array {
        /// Whether every element is an integer.
        integers: bool,
    },
    Map,
}

impl Kind {
    /// An array nothing is known about.
    pub const ARRAY: Kind = Kind::Array { integers: false };

    /// Whether a variable of this kind is sure to have something in it.
    pub fn is_filled(self) -> bool {
        matches!(self, Self::Integer | Self::Filled)
    }

    pub fn is_scalar(self) -> bool {
        matches!(self, Self::Integer | Self::String | Self::Filled)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Integer => "integer",
            Self::String => "string",
            Self::Filled => "filled string",
            Self::Array { integers: true } => "array of integers",
            Self::Array { integers: false } => "array",
            Self::Map => "map",
        })
    }
}
