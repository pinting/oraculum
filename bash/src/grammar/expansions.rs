//! Everything a `$` starts.
//!
//! ```text
//! <expansion> := $name | $1 | $@ | $* | $# | $? | $$ | $0
//!              | ${<parameter>} | $((<arithmetic>)) | $(<commands>)
//!              | <(<commands>) | >(<commands>)
//! ```
//!
//! Only what has a value at this point is offered by name, which is the rule
//! the whole language is built around. The one exception is `${name:-word}`,
//! which exists to be asked about a variable that may have none; even then it
//! has to be one the script gives a value somewhere.

use super::arithmetic::expression;
use super::combinators::*;
use super::lists;
use super::tokens::*;
use super::words::Style;
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::Kind;
use crate::state::{Block, Last, Shape};

/// How deep the parentheses of one expression may go.
const PARENTHESES: usize = 3;

/// An expansion after `lead`, which is a pattern of its own.
pub fn expansion(lead: &'static str, style: Style, next: Thunk) -> Thunk {
    let mut forms = vec![integers(lead, next.clone())];

    if style.is_bare() {
        forms.push(texts(lead, style, next.clone()));
    } else {
        forms.push(variables(lead, |kind| kind == Kind::Integer, style, next));
    }

    branch(forms)
}

/// An expansion that is sure to be an integer.
pub fn integer_expansion(lead: &'static str, next: Thunk) -> Thunk {
    // An integer reads the same quoted and not, so any style does.
    let style = Style::Whole;

    branch(vec![
        integers(lead, next.clone()),
        variables(lead, |kind| kind == Kind::Integer, style, next),
    ])
}

/// `$name` and `${name}`, of the variables `wanted` picks.
fn variables<F>(lead: &'static str, wanted: F, style: Style, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Copy + Send + Sync + 'static,
{
    given(
        wanted,
        branch(vec![
            guard(
                may_name(style),
                exp(
                    format!(r"({lead})\$"),
                    None,
                    named(wanted, style, next.clone()),
                ),
            ),
            exp(
                format!(r"({lead})\$\{{"),
                None,
                readable(wanted, close(style, next)),
            ),
        ]),
    )
}

/// Whether a name may be written without braces around it. In `{$a,b}c` the one
/// that is read is `$ac`; quotes would keep the two apart.
fn may_name(style: Style) -> impl Fn(&Context) -> bool {
    let is_quoted = matches!(style, Style::Quoted { .. });

    move |context| is_quoted || !context.command.braced
}

/// Those whose value is an integer whatever they are asked about.
fn integers(lead: &'static str, next: Thunk) -> Thunk {
    let integer = || step(|context| context.part(Shape::Integer, Last::Closed));

    let computed = {
        let next = next.clone();

        later(move || expression(PARENTHESES, exp(r"[ \t]*\)\)", integer(), next.clone())))
    };

    branch(vec![
        exp(format!(r"({lead})\$[#?]"), integer(), next.clone()),
        exp(
            format!(r"({lead})\$\$"),
            step(|context| context.part(Shape::Integer, Last::Name)),
            next.clone(),
        ),
        exp(format!(r"({lead})\$\(\([ \t]*"), None, computed),
        given(
            |_| true,
            exp(format!(r"({lead})\$\{{#"), None, length(integer(), next)),
        ),
    ])
}

/// `name}` or `name[@]}`, of a `${#`.
pub fn length(selector: Selector, next: Thunk) -> Thunk {
    branch(vec![
        readable(Kind::is_scalar, lat("}", selector.clone(), next.clone())),
        readable(|kind| !kind.is_scalar(), exp(r"\[[@*]\]\}", selector, next)),
    ])
}

/// Those that may be any text.
fn texts(lead: &'static str, style: Style, next: Thunk) -> Thunk {
    let mut forms = vec![
        guard(
            may_name(style),
            exp(
                format!(r"({lead})\$"),
                None,
                named(Kind::is_scalar, style, next.clone()),
            ),
        ),
        exp(
            format!(r"({lead})\$\{{"),
            None,
            parameter(style, next.clone()),
        ),
        exp(
            format!(r"({lead})\$0"),
            step(|context| context.part(Shape::Text, Last::Name)),
            next.clone(),
        ),
        exp(
            format!(r"({lead})\$\*"),
            step(move |context| context.part(shape(style, Kind::String), Last::Closed)),
            next.clone(),
        ),
        guard(
            Context::can_substitute,
            exp(
                format!(r"({lead})\$\([ \t\n]*"),
                step({
                    let resume = pass(
                        move |context| context.part(shape(style, Kind::String), Last::Closed),
                        next.clone(),
                    );

                    move |context| context.open(Block::Substitution, resume.clone())
                }),
                lists::statement(),
            ),
        ),
    ];

    if style.spreads() {
        forms.push(exp(
            format!(r"({lead})\$@"),
            step(move |context| context.spread(shape(style, Kind::String))),
            next.clone(),
        ));
    }

    // `<(...)` and `>(...)`, which are the name of a file.
    if style.is_argument() {
        let resume = pass(|context| context.part(Shape::Filled, Last::Closed), next);

        forms.push(guard(
            |context: &Context| context.can_substitute() && context.command.word == Shape::Empty,
            exp(
                format!(r"({lead})[<>]\([ \t\n]*"),
                step(move |context| context.open(Block::Substitution, resume.clone())),
                lists::statement(),
            ),
        ));
    }

    branch(forms)
}

/// What a word is known to be worth once a variable of `kind` is put in it.
fn shape(style: Style, kind: Kind) -> Shape {
    match kind {
        Kind::Integer => Shape::Integer,
        Kind::Filled => Shape::Filled,
        // Whatever falls apart leaves no empty words behind.
        _ if style == Style::Split => Shape::Filled,
        _ => Shape::Text,
    }
}

/// The name of a `$name`, or the digit of a `$1`.
fn named<F>(wanted: F, style: Style, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Copy + Send + Sync + 'static,
{
    let variables = {
        let next = next.clone();

        dynamic(move |context: &Context| {
            context
                .readable()
                .filter(|(_, kind)| wanted(*kind))
                .map(|(name, kind)| {
                    let shape = shape(style, kind);

                    lat(
                        name,
                        step(move |context| context.part(shape, Last::Name)),
                        next.clone(),
                    )
                })
                .collect()
        })
    };

    // An argument is text whatever its caller passes.
    if !wanted(Kind::String) {
        return variables;
    }

    let arguments = argument(
        select(move |context, digit| {
            context.need_argument(number(digit))
                && context.part(shape(style, Kind::String), Last::Name)
        }),
        next,
    );

    branch(vec![variables, arguments])
}

/// The digit of an argument that is sure to be there.
fn argument(selector: Selector, next: Thunk) -> Thunk {
    dynamic(move |context: &Context| {
        let digits = match context.arguments() {
            0 => return Vec::new(),
            last => format!("[1-{last}]"),
        };

        vec![exp(digits, selector.clone(), next.clone())]
    })
}

fn number(digit: &str) -> usize {
    digit.parse().unwrap_or(usize::MAX)
}

/// The end of a plain `${name}`, worth what the variable holds.
fn close(style: Style, next: Thunk) -> Thunk {
    lat(
        "}",
        step(move |context| {
            let kind = context.command.subject.unwrap_or(Kind::String);

            context.part(shape(style, kind), Last::Closed)
        }),
        next,
    )
}

/// The end of anything done to a variable, which leaves text.
fn text(style: Style) -> Selector {
    step(move |context| context.part(shape(style, Kind::String), Last::Closed))
}

/// What follows `${`.
fn parameter(style: Style, next: Thunk) -> Thunk {
    let plain = close(style, next.clone());
    let fallback = fallback(style, next.clone());
    let changed = changed(style, next.clone());

    // Names the script gives a value, just not surely before this point.
    let doubtful = {
        let fallback = fallback.clone();

        dynamic(move |context: &Context| {
            context
                .flow
                .kinds
                .iter()
                .filter(|(name, kind)| kind.is_scalar() && !context.flow.is_live(name))
                .map(|(name, _)| lat(name, None, fallback.clone()))
                .collect()
        })
    };

    let argument = argument(
        select(|context, digit| {
            context.command.subject = Some(Kind::String);

            context.need_argument(number(digit))
        }),
        branch(vec![plain.clone(), changed.clone()]),
    );

    let mut forms = vec![
        readable(
            Kind::is_scalar,
            branch(vec![plain, changed, fallback.clone()]),
        ),
        doubtful,
        argument,
        exp("[1-9]", None, fallback.clone()),
        readable(
            |kind| kind == Kind::Map,
            lat(
                "[",
                None,
                key(element(style, fallback.clone(), next.clone())),
            ),
        ),
        readable(
            |kind| matches!(kind, Kind::Array { .. }),
            lat("[", None, index(element(style, fallback, next.clone()))),
        ),
        elements(r"\[\*\]", style, next.clone()),
    ];

    if style.spreads() {
        forms.push(elements(r"\[@\]", style, next.clone()));
        forms.push(given(|kind| !kind.is_scalar(), lat("!", None, keys(next))));
    }

    branch(forms)
}

/// `:-word}` and `:+word}`
fn fallback(style: Style, next: Thunk) -> Thunk {
    let inside = Thunk::recursive(|inside| {
        let written = |last| {
            step(move |context| {
                context.command.last = last;

                true
            })
        };

        let at = |last| move |context: &Context| context.command.last == last;

        let name = dynamic({
            let inside = inside.clone();

            move |context: &Context| {
                context
                    .readable()
                    .filter(|(_, kind)| kind.is_scalar())
                    .map(|(name, _)| lat(name, written(Last::Name), inside.clone()))
                    .collect()
            }
        });

        branch(vec![
            lat("}", text(style), next),
            guard(
                at(Last::Nothing),
                exp(FALLBACK, written(Last::Literal), inside.clone()),
            ),
            guard(
                at(Last::Name),
                exp(FALLBACK_AFTER_NAME, written(Last::Literal), inside),
            ),
            given(Kind::is_scalar, lat("$", None, name)),
        ])
    });

    exp(
        ":[-+]",
        step(|context| {
            context.command.last = Last::Nothing;

            true
        }),
        inside,
    )
}

/// What can be done to the text of a variable.
///
/// ```text
/// :1  :1:2  : -2  :i  #pattern  ##pattern  %pattern  %%pattern
/// /pattern/text  //pattern/text  ^  ^^  ,  ,,
/// ```
fn changed(style: Style, next: Thunk) -> Thunk {
    let prefix_or_suffix = r"(##?|%%?)";

    branch(vec![
        exp(
            format!(r":({NATURAL}| -({POSITIVE}))(:({NATURAL}))?\}}"),
            text(style),
            next.clone(),
        ),
        lat(
            ":",
            None,
            readable(
                |kind| kind == Kind::Integer,
                exp(format!(r"(:({NATURAL}))?\}}"), text(style), next.clone()),
            ),
        ),
        exp(
            format!(r"{prefix_or_suffix}{}\}}", trim()),
            text(style),
            next.clone(),
        ),
        exp(
            format!(r#"{prefix_or_suffix}"\$"#),
            None,
            readable(Kind::is_scalar, exp(r#""/?\}"#, text(style), next.clone())),
        ),
        exp(
            format!(r"//?{}(/{REPLACEMENT})?\}}", search()),
            text(style),
            next.clone(),
        ),
        exp(r"(\^\^?|,,?)\}", text(style), next),
    ])
}

/// The end of a `${name[index]}`. Nothing says the element is there, so it is
/// text whatever the others are.
fn element(style: Style, fallback: Thunk, next: Thunk) -> Thunk {
    lat(
        "]",
        None,
        branch(vec![lat("}", text(style), next), fallback]),
    )
}

/// `name[@]}` and `name[@]:1:2}`
fn elements(all: &'static str, style: Style, next: Thunk) -> Thunk {
    let spread = all.contains('@');

    readable(
        |kind| !kind.is_scalar(),
        exp(
            format!(r"{all}(:({NATURAL})(:({NATURAL}))?)?\}}"),
            step(move |context| {
                if !spread {
                    return context.part(shape(style, Kind::String), Last::Closed);
                }

                let shape = match context.command.subject {
                    Some(Kind::Array { integers: true }) => Shape::Integer,
                    _ => shape(style, Kind::String),
                };

                context.spread(shape)
            }),
            next,
        ),
    )
}

/// `name[@]}`, of a `${!`: the keys of a map, or the indexes of an array.
fn keys(next: Thunk) -> Thunk {
    readable(
        |kind| !kind.is_scalar(),
        exp(
            r"\[@\]\}",
            step(|context| {
                let shape = match context.command.subject {
                    Some(Kind::Map) => Shape::Filled,
                    _ => Shape::Integer,
                };

                context.spread(shape)
            }),
            next,
        ),
    )
}

/// What an element of an array is found by.
pub fn index(next: Thunk) -> Thunk {
    let after = branch(vec![
        next.clone(),
        exp(format!(r"[ \t]*\+[ \t]*({NATURAL})"), None, next.clone()),
    ]);

    let variable = named_only(|kind| kind == Kind::Integer, after);

    branch(vec![
        exp(NATURAL, None, next),
        variable.clone(),
        given(|kind| kind == Kind::Integer, lat("$", None, variable)),
    ])
}

/// What an element of a map is found by. An empty key is an error, so only a
/// variable that is sure to have something in it may be one.
pub fn key(next: Thunk) -> Thunk {
    let variable = |next| named_only(Kind::is_filled, next);

    branch(vec![
        exp(KEY, None, next.clone()),
        given(
            Kind::is_filled,
            branch(vec![
                lat("$", None, variable(next.clone())),
                lat("\"$", None, variable(lat("\"", None, next))),
            ]),
        ),
    ])
}

/// A variable that is only read on the way to something else, and leaves the
/// subject alone.
pub fn named_only<F>(wanted: F, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Send + Sync + 'static,
{
    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(_, kind)| wanted(*kind))
            .map(|(name, _)| lat(name, None, next.clone()))
            .collect()
    })
}
