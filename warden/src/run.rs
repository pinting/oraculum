//! Running what was written, once a person has said so.

use std::io::{self, BufRead, IsTerminal, Write};
use std::process::{Command, ExitCode};

use anyhow::{Context, Result};

/// What has to be typed. A single key is pressed out of habit.
const CONSENT: &str = "YES";

/// Ask on `output` whether to go on, and read the answer from `input`. Nothing
/// but a `YES` is one, and neither is the end of the input.
pub fn is_confirmed(mut input: impl BufRead, mut output: impl Write) -> io::Result<bool> {
    writeln!(output, "Type in yes in uppercase to execute")?;
    output.flush()?;

    let mut answer = String::new();
    input.read_line(&mut answer)?;

    let is_confirmed = answer.trim() == CONSENT;

    if !is_confirmed {
        writeln!(output, "Canceling execution")?;
    }

    Ok(is_confirmed)
}

/// Offer to run `script`, which has been shown already, and do so.
pub fn offer(script: &str) -> Result<ExitCode> {
    // Nobody is there to ask, or what is printed is meant for something else.
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(ExitCode::SUCCESS);
    }

    match is_confirmed(io::stdin().lock(), io::stdout().lock())? {
        true => run(script),
        false => Ok(ExitCode::SUCCESS),
    }
}

/// Run `script` where warden was started, and answer as it does.
pub fn run(script: &str) -> Result<ExitCode> {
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
