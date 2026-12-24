//! Loops, branches, groups, and functions.
//!
//! ```text
//! if <body> then <body> [elif <body> then <body>]* [else <body>] fi
//! while <body> do <body> done            until <body> do <body> done
//! for name in <word>+; do <body> done    for ((...; ...; ...)); do <body> done
//! case <word> in [<pattern>) <body> ;;]+ esac
//! { <body> }                             ( <body> )
//! name() { <body> }                      function name { <body> }
//! ```
//!
//! Only the openings are here. How a body goes on and what closes it is the
//! business of `lists`, which finds the block in the context.

use common::IndexDraft;

use super::arithmetic;
use super::combinators::*;
use super::commands::may_open_paren;
use super::lists;
use super::tokens::*;
use super::words::{number, word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::Value;
use crate::state::Block;

pub fn compound() -> Thunk {
    let opening = |pattern: String, open: fn(&mut Context, Thunk) -> bool| {
        exp(
            pattern,
            step(move |context| open(context, lists::tail())),
            lists::statement(),
        )
    };

    guard(
        Context::can_open,
        branch(vec![
            opening(format!("if{AFTER_KEYWORD}"), Context::open_if),
            opening(format!("while{AFTER_KEYWORD}"), |context, resume| {
                context.open_loop(false, resume)
            }),
            opening(format!("until{AFTER_KEYWORD}"), |context, resume| {
                context.open_loop(true, resume)
            }),
            opening(format!(r"\{{{AFTER_KEYWORD}"), |context, resume| {
                context.open(Block::Group, resume)
            }),
            guard(
                may_open_paren,
                opening(r"\([ \t\n]*".to_string(), |context, resume| {
                    context.open(Block::Subshell, resume)
                }),
            ),
            each(),
            counting(),
            guard(Context::can_open_case, case()),
        ]),
    )
}

/// The `do` of a `for`, which has no condition to end.
fn body(open: fn(&mut Context, Thunk) -> bool) -> Thunk {
    exp(
        format!("({SEMICOLON}|{LINE})do{AFTER_KEYWORD}"),
        step(move |context| open(context, lists::tail())),
        lists::statement(),
    )
}

/// `for name in ...`
///
/// The loop may bring its own variable, or use one of the script's that its
/// words fit.
fn each() -> Thunk {
    let words = |wanted: Option<Value>| {
        let rest = Thunk::recursive(|rest| {
            let next = branch(vec![body(Context::open_for), rest]);

            match wanted {
                None => word(BLANK, Style::Split, next),
                Some(wanted) => number(BLANK, wanted, next),
            }
        });

        exp(format!("{BLANK}in"), None, rest)
    };

    exp(
        format!("for{BLANK}"),
        None,
        branch(vec![
            fresh(words(None)),
            assignable_text(words(None)),
            assignable_number(|wanted| words(Some(wanted))),
        ]),
    )
}

/// `for ((i = 0; i < 9; i++))`
fn counting() -> Thunk {
    let step_part = arithmetic::change(exp(r"[ \t]*\)\)", None, body(Context::open_counting)));

    let condition =
        arithmetic::condition(exp(r"[ \t]*;[ \t]*", step(Context::begin_step), step_part));

    exp(
        format!(r"for({BLANK})?\(\([ \t]*"),
        None,
        arithmetic::assignment(exp(r"[ \t]*;[ \t]*", step(Context::begin_scope), condition)),
    )
}

fn case() -> Thunk {
    exp(
        format!("case{BLANK}"),
        None,
        word(
            "",
            Style::Whole,
            exp(
                format!("{BLANK}in{AFTER_KEYWORD}"),
                step(|context| context.open_case(lists::tail())),
                branches(),
            ),
        ),
    )
}

/// `<pattern> | <pattern>)`, and the body after it.
pub fn branches() -> Thunk {
    // Bash takes this one for the end of the whole thing.
    let not_the_end = IndexDraft::expression(r"esac([ \t]*\|.*)?");

    let body = branch(vec![lists::statement(), lists::end_of_pattern("")]);

    node(
        IndexDraft::group(IndexDraft::expression(cases()), vec![not_the_end]),
        select(|context, patterns| {
            // A bar between quotes separates nothing.
            let quoted = patterns.contains(['"', '\'', '\\', '[']);
            let everything = !quoted && patterns.split('|').any(|one| one.trim() == "*");

            context.enter_pattern(everything)
        }),
        exp(format!(r"[ \t]*\){LINES}"), None, body),
    )
}

/// A function, whose body is written long before it runs. It may only be
/// defined where nothing can keep the definition from being reached, and only
/// be called after it.
pub fn definition() -> Thunk {
    let opening = |pattern: String| {
        exp(
            pattern,
            step(|context| context.open_function(lists::end_of_definition())),
            lists::statement(),
        )
    };

    let name = |next: Thunk| node_from(Context::free_function, select(Context::target), next);

    let brackets = opening(format!(r"[ \t]*\(\)[ \t\n]*\{{{AFTER_KEYWORD}"));

    guard(
        Context::at_top,
        branch(vec![
            name(brackets.clone()),
            exp(
                format!("function{BLANK}"),
                None,
                name(branch(vec![
                    brackets,
                    opening(format!(r"{BLANK}\{{{AFTER_KEYWORD}")),
                ])),
            ),
        ]),
    )
}
