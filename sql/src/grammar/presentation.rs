//! ORDER BY and LIMIT, after the body of a query.
//!
//! ```text
//!     <presentation> := [ORDER BY <key> [ASC | DESC] [, ...]*] [LIMIT <count> [OFFSET <count>]]
//!     <key>          := <output> | <operand> | <aggregate>
//! ```
//!
//! What a key may be is the presentation part's question (`query.presentation`):
//! an output name, a value of the relation or a function over one, an aggregate -
//! whichever the result allows. Each is offered only once the body is complete,
//! which is the virtual table's to say.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, comma, exp, guard, keyword, lat, ws};
use crate::grammar::operands::{aggregates, offers, operands, Leaves, OperandThen};
use crate::grammar::selectors::{select, step};
use crate::grammar::tokens::{COUNT, EXPRESSION_DEPTH};
use crate::graph::{Selector, Thunk};
use crate::query::Operand;
use crate::state::Clause;

fn select_sort(key: Operand) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().use_order_key(&key))
}

fn select_direct(direction: String) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().use_order_direction(&direction))
}

/// A comma separated list of sort keys, each with an optional direction.
pub fn order_keys(next: Thunk) -> Thunk {
    let candidates: Leaves =
        Arc::new(|ctx: &Context| ctx.query().presentation.as_ref().unwrap().candidates(None));

    let arguments: Leaves = Arc::new(|ctx: &Context| {
        ctx.query()
            .presentation
            .as_ref()
            .unwrap()
            .arguments()
            .to_vec()
    });

    let more = offers(
        candidates.clone(),
        arguments.clone(),
        None,
        EXPRESSION_DEPTH,
    );

    let next_clone = next.clone();
    let fork_guard = guard(
        move |ctx| ctx.query().presentation.as_ref().unwrap().aggregates || more(ctx),
        Thunk::deferred(move || comma(order_keys(next_clone.clone()))),
    );
    let fork = branch(vec![next, fork_guard]);
    let fork_arc = Arc::new(fork);

    let directed = branch(vec![
        (*fork_arc).clone(),
        ws(branch(vec![
            lat("ASC", select_direct("ASC".to_string()), (*fork_arc).clone()),
            lat(
                "DESC",
                select_direct("DESC".to_string()),
                (*fork_arc).clone(),
            ),
        ])),
    ]);
    let directed_arc = Arc::new(directed);

    let then: OperandThen =
        Arc::new(move |key: Operand| (select_sort(key), (*directed_arc).clone()));

    branch(vec![
        operands(candidates, arguments, None, then.clone(), EXPRESSION_DEPTH),
        guard(
            |ctx| ctx.query().presentation.as_ref().unwrap().aggregates,
            aggregates(
                Arc::new(|ctx: &Context| ctx.query().refinement.as_ref().unwrap().operands(None)),
                None,
                then,
                EXPRESSION_DEPTH,
            ),
        ),
    ])
}

/// `LIMIT <count> [OFFSET <count>]`.
pub fn limit_clause(next: Thunk) -> Thunk {
    let use_limit = select(|ctx, m| ctx.query_mut().use_limit(m));
    let use_offset = select(|ctx, m| ctx.query_mut().use_offset(m));
    let enter_limiting = step(|ctx| ctx.query_mut().enter_limiting());

    let offset = keyword("OFFSET", None, ws(exp(COUNT, use_offset, next.clone())));
    let after_limit = branch(vec![next, offset]);

    guard(
        |ctx| ctx.query().can_enter(Clause::Limiting),
        keyword(
            "LIMIT",
            enter_limiting,
            ws(exp(COUNT, use_limit, after_limit)),
        ),
    )
}

/// An optional ORDER BY, an optional LIMIT, then `next`.
pub fn presentation(next: Thunk) -> Thunk {
    let limited = branch(vec![next.clone(), limit_clause(next)]);
    let enter_ordering = step(|ctx| ctx.query_mut().enter_ordering());

    branch(vec![
        limited.clone(),
        guard(
            |ctx| ctx.query().can_order(),
            keyword(
                "ORDER",
                None,
                ws(lat("BY", enter_ordering, ws(order_keys(limited)))),
            ),
        ),
    ])
}
