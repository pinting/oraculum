//! Here-documents.
//!
//! ```text
//! <document> := << (END | 'END' | "END") [(> | >>) <word>] newline
//!               <line>* END newline
//! ```
//!
//! The lines come after the one the command stands on, so only a redirection
//! may follow on that. Without quotes around the delimiter variables are put
//! in, and a `$` that stands for itself has to be escaped, as between double
//! quotes.

use common::IndexDraft;

use super::combinators::*;
use super::expansions::{expansion, Place};
use super::lists;
use super::tokens::*;
use super::words::{word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::state::{Delimiter, Last};

const DELIMITER: &str = "[A-Za-z_][A-Za-z0-9_]*";

pub fn document() -> Thunk {
    let first = pass(
        // Every line is read before the command runs.
        |context: &mut Context| context.begin_redirection() && context.begin_word(),
        line(),
    );

    let start = exp(r"[ \t]*\n", None, first);

    let into = exp(
        format!(r"{BLANK}>>?[ \t]*"),
        step(|context| context.divert() && context.begin_redirection()),
        word(
            "",
            Style::Single,
            pass(
                |context: &mut Context| context.end_redirection(false),
                start.clone(),
            ),
        ),
    );

    let start = exp(
        format!(r#"{BLANK}<<[ \t]*({DELIMITER}|'{DELIMITER}'|"{DELIMITER}")"#),
        select(|context, matched| {
            let word = matched.split_once("<<").map_or("", |(_, word)| word.trim());
            let name = word.trim_matches(['\'', '"']);

            context.command.delimiter = Delimiter {
                word: name.to_string(),
                is_quoted: name != word,
            };

            true
        }),
        branch(vec![start, into]),
    );

    guard(Context::can_document, start)
}

/// Any number of lines, and the delimiter on one of its own.
fn line() -> Thunk {
    let last = |last| {
        step(move |context| {
            context.command.word.last = last;

            true
        })
    };

    Thunk::recursive(|line| {
        let end = lat("\n", last(Last::Nothing), line);

        let put_in = |next: Thunk| {
            branch(vec![
                exp(DOCUMENT_DOLLAR, last(Last::Closed), next.clone()),
                expansion("", Place::of(Style::Quoted { split: false }), next),
            ])
        };

        let rest = Thunk::recursive(|rest| {
            let after = |last| move |context: &Context| context.command.word.last == last;

            branch(vec![
                end.clone(),
                guard(
                    after(Last::Closed),
                    exp(DOCUMENT, last(Last::Literal), rest.clone()),
                ),
                guard(
                    after(Last::Name),
                    exp(DOCUMENT_AFTER_NAME, last(Last::Literal), rest.clone()),
                ),
                not_quoted(put_in(rest)),
            ])
        });

        let start = node_from(
            |context: &Context| {
                let Delimiter { word, is_quoted } = &context.command.delimiter;

                IndexDraft::expression(document_start(word, *is_quoted))
            },
            last(Last::Literal),
            rest.clone(),
        );

        branch(vec![finished(), end, start, not_quoted(put_in(rest))])
    })
}

fn not_quoted(next: Thunk) -> Thunk {
    guard(
        |context: &Context| !context.command.delimiter.is_quoted,
        next,
    )
}

/// The delimiter, and whatever goes on below it.
fn finished() -> Thunk {
    let after = pass(
        |context: &mut Context| context.end_redirection(true),
        lists::next_line(),
    );

    node_from(
        |context: &Context| IndexDraft::lattice(&context.command.delimiter.word),
        None,
        after,
    )
}
