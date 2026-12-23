//! The combinators a grammar is written with.
//!
//! A grammar is written backwards: every combinator takes the thunk for what
//! comes after it, so the last thing said is the first thing built. Each
//! returns a [`Thunk`], so nodes only exist once a context is pushed through
//! them, which is what lets the alternatives depend on what has already been
//! written.
//!
//! What counts as whitespace, a comma or a name is each language's own affair;
//! only what is true of any grammar is here.

use std::sync::Arc;

use crate::runtime::{Context, IndexDraft, Node, Selector, Thunk};

/// Every alternative at once.
pub fn branch<C: Context>(alternatives: Vec<Thunk<C>>) -> Thunk<C> {
    Thunk::new(move |context, step| {
        for thunk in &alternatives {
            thunk.expand(context, step);
        }
    })
}

/// Alternatives read off the context.
pub fn dynamic<C, F>(build: F) -> Thunk<C>
where
    C: Context,
    F: Fn(&C) -> Vec<Thunk<C>> + Send + Sync + 'static,
{
    Thunk::new(move |context, step| {
        for thunk in build(context) {
            thunk.expand(context, step);
        }
    })
}

/// `next`, but only where the context allows it.
pub fn guard<C, P>(allowed: P, next: Thunk<C>) -> Thunk<C>
where
    C: Context,
    P: Fn(&C) -> bool + Send + Sync + 'static,
{
    Thunk::new(move |context, step| {
        if allowed(context) {
            next.expand(context, step);
        }
    })
}

/// `next`, in the context `apply` makes of this one, or nothing if it refuses.
///
/// For what has to be recorded when something ends rather than when a token is
/// matched: an assignment is made once its value is whole, and only what comes
/// after says that it is.
pub fn pass<C, F>(apply: F, next: Thunk<C>) -> Thunk<C>
where
    C: Context + Clone,
    F: Fn(&mut C) -> bool + Send + Sync + 'static,
{
    Thunk::new(move |context: &Arc<C>, step| {
        let mut copy = (**context).clone();

        if apply(&mut copy) {
            next.expand(&Arc::new(copy), step);
        }
    })
}

/// Match the index `draft` describes.
pub fn node<C: Context>(draft: IndexDraft, selector: Selector<C>, next: Thunk<C>) -> Thunk<C> {
    Thunk::new(move |context: &Arc<C>, step| {
        step.nodes.push(Node {
            draft: draft.clone(),
            context: context.clone(),
            selector: selector.clone(),
            next: next.clone(),
        });
    })
}

/// Match an index read off the context.
pub fn node_from<C, F>(draft: F, selector: Selector<C>, next: Thunk<C>) -> Thunk<C>
where
    C: Context,
    F: Fn(&C) -> IndexDraft + Send + Sync + 'static,
{
    Thunk::new(move |context: &Arc<C>, step| {
        step.nodes.push(Node {
            draft: draft(context),
            context: context.clone(),
            selector: selector.clone(),
            next: next.clone(),
        });
    })
}

/// Match a constant string.
pub fn lat<C: Context>(word: impl Into<String>, selector: Selector<C>, next: Thunk<C>) -> Thunk<C> {
    node(IndexDraft::lattice(word), selector, next)
}

/// Match a regular expression.
pub fn exp<C: Context>(
    pattern: impl Into<String>,
    selector: Selector<C>,
    next: Thunk<C>,
) -> Thunk<C> {
    node(IndexDraft::expression(pattern), selector, next)
}

/// A selector applying `apply(copy, matched)` to a copy of the context.
///
/// Every selector has the same shape: copy the context, apply one operation to
/// the copy, and hand the copy on - or hand on nothing, when the operation
/// refuses, which ends the branch there instead of carrying a context forward
/// that never recorded what the text says it did.
pub fn select<C, F>(apply: F) -> Selector<C>
where
    C: Context + Clone,
    F: Fn(&mut C, &str) -> bool + Send + Sync + 'static,
{
    Some(Arc::new(move |context: &C, matched: &str| {
        let mut copy = context.clone();

        apply(&mut copy, matched).then_some(copy)
    }))
}

/// A selector for a keyword, whose matched text says nothing new.
pub fn step<C, F>(apply: F) -> Selector<C>
where
    C: Context + Clone,
    F: Fn(&mut C) -> bool + Send + Sync + 'static,
{
    select(move |context, _matched| apply(context))
}
