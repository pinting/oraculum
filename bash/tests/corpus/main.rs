//! The corpus, fed into the parser one character at a time.
//!
//! Every record has to end the way it declares, and every legal one that
//! completes is then run by Bash in a sandbox (see `sandbox.rs`), which must
//! have nothing to say about it: no syntax error, no variable without a value,
//! no command that does not exist, no assignment to a name from outside. The
//! parser is opened with what `bash` finds in the sandbox, so the two cannot
//! disagree about what exists.

use bash::{system, Bash};
use common::testing::corpus::{self, Expectation};
use common::testing::{indexes, run, Feeder};
use common::Language;

mod random;
mod sandbox;
mod values;

use sandbox::{Input, Sandbox};

const CASES: &str = include_str!("cases.yaml");

#[test]
fn every_record_behaves_as_declared() {
    let records = corpus::read(CASES).unwrap();
    let sandbox = Sandbox::new().unwrap();
    let config = system::discover_in(sandbox.environment(), &sandbox.work()).unwrap();

    let indexes = indexes(records.iter().map(|record| record.text.as_str()));
    let parser = Bash.open(&config, indexes.clone()).unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    run(
        &records,
        &mut feeder,
        &[(
            "Bash",
            Box::new(|script| sandbox.check(script, Input::NONE).map(|_| ())),
        )],
    );
}

/// Whatever the parser permits has to be a script Bash can run, and not only
/// what somebody thought of writing down.
#[test]
fn whatever_is_permitted_runs() {
    let records = corpus::read(CASES).unwrap();
    let legal = records
        .iter()
        .filter(|record| record.expect == Expectation::Completed);
    let texts: Vec<&str> = legal.map(|record| record.text.as_str()).collect();

    random::check(
        &texts,
        setting("RANDOM_SEED", 1),
        setting("RANDOM_SCRIPTS", 400),
    );
}

/// A value the script has not looked at must not be able to end it.
#[test]
fn whatever_a_variable_holds_is_put_up_with() {
    values::check(setting("RANDOM_SEED", 1), setting("RANDOM_VALUES", 1500));
}

fn setting(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).map_or(otherwise, |value| value.parse().unwrap())
}

/// A sandbox that lets a script through proves nothing about the others.
#[test]
fn the_sandbox_holds() {
    let sandbox = Sandbox::new().unwrap();
    let outside = std::env::temp_dir().join(format!("bash-outside-{}", std::process::id()));

    let escape = format!("echo x > {}", outside.display());
    let outcome = sandbox.run(&escape, Input::NONE).unwrap();

    assert!(!outcome.status.success());
    assert!(
        outcome.stderr.contains("Permission denied"),
        "{}",
        outcome.stderr
    );
    assert!(!outside.exists());

    let home = std::env::var("HOME").unwrap_or("/root".to_string());
    let outcome = sandbox.run(&format!("ls -A {home}"), Input::NONE).unwrap();
    assert!(!outcome.status.success(), "it can read {home}");

    let signal = format!("kill -0 {}", std::process::id());
    assert!(!sandbox.run(&signal, Input::NONE).unwrap().status.success());

    // What a script does in its own directory is its own business.
    let outcome = sandbox
        .check("echo x > made; cat made", Input::NONE)
        .unwrap();
    assert_eq!(outcome.stdout, "x\n");
}

#[test]
fn the_sandbox_reports_what_bash_does() {
    let sandbox = Sandbox::new().unwrap();

    for (script, complaint) in [
        ("echo $missing", "unbound variable"),
        ("missing", "command not found"),
        ("HOME=/", "readonly variable"),
        ("if true; then", "syntax error"),
        ("echo $((08))", "value too great for base"),
        ("curl http://localhost", "command not found"),
    ] {
        let error = sandbox.check(script, Input::NONE).err().unwrap_or_default();
        assert!(error.contains(complaint), "{script:?} gave {error:?}");
    }
}
