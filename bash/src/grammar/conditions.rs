//! Tests: `[[ ]]` and `[ ]`.
//!
//! ```text
//! <double> := [[ <either> ]]
//! <either> := <term> [(&& | ||) <term>]*
//! <term>   := [!] (<test> | ( <either> ))
//! <single> := [ [!] <test> ]
//! <test>   := -f <word> | -z <word> | <word> == <word> | <integer> -lt <integer>
//! ```
//!
//! `[[ ]]` is syntax, so what stands in it is never taken apart. `[ ]` is a
//! command like any other, and an operand that turned into two words, or none,
//! would be an error: there everything has to be quoted unless it is a number.

use super::combinators::*;
use super::lists;
use super::tokens::*;
use super::words::{integer, word, Style};
use crate::graph::Thunk;

/// How deep the parentheses of a `[[ ]]` may go.
const PARENTHESES: usize = 2;

pub fn tests() -> Thunk {
    let double = exp(
        format!(r"\[\[{BLANK}"),
        None,
        either(
            PARENTHESES,
            exp(format!(r"{BLANK}\]\]"), None, lists::tail()),
        ),
    );

    let single = {
        let test = test(
            Style::Operand,
            exp(format!(r"{BLANK}\]"), None, lists::tail()),
        );

        exp(
            format!(r"\[{BLANK}"),
            None,
            branch(vec![test.clone(), exp(format!("!{BLANK}"), None, test)]),
        )
    };

    branch(vec![double, single])
}

fn either(depth: usize, next: Thunk) -> Thunk {
    Thunk::recursive(|start| {
        let after = branch(vec![
            next,
            exp(format!(r"{BLANK}(&&|\|\|){BLANK}"), None, start),
        ]);

        let mut terms = vec![test(Style::Tested, after.clone())];

        if depth > 0 {
            terms.push(exp(
                format!(r"\({BLANK}"),
                None,
                later(move || either(depth - 1, exp(format!(r"{BLANK}\)"), None, after.clone()))),
            ));
        }

        let term = branch(terms);

        branch(vec![term.clone(), exp(format!("!{BLANK}"), None, term)])
    })
}

fn test(style: Style, next: Thunk) -> Thunk {
    let is_syntax = style == Style::Tested;

    let compared = match is_syntax {
        true => branch(vec![
            exp(
                format!("{BLANK}(==?|!=){BLANK}"),
                None,
                word("", Style::Pattern, next.clone()),
            ),
            exp(
                format!("{BLANK}[<>]{BLANK}"),
                None,
                word("", style, next.clone()),
            ),
        ]),
        false => exp(
            format!("{BLANK}(==?|!=){BLANK}"),
            None,
            word("", style, next.clone()),
        ),
    };

    branch(vec![
        exp(
            format!("-[defhLnprswxz]{BLANK}"),
            None,
            word("", style, next.clone()),
        ),
        word("", style, compared),
        integer(
            "",
            exp(
                format!("{BLANK}-(eq|ne|lt|le|gt|ge){BLANK}"),
                None,
                integer("", next),
            ),
        ),
    ])
}
