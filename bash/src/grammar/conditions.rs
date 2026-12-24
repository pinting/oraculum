//! Tests: `[[ ]]` and `[ ]`.
//!
//! ```text
//! <double> := [[ <either> ]]
//! <either> := <term> [(&& | ||) <term>]*
//! <term>   := [!] (<test> | ( <either> ))
//! <single> := [ [!] <test> ]
//! <test>   := -f <word> | -z <word> | <word> == <word> | <number> -lt <number>
//!           | <word> -nt <word> | <word> =~ <regex>
//! ```
//!
//! `[[ ]]` is syntax, so what stands in it is never taken apart. `[ ]` is a
//! command like any other, and an operand that turned into two words, or none,
//! would be an error: there everything has to be quoted unless it is a number.
//!
//! A test is also how a script finds out what is in a variable. What it says
//! about one holds where it succeeded, or where it failed; see
//! [`Test`](crate::state::Test).

use super::combinators::*;
use super::lists;
use super::tokens::*;
use super::words::{number, word, Style};
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::{Kind, Number, Value};
use crate::state::Status;

/// How deep the parentheses of a `[[ ]]` may go.
const PARENTHESES: usize = 2;

/// What a `=~` finds, whether it does or not.
const MATCHES: &str = "BASH_REMATCH";

/// `[[ ]]`
pub fn double() -> Thunk {
    exp(
        format!(r"\[\[{BLANK}"),
        None,
        either(
            PARENTHESES,
            exp(
                format!(r"{BLANK}\]\]"),
                None,
                pass(Context::end_test, lists::tail()),
            ),
        ),
    )
}

/// What follows the `[` of a `[ ]`.
pub fn single() -> Thunk {
    let test = test(
        Style::Compared,
        exp(
            format!(r"{BLANK}\]"),
            None,
            pass(Context::end_test, lists::tail()),
        ),
    );

    exp(
        BLANK,
        None,
        branch(vec![
            test.clone(),
            exp(format!("!{BLANK}"), negation(), test),
        ]),
    )
}

fn either(depth: usize, next: Thunk) -> Thunk {
    Thunk::recursive(|start| {
        let after = branch(vec![
            next,
            exp(
                format!(r"{BLANK}(&&|\|\|){BLANK}"),
                select(|context, matched| {
                    context.command.test.connect(matched);

                    true
                }),
                start,
            ),
        ]);

        let mut terms = vec![test(Style::Tested, after.clone())];

        if depth > 0 {
            terms.push(exp(
                format!(r"\({BLANK}"),
                step(|context| {
                    context.command.test.open_bracket();

                    true
                }),
                later(move || either(depth - 1, exp(format!(r"{BLANK}\)"), None, after.clone()))),
            ));
        }

        let term = branch(terms);

        branch(vec![
            term.clone(),
            exp(format!("!{BLANK}"), negation(), term),
        ])
    })
}

/// `!`
fn negation() -> Selector {
    step(|context| {
        context.command.test.negate();

        true
    })
}

/// An operator, after what stands on the left of it.
fn compare() -> Selector {
    select(|context, matched| {
        let word = &context.command.word;
        let left = word.source.clone().map(|source| (source, word.worth()));

        context.command.test.compare(left, matched);

        true
    })
}

fn test(style: Style, next: Thunk) -> Thunk {
    let next = pass(
        |context: &mut Context| {
            context.command.test.end_part();

            true
        },
        next,
    );

    let comparison = |operators: &str, style| {
        exp(
            format!("{BLANK}({operators}){BLANK}"),
            None,
            word("", style, next.clone()),
        )
    };

    let mut comparisons = vec![comparison("-nt|-ot|-ef", style)];

    // `[ ]` takes nothing for a number that has nothing in it.
    let mut wanted = Value::INTEGER;

    if style == Style::Tested {
        wanted = Value::COUNT;

        comparisons.push(comparison("==?|!=", Style::Pattern));
        comparisons.push(comparison("[<>]", style));
        comparisons.push(exp(
            format!("{BLANK}=~{BLANK}"),
            compare(),
            exp(
                regex(),
                select(|context, regex| {
                    context.command.test.regex(regex);

                    // It is not looked for where the test is decided already.
                    context.provide(MATCHES, Kind::Array(Number::Text), Status::Declared)
                }),
                next.clone(),
            ),
        ));
    } else {
        comparisons.push(comparison("==?|!=", style));
    }

    let named = pass(
        |context: &mut Context| {
            let source = context.command.word.source.take();
            context.command.test.word(source);

            true
        },
        next.clone(),
    );

    let counted = pass(
        |context: &mut Context| {
            let text = context.command.word.text.as_deref();
            let constant = text.and_then(|text| text.parse().ok());

            context.command.test.number(constant);

            true
        },
        next.clone(),
    );

    branch(vec![
        exp(
            format!("-[abcdefghknprsuwxzGLNOS]{BLANK}"),
            compare(),
            word("", style, named),
        ),
        exp(format!("-t{BLANK}[0-2]"), None, next),
        word("", style, branch(comparisons)),
        number(
            "",
            wanted,
            exp(
                format!("{BLANK}-(eq|ne|lt|le|gt|ge){BLANK}"),
                compare(),
                number("", wanted, counted),
            ),
        ),
    ])
}
