//! Giving a variable a value.
//!
//! ```text
//! <assignment>  := name=[<word>] | name+=<word>
//!                | name=(<word>*) | name+=(<word>*) | name[<index>]=[<word>]
//! <declaration> := (declare | local) [-i | -a | -A | -r] (name=<value>)+
//!                | (declare | local) (-a | -A) name | local name+
//!                | readonly [-a | -A] (name=<value>)+
//!                | export (name=<value> | name)+
//! ```
//!
//! A name is taken by its first assignment, which also says what it is: an
//! integer, text, an array or a map. Later ones have to agree, and in a loop
//! also with what it has relied on. What already has a meaning outside of the
//! script is never offered as a target.

use super::combinators::*;
use super::expansions::{index, key};
use super::lists;
use super::tokens::*;
use super::words::{number, word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::{Kind, Value};
use crate::state::Given;

/// Blanks between the elements of an array, which may be on lines of their own.
const BETWEEN: &str = r"[ \t\n]+";

const OPEN: &str = r"\([ \t\n]*";
const CLOSE: &str = r"[ \t\n]*\)";

/// A variable's new value, which may be nothing at all.
pub fn value(style: Style, next: Thunk) -> Thunk {
    branch(vec![
        pass(Context::begin_word, next.clone()),
        word("", style, next),
    ])
}

/// `(a b c)`, each a word like any argument.
fn array(integers: bool, next: Thunk) -> Thunk {
    let element = move |lead: &'static str, next: Thunk| match integers {
        true => number(lead, Value::INTEGER, next),
        false => word(lead, Style::Element, next),
    };

    let rest = Thunk::recursive(|rest| {
        branch(vec![exp(CLOSE, None, next.clone()), element(BETWEEN, rest)])
    });

    exp(
        OPEN,
        step(Context::begin_array),
        branch(vec![lat(")", None, next), element("", rest)]),
    )
}

/// `([a]=1 [b]=2)`
fn map(next: Thunk) -> Thunk {
    let entry = |rest: Thunk| key(lat("]=", None, value(Style::Entry, rest)));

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
    /// Give the target what the words just written say.
    fn give(given: fn(&Context) -> Given) -> Thunk {
        pass(
            move |context: &mut Context| {
                let given = given(context);
                context.assign(given)
            },
            lists::tail(),
        )
    }

    /// Put them into it.
    fn put_in(kind: fn(&Context) -> Kind) -> Thunk {
        pass(
            move |context: &mut Context| {
                let kind = kind(context);
                context.put_in(kind, true)
            },
            lists::tail(),
        )
    }

    let scalar = || value(Style::Whole, give(Context::as_scalar));

    let more = |integers| {
        let added = pass(
            |context: &mut Context| {
                let Given { kind, value, .. } = context.as_array();
                context.put_in(kind, value.is_filled)
            },
            lists::tail(),
        );

        array(integers, added)
    };

    // An element says something about all of them.
    let arrays = |integers: bool, element: Thunk| {
        let wanted = move |kind| match kind {
            Kind::EMPTY => !integers,
            Kind::Array(elements) => elements.is_integer() == integers,
            _ => false,
        };

        branch(vec![
            assignable_where(
                move |context, name, kind| wanted(kind) && context.is_free(name),
                lat("=", None, array(integers, give(Context::as_array))),
            ),
            assignable_where(
                move |context, name, kind| wanted(kind) && context.flow.is_declared(name),
                branch(vec![
                    lat("+=", None, more(integers)),
                    lat("[", None, index(lat("]=", None, element))),
                ]),
            ),
        ])
    };

    branch(vec![
        fresh(lat(
            "=",
            None,
            branch(vec![scalar(), array(false, give(Context::as_array))]),
        )),
        assignable_text(lat("=", None, scalar())),
        assignable_number(|wanted| lat("=", None, number("", wanted, give(Context::as_scalar)))),
        assignable_where(
            |context, name, kind| {
                kind.is_scalar() && context.is_free(name) && context.flow.is_set(name)
            },
            lat(
                "+=",
                None,
                word("", Style::Whole, give(|_| Kind::Scalar(Value::TEXT).into())),
            ),
        ),
        arrays(
            true,
            number("", Value::INTEGER, put_in(Context::as_element)),
        ),
        arrays(false, value(Style::Whole, put_in(Context::as_element))),
        assignable_where(
            |context, name, kind| kind == Kind::Map && context.flow.is_declared(name),
            lat(
                "[",
                None,
                key(lat("]=", None, value(Style::Whole, put_in(|_| Kind::Map)))),
            ),
        ),
    ])
}

/// What a declaration does once all of it has been read.
type Finish = fn(&mut Context) -> bool;

/// `name=<value>` any number of times, after the options of a declaration.
fn declared(value: fn(Thunk) -> Thunk, given: fn(&Context) -> Given, finish: Finish) -> Thunk {
    named(finish, move |after| {
        let end = pass(
            move |context: &mut Context| {
                let given = given(context);

                context.reserve() && context.promise(given)
            },
            after,
        );

        lat("=", None, value(end))
    })
}

/// New names any number of times, with whatever `each` puts after one.
fn named(finish: Finish, each: impl FnOnce(Thunk) -> Thunk) -> Thunk {
    Thunk::recursive(move |again| {
        let after = branch(vec![again, pass(finish, lists::tail())]);

        exp(BLANK, None, fresh(each(after)))
    })
}

fn declared_scalars(finish: Finish) -> Thunk {
    declared(|next| value(Style::Whole, next), Context::as_scalar, finish)
}

/// `-a` and `-A`
fn declared_lists(finish: Finish) -> Thunk {
    branch(vec![
        exp(
            format!("{BLANK}-a"),
            None,
            declared(|next| array(false, next), Context::as_array, finish),
        ),
        exp(
            format!("{BLANK}-A"),
            None,
            declared(map, |_| Kind::Map.into(), finish),
        ),
    ])
}

/// `declare` and `local`.
pub fn declaration() -> Thunk {
    let keep = Context::keep_promises;

    // One that is given no value has none, but may be put elements into.
    let empty = |option: &'static str, kind: Kind| {
        exp(
            format!("{BLANK}{option}{BLANK}"),
            None,
            fresh(pass(
                move |context: &mut Context| context.reserve() && context.leave_unset(kind),
                lists::tail(),
            )),
        )
    };

    // Without a value it is only the name that is claimed: what it holds will
    // be seen when it is given one. In the script itself that would do nothing.
    let scalars = named(keep, |after| {
        let end = pass(
            |context: &mut Context| {
                let given = context.as_scalar();

                context.reserve() && context.promise(given)
            },
            after.clone(),
        );

        branch(vec![
            lat("=", None, value(Style::Whole, end)),
            guard(Context::in_function, pass(Context::reserve, after)),
        ])
    });

    branch(vec![
        scalars,
        declared_lists(keep),
        exp(
            format!("{BLANK}-i"),
            None,
            declared(
                |next| number("", Value::INTEGER, next),
                Context::as_scalar,
                keep,
            ),
        ),
        // Reached twice, it would fail on what it did the first time.
        guard(
            |context: &Context| context.at_top() || context.at_top_of_function(),
            exp(
                format!("{BLANK}-r"),
                None,
                declared_scalars(Context::keep_constants),
            ),
        ),
        empty("-a", Kind::EMPTY),
        empty("-A", Kind::Map),
    ])
}

/// `readonly`, wherever it is reached once.
pub fn constants() -> Thunk {
    branch(vec![
        declared_scalars(Context::keep_constants),
        declared_lists(Context::keep_constants),
    ])
}

/// `export name=value` and `export name`.
pub fn export() -> Thunk {
    Thunk::recursive(|again| {
        let after = branch(vec![again, pass(Context::keep_promises, lists::tail())]);

        let created = fresh(lat(
            "=",
            None,
            value(
                Style::Whole,
                pass(
                    |context: &mut Context| {
                        let given = context.as_scalar();
                        context.promise(given)
                    },
                    after.clone(),
                ),
            ),
        ));

        let known = dynamic(move |context: &Context| {
            context
                .readable()
                .filter(|(_, kind)| kind.is_scalar())
                .map(|(name, _)| lat(name, None, after.clone()))
                .collect()
        });

        exp(BLANK, None, branch(vec![created, known]))
    })
}
