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

/// The way to every file from here, and what each may be used for:
/// `notes.txt`, `src/main.rs`.
pub fn files(directory: &Directory) -> Vec<(String, Mode)> {
    let mut found = Vec::new();
    let mut pending = vec![(String::new(), directory)];

    while let Some((path, directory)) = pending.pop() {
        for (name, entry) in directory {
            match entry {
                Entry::File(mode) => found.push((format!("{path}{name}"), *mode)),
                Entry::Directory(inner) => pending.push((format!("{path}{name}/"), inner)),
            }
        }
    }

    found
}
