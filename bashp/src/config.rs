//! The JSON the outside of a script is configured with.
//!
//! ```json
//! {
//!     "variables": { "HOME": "string", "UID": "integer", "DIRSTACK": "array" },
//!     "binaries": ["cat", "grep", "ls"],
//!     "arguments": 0
//! }
//! ```
//!
//! `variables` are the ones that have a value before the script starts, with
//! what they hold; `binaries` are the commands the user running it may run, by
//! name; `arguments` is how many the script is given, none if left out. Values
//! are not part of it: the grammar has no use for them, and an environment is
//! full of secrets.
//!
//! [`system::discover`](crate::system::discover) writes one for this machine.

use std::collections::{BTreeMap, BTreeSet};

use common::ConfigError;
use serde::Deserialize;
use serde_json::Value;

use crate::model::{Kind, World};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    variables: BTreeMap<String, Outer>,
    #[serde(default)]
    binaries: BTreeSet<String>,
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
            Outer::Integer => Kind::Integer,
            Outer::String => Kind::String,
            Outer::Array => Kind::ARRAY,
            Outer::Map => Kind::Map,
        }
    }
}

/// The world a configuration describes.
pub(crate) fn read_world(config: &Value) -> Result<World, ConfigError> {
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

    let variables = config
        .variables
        .into_iter()
        .map(|(name, outer)| (name, outer.into()))
        .collect();

    Ok(World::new(variables, &config.binaries, config.arguments))
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();

    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}
