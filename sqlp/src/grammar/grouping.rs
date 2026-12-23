//! GROUP BY and HAVING.
//!
//! ```text
//!     <grouping> := GROUP BY <key> [, <key>]* [HAVING <filters>]
//!     <key>      := <column> | FN "(" <key> ")"
//! ```
//!
//! A key is a value of the closed relation: a column, grouped once however it is
//! spelled, or a scalar function over columns, which is a key of its own -
//! `GROUP BY LOWER(email)` groups the lower cased addresses, and covers the item
//! `LOWER(email)` but not `email`.
//!
//! HAVING is the condition grammar of `conditions.rs` over a different domain: on
//! the left a grouped value, a function over grouped values or an aggregate over
//! any column, on the right a literal or a grouped value of the same class.
//!
//! Whether the query may end after its keys is the virtual table's question, and
//! it is asked where the query ends, not here.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, comma, guard, keyword, lat, ws};
use crate::grammar::conditions::{comparable, filters, Continuation, Domain, Right};
use crate::grammar::operands::{aggregates, offers, operands, Leaves, OperandThen};
use crate::grammar::selectors::{select, step};
use crate::grammar::tokens::{EXPRESSION_DEPTH, NESTING_LIMIT};
use crate::graph::{Selector, Thunk};
use crate::model::TypeClass;
use crate::query::Operand;
use crate::state::Clause;

fn select_key(key: Operand) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().use_group_key(&key))
}

/// A comma separated list of keys, no column grouped twice.
pub fn keys(next: Thunk) -> Thunk {
    let candidates: Leaves =
        Arc::new(|ctx: &Context| ctx.query().refinement.as_ref().unwrap().group_candidates());

    let arguments: Leaves =
        Arc::new(|ctx: &Context| ctx.query().refinement.as_ref().unwrap().operands(None));

    let next_clone = next.clone();
    let offers_pred = offers(
        candidates.clone(),
        arguments.clone(),
        None,
        EXPRESSION_DEPTH,
    );
    let fork_guard = guard(
        move |ctx| offers_pred(ctx),
        Thunk::deferred(move || comma(keys(next_clone.clone()))),
    );
    let fork = branch(vec![next, fork_guard]);
    let fork_arc = Arc::new(fork);

    let then: OperandThen = Arc::new(move |key: Operand| (select_key(key), (*fork_arc).clone()));

    operands(candidates, arguments, None, then, EXPRESSION_DEPTH)
}

/// Build the `Domain` for HAVING condition comparisons.
pub fn having_domain() -> Domain {
    let right: Right = Arc::new(|ctx: &Context, kind: TypeClass| {
        let mut res = ctx.query().refinement.as_ref().unwrap().grouped(Some(kind));
        res.extend(ctx.query().correlated(Some(kind)));
        res
    });

    let right_for_left = right.clone();
    let left = Arc::new(move |then: Continuation| {
        let right_clone = right_for_left.clone();
        let grouped: Leaves = Arc::new(|ctx: &Context| {
            let mut res = ctx.query().refinement.as_ref().unwrap().grouped(None);
            res.extend(ctx.query().correlated(None));
            res
        });

        let then_clone1 = then.clone();
        let continued1: OperandThen = Arc::new(move |op: Operand| (None, then_clone1(op)));

        let then_clone2 = then.clone();
        let continued2: OperandThen = Arc::new(move |op: Operand| (None, then_clone2(op)));

        let args: Leaves =
            Arc::new(|ctx: &Context| ctx.query().refinement.as_ref().unwrap().operands(None));

        branch(vec![
            operands(
                comparable(right_clone, grouped.clone()),
                grouped,
                None,
                continued1,
                EXPRESSION_DEPTH,
            ),
            aggregates(args, None, continued2, EXPRESSION_DEPTH),
        ])
    });

    Domain {
        left,
        right,
        record: Arc::new(|ctx: &mut Context, text: &str| ctx.query_mut().use_filter(text)),
    }
}

/// An optional `HAVING <filters>` clause after GROUP BY keys.
pub fn having_clause(next: Thunk) -> Thunk {
    let enter_having = step(|ctx| ctx.query_mut().enter_having());
    guard(
        |ctx| ctx.query().can_enter(Clause::Having),
        keyword(
            "HAVING",
            enter_having,
            ws(filters(having_domain(), next, NESTING_LIMIT)),
        ),
    )
}

/// An optional `GROUP BY <keys> [HAVING <filters>]` before `next`.
pub fn grouping_clause(next: Thunk) -> Thunk {
    let next_grouped = branch(vec![next.clone(), having_clause(next.clone())]);
    let grouped = keys(next_grouped);
    let enter_grouping = step(|ctx| ctx.query_mut().enter_grouping());

    branch(vec![
        next,
        guard(
            |ctx| ctx.query().can_enter(Clause::Grouping),
            keyword("GROUP", None, ws(lat("BY", enter_grouping, ws(grouped)))),
        ),
    ])
}
