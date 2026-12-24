//! What the test suites of the languages share.
//!
//! A suite is a corpus of texts that say which way they have to go (`corpus`),
//! each fed one character at a time into a parser (`feeder`), with whatever the
//! language then checks a finished text against. [`run`] ties the three
//! together and reports.

pub mod corpus;
pub mod feeder;

use std::collections::BTreeSet;
use std::sync::Arc;

pub use corpus::{Expectation, Record};
pub use feeder::{Feeder, Outcome};

use crate::language::TokenId;
use crate::runtime::IndexFactory;
use crate::Vocabulary;

/// The end of sequence token of the vocabularies made up here.
pub const EOS_ID: u32 = 1;

/// Something a finished text is checked against: the text, or why it failed.
pub type Check<'a> = (&'a str, Box<dyn Fn(&str) -> Result<(), String> + 'a>);

/// Indexes over a vocabulary a model could have learned from `texts`: every
/// character, and the words and runs of punctuation in them along with whatever
/// those begin with.
///
/// A real vocabulary comes out of a model, and no test should need one.
pub fn indexes<'a>(texts: impl IntoIterator<Item = &'a str>) -> Arc<IndexFactory> {
    IndexFactory::new(Arc::new(vocabulary(texts)), 1).expect("the vocabulary is empty")
}

/// The vocabulary [`indexes`] are built over.
pub fn vocabulary<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vocabulary<TokenId> {
    let mut tokens: BTreeSet<String> = (' '..='~').chain(['\n', '\t']).map(String::from).collect();

    for text in texts {
        for piece in pieces(text) {
            let ends = piece.char_indices().map(|(at, c)| at + c.len_utf8());

            tokens.extend(ends.map(|end| piece[..end].to_string()));
        }

        tokens.extend(text.chars().map(String::from));
    }

    Vocabulary::from_tokens(tokens.into_iter().zip(EOS_ID + 1..), EOS_ID)
}

/// `text` the way a tokenizer cuts it up: words, runs of punctuation and runs
/// of blanks, where the last blank goes with what follows it.
fn pieces(text: &str) -> Vec<&str> {
    let kind = |c: char| match c {
        c if c.is_whitespace() => 0,
        c if c.is_alphanumeric() || c == '_' => 1,
        _ => 2,
    };

    let mut pieces = Vec::new();
    let mut start = 0;
    let mut last: Option<char> = None;

    for (at, c) in text.char_indices() {
        let goes_on = match last {
            None => true,
            Some(' ') => at - start == 1 || c == ' ',
            Some(last) => kind(last) == kind(c),
        };

        if !goes_on {
            pieces.push(&text[start..at]);
            start = at;
        }

        last = Some(c);
    }

    pieces.push(&text[start..]);

    pieces
}

/// The beginning of a GGUF file with these tokens in it, each with its type.
pub fn gguf(model: &str, tokens: &[(&str, i32)]) -> Vec<u8> {
    let mut file = b"GGUF".to_vec();

    let string = |file: &mut Vec<u8>, text: &str| {
        file.extend((text.len() as u64).to_le_bytes());
        file.extend(text.as_bytes());
    };

    file.extend(3u32.to_le_bytes());
    file.extend(0u64.to_le_bytes());
    file.extend(4u64.to_le_bytes());

    // Something nobody asked for, which has to be read past.
    string(&mut file, "general.alignment");
    file.extend(4u32.to_le_bytes());
    file.extend(32u32.to_le_bytes());

    string(&mut file, "tokenizer.ggml.model");
    file.extend(8u32.to_le_bytes());
    string(&mut file, model);

    string(&mut file, "tokenizer.ggml.tokens");
    file.extend(9u32.to_le_bytes());
    file.extend(8u32.to_le_bytes());
    file.extend((tokens.len() as u64).to_le_bytes());

    for (token, _) in tokens {
        string(&mut file, token);
    }

    string(&mut file, "tokenizer.ggml.token_type");
    file.extend(9u32.to_le_bytes());
    file.extend(5u32.to_le_bytes());
    file.extend((tokens.len() as u64).to_le_bytes());

    for (_, kind) in tokens {
        file.extend(kind.to_le_bytes());
    }

    file
}

/// Feed every record, run `checks` on the ones that have to complete, and
/// panic with everything that went wrong.
pub fn run(records: &[Record], feeder: &mut Feeder, checks: &[Check<'_>]) {
    let mut failures: Vec<String> = Vec::new();
    let mut passed = vec![0; checks.len()];
    let mut legal = 0;

    for record in records {
        let outcome = feeder.feed(&record.text);
        let expected = record.expect == Expectation::Completed;

        legal += usize::from(expected);

        if outcome.completed != expected {
            failures.push(format!(
                "{}\n  {:?}\n  expected {}, {}",
                record.group,
                record.text,
                record.expect,
                outcome.describe(&record.text)
            ));

            continue;
        }

        if !expected {
            continue;
        }

        let outcome = feeder.feed_whole_tokens(&record.text);

        if !outcome.completed {
            failures.push(format!(
                "{}\n  {:?}\n  in whole tokens it {}",
                record.group,
                record.text,
                outcome.describe(&record.text)
            ));
        }

        for ((name, check), passed) in checks.iter().zip(&mut passed) {
            match check(&record.text) {
                Ok(()) => *passed += 1,
                Err(error) => failures.push(format!(
                    "{}\n  {:?}\n  {name} refused it: {error}",
                    record.group, record.text
                )),
            }
        }
    }

    println!(
        "{} records, {legal} legal and {} illegal",
        records.len(),
        records.len() - legal
    );

    for ((name, _), passed) in checks.iter().zip(passed) {
        println!("{passed}/{legal} legal records passed {name}");
    }

    assert!(
        failures.is_empty(),
        "{} failures\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
