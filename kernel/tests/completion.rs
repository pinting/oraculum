//! Where a generation may end, as the runner reports it.

use std::sync::Arc;

use kernel::{Draft, Expansion, Factory, FlatDFA, Report, Request, Resolver, Runner, Vocabulary};

const EOS: u32 = 0;

fn vocabulary() -> Arc<Vocabulary<u32>> {
    let tokens = ["a", "b", "ab", ";"];

    Arc::new(Vocabulary::from_tokens(
        tokens.iter().zip(1..).map(|(token, id)| (*token, id)),
        EOS,
    ))
}

/// `a` may end the sentence or be followed by `b`, which then has to be
/// followed by `;`.
struct Sentence;

impl Resolver<char> for Sentence {
    fn resolve(&self, report: &Report<'_, char>) -> Expansion<char> {
        let next = |word: &str, state: char| {
            vec![Request::new(Draft::Lattice(word.to_string()), state)]
        };

        match report.payload {
            'a' => Expansion::Optional(next("b", 'b')),
            'b' => Expansion::Children(next(";", ';')),
            _ => Expansion::Terminal,
        }
    }
}

fn runner() -> Runner<u32, u32, FlatDFA<u32, u32>, char> {
    let factory = Arc::new(Factory::new(vocabulary(), true).unwrap());
    let mut runner = Runner::new(factory, 1).unwrap();

    runner.spawn_many(vec![Request::new(Draft::Lattice("a".to_string()), 'a')]);
    runner.settle(&Sentence);

    runner
}

#[test]
fn completion_belongs_to_the_position() {
    let mut runner = runner();
    let id = |token: &str| vocabulary().get_id_by_token(token).unwrap();

    assert!(!runner.is_completed());

    assert!(runner.feed(id("a"), &Sentence));
    assert!(runner.is_completed(), "`a` is a sentence");
    assert_eq!(runner.routes(), vec![id("b")], "and it may go on");

    assert!(runner.feed(id("b"), &Sentence));
    assert!(!runner.is_completed(), "`ab` is only the start of one");

    assert!(runner.feed(id(";"), &Sentence));
    assert!(runner.is_completed());
    assert!(runner.routes().is_empty());
}

#[test]
fn a_rejected_token_completes_nothing() {
    let mut runner = runner();
    let id = |token: &str| vocabulary().get_id_by_token(token).unwrap();

    assert!(runner.feed(id("a"), &Sentence));
    assert!(!runner.feed(id(";"), &Sentence));
    assert!(!runner.is_completed());
    assert!(runner.is_empty());
}

#[test]
fn a_vocabulary_drops_what_no_index_can_spell() {
    let tokens: Vec<(Vec<u8>, u32)> = vec![
        (b"a".to_vec(), 1),
        (vec![0xff], 2),
        (Vec::new(), 3),
        (b"</s>".to_vec(), EOS),
    ];
    let vocabulary = Vocabulary::from_tokens(tokens, EOS);

    assert_eq!(vocabulary.get_ids(), &vec![1]);
    assert_eq!(vocabulary.get_token_by_id(EOS), None);
}
