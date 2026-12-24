//! What the page offers to try has to work.

use common::testing::{gguf, indexes};
use serde_json::{json, Value};
use wasm::Playground;

const SCHEMA: &str = include_str!("../../sql/schema.sql");
const SYSTEM: &str = include_str!("../samples/bash.json");
const TEXTS: &str = include_str!("../samples/texts.json");

/// A playground over the beginning of a model that knows the words of `texts`.
fn playground(texts: &[&str]) -> Playground {
    let vocabulary = indexes(texts.iter().copied()).vocabulary().clone();

    // The ends of a text have no text themselves.
    let mut tokens = vec![("<pad>", 3), ("<eos>", 3)];
    tokens.extend(vocabulary.get_tokens().iter().map(|token| (&**token, 1)));

    Playground::new(&gguf("gemma4", &tokens), 1).ok().unwrap()
}

fn view(playground: &Playground, prefix: &str) -> Value {
    serde_json::from_str(&playground.view(prefix, 64)).unwrap()
}

fn open(playground: &mut Playground, language: &str) {
    let config = match language {
        "sql" => json!({ "ddl": SCHEMA }).to_string(),
        _ => SYSTEM.to_string(),
    };

    assert!(playground.open(language, &config).is_ok());
}

#[test]
fn every_sample_can_be_written() {
    let mut playground = playground(&[TEXTS, SCHEMA]);
    let texts: Value = serde_json::from_str(TEXTS).unwrap();

    for (language, texts) in texts.as_object().unwrap() {
        open(&mut playground, language);

        for text in texts.as_array().unwrap() {
            let text = text.as_str().unwrap();

            playground.reset();

            let taken = playground.write(text);
            assert_eq!(&text[taken..], "", "{language}");

            let view = view(&playground, "");
            assert_eq!(view["complete"], true, "{text}");
            assert_eq!(view["text"], text);
        }
    }
}

#[test]
fn a_token_on_offer_can_be_taken() {
    let mut playground = playground(&["SELECT"]);
    open(&mut playground, "sql");

    let offered = view(&playground, "SELECT");
    let token = offered["exact"].as_u64().unwrap();

    assert!(playground.feed(token as u32));
    assert_eq!(view(&playground, "")["text"], "SELECT");

    // Refused text leaves the parser where it stood.
    assert_eq!(playground.write(" ;"), 1);
    assert_eq!(view(&playground, "")["text"], "SELECT ");
}
