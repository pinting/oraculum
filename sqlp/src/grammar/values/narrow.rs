//! Narrowing a value written where its class was free, once something asks for one.
//!
//! `id + 1` only learns that `id` is numeric at the `+`, and `x = 'a'` inside a
//! CASE that `x` is text at the `=`. What has to be narrowed is the columns the
//! value follows (`expression::narrowing`); the operator is offered only where the
//! algebra can still hold them to the class, and its selector applies it.

use crate::context::Context;
use crate::grammar::selectors::select;
use crate::graph::Selector;
use crate::model::Kinds;
use crate::query::expression::Column;

/// Narrow `columns` to `kinds`; nothing to do where a value's shape already fixes it.
pub fn narrower(columns: &[Column], kinds: Kinds) -> Selector {
    if columns.is_empty() {
        return None;
    }
    let cols = columns.to_vec();
    select(move |ctx, _matched| ctx.query_mut().narrow(&cols, kinds.clone()))
}

/// Whether the current selection can narrow `columns` to `kinds`.
pub fn can_narrow(ctx: &Context, columns: Option<&[Column]>, kinds: Kinds) -> bool {
    match columns {
        None => false,
        Some(cols) => cols.is_empty() || ctx.query().selection.can_narrow(cols, kinds),
    }
}
