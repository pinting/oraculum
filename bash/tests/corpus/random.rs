//! Scripts nobody has thought of.
//!
//! Every one is pieced together from the legal ones of the corpus, wherever the
//! parser lets one piece follow another. They make little sense, but they are
//! built like something a person would write, and Bash should have nothing to
//! say about them, whatever they are given to read. They are the same on every
//! run: `RANDOM_SEED` picks others, and `RANDOM_SCRIPTS` says how many.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use bash::{system, Bash};
use common::testing::indexes;
use common::{Language, Parser, TokenId, Vocabulary};
use serde_json::Value;

use crate::sandbox::{Input, Sandbox, HOSTILE};

/// How many characters are written before it looks for an end, and when it is
/// given up.
const LONG: usize = 200;
const LONGEST: usize = 600;

/// How often it looks for a piece that fits.
const TRIES: usize = 200;

/// What brings an end closer.
const CLOSING: &[&str] = &[
    "\n", "}", ")", "]", "fi", "done", "esac", "do\n", "then\n", ";;", ";", " ]", "1", " | wc -l",
];

/// The same between quotes, where all of the others would be text.
const CLOSING_QUOTED: &[&str] = &["\"", "'"];

/// What is left alone: a command that takes its time, those that start
/// others, and one that is particular about its arguments and part of Bash.
const LEFT_OUT: &[&str] = &["sleep", "xargs", "env", "find", "test"];

/// What cannot be read off a script: what a builtin or a `[ ]` thinks of
/// arguments that are its own business, and what the system runs out of.
const NOBODYS_FAULT: &[&str] = &[
    " type: ",
    " command: ",
    "unary operator expected",
    "binary operator expected",
    "[: syntax error",
    "ignored null byte",
    "Text file busy",
    "too many arguments",
    " printf: ",
    " wait: ",
    "invalid option",
    "null directory",
    "cannot change locale",
    "File size limit exceeded",
    "Argument list too long",
];

pub fn check(texts: &[&str], seed: u64, count: u64) {
    let count = count as usize;
    let next = AtomicUsize::new(0);
    let failures: Mutex<Vec<String>> = Mutex::default();
    let finished = AtomicUsize::new(0);

    let indexes = indexes(texts.iter().copied());

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let sandbox = Sandbox::new()
                    .unwrap()
                    .with_timeout(Duration::from_millis(1500));

                let mut parser = Bash.open(&config(&sandbox), indexes.clone()).unwrap();

                loop {
                    let number = next.fetch_add(1, Ordering::Relaxed);

                    if number >= count {
                        break;
                    }

                    let mut chance = Chance(seed.wrapping_mul(1_000_003) + number as u64 + 1);

                    let Some(script) =
                        write(parser.as_mut(), indexes.vocabulary(), texts, &mut chance)
                    else {
                        continue;
                    };

                    finished.fetch_add(1, Ordering::Relaxed);

                    let input = HOSTILE[chance.below(HOSTILE.len())];

                    if let Some(complaint) = complaint(&sandbox, &script, input) {
                        let mut failures = failures.lock().unwrap();
                        failures.push(format!("{script}\n  {input:?}\n  => {complaint}"));
                    }
                }
            });
        }
    });

    let failures = failures.into_inner().unwrap();
    let finished = finished.into_inner();

    println!("{finished} of {count} scripts came to an end");

    assert!(
        failures.is_empty(),
        "{} failures\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );

    // The others were cut off. Whether they could have gone on is checked at
    // every step, so this is only about having run enough of them.
    assert!(finished * 3 > count, "too few of them came to an end");
}

/// What there is in the sandbox, short of what is left out.
fn config(sandbox: &Sandbox) -> Value {
    let mut config = system::discover_in(sandbox.environment(), &sandbox.work()).unwrap();

    config["binaries"]
        .as_array_mut()
        .unwrap()
        .retain(|name| !LEFT_OUT.contains(&name.as_str().unwrap()));

    // Whatever they are, there are two of them.
    config["arguments"] = 2.into();

    config
}

/// Write one script. It follows a legal one, and by chance, or where that is
/// refused, goes on in the middle of another.
fn write(
    parser: &mut dyn Parser,
    vocabulary: &Vocabulary<TokenId>,
    texts: &[&str],
    chance: &mut Chance,
) -> Option<String> {
    parser.reset();

    let mut rest = texts[chance.below(texts.len())];
    let mut is_ending = false;

    for length in 0..LONGEST {
        let permitted = parser.permitted();

        assert!(!permitted.is_empty(), "a dead end: {:?}", parser.text());

        let is_long = length > LONG;

        if rest.is_empty() && parser.is_complete() {
            if is_long || chance.below(4) == 0 {
                return Some(parser.text());
            }

            rest = "\n";
        }

        let take = |text: &str| {
            let first = text.chars().next()?;
            let id = vocabulary.get_id_by_token(&text[..first.len_utf8()])?;

            permitted.binary_search(&id).ok().map(|_| id)
        };

        let is_between = !parser.text().ends_with(is_word);
        let is_refused = take(rest).is_none();

        // Nowhere else may all of these follow.
        let is_quoted = ["(", ">", ","].iter().all(|text| take(text).is_some());
        let closing = if is_quoted { CLOSING_QUOTED } else { CLOSING };

        let ends: Vec<&str> = closing
            .iter()
            .copied()
            .filter(|end| is_between || is_quoted || !end.starts_with(is_word))
            .filter(|end| take(end).is_some())
            // In arithmetic the bar is an operator, and there is no end to it.
            .filter(|end| !end.contains('|') || take(")").is_none())
            .collect();

        // What has been begun to end something is not left halfway.
        let may_end = is_refused || rest.is_empty() || is_between && !is_ending;

        if is_long && may_end && !ends.is_empty() && (is_refused || chance.below(3) == 0) {
            rest = ends[chance.below(ends.len())];
            is_ending = true;
        } else if is_refused || is_between && chance.below(15) == 0 {
            rest = (0..TRIES)
                .map(|_| somewhere(texts, chance))
                .find(|text| take(text).is_some())
                .unwrap_or_default();
            is_ending = false;
        }

        let id = take(rest).or_else(|| permitted.first().copied())?;

        if id == vocabulary.get_eos_id() {
            return Some(parser.text());
        }

        assert!(parser.feed(id), "refused what it had permitted");

        let mut characters = rest.chars();
        characters.next();
        rest = characters.as_str();
    }

    None
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The rest of some text from a place where one thing ends and another begins.
fn somewhere<'a>(texts: &[&'a str], chance: &mut Chance) -> &'a str {
    let text = texts[chance.below(texts.len())];
    let places: Vec<usize> = text
        .char_indices()
        .zip(std::iter::once(' ').chain(text.chars()))
        .filter(|((_, this), before)| !(is_word(*this) && is_word(*before)))
        .map(|((at, _), _)| at)
        .collect();

    &text[places[chance.below(places.len())]..]
}

fn complaint(sandbox: &Sandbox, script: &str, input: Input<'_>) -> Option<String> {
    let complaint = match sandbox.check(script, input) {
        Ok(_) => return None,
        Err(complaint) => complaint,
    };

    // One that never ends, or fills the disk, is still a script.
    let is_endless = complaint.contains("it took too long") || complaint.starts_with("signal");

    let is_excused = NOBODYS_FAULT
        .iter()
        .any(|excuse| complaint.contains(excuse));

    // A string in a `$( )` may have the end of a here-document around it on a
    // line of its own.
    let is_cut_short = script.match_indices("<<").any(|(start, _)| {
        let rest = script[start + 2..].trim_start_matches([' ', '\t', '"', '\'']);
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());

        let ends = rest
            .lines()
            .skip(1)
            .filter(|line| end > 0 && line.starts_with(&rest[..end]));

        rest.contains("$(") && ends.count() > 1
    });

    // `${name:?why}` is there to complain, whatever the name.
    let is_meant = script.split("${").skip(1).any(|rest| {
        rest.split_once('?')
            .is_some_and(|(before, _)| before.ends_with([':', ']']) || before.chars().all(is_word))
    });

    (!is_endless && !is_excused && !is_cut_short && !is_meant).then_some(complaint)
}

/// Numbers that are the same every time: SplitMix64.
pub struct Chance(pub u64);

impl Chance {
    pub fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);

        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);

        ((mixed ^ (mixed >> 31)) % end as u64) as usize
    }
}
