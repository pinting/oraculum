//! A scalar subquery as a value: `(SELECT MAX(id) FROM posts)`.
//!
//! It is written where its value stands, before the FROM clause of the query
//! around it exists, so it reads nothing of that query: it is the same value for
//! every row, which grouping counts as a constant. Its class is whatever its one
//! item turns out to be, within what the position allows, and is only known once
//! it closes - so the value is built then, from the result it hands back.
//!
//! Its one item has to fold the whole query into one row, so it is only offered
//! where the position allows a class an aggregate can have.

use crate::context::Context;
use crate::grammar::combinators::dynamic;
use crate::grammar::subquery::bracketed;
use crate::grammar::values::position::{Position, Then};
use crate::graph::Thunk;
use crate::model::AGGREGATED;
use crate::query::expression::Expr;
use crate::query::purpose::{Purpose, Scalar};

/// A scalar subquery as a value at `position`, handing the result to `then`.
pub fn scalar_subquery(position: Position, then: Then) -> Option<Thunk> {
    if let Some(ref kinds) = position.kinds {
        if kinds.is_disjoint(&AGGREGATED) {
            return None;
        }
    }

    let resume = dynamic(move |ctx: &Context| {
        let field = ctx.finished().result()[0].field.clone();
        let serial = ctx.serial();
        vec![then(Expr::Subquery {
            result: field,
            serial,
        })]
    });

    Some(bracketed(
        Purpose::Scalar(Scalar {
            kinds: position.kinds.unwrap_or_else(|| AGGREGATED.clone()),
        }),
        resume,
        None,
        None,
    ))
}
