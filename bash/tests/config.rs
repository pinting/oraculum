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
        "directory": {"run": "executable", "src": {"go.sh": "executable", "a": "file"}},
        "arguments": 1,
    }));

    assert!(feeder.feed("frobnicate --new-option=$NAME $1").completed);
    assert!(feeder.feed("sudo frobnicate").completed);
    assert!(feeder.feed("./run && ./src/go.sh -x").completed);
    assert!(!feeder.feed("ls").completed);
    assert!(!feeder.feed("frobnicate $HOME").completed);
    assert!(!feeder.feed("frobnicate $2").completed);
    assert!(!feeder.feed("./src/a").completed);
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
