//! The WHERE clause: conditions over the relation the FROM clause produced.
//!
//! Its keyword closes the FROM clause, and every operand afterwards is a value
//! of that one relation - a column, written the way SQL's ambiguity rule allows,
//! or a scalar function over columns - or, in a subquery, a column of a query
//! around it, qualified.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, keyword, ws};
use crate::grammar::conditions::{comparable, filters, Continuation, Domain, Right};
use crate::grammar::operands::{operands, Leaves, OperandThen};
use crate::grammar::selectors::step;
use crate::grammar::tokens::{EXPRESSION_DEPTH, NESTING_LIMIT};
use crate::graph::Thunk;
use crate::model::TypeClass;
use crate::query::Operand;

/// Build the `Domain` for WHERE conditions over the current relation.
pub fn where_domain() -> Domain {
    let right: Right =
        Arc::new(|ctx: &Context, kind: TypeClass| ctx.query().condition_operands(Some(kind)));

    let right_for_left = right.clone();
    let left = Arc::new(move |then: Continuation| {
        let columns: Leaves = Arc::new(|ctx: &Context| ctx.query().condition_operands(None));

        let comp = comparable(right_for_left.clone(), columns.clone());
        let then_clone = then.clone();
        let continued: OperandThen = Arc::new(move |operand: Operand| (None, then_clone(operand)));

        operands(comp, columns, None, continued, EXPRESSION_DEPTH)
    });

    Domain {
        left,
        right,
        record: Arc::new(|ctx: &mut Context, text: &str| ctx.query_mut().use_filter(text)),
    }
}

/// An optional `WHERE <filters>` between the FROM clause and what follows.
pub fn where_clause(next: Thunk) -> Thunk {
    let enter_filter = step(|ctx| ctx.query_mut().enter_filter());
    branch(vec![
        next.clone(),
        keyword(
            "WHERE",
            enter_filter,
            ws(filters(where_domain(), next, NESTING_LIMIT)),
        ),
    ])
}
