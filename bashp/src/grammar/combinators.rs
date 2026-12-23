//! What the grammar is written with: the combinators of `common`, over this
//! language's context.

use common::IndexDraft;

pub use common::grammar::{branch, dynamic, exp, guard, lat, node, node_from};

use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::Kind;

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

/// A variable of the script that may be assigned and that `wanted(kind, live)`
/// picks. It becomes the target.
pub fn assignable<F>(wanted: F, next: Thunk) -> Thunk
where
    F: Fn(Kind, bool) -> bool + Send + Sync + 'static,
{
    dynamic(move |context: &Context| {
        context
            .flow
            .assignable()
            .filter(|(name, kind)| wanted(*kind, context.flow.is_live(name)))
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

/// A variable that has a value here and that `wanted` picks. What it holds
/// becomes the subject.
pub fn readable<F>(wanted: F, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Send + Sync + 'static,
{
    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(_, kind)| wanted(*kind))
            .map(|(name, kind)| lat(name, subject(kind), next.clone()))
            .collect()
    })
}

/// `next`, where there is a variable to read that `wanted` picks. For a sigil,
/// which would otherwise be written with nothing to come after it.
pub fn given<F>(wanted: F, next: Thunk) -> Thunk
where
    F: Fn(Kind) -> bool + Send + Sync + 'static,
{
    guard(
        move |context: &Context| context.readable().any(|(_, kind)| wanted(kind)),
        next,
    )
}

/// Record what the variable just named holds.
pub fn subject(kind: Kind) -> Selector {
    step(move |context| {
        context.command.subject = Some(kind);

        true
    })
}
