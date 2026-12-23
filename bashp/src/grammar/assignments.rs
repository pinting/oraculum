//! Giving a variable a value.
//!
//! ```text
//! <assignment>  := name=[<word>] | name+=<word>
//!                | name=(<word>*) | name+=(<word>*) | name[<index>]=[<word>]
//! <declaration> := (declare | local) [-i | -a | -A] (name=<value>)+
//!                | readonly [-a | -A] (name=<value>)+
//!                | export (name=<value> | name)+
//! ```
//!
//! A name is taken by its first assignment, which also says what it is: an
//! integer, a string, an array or a map. Later ones have to agree. What already
//! has a meaning outside of the script is never offered as a target.

use super::combinators::*;
use super::expansions::{index, key};
use super::lists;
use super::tokens::*;
use super::words::{integer, word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::Kind;
use crate::state::Shape;

/// Blanks between the elements of an array, which may be on lines of their own.
const BETWEEN: &str = r"[ \t\n]+";

const OPEN: &str = r"\([ \t\n]*";
const CLOSE: &str = r"[ \t\n]*\)";

/// A variable's new value, which may be nothing at all.
fn value(next: Thunk) -> Thunk {
    branch(vec![
        pass(Context::begin_word, next.clone()),
        word("", Style::Whole, next),
    ])
}

/// `(a b c)`, each a word like any argument.
fn array(integers: bool, next: Thunk) -> Thunk {
    let element = move |lead: &'static str, next: Thunk| match integers {
        true => integer(lead, next),
        false => word(lead, Style::Split, next),
    };

    let rest = Thunk::recursive(|rest| {
        branch(vec![exp(CLOSE, None, next.clone()), element(BETWEEN, rest)])
    });

    exp(
        OPEN,
        step(|context| {
            context.command.words = Shape::Empty;

            true
        }),
        branch(vec![lat(")", None, next), element("", rest)]),
    )
}

/// Where an array may be written out. Bash reads a command substitution twice,
/// and loses its way the second time over a quote inside of one.
fn may_list(context: &Context) -> bool {
    !context.is_substituting()
}

/// `([a]=1 [b]=2)`
fn map(next: Thunk) -> Thunk {
    let entry = |rest: Thunk| key(lat("]=", None, value(rest)));

    let rest = Thunk::recursive(|rest| {
        branch(vec![
            exp(CLOSE, None, next.clone()),
            exp(r"[ \t\n]+\[", None, entry(rest)),
        ])
    });

    exp(
        OPEN,
        None,
        branch(vec![lat(")", None, next), lat("[", None, entry(rest))]),
    )
}

/// An assignment with no keyword in front of it.
pub fn assignment() -> Thunk {
    let end = lists::tail();

    let to = |kind: Kind| {
        let end = end.clone();
        pass(move |context: &mut Context| context.assign(kind), end)
    };

    let as_written = pass(
        |context: &mut Context| {
            let kind = context.command.word.scalar();
            context.assign(kind)
        },
        end.clone(),
    );

    let as_filled = pass(
        |context: &mut Context| {
            let kind = context.command.words.array();
            context.assign(kind)
        },
        end.clone(),
    );

    // The value of an element changes nothing about what the array is.
    let string_element = lat("]=", None, value(end.clone()));
    let integer_element = lat("]=", None, integer("", end.clone()));

    let arrays = |integers: bool, element: Thunk| {
        let kind = Kind::Array { integers };

        branch(vec![
            assignable(
                move |found, _| found == kind,
                guard(may_list, lat("=", None, array(integers, to(kind)))),
            ),
            assignable(
                move |found, live| found == kind && live,
                branch(vec![
                    guard(may_list, lat("+=", None, array(integers, to(kind)))),
                    lat("[", None, index(element)),
                ]),
            ),
        ])
    };

    branch(vec![
        fresh(lat(
            "=",
            None,
            branch(vec![
                value(as_written),
                guard(may_list, array(false, as_filled)),
            ]),
        )),
        assignable(
            |kind, _| kind == Kind::Integer,
            lat("=", None, integer("", to(Kind::Integer))),
        ),
        assignable(
            |kind, _| kind == Kind::String,
            lat("=", None, value(to(Kind::String))),
        ),
        assignable(
            |kind, live| kind == Kind::String && live,
            lat("+=", None, word("", Style::Whole, to(Kind::String))),
        ),
        arrays(true, integer_element),
        arrays(false, string_element.clone()),
        assignable(
            |kind, live| kind == Kind::Map && live,
            lat("[", None, key(string_element)),
        ),
    ])
}

/// `declare`, `local` and `readonly`, up to the end of the command.
///
/// Every name has to be given a value: one without is declared and still has
/// none, which is an error to read.
fn declaration(keyword: &'static str, finish: Thunk) -> Thunk {
    let names = |value: fn(Thunk) -> Thunk, kind: fn(&Context) -> Kind| {
        let finish = finish.clone();

        Thunk::recursive(move |again| {
            let end = pass(
                move |context: &mut Context| {
                    let kind = kind(context);
                    context.declare(kind)
                },
                branch(vec![again, finish]),
            );

            exp(BLANK, None, fresh(lat("=", None, value(end))))
        })
    };

    let array_kind = |context: &Context| context.command.words.array();

    lat(
        keyword,
        None,
        branch(vec![
            names(value, |context| context.command.word.scalar()),
            // The one attribute `readonly` does not take.
            guard(
                move |_: &Context| keyword != "readonly",
                exp(
                    format!("{BLANK}-i"),
                    None,
                    names(|next| integer("", next), |_| Kind::Integer),
                ),
            ),
            guard(
                may_list,
                branch(vec![
                    exp(
                        format!("{BLANK}-a"),
                        None,
                        names(|next| array(false, next), array_kind),
                    ),
                    exp(format!("{BLANK}-A"), None, names(map, |_| Kind::Map)),
                ]),
            ),
        ]),
    )
}

pub fn declarations() -> Thunk {
    let done = || pass(Context::declared, lists::tail());

    let constant = pass(
        |context: &mut Context| {
            for name in context.command.declares.clone() {
                context.flow.make_constant(&name);
            }

            context.declared()
        },
        lists::tail(),
    );

    branch(vec![
        declaration("declare", done()),
        guard(Context::in_function, declaration("local", done())),
        // Reached twice, it would fail on what it did the first time.
        guard(Context::at_top, declaration("readonly", constant)),
        export(done()),
    ])
}

/// `export name=value` and `export name`.
fn export(finish: Thunk) -> Thunk {
    let names = Thunk::recursive(|again| {
        let after = branch(vec![again, finish]);

        let created = fresh(lat(
            "=",
            None,
            value(pass(
                |context: &mut Context| {
                    let kind = context.command.word.scalar();
                    context.promise(kind)
                },
                after.clone(),
            )),
        ));

        let known = dynamic(move |context: &Context| {
            context
                .flow
                .readable()
                .filter(|(_, kind)| kind.is_scalar())
                .map(|(name, _)| lat(name, None, after.clone()))
                .collect()
        });

        exp(BLANK, None, branch(vec![created, known]))
    });

    lat("export", None, names)
}
