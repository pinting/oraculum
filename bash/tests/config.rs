//! The JSON a system arrives as, and what is found when nobody writes one.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use bash::{system, Bash};
use common::testing::{indexes, Feeder};
use common::Language;
use serde_json::{json, Value};

fn feeder(config: &Value) -> Feeder {
    let indexes = indexes([]);
    let parser = Bash.open(config, indexes.clone()).unwrap();

    Feeder::new(parser, indexes.vocabulary().clone())
}

#[test]
fn a_configuration_that_makes_no_sense_is_refused() {
    for config in [
        json!({"variables": {"A B": "string"}}),
        json!({"variables": {"A": "number"}}),
        json!({"binaries": ["/bin/ls"]}),
        json!({"directory": {"a": "link"}}),
        json!({"directory": {"a/b": "file"}}),
        json!({"directory": {"a": {"..": "file"}}}),
        json!({"commands": []}),
    ] {
        assert!(Bash.open(&config, indexes([])).is_err(), "{config}");
    }
}

#[test]
fn only_what_is_configured_exists() {
    let mut feeder = feeder(&json!({
        "variables": {"NAME": "string"},
        "binaries": ["frobnicate", "sudo"],
        "builtins": ["cd"],
        "directory": {"run": "executable", "src": {"go.sh": "executable", "a": "file"}},
        "arguments": 1,
    }));

    assert!(feeder.feed("frobnicate --new-option=$NAME $1").completed);
    assert!(feeder.feed("sudo frobnicate").completed);
    assert!(feeder.feed("./run && ./src/go.sh -x").completed);
    assert!(feeder.feed("cd src").completed);
    assert!(!feeder.feed("ls").completed);
    assert!(!feeder.feed("frobnicate $HOME").completed);
    assert!(!feeder.feed("frobnicate $2").completed);
    assert!(!feeder.feed("./src/a").completed);
}

/// Nothing about builtins is known by itself: neither which there are, nor that
/// some of them are binaries as well.
#[test]
fn builtins_are_configured_like_anything_else() {
    let written = [
        "cd /",
        "exit 1",
        "read -r x",
        "printf '%s' a",
        "export X=1",
        "set -e",
        "[ -f a ]",
        "trap - EXIT",
        ": a",
    ];

    let mut none = feeder(&json!({"binaries": ["ls"]}));

    for script in written
        .into_iter()
        .chain(["echo a", "true", "pwd", "test -f a"])
    {
        assert!(!none.feed(script).completed, "{script}");
    }

    // What is syntax needs no builtin.
    for script in [
        "x=1; ls $x",
        "[[ -f a ]] && ls",
        "((1 + 1))",
        "if ls; then ls; fi",
    ] {
        assert!(none.feed(script).completed, "{script}");
    }

    let names = [
        "cd", "exit", "read", "printf", "export", "set", "[", "trap", ":",
    ];
    let mut some = feeder(&json!({"builtins": names}));

    for script in written {
        assert!(some.feed(script).completed, "{script}");
    }

    // One that is a binary is written like any other, whatever it is called.
    assert!(!some.feed("echo a").completed);
    let mut echo = feeder(&json!({"binaries": ["echo", "true", "test", "pwd"]}));

    for script in ["echo -n a", "true", "pwd -P", "test -f a"] {
        assert!(echo.feed(script).completed, "{script}");
    }
}

/// A binary does not get around the syntax the builtin of its name has.
#[test]
fn a_binary_does_not_replace_a_builtin() {
    let mut feeder = feeder(&json!({
        "binaries": ["printf", "[", "cd", "if", "echo"],
        "builtins": ["printf", "[", "cd"],
    }));

    assert!(feeder.feed("printf '%s' a; [ -f a ]; cd /").completed);

    for script in ["printf", "[ -f a", "cd a b", "if a"] {
        assert!(!feeder.feed(script).completed, "{script}");
    }
}

/// A builtin the grammar has no syntax for cannot be used, whoever lists it.
#[test]
fn a_builtin_without_a_syntax_is_left_out() {
    let mut feeder = feeder(&json!({"builtins": ["eval", "source", "alias", "exec", "cd"]}));

    for script in ["eval ls", "source a", "alias a=b", "exec ls"] {
        assert!(!feeder.feed(script).completed, "{script}");
    }
}

/// Which commands print a number is for the configuration to say.
#[test]
fn a_command_counts_if_it_is_said_to() {
    let config = |counts: &[&str], sequences: &[&str]| {
        json!({
            "binaries": ["tally", "range", "show"],
            "directory": {"list": "file"},
            "counts": counts,
            "sequences": sequences,
        })
    };

    let sum = "n=$(tally -q list); show $((n + 1))";
    let sure = "n=$(tally -q list); show $(($n + 1))";
    let unsure = "n=$(tally -q other); show $(($n + 1))";
    let directly = "show $(($(show | tally)))";
    let many = "for i in $(range 1 3); do show $((i * 2)); done";

    let mut none = feeder(&config(&[], &[]));

    for script in [sum, sure, unsure, directly, many] {
        assert!(!none.feed(script).completed, "{script}");
    }

    let mut some = feeder(&config(
        &["tally", "tally -q FILE"],
        &["range NUMBER NUMBER"],
    ));

    for script in [sum, sure, directly, many] {
        assert!(some.feed(script).completed, "{script}");
    }

    for script in [
        unsure,
        "n=$(tally -v list); show $((n + 1))",
        "n=$(tally -q list list); show $((n + 1))",
        "n=$(show); show $((n + 1))",
        "for i in $(range 1 a); do show $((i * 2)); done",
        "for i in $(range 1); do show $((i * 2)); done",
        "n=$(range 1 3); show $((n + 1))",
    ] {
        assert!(!some.feed(script).completed, "{script}");
    }

    // One that has to be given a file may print nothing, and there is nothing
    // else here to end such a substitution with.
    let mut files = feeder(&config(&["tally -q FILE"], &[]));
    assert!(files.feed(sum).completed);
    assert!(!files.feed("show $(($(tally -q list)))").completed);
}

#[test]
fn commands_are_tried_before_they_count() {
    use std::io::Write;

    let root = std::env::temp_dir().join(format!("bash-counts-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();

    // One that works, one that writes a large number its own way, and one that
    // knows none of its options.
    for (name, script) in [
        ("wc", "echo '       0'"),
        ("seq", "echo 1e+06"),
        ("stat", "echo 'stat: illegal option' >&2; exit 1"),
        ("nproc", "echo about 8"),
    ] {
        let path = root.join(name);
        let mut file = fs::File::create(&path).unwrap();

        writeln!(file, "#!/bin/sh\n{script}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let environment = [("PATH".into(), root.clone().into_os_string())];
    let config = system::discover_in(environment, &root).unwrap();
    fs::remove_dir_all(&root).unwrap();

    assert_eq!(
        config["counts"],
        json!(["wc -c", "wc -l", "wc -m", "wc -w"])
    );
    assert_eq!(config["sequences"], json!([]));
}

#[test]
fn bash_is_asked_for_its_builtins() {
    let config = Bash.discover().unwrap().unwrap();

    let has = |key: &str, name: &str| {
        config[key]
            .as_array()
            .unwrap()
            .iter()
            .any(|known| known == name)
    };

    for name in ["cd", "echo", "exit", "printf", "read", "["] {
        assert!(has("builtins", name), "{name}");
    }

    assert!(has("binaries", "echo") && !has("builtins", "ls"));

    // A binary of this name could never be reached.
    for name in ["exec", "eval", "exit", "set"] {
        assert!(!has("binaries", name), "{name}");
    }
}

/// Bash takes functions from the environment, and one could pose as a builtin
/// while it is being asked.
#[test]
fn the_environment_does_not_answer_for_bash() {
    let path = std::env::var_os("PATH").unwrap();

    let environment = [
        ("PATH".into(), path),
        (
            "BASH_FUNC_enable%%".into(),
            "() { echo enable fake; }".into(),
        ),
        ("BASH_FUNC_echo%%".into(), "() { :; }".into()),
    ];

    let here = std::env::current_dir().unwrap();
    let config = system::discover_in(environment, &here).unwrap();

    assert!(config["builtins"]
        .as_array()
        .unwrap()
        .iter()
        .any(|name| name == "cd"));
    assert!(!config.to_string().contains("fake"));
}

#[test]
fn the_system_is_described_without_values() {
    let config = Bash.discover().unwrap().unwrap();

    for (name, kind) in config["variables"].as_object().unwrap() {
        let kind = kind.as_str().unwrap();
        assert!(
            ["integer", "string", "array", "map"].contains(&kind),
            "{name} is a {kind}"
        );
    }

    assert!(!config["binaries"].as_array().unwrap().is_empty());
    assert_eq!(config["directory"]["Cargo.toml"], "file");
    assert_eq!(config["directory"]["src"]["lib.rs"], "file");
    assert!(Bash.open(&config, indexes([])).is_ok());
}

#[test]
fn a_directory_is_listed_as_far_as_it_is_worth_it() {
    let root = std::env::temp_dir().join(format!("bash-directory-{}", std::process::id()));

    for path in [
        "src/deep/deeper/deepest",
        ".git",
        "target",
        "node_modules/left",
    ] {
        fs::create_dir_all(root.join(path)).unwrap();
    }

    for path in [
        "run.sh",
        "src/deep/deeper/deepest/hidden",
        ".git/HEAD",
        "target/CACHEDIR.TAG",
        "a\nb",
    ] {
        fs::write(root.join(path), "").unwrap();
    }

    fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(&root, root.join("src/loop")).unwrap();

    let config = system::discover_in(std::env::vars_os(), &root).unwrap();
    fs::remove_dir_all(&root).unwrap();

    assert_eq!(
        config["directory"],
        json!({
            ".git": {},
            "node_modules": {},
            "run.sh": "executable",
            "src": {"deep": {"deeper": {"deepest": {}}}, "loop": {}},
            "target": {},
        })
    );
}
