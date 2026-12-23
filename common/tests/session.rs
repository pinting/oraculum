//! A small language, driven the way a sampler and a person would.
//!
//! `let <name> [, <name>]*` with an optional `;` at the end, where no name may
//! be declared twice. It has everything the runtime has to get right: a
//! sentence that may end in two places, a name that is a group read off the
//! context, and a grammar that refers to itself.

use std::fmt;
use std::sync::Arc;

use common::grammar::{branch, exp, lat, node_from, select};
use common::suggest::{self, Routes};
use common::{Hint, IndexDraft, IndexFactory, Parser, Session, Thunk, Vocabulary};

const EOS: u32 = 0;

#[derive(Clone, Default)]
struct Names(Vec<String>);

impl fmt::Display for Names {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.join(" "))
    }
}

fn free_name(names: &Names) -> IndexDraft {
    IndexDraft::group(
        IndexDraft::expression("[a-z]+"),
        names.0.iter().map(IndexDraft::lattice).collect(),
    )
}

fn names() -> Thunk<Names> {
    let declare = select(|names: &mut Names, matched| {
        names.0.push(matched.to_string());
        true
    });

    node_from(
        free_name,
        declare,
        branch(vec![
            Thunk::terminal(),
            lat(";", None, Thunk::terminal()),
            Thunk::deferred(|| exp(" *, *", None, names())),
        ]),
    )
}

fn vocabulary() -> Arc<Vocabulary<u32>> {
    let letters = ('a'..='z').map(String::from);
    let others = [" ", ",", ";", "let", "ab", " ,", "\u{1}"].map(String::from);

    Arc::new(Vocabulary::from_tokens(letters.chain(others).zip(1..), EOS))
}

fn parser() -> Session<Names> {
    let indexes = IndexFactory::new(vocabulary(), 1).unwrap();

    Session::new(indexes, Arc::default(), lat("let ", None, names()))
}

fn write(parser: &mut Session<Names>, text: &str) -> usize {
    suggest::write(parser, &vocabulary(), text)
}

#[test]
fn the_end_is_offered_only_where_the_sentence_may_end() {
    let mut parser = parser();

    for (text, complete) in [
        ("let ", false),
        ("a", true),
        (" ", false),
        (",", false),
        ("b", true),
    ] {
        assert_eq!(write(&mut parser, text), text.len());
        assert_eq!(parser.is_complete(), complete, "after {:?}", parser.text());
        assert_eq!(parser.permitted().contains(&EOS), complete);
    }

    assert!(parser.feed(EOS));
    assert_eq!(parser.text(), "let a ,b");
    assert!(parser.permitted().is_empty());
}

#[test]
fn a_name_is_taken_once() {
    let mut parser = parser();

    write(&mut parser, "let a,a");
    assert!(!parser.is_complete(), "`a` is taken, so it has to grow");

    write(&mut parser, "b;");
    assert!(parser.is_complete());
    assert_eq!(parser.permitted(), vec![EOS]);
}

#[test]
fn a_refused_token_ends_it_until_a_reset() {
    let mut parser = parser();

    assert!(!parser.feed(EOS));
    assert!(parser.permitted().is_empty());

    parser.reset();
    assert_eq!(write(&mut parser, "let !"), 4);
    assert_eq!(
        write(&mut parser, "a"),
        1,
        "the refused character was not fed"
    );
}

#[test]
fn routes_are_what_can_be_read_and_typed() {
    let vocabulary = vocabulary();
    let mut parser = parser();

    assert_eq!(parser.hints(), vec![Hint::Word("let ".to_string())]);

    let routes = Routes::read(&parser, &vocabulary);
    let texts = |prefix: &str, limit| -> Vec<String> {
        let found = routes.suggest(prefix, limit).routes;
        found.into_iter().map(|route| route.text).collect()
    };

    assert_eq!(texts("", 9), ["l", "let"]);
    assert_eq!(texts("le", 9), ["let"]);
    assert_eq!(routes.exact("let"), vocabulary.get_id_by_token("let"));
    assert_eq!(routes.exact("a"), None);

    write(&mut parser, "let ");
    let routes = Routes::read(&parser, &vocabulary);
    let shown = routes.suggest("a", 1);

    assert_eq!(shown.routes[0].text, "a");
    assert_eq!((shown.matching, shown.hidden), (2, 1));
}
