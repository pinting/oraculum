//! The bridge from what was matched to what the context records.
//!
//! Both are `common`'s, with the context filled in so that a closure over it
//! needs no annotation.

use crate::context::Context;
use crate::graph::Selector;

/// A selector applying `apply(copy, matched)` to a copy of the context.
pub fn select<F>(apply: F) -> Selector
where
    F: Fn(&mut Context, &str) -> bool + Send + Sync + 'static,
{
    common::grammar::select(apply)
}

/// A selector for a keyword, whose matched text says nothing new.
pub fn step<F>(apply: F) -> Selector
where
    F: Fn(&mut Context) -> bool + Send + Sync + 'static,
{
    common::grammar::step(apply)
}
