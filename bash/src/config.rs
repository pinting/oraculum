//! The JSON the outside of a script is configured with.
//!
//! ```json
//! {
//!     "variables": { "HOME": "string", "UID": "integer", "DIRSTACK": "array" },
//!     "binaries": ["cat", "echo", "grep", "ls"],
//!     "builtins": ["cd", "echo", "exit", "read"],
//!     "counts": ["wc -l", "grep -c PATTERN", "stat -c %s FILE"],
//!     "sequences": ["seq NUMBER NUMBER"],
//!     "directory": { "build.sh": "executable", "src": { "main.rs": "file" } },
//!     "arguments": 0
//! }
//! ```
//!
//! `variables` are the ones that have a value before the script starts, with
//! what they hold; `binaries` are the commands the user running it may run, by
//! name; `builtins` are the ones its Bash brings along; `counts` are those of
//! the commands that print one integer and nothing else, which is how the
//! output of a command comes to be used as a number, and `sequences` those that
//! print one to a line; `directory` is what the
//! directory it starts in has in it, of which the executables may be run as
//! well; `arguments` is how many the script is given. Whatever is left out is
//! not there.
//!
//! A builtin acts on the shell itself, so only those the grammar has a syntax
//! for may be used. One that is a binary as well, such as `echo`, is written
//! like any binary.
//!
//! An `integer` is one that is not negative. In `counts` a `FILE` stands for the
//! name of a file, without which nothing would be printed, and a `PATTERN` for
//! any other word that is no `NUMBER`. Neither may turn out to be an option, so one that comes out
//! of a variable has to be written after a `--`.
//!
//! Values are not part of it: the grammar has no use for them, and an
//! environment is full of secrets.
//!
//! [`system::discover`](crate::system::discover) writes one for this machine.

use std::collections::{BTreeMap, BTreeSet};

use common::ConfigError;
use serde::Deserialize;
use serde_json::Value;

use crate::model::directory::Entry;
use crate::model::{Counts, Directory, Kind, Number, Value as Worth, World};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    variables: BTreeMap<String, Outer>,
    #[serde(default)]
    binaries: BTreeSet<String>,
    #[serde(default)]
    builtins: BTreeSet<String>,
    #[serde(default)]
    counts: Vec<String>,
    #[serde(default)]
    sequences: Vec<String>,
    #[serde(default)]
    directory: Directory,
    #[serde(default)]
    arguments: usize,
}

/// What a variable from outside holds.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outer {
    Integer,
    String,
    Array,
    Map,
}

impl From<Outer> for Kind {
    fn from(outer: Outer) -> Self {
        match outer {
            Outer::Integer => Kind::Scalar(Worth::NATURAL),
            Outer::String => Kind::Scalar(Worth::TEXT),
            Outer::Array => Kind::Array(Number::Text),
            Outer::Map => Kind::Map,
        }
    }
}

/// The world a configuration describes. `written` are the builtins the grammar
/// has a syntax for.
pub(crate) fn read_world(config: &Value, written: &[&str]) -> Result<World, ConfigError> {
    let config = Config::deserialize(config)
        .map_err(|error| ConfigError::new(format!("not a Bash configuration: {error}")))?;

    for name in config.variables.keys() {
        if !is_name(name) {
            return Err(ConfigError::new(format!(
                "a variable cannot be called {name:?}"
            )));
        }
    }

    for name in &config.binaries {
        if name.is_empty() || name.contains('/') {
            return Err(ConfigError::new(format!(
                "{name:?} is not the name of a binary"
            )));
        }
    }

    if let Some(name) = misnamed(&config.directory) {
        return Err(ConfigError::new(format!(
            "{name:?} is not the name of a file"
        )));
    }

    let variables = config
        .variables
        .into_iter()
        .map(|(name, outer)| (name, outer.into()))
        .collect();

    Ok(World::new(
        variables,
        config.binaries,
        config.builtins,
        Counts::new(&config.counts, &config.sequences),
        &config.directory,
        config.arguments,
        written,
    ))
}

/// The first name in `directory` that leads somewhere else.
fn misnamed(directory: &Directory) -> Option<&str> {
    directory.iter().find_map(|(name, entry)| {
        if name.contains('/') || matches!(name.as_str(), "" | "." | "..") {
            return Some(name.as_str());
        }

        match entry {
            Entry::Directory(inner) => misnamed(inner),
            Entry::File(_) => None,
        }
    })
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();

    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}
