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
use super::expansions::{expansion, Place};
use super::tokens::*;
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::{Number, Value};
use crate::state::{Last, Word};

/// Where a word stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Among others, where it may become any number of words.
    Split,
    /// The same in the brackets of an array, where one that starts like `[a]=`
    /// says where it goes. Bash loses a backslash outside of quotes there when
    /// it reads a command substitution again, so there is none.
    Element,
    /// After an `=`, where it is one word whatever is in it.
    Whole,
    /// The same in the brackets of a map, without a backslash either.
    Entry,
    /// The same in front of a command. Every assignment may turn out to be one
    /// of these, so what would have to be followed twice is left out.
    Setting,
    /// Where it has to be exactly one word, so that anything that might fall
    /// apart has to be quoted.
    Single,
    /// The same, where it must not be written like an option.
    Operand,
    /// Inside `[ ]`: one word that must not look like an operator.
    Compared,
    /// Inside `[[ ]]`, where nothing falls apart.
    Tested,
    /// On the right of a `==` inside `[[ ]]`.
    Pattern,
    /// Between double quotes, in a word that may become several or not.
    Quoted { split: bool },
}

impl Style {
    /// Whether the word is one of those a command is given.
    pub fn is_argument(self) -> bool {
        matches!(self, Self::Split | Self::Element)
    }

    /// Whether an expansion may stand here without quotes.
    pub fn is_bare(self) -> bool {
        !matches!(self, Self::Single | Self::Operand | Self::Compared)
    }

    /// Whether a `$@` keeps its words apart here.
    pub fn spreads(self) -> bool {
        self.is_argument() || self == Self::Quoted { split: true }
    }

    fn literal(self) -> String {
        match self {
            Self::Split => argument(),
            Self::Element => element(),
            Self::Entry => entry(),
            Self::Operand => operand(),
            Self::Pattern => pattern(),
            Self::Compared | Self::Tested => tested(),
            _ => literal(),
        }
    }

    fn literal_goes_on(self, after_name: bool) -> String {
        match (self, after_name) {
            (Self::Split, _) => argument_goes_on(after_name),
            (Self::Element, _) => element_goes_on(after_name),
            (Self::Entry, _) => entry_goes_on(after_name),
            (Self::Compared | Self::Tested, _) => tested_goes_on(after_name),
            (Self::Pattern, true) => pattern_after_name(),
            (Self::Pattern, false) => pattern(),
            _ => literal_goes_on(after_name),
        }
    }

    /// How text between quotes begins, at the start of the word.
    fn quotes(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Operand => (OPERAND_QUOTED, OPERAND_SINGLE_QUOTED, OPERAND_ANSI_QUOTED),
            _ => (QUOTED, SINGLE_QUOTED, ANSI_QUOTED),
        }
    }
}

/// A selector that adds something to the word.
fn add(apply: impl Fn(&mut Word, &str) + Send + Sync + 'static) -> crate::graph::Selector {
    select(move |context, matched| {
        apply(&mut context.command.word, matched);

        true
    })
}

/// A word after `lead`, which is a pattern of its own: blanks, or nothing.
pub fn word(lead: &'static str, style: Style, next: Thunk) -> Thunk {
    let end = pass(Context::end_word, next);

    // One that nothing follows starts nothing, and a pattern often ends in it.
    let dollar = |lead: &'static str| {
        guard(
            move |_: &Context| style.is_argument(),
            exp(
                format!(r"({lead})\$"),
                add(|word, _| word.add_literal("$")),
                end.clone(),
            ),
        )
    };

    let literal = || add(|word, matched| word.add_literal(unled(matched)));

    let rest = Thunk::recursive(|rest| {
        let after = |last, after_name| {
            guard(
                move |context: &Context| context.command.word.last == last,
                exp(style.literal_goes_on(after_name), literal(), rest.clone()),
            )
        };

        branch(vec![
            end.clone(),
            dollar(""),
            after(Last::Closed, false),
            after(Last::Name, true),
            delimited("", style, (QUOTED, SINGLE_QUOTED, ANSI_QUOTED), rest),
        ])
    });

    let start = exp(
        format!("({lead})({})", style.literal()),
        literal(),
        rest.clone(),
    );

    pass(
        Context::begin_word,
        branch(vec![
            start,
            dollar(lead),
            delimited(lead, style, style.quotes(), rest),
        ]),
    )
}

/// The parts of a word that say themselves where they end.
fn delimited(
    lead: &'static str,
    style: Style,
    (double, single, ansi): (&'static str, &'static str, &'static str),
    next: Thunk,
) -> Thunk {
    let verbatim = |pattern: &str| {
        exp(
            format!("({lead}){pattern}"),
            add(Word::add_verbatim),
            next.clone(),
        )
    };

    let mut parts = vec![
        quoted(lead, style.is_argument(), double, next.clone()),
        verbatim(single),
        verbatim(ansi),
        expansion(lead, Place::of(style), next.clone()),
    ];

    if style.is_argument() {
        let braces = |pattern: &str, value: Value| {
            exp(
                format!("({lead}){pattern}"),
                add(move |word, _| word.add_braces(value)),
                next.clone(),
            )
        };

        // Bash writes these out before it looks at any variable, so right after
        // a name they would become part of it: `$a{b,c}` is `$ab $ac`.
        parts.push(guard(
            |context: &Context| context.command.word.last != Last::Name,
            branch(vec![
                braces(RANGE, Value::INTEGER),
                braces(ALTERNATIVES, Value::FILLED),
            ]),
        ));
    }

    branch(parts)
}

/// `"..."`, where text that comes first has to match `first`.
fn quoted(lead: &'static str, split: bool, first: &'static str, next: Thunk) -> Thunk {
    let text = || add(Word::add_quoted);

    let inside = Thunk::recursive(|inside| {
        let last = |last| move |context: &Context| context.command.word.last == last;

        branch(vec![
            lat("\"", add(|word, _| word.close_quote()), next.clone()),
            exp(DOLLAR, text(), inside.clone()),
            lat(
                "$\"",
                add(|word, _| {
                    word.add_quoted("$");
                    word.close_quote();
                }),
                next,
            ),
            guard(last(Last::Nothing), exp(first, text(), inside.clone())),
            guard(last(Last::Closed), exp(QUOTED, text(), inside.clone())),
            guard(
                last(Last::Name),
                exp(QUOTED_AFTER_NAME, text(), inside.clone()),
            ),
            expansion("", Place::of(Style::Quoted { split }), inside),
        ])
    });

    exp(
        format!("({lead})\""),
        add(|word, _| word.open_quote()),
        inside,
    )
}

/// One word that is a number whatever happens, quoted or not.
pub fn number(lead: &'static str, wanted: Value, next: Thunk) -> Thunk {
    let literal = match wanted.number {
        Number::Positive => POSITIVE,
        Number::Natural | Number::Digits => NATURAL,
        _ => INTEGER,
    };

    number_like(lead, literal, wanted, next)
}

/// The same, where one that is written out has to match `literal`.
pub fn number_like(lead: &'static str, literal: &'static str, wanted: Value, next: Thunk) -> Thunk {
    let end = pass(Context::end_word, next);

    let plain = |lead: &'static str, style, next: Thunk| {
        let literal = exp(
            format!("({lead})({literal})"),
            add(|word, matched| {
                word.add_literal(unled(matched).trim_matches('"'));
                word.last = Last::Closed;
            }),
            next.clone(),
        );

        branch(vec![
            literal,
            expansion(lead, Place::of(style).wanting(wanted), next),
        ])
    };

    let inside = plain(
        "",
        Style::Quoted { split: false },
        lat("\"", None, end.clone()),
    );

    pass(
        Context::begin_word,
        branch(vec![
            plain(lead, Style::Whole, end),
            exp(format!("({lead})\""), None, inside),
        ]),
    )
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
