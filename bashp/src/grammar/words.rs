//! Words: text, quotes and expansions with nothing between them.
//!
//! ```text
//! <word> := <part>+
//! <part> := literal | '...' | $'...' | "<quoted>*" | <expansion> | {a,b} | {1..5}
//! ```
//!
//! What an unquoted expansion turns into depends on where it stands. Among the
//! arguments of a command it falls apart into as many words as there are in it,
//! which may be none; after an `=` it stays in one piece. A [`Style`] says which.

use super::combinators::*;
use super::expansions::{expansion, integer_expansion};
use super::tokens::*;
use crate::context::Context;
use crate::graph::Thunk;
use crate::state::{Last, Shape};

/// Where a word stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Among others, where it may become any number of words.
    Split,
    /// After an `=`, where it is one word whatever is in it.
    Whole,
    /// Where it has to be exactly one word, so that anything that might fall
    /// apart has to be quoted.
    Single,
    /// The same, where it must not look like an option.
    Operand,
    /// Inside `[[ ]]`, where nothing falls apart.
    Tested,
    /// On the right of a `==` inside `[[ ]]`.
    Pattern,
    /// Between double quotes, in a word that may become several or not.
    Quoted { split: bool },
}

impl Style {
    /// Whether an expansion may stand here without quotes.
    pub fn is_bare(self) -> bool {
        !matches!(self, Self::Single | Self::Operand)
    }

    /// Whether a `$@` keeps its words apart here.
    pub fn spreads(self) -> bool {
        matches!(self, Self::Split | Self::Quoted { split: true })
    }

    fn literal(self) -> String {
        match self {
            Self::Split => glob(),
            Self::Pattern => pattern(),
            Self::Operand | Self::Tested => operand(),
            _ => literal(),
        }
    }

    fn literal_goes_on(self, after_name: bool) -> String {
        match (self, after_name) {
            (Self::Split, _) => glob_goes_on(after_name),
            (Self::Pattern, true) => pattern_after_name(),
            (Self::Pattern, false) => pattern(),
            _ => literal_goes_on(after_name),
        }
    }
}

/// A word after `lead`, which is a pattern of its own: blanks, or nothing.
pub fn word(lead: &'static str, style: Style, next: Thunk) -> Thunk {
    let rest = Thunk::recursive(|rest| {
        let after = |last, after_name| {
            guard(
                move |context: &Context| context.command.last == last,
                exp(
                    style.literal_goes_on(after_name),
                    select(Context::literal),
                    rest.clone(),
                ),
            )
        };

        branch(vec![
            pass(Context::end_word, next),
            after(Last::Closed, false),
            after(Last::Name, true),
            delimited("", style, rest.clone()),
        ])
    });

    let start = exp(
        format!("({lead})({})", style.literal()),
        select(move |context, matched| context.literal(unled(matched))),
        rest.clone(),
    );

    pass(
        Context::begin_word,
        branch(vec![start, delimited(lead, style, rest)]),
    )
}

/// The parts of a word that say themselves where they end.
fn delimited(lead: &'static str, style: Style, next: Thunk) -> Thunk {
    let filled = |shape| {
        step(move |context| {
            context.part(shape, Last::Closed);
            context.command.solid = true;

            true
        })
    };

    let mut parts = vec![
        quoted(lead, style == Style::Split, next.clone()),
        exp(
            format!("({lead}){SINGLE_QUOTED}"),
            filled(Shape::Text),
            next.clone(),
        ),
        exp(
            format!("({lead}){ANSI_QUOTED}"),
            filled(Shape::Text),
            next.clone(),
        ),
        expansion(lead, style, next.clone()),
    ];

    if style == Style::Split {
        // Bash writes these out before it looks at any variable, so right after
        // a name they would become part of it: `$a{b,c}` is `$ab $ac`.
        parts.push(guard(
            |context: &Context| context.command.last != Last::Name,
            branch(vec![
                exp(
                    format!("({lead}){RANGE}"),
                    filled(Shape::Integer),
                    next.clone(),
                ),
                exp(
                    format!("({lead}){ALTERNATIVES}"),
                    filled(Shape::Filled),
                    next,
                ),
            ]),
        ));
    }

    branch(parts)
}

/// `"..."`
fn quoted(lead: &'static str, split: bool, next: Thunk) -> Thunk {
    let inside = Thunk::recursive(|inside| {
        let after_name = |context: &Context| context.command.last == Last::Name;
        let after_other =
            |context: &Context| !matches!(context.command.last, Last::Name | Last::Literal);

        let text = select(Context::literal);

        branch(vec![
            lat("\"", step(Context::close_quote), next),
            guard(after_other, exp(QUOTED, text.clone(), inside.clone())),
            guard(after_name, exp(QUOTED_AFTER_NAME, text, inside.clone())),
            expansion("", Style::Quoted { split }, inside),
        ])
    });

    exp(format!("({lead})\""), step(Context::open_quote), inside)
}

/// One integer and nothing else, quoted or not.
pub fn integer(lead: &'static str, next: Thunk) -> Thunk {
    let end = pass(Context::end_word, next);

    let plain = |lead: &'static str, next: Thunk| {
        let literal = exp(
            format!("({lead})({INTEGER})"),
            step(|context| context.part(Shape::Integer, Last::Closed)),
            next.clone(),
        );

        branch(vec![literal, integer_expansion(lead, next)])
    };

    let quoted = exp(
        format!("({lead})\""),
        None,
        plain("", lat("\"", None, end.clone())),
    );

    pass(Context::begin_word, branch(vec![plain(lead, end), quoted]))
}

/// What was matched, without the blanks it was led by.
fn unled(matched: &str) -> &str {
    let text = matched.trim_start_matches([' ', '\t', '\n']);

    // A continued line leads with its backslash.
    match text.strip_prefix("\\\n") {
        Some(rest) => unled(rest),
        None => text,
    }
}
