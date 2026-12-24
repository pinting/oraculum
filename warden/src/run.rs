//! Running what was written, once a person has said so.

use std::io::{self, IsTerminal, Write};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result};
use dialoguer::console::{Key, Term};

/// Whether `key` is a yes. Something dangerous takes a deliberate one: a `y`
/// is pressed out of habit.
pub fn is_approved(key: char, is_dangerous: bool) -> bool {
    match is_dangerous {
        true => key == 'Y',
        false => matches!(key, 'y' | 'Y'),
    }
}

/// Offer to run `script`, which has been shown already, and do so.
pub fn offer(script: &str, is_dangerous: bool) -> Result<ExitCode> {
    // Nobody is there to ask.
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        eprintln!("Not run: there is no terminal to ask on.");

        return Ok(ExitCode::FAILURE);
    }

    let terminal = Term::stderr();

    let question = match is_dangerous {
        true => "This may delete or change something. Press an upper case Y to run it: ",
        false => "Press y to run it: ",
    };

    write!(&terminal, "{question}")?;

    let key = match terminal.read_key() {
        Ok(Key::Char(key)) => Some(key),
        // Whatever else was pressed is not a yes, and neither is Ctrl-C.
        Ok(_) | Err(_) => None,
    };

    writeln!(&terminal, "{}", key.unwrap_or_default())?;

    if !key.is_some_and(|key| is_approved(key, is_dangerous)) {
        eprintln!("Not run.");

        return Ok(ExitCode::SUCCESS);
    }

    run(script)
}

/// Run `script` where warden was started, and answer as it does.
fn run(script: &str) -> Result<ExitCode> {
    // `-p` keeps the environment from bringing functions along: one called
    // `ls` would be run in place of the binary the script was written for.
    let status = Command::new("bash")
        .args(["--noprofile", "--norc", "-p", "-c", script])
        .status()
        .context("cannot start bash")?;

    // It has none if a signal ended it.
    let code = status.code().and_then(|code| u8::try_from(code).ok());

    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}
