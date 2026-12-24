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

use super::counts::Counts;
use super::directory::{files, Directory, Mode};
use super::kind::Kind;
use super::words::{KEYWORDS, SHELL_VARIABLES, SHELL_VARIABLE_PATTERN};

/// What a name may look like at all.
const NAME: &str = "[a-zA-Z_][a-zA-Z0-9_]*";

pub struct World {
    /// The variables of the environment and of the shell itself.
    pub variables: BTreeMap<String, Kind>,
    /// How many arguments the script is run with.
    pub arguments: usize,
    /// The commands that are written with plain arguments.
    pub commands: Vec<IndexDraft>,
    /// The executables of the directory the script starts in, by the way to
    /// them from there.
    pub programs: Vec<IndexDraft>,
    /// What a variable of the script may be called.
    pub free_variable: IndexDraft,
    /// What a function of the script may be called.
    pub free_function: IndexDraft,
    /// The ones of them that print numbers.
    pub counts: Counts,
    /// The builtins this Bash has.
    builtins: BTreeSet<String>,
    /// Every file of the directory, by the way to it.
    files: BTreeSet<String>,
}

impl World {
    /// `written` are the builtins the grammar has a syntax for.
    ///
    /// They are not to be had as a plain command, although some systems have
    /// binaries of these names as well: Bash would run the builtin, and what a
    /// `cd` or a `read` does to the script has to be known.
    pub fn new(
        variables: BTreeMap<String, Kind>,
        binaries: BTreeSet<String>,
        builtins: BTreeSet<String>,
        mut counts: Counts,
        directory: &Directory,
        arguments: usize,
        written: &[&str],
    ) -> Self {
        counts.retain(|name| binaries.contains(name) && is_plain(name) && !written.contains(&name));

        let commands = binaries
            .iter()
            .map(String::as_str)
            .filter(|name| is_plain(name) && !KEYWORDS.contains(name) && !written.contains(name));

        let files = files(directory);

        let programs = files
            .iter()
            .filter(|(path, mode)| *mode == Mode::Executable && path.split('/').all(is_plain))
            .map(|(path, _)| format!("./{path}"));

        let taken_variables = variables
            .keys()
            .map(String::as_str)
            .chain(SHELL_VARIABLES.iter().copied())
            .chain(KEYWORDS.iter().copied());

        let taken_functions = binaries
            .iter()
            .chain(&builtins)
            .map(String::as_str)
            .chain(KEYWORDS.iter().copied());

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
            free_function: IndexDraft::group(IndexDraft::expression(NAME), drafts(taken_functions)),
            files: files.into_iter().map(|(path, _)| path).collect(),
            counts,
            builtins,
            variables,
        }
    }

    pub fn has_builtin(&self, name: &str) -> bool {
        self.builtins.contains(name)
    }

    /// Whether there is a file at `path`, seen from where the script starts.
    pub fn has_file(&self, path: &str) -> bool {
        self.files.contains(path.strip_prefix("./").unwrap_or(path))
    }
}

fn drafts(names: impl Iterator<Item = impl Into<String>>) -> Vec<IndexDraft> {
    let names: BTreeSet<String> = names.map(Into::into).collect();

    names.into_iter().map(IndexDraft::lattice).collect()
}

/// Whether a command can be written as it is, with nothing in it to quote.
fn is_plain(name: &str) -> bool {
    let starts = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let goes_on = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);

    name.starts_with(starts) && name.chars().all(goes_on)
}
