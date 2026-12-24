//! What is in the directory a script is started from.
//!
//! ```json
//! { "build.sh": "executable", "notes.txt": "file", "src": { "main.rs": "file" } }
//! ```
//!
//! A directory is an object, and one that was not looked into an empty one.

use std::collections::BTreeMap;

use serde::Deserialize;

pub type Directory = BTreeMap<String, Entry>;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Entry {
    File(Mode),
    Directory(Directory),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    File,
    /// A file that the user running the script may execute.
    Executable,
}

/// The way to every executable from here: `./build.sh`, `./bin/run`.
pub fn programs(directory: &Directory) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![(".".to_string(), directory)];

    while let Some((path, directory)) = pending.pop() {
        for (name, entry) in directory {
            let path = format!("{path}/{name}");

            match entry {
                Entry::File(Mode::Executable) => found.push(path),
                Entry::File(Mode::File) => {}
                Entry::Directory(inner) => pending.push((path, inner)),
            }
        }
    }

    found
}
