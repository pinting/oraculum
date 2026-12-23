//! The projection: `[DISTINCT] <item> [, <item>]*`.
//!
//! ```text
//!     <item> := <value> [AS <name>]
//! ```
//!
//! A value is whatever `values.rs` writes, and its columns are demanded as
//! they are taken. The item itself is committed on the separator after it - the
//! comma, or the whitespace before `AS` or `FROM` - rather than on its own last
//! token, because a value does not know it is finished when its last token is
//! written: `id` may still become `id + 1`. The separator is the first token that
//! says it is, and both readings stay alive as two heads until then.
//!
//! What may follow an item is read off the selection before the item is
//! committed: a shaped projection offers the comma only while it is short of its
//! arity and `FROM` only once it has it, and a named one offers `FROM` and the
//! comma only after an `AS` where the item has no name of its own, or one another
//! item already goes by.

use std::sync::{Arc, Mutex};

use rustc_hash::FxHashMap;

use crate::context::Context;
use crate::grammar::combinators::{branch, comma, dynamic, exp, guard, lat, name, ws};
use crate::grammar::selectors::{select, step};
use crate::grammar::tokens::{COMMA, EXPRESSION_DEPTH, WHITESPACE};
use crate::grammar::values::position::{Need, Position};
use crate::grammar::values::values;
use crate::graph::{Selector, Thunk};
use crate::query::expression::Expr;
use crate::query::names::NameUse;
use crate::query::projection::Item;
use crate::query::selection::Selection;

fn name_item() -> Selector {
    select(|ctx, matched| ctx.query_mut().name_item(matched))
}

fn use_distinct() -> Selector {
    step(|ctx| ctx.query_mut().use_distinct())
}

/// Where the next item is written: of the class a shape may fix.
///
/// The item of a scalar subquery has to aggregate, which is what keeps it to
/// the one row a value is.
pub fn item_position(selection: &Selection) -> Position {
    let allowed = selection.allows_aggregates();
    let need = if selection.contract.single_row {
        Need::Aggregate
    } else {
        Need::Row
    };
    Position::new(
        selection.item_kinds(),
        EXPRESSION_DEPTH,
        allowed,
        allowed && need == Need::Row,
        need,
    )
}

/// A comma separated item list, then `next` - which starts at `FROM`.
pub fn items(next: Thunk) -> Thunk {
    let values_cache: Arc<Mutex<FxHashMap<Position, Thunk>>> =
        Arc::new(Mutex::new(FxHashMap::default()));

    let next_arc = Arc::new(next);

    let end = {
        let next_for_end = next_arc.clone();

        Arc::new(move |expr: Expr, loop_thunk: Thunk| -> Thunk {
            let expr_arc = Arc::new(expr);
            let next = next_for_end.clone();

            dynamic(move |ctx: &Context| {
                let expr = (*expr_arc).clone();
                let commit = select({
                    let expr = expr.clone();
                    move |ctx, _matched| ctx.query_mut().add_item(expr.clone())
                });

                let selection = &ctx.query().selection;
                if !selection.admits(&expr) {
                    return Vec::new();
                }

                let unnamed = !selection.needs_name(&expr);
                let more = selection.can_follow();

                let last = selection.can_end(Item::new(expr).output());
                let last_named = selection.can_end(None);

                let mut following = Vec::new();
                if more {
                    following.push(comma(loop_thunk.clone()));
                }
                if last_named {
                    following.push(ws((*next).clone()));
                }

                let named_thunk = branch(following);

                let mut after = vec![lat(
                    "AS",
                    None,
                    ws(name(
                        |ctx: &Context| ctx.query().selection.reserved(NameUse::Output, None),
                        name_item(),
                        named_thunk,
                    )),
                )];

                let mut options = Vec::new();
                if unnamed && more {
                    options.push(exp(COMMA, commit.clone(), loop_thunk.clone()));
                }
                if unnamed && last {
                    after.push((*next).clone());
                }

                options.push(exp(WHITESPACE, commit, branch(after)));
                options
            })
        })
    };

    let loop_ref: Arc<Mutex<Option<Thunk>>> = Arc::new(Mutex::new(None));

    let loop_thunk = {
        let loop_ref_clone = loop_ref.clone();
        let end_clone = end.clone();
        let cache_clone = values_cache.clone();

        dynamic(move |ctx: &Context| {
            let pos = item_position(&ctx.query().selection);
            let mut guard = cache_clone.lock().unwrap();

            if let Some(t) = guard.get(&pos) {
                return vec![t.clone()];
            }

            let end_fn = end_clone.clone();
            let loop_self = loop_ref_clone.lock().unwrap().clone().unwrap();

            let after_val = Arc::new(move |expr: Expr| end_fn(expr, loop_self.clone()));
            let t = values::value(pos.clone(), after_val);
            guard.insert(pos, t.clone());
            vec![t]
        })
    };

    *loop_ref.lock().unwrap() = Some(loop_thunk.clone());
    loop_thunk
}

/// The items, `DISTINCT` first where the query may deduplicate.
pub fn projection(next: Thunk) -> Thunk {
    let listed = items(next);
    let listed_clone = listed.clone();

    branch(vec![
        listed,
        guard(
            |ctx| !ctx.query().selection.is_simple(),
            lat("DISTINCT", use_distinct(), ws(listed_clone)),
        ),
    ])
}
