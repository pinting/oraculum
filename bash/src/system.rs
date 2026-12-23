//! Finding out what this machine has.
//!
//! The answer is a configuration as [`config`](crate::config) reads it: the
//! names of the variables a script started from here would see, and of the
//! binaries it could run. No value is ever part of it.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};

use common::ConfigError;
use serde_json::{json, Value};

/// Prints every variable a script starts with and what it holds, one to a
/// line. Whatever arithmetic would misread counts as a string. The variables of
/// the loop itself are positional parameters, which are not listed, and
/// `BASH_EXECUTION_STRING` is only there because this one is run with `-c`.
const PROBE: &str = r#"
set -- $(compgen -v)
while (( $# )); do
    if [[ $1 != _ && $1 != BASH_EXECUTION_STRING ]] && [[ -v $1 || ${!1@a} == *[aA]* ]]; then
        case ${!1@a} in
            *A*) printf '%s map\n' "$1" ;;
            *a*) printf '%s array\n' "$1" ;;
            *)
                case ${!1} in
                    0 | [1-9] | [1-9]*[0-9])
                        case ${!1} in
                            *[!0-9]* | ???????????????????*) printf '%s string\n' "$1" ;;
                            *) printf '%s integer\n' "$1" ;;
                        esac ;;
                    *) printf '%s string\n' "$1" ;;
                esac ;;
        esac
    fi
    shift
done
"#;

/// What a script started by this process would find.
pub fn discover() -> Result<Value, ConfigError> {
    discover_in(std::env::vars_os())
}

/// What a script started with `environment` would find.
pub fn discover_in(
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Value, ConfigError> {
    let environment: BTreeMap<OsString, OsString> = environment.into_iter().collect();
    let path = environment.get(OsStr::new("PATH")).cloned();

    Ok(json!({
        "variables": variables(&environment)?,
        "binaries": path.as_deref().map(binaries).unwrap_or_default(),
        "arguments": 0,
    }))
}

/// Ask Bash, which adds variables of its own to the ones it is given.
fn variables(
    environment: &BTreeMap<OsString, OsString>,
) -> Result<BTreeMap<String, String>, ConfigError> {
    let failed = |reason: String| ConfigError::new(format!("cannot ask bash: {reason}"));

    // By its full name: the environment of the child is not to be searched.
    let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("bash"))
        .find(|path| is_executable(path))
        .unwrap_or_else(|| "/bin/bash".into());

    let output = Command::new(bash)
        .args(["--noprofile", "--norc", "-c", PROBE])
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
        .map(|(name, kind)| (name.to_string(), kind.to_string()))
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

/// Whether the user running this may execute the file at `path`.
fn is_executable(path: &Path) -> bool {
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };

    // SAFETY: `name` is a string that ends in a zero and outlives the call.
    path.is_file() && unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
}
