//! What the grammar is written with: the combinators of `common`, over this
//! language's context.

use common::IndexDraft;

pub use common::grammar::{branch, dynamic, exp, guard, lat, node, node_from};

use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::{Kind, Number, Value};
use crate::state::Source;

/// A selector applying `apply(copy, matched)` to a copy of the context.
pub fn select<F>(apply: F) -> Selector
where
    F: Fn(&mut Context, &str) -> bool + Send + Sync + 'static,
{
    common::grammar::select(apply)
}

/// A selector for text that says nothing new.
pub fn step<F>(apply: F) -> Selector
where
    F: Fn(&mut Context) -> bool + Send + Sync + 'static,
{
    common::grammar::step(apply)
}

/// `next`, once `apply` has recorded that something ended.
pub fn pass<F>(apply: F, next: Thunk) -> Thunk
where
    F: Fn(&mut Context) -> bool + Send + Sync + 'static,
{
    common::grammar::pass(apply, next)
}

/// `next`, which is only built when it is first reached.
pub fn later<F>(build: F) -> Thunk
where
    F: Fn() -> Thunk + Send + Sync + 'static,
{
    Thunk::deferred(build)
}

/// A name nothing has yet, for a variable. It becomes the target.
pub fn fresh(next: Thunk) -> Thunk {
    node_from(Context::free_variable, select(Context::target), next)
}

/// A variable of the script that may be given any text.
pub fn assignable_text(next: Thunk) -> Thunk {
    assignable_where(
        |context, name, kind| kind.is_scalar() && context.is_free(name),
        next,
    )
}

/// A variable of the script that has to be given a number, with what `next`
/// makes of the one that is wanted.
pub fn assignable_number(next: impl Fn(Value) -> Thunk) -> Thunk {
    let each = Value::NUMBERS.map(|wanted| {
        assignable_where(
            move |context, name, kind| {
                let demand = context.demand(name);

                // Where it must not be negative it must not be missing either.
                let demand = match demand.number {
                    Number::Natural | Number::Positive => demand.filled(),
                    _ => demand,
                };

                kind.is_scalar() && demand == wanted
            },
            next(wanted),
        )
    });

    branch(each.to_vec())
}

/// A variable of the script that `wanted` picks. It becomes the target.
pub fn assignable_where<F>(wanted: F, next: Thunk) -> Thunk
where
    F: Fn(&Context, &str, Kind) -> bool + Send + Sync + 'static,
{
    dynamic(move |context: &Context| {
        context
            .flow
            .assignable()
            .filter(|(name, kind)| wanted(context, name, *kind))
            .map(|(name, _)| {
                node(
                    IndexDraft::lattice(name),
                    select(Context::target),
                    next.clone(),
                )
            })
            .collect()
    })
}

/// Does something with a variable that has just been named, and with what is
/// known about it.
type Use = fn(&mut Context, &str, Value) -> bool;

/// Remember it as the one being expanded.
pub fn as_subject(context: &mut Context, name: &str, value: Value) -> bool {
    context.command.subject = (value, Some(Source::Variable(name.to_string())));

    true
}

/// A variable that has a value here which can be relied on to be `wanted`.
pub fn readable(wanted: Value, apply: Use, next: Thunk) -> Thunk {
    let used = select(move |context, name| {
        let value = context.rely(name, wanted);

        apply(context, name, value)
    });

    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(name, kind)| kind.is_scalar() && context.can_rely(name, wanted))
            .map(|(name, _)| lat(name, used.clone(), next.clone()))
            .collect()
    })
}

/// One that is only read on the way to something else.
pub fn named_only(wanted: Value, next: Thunk) -> Thunk {
    readable(wanted, |_, _, _| true, next)
}

/// An array or a map whose elements may be asked for, whether or not there are
/// any yet. What is in them becomes the subject. `is_filled` asks for one that
/// is sure to have some.
pub fn listable<F>(picks: F, is_filled: bool, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Send + Sync + 'static,
{
    let wanted = Value::new(Number::Text, is_filled);

    let used = select(move |context, name| {
        context.rely(name, wanted);

        // Anything may still be put into one that is empty.
        let elements = match context.flow.kind(name) {
            Some(Kind::Array(Number::Integer)) => Number::Integer,
            _ => Number::Text,
        };

        context.command.subject = (Value::new(elements, false), None);

        true
    });

    dynamic(move |context: &Context| {
        context
            .listable()
            .filter(|(name, kind)| picks(*kind) && context.can_rely(name, wanted))
            .map(|(name, _)| lat(name, used.clone(), next.clone()))
            .collect()
    })
}

/// The same for an array of numbers, which is what it stays.
pub fn counting_array(next: Thunk) -> Thunk {
    let settled = select(|context, name| {
        context.flow.give_kind(name, Kind::Array(Number::Integer));
        context.command.subject = (Value::COUNT, None);

        true
    });

    // One that has never been given an element is no variable yet.
    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(name, kind)| match *kind {
                // It is not settled yet what is being put into it.
                Kind::EMPTY => !context.is_written(name),
                Kind::Array(elements) => elements.is_integer(),
                _ => false,
            })
            .map(|(name, _)| lat(name, settled.clone(), next.clone()))
            .collect()
    })
}

/// `next`, where there is a variable that can be relied on to be `wanted`. For
/// a sigil, which would otherwise be written with nothing to come after it.
pub fn given(wanted: Value, next: Thunk) -> Thunk {
    guard(
        move |context: &Context| {
            context
                .readable()
                .any(|(name, kind)| kind.is_scalar() && context.can_rely(name, wanted))
        },
        next,
    )
}
