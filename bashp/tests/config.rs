//! The JSON a system arrives as, and what is found when nobody writes one.

use bashp::Bash;
use common::testing::{indexes, Feeder};
use common::Language;
use serde_json::json;

#[test]
fn a_configuration_that_makes_no_sense_is_refused() {
    for config in [
        json!({"variables": {"A B": "string"}}),
        json!({"variables": {"A": "number"}}),
        json!({"binaries": ["/bin/ls"]}),
        json!({"commands": []}),
    ] {
        assert!(Bash.open(&config, indexes()).is_err(), "{config}");
    }
}

#[test]
fn only_what_is_configured_exists() {
    let indexes = indexes();
    let config = json!({
        "variables": {"NAME": "string"},
        "binaries": ["frobnicate", "sudo"],
        "arguments": 1,
    });

    let parser = Bash.open(&config, indexes.clone()).unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    assert!(feeder.feed("frobnicate $NAME $1").completed);
    assert!(!feeder.feed("ls").completed);
    assert!(!feeder.feed("frobnicate $HOME").completed);
    assert!(!feeder.feed("frobnicate $2").completed);
    // It would run whatever it is told to.
    assert!(!feeder.feed("sudo a").completed);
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
    assert!(Bash.open(&config, indexes()).is_ok());
}
