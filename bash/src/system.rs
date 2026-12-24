//! Finding out what this machine has.
//!
//! The answer is a configuration as [`config`](crate::config) reads it: the
//! names of the variables a script started from here would see, of the binaries
//! it could run, of the builtins its Bash has and of the files around it, along
//! with the commands that turned out to print a number. No value and no content
//! is ever part of it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::ConfigError;
use serde_json::{json, Map, Value};

/// How many files are listed, and how deep they may lie. What is near comes
/// first.
const ENTRIES: usize = 500;
const DEPTH: usize = 4;

/// Commands that may print one integer and nothing else, as `counts` of the
/// configuration has them. Which of these do is found out by running them.
const COUNTS: &[&str] = &[
    "date +%s",
    "getconf _NPROCESSORS_ONLN",
    "grep -c PATTERN",
    "grep -c PATTERN FILE",
    "grep -ci PATTERN",
    "grep -ci PATTERN FILE",
    "grep -cE PATTERN",
    "grep -cE PATTERN FILE",
    "grep -cv PATTERN",
    "grep -cv PATTERN FILE",
    "id -g",
    "id -u",
    "nproc",
    "stat -c %Y FILE",
    "stat -c %s FILE",
    "stat -f %m FILE",
    "stat -f %z FILE",
    "wc -c",
    "wc -l",
    "wc -m",
    "wc -w",
];

/// The same for `sequences`: commands that print one integer to a line.
const SEQUENCES: &[&str] = &[
    "seq NUMBER",
    "seq NUMBER NUMBER",
    "seq NUMBER NUMBER NUMBER",
];

/// Runs each of its arguments with nothing to read, and prints those that print
/// an integer last. Some write a million as `1e+06`.
const COUNT: &str = r#"
for command; do
    words=()

    for word in $command; do
        case $word in
            PATTERN) words+=(x) ;;
            FILE) words+=(/dev/null) ;;
            NUMBER) words+=(1000000) ;;
            *) words+=("$word") ;;
        esac
    done

    type -P "${words[0]}" > /dev/null || continue
    number=$(command -- "${words[@]}" 2> /dev/null < /dev/null)
    [[ $command == *NUMBER* ]] && number=${number##*$'\n'}
    [[ $number =~ ^[[:blank:]]*-?(0|[1-9][0-9]{0,17})$ ]] && echo "count $command"
done
exit 0
"#;

/// Prints what Bash has to say about itself, one thing to a line: its builtins,
/// those of them it calls special, and every variable a script starts with
/// along with what it holds. Whatever arithmetic would misread counts as a string. The variables of
/// the loop itself are positional parameters, which are not listed, and
/// `BASH_EXECUTION_STRING` is only there because this one is run with `-c`.
const PROBE: &str = r#"
compgen -b | while read -r name; do echo "builtin $name"; done
enable -s | while read -r _ name; do echo "special $name"; done
set -- $(compgen -v)
while (( $# )); do
    if [[ $1 != _ && $1 != BASH_EXECUTION_STRING ]] && [[ -v $1 || ${!1@a} == *[aA]* ]]; then
        case ${!1@a} in
            *A*) printf 'map %s\n' "$1" ;;
            *a*) printf 'array %s\n' "$1" ;;
            *)
                case ${!1} in
                    0 | [1-9] | [1-9]*[0-9])
                        case ${!1} in
                            *[!0-9]* | ???????????????????*) printf 'string %s\n' "$1" ;;
                            *) printf 'integer %s\n' "$1" ;;
                        esac ;;
                    *) printf 'string %s\n' "$1" ;;
                esac ;;
        esac
    fi
    shift
done
"#;

/// What a script started by this process would find.
pub fn discover() -> Result<Value, ConfigError> {
    let directory = std::env::current_dir()
        .map_err(|error| ConfigError::new(format!("there is no current directory: {error}")))?;

    discover_in(std::env::vars_os(), &directory)
}

/// What a script started in `directory` with `environment` would find.
pub fn discover_in(
    environment: impl IntoIterator<Item = (OsString, OsString)>,
    directory: &Path,
) -> Result<Value, ConfigError> {
    let environment: BTreeMap<OsString, OsString> = environment.into_iter().collect();
    let path = environment.get(OsStr::new("PATH")).cloned();

    let shell = ask(&environment)?;
    let mut binaries = path.as_deref().map(binaries).unwrap_or_default();

    // A special builtin acts on the script it is in, and a binary of its name
    // cannot be reached past it.
    binaries.retain(|name| !shell.special.contains(name));

    Ok(json!({
        "variables": shell.variables,
        "binaries": binaries,
        "builtins": shell.builtins,
        "counts": counting(COUNTS, &environment)?,
        "sequences": counting(SEQUENCES, &environment)?,
        "directory": files(directory),
        "arguments": 0,
    }))
}

/// What Bash has to say about itself.
#[derive(Default)]
struct Shell {
    variables: BTreeMap<String, String>,
    builtins: BTreeSet<String>,
    special: BTreeSet<String>,
}

/// Ask Bash, which has builtins, and adds variables of its own to the ones it
/// is given.
fn ask(environment: &BTreeMap<OsString, OsString>) -> Result<Shell, ConfigError> {
    let mut shell = Shell::default();

    for (kind, name) in run(PROBE, &[], environment)? {
        match kind.as_str() {
            "builtin" => drop(shell.builtins.insert(name)),
            "special" => drop(shell.special.insert(name)),
            _ => drop(shell.variables.insert(name, kind)),
        }
    }

    Ok(shell)
}

/// Those of `commands` that print a number here.
fn counting(
    commands: &[&str],
    environment: &BTreeMap<OsString, OsString>,
) -> Result<Vec<String>, ConfigError> {
    let lines = run(COUNT, commands, environment)?;

    Ok(lines.into_iter().map(|(_, command)| command).collect())
}

/// The lines a script of our own prints, each cut in two at the first blank.
fn run(
    script: &str,
    arguments: &[&str],
    environment: &BTreeMap<OsString, OsString>,
) -> Result<Vec<(String, String)>, ConfigError> {
    let failed = |reason: String| ConfigError::new(format!("cannot ask bash: {reason}"));

    // By its full name: the environment of the child is not to be searched.
    let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("bash"))
        .find(|path| is_executable(path))
        .unwrap_or_else(|| "/bin/bash".into());

    let output = Command::new(bash)
        // `-p` keeps functions of the environment out, which could go by the
        // name of a builtin.
        .args(["--noprofile", "--norc", "-p", "-c", script, "bash"])
        .args(arguments)
        .env_clear()
        .envs(environment)
        // A script that is to run first could print anything.
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| failed(error.to_string()))?;

    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).into_owned()));
    }

    let text = String::from_utf8(output.stdout).map_err(|error| failed(error.to_string()))?;

    Ok(text
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(kind, name)| (kind.to_string(), name.to_string()))
        .collect())
}

/// The files along `path` that this user may execute, by name.
fn binaries(path: &OsStr) -> BTreeSet<String> {
    std::env::split_paths(path)
        // An empty entry is the directory the script happens to run in.
        .filter(|directory| directory.is_absolute())
        .filter_map(|directory| std::fs::read_dir(directory).ok())
        .flat_map(|entries| entries.filter_map(Result::ok))
        .filter(|entry| is_executable(&entry.path()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// The files under `root`, as [`directory`](crate::config) is written down.
///
/// Only what a person would look at is looked into: neither a hidden directory,
/// nor one that says it is a cache, nor where a link leads.
fn files(root: &Path) -> Value {
    let mut tree = Map::new();
    let mut pending = VecDeque::from([Vec::<String>::new()]);
    let mut count = 0;

    while let Some(path) = pending.pop_front() {
        let Ok(entries) = std::fs::read_dir(path.iter().fold(root.into(), join)) else {
            continue;
        };

        let entries: BTreeMap<String, std::fs::DirEntry> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry)))
            .filter(|(name, _)| !name.contains(char::is_control))
            .collect();

        if !path.is_empty() && entries.contains_key("CACHEDIR.TAG") {
            continue;
        }

        for (name, entry) in entries {
            if count == ENTRIES {
                return Value::Object(tree);
            }

            count += 1;

            let is_directory = entry.path().is_dir();
            let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());

            let value = match () {
                () if is_directory => json!({}),
                () if is_executable(&entry.path()) => json!("executable"),
                () => json!("file"),
            };

            if let Some(inside) = path.iter().try_fold(&mut tree, |tree, name| {
                tree.get_mut(name).and_then(Value::as_object_mut)
            }) {
                inside.insert(name.clone(), value);
            }

            let is_open = !name.starts_with('.') && name != "node_modules";

            if is_directory && !is_link && is_open && path.len() + 1 < DEPTH {
                pending.push_back(path.iter().cloned().chain([name]).collect());
            }
        }
    }

    Value::Object(tree)
}

fn join(path: PathBuf, name: &String) -> PathBuf {
    path.join(name)
}

/// Whether the user running this may execute the file at `path`.
fn is_executable(path: &Path) -> bool {
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };

    // SAFETY: `name` is a string that ends in a zero and outlives the call.
    path.is_file() && unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
}
