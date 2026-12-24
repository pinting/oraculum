//! The system a script is written for.
//!
//! The variables that exist before the script starts and the commands the user
//! running it may run. None of it changes while the script is written, and the
//! script may take none of these names for itself.
//!
//! Every place a command may start offers all of the commands, and every name
//! the script invents has to avoid all of them, so the indexes for both are
//! drafted once, here.

use std::collections::{BTreeMap, BTreeSet};

use common::IndexDraft;

use super::directory::{programs, Directory};
use super::kind::Kind;
use super::words::{BUILTINS, KEYWORDS, PLAIN_BUILTINS, SHELL_VARIABLES, SHELL_VARIABLE_PATTERN};

/// What a name may look like at all.
const NAME: &str = "[a-zA-Z_][a-zA-Z0-9_]*";

pub struct World {
    /// The variables of the environment and of the shell itself.
    pub variables: BTreeMap<String, Kind>,
    /// How many arguments the script is run with.
    pub arguments: usize,
    /// Commands taking plain arguments: the binaries, and builtins like them.
    pub commands: Vec<IndexDraft>,
    /// The executables of the directory the script starts in, by the way to
    /// them from there.
    pub programs: Vec<IndexDraft>,
    /// What a variable of the script may be called.
    pub free_variable: IndexDraft,
    /// What a function of the script may be called.
    pub free_function: IndexDraft,
}

impl World {
    pub fn new(
        variables: BTreeMap<String, Kind>,
        binaries: &BTreeSet<String>,
        directory: &Directory,
        arguments: usize,
    ) -> Self {
        let reachable =
            |name: &&str| is_plain(name) && !KEYWORDS.contains(name) && !BUILTINS.contains(name);

        let commands: BTreeSet<&str> = binaries
            .iter()
            .map(String::as_str)
            .filter(reachable)
            .chain(PLAIN_BUILTINS.iter().copied())
            .collect();

        let taken_variables: BTreeSet<&str> = variables
            .keys()
            .map(String::as_str)
            .chain(SHELL_VARIABLES.iter().copied())
            .chain(KEYWORDS.iter().copied())
            .collect();

        let programs = programs(directory);

        let programs: BTreeSet<&str> = programs
            .iter()
            .map(String::as_str)
            .filter(|path| path.split('/').skip(1).all(is_plain))
            .collect();

        let taken_commands: BTreeSet<&str> = binaries
            .iter()
            .map(String::as_str)
            .chain(KEYWORDS.iter().copied())
            .chain(BUILTINS.iter().copied())
            .collect();

        Self {
            arguments,
            commands: drafts(commands),
            programs: drafts(programs),
            free_variable: IndexDraft::group(
                IndexDraft::expression(NAME),
                drafts(taken_variables)
                    .into_iter()
                    .chain([IndexDraft::expression(SHELL_VARIABLE_PATTERN)])
                    .collect(),
            ),
            free_function: IndexDraft::group(IndexDraft::expression(NAME), drafts(taken_commands)),
            variables,
        }
    }
}

fn drafts(names: BTreeSet<&str>) -> Vec<IndexDraft> {
    names.into_iter().map(IndexDraft::lattice).collect()
}

/// Whether a command can be written as it is, with nothing in it to quote.
fn is_plain(name: &str) -> bool {
    let starts = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let goes_on = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);

    name.starts_with(starts) && name.chars().all(goes_on)
}
