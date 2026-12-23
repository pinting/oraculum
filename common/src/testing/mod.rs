//! What the test suites of the languages share.
//!
//! A suite is a corpus of texts that say which way they have to go (`corpus`),
//! each fed one character at a time into a parser (`feeder`), with whatever the
//! language then checks a finished text against. [`run`] ties the three
//! together and reports.

pub mod corpus;
pub mod feeder;

use std::path::PathBuf;
use std::sync::Arc;

pub use corpus::{Expectation, Record};
pub use feeder::{Feeder, Outcome};

use crate::runtime::IndexFactory;
use crate::Vocabulary;

/// The end of sequence token of the vocabulary in the repository.
pub const EOS_ID: u32 = 1;

/// Something a finished text is checked against: the text, or why it failed.
pub type Check<'a> = (&'a str, Box<dyn Fn(&str) -> Result<(), String> + 'a>);

/// Indexes over the vocabulary at the root of the repository.
pub fn indexes() -> Arc<IndexFactory> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../vocabulary.tiktoken");
    let vocabulary = Vocabulary::from_file_path(path.to_str().unwrap(), EOS_ID)
        .expect("vocabulary.tiktoken is missing");

    IndexFactory::new(Arc::new(vocabulary), 1).expect("the vocabulary is empty")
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
