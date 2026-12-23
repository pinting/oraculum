//! Subqueries: `( SELECT ... )` wherever one may stand.
//!
//! ```text
//!     <subquery> := "(" <query> ")"
//! ```
//!
//! A subquery is a query like any other - members, set operators, ORDER BY and
//! LIMIT, subqueries of its own - so its body is the statement's own `<query>`,
//! built once and shared by every place a subquery may stand: a value of the
//! projection, the right side of a comparison, the list of an `IN`, an `EXISTS`, a
//! table of the FROM clause.
//!
//! What differs between those places is what comes after the closing bracket
//! and what the query around it does with the result, and both are handed to the
//! context when the subquery opens (`Context::begin_subquery`): the closing
//! bracket hands the result back and the grammar resumes where the caller said,
//! the way a call returns to its caller. The opening bracket is the caller's to
//! write, since `IN (` opens a list of literals just as well; where it opens
//! nothing else, `bracketed` writes it.
//!
//! Every subquery is offered only while the nesting limit leaves room for it,
//! and so is a bracket that opens nothing but one - otherwise the bracket would
//! be offered at the limit and lead nowhere.

use std::sync::OnceLock;

use crate::context::{Commit, Context};
use crate::grammar::combinators::{dynamic, exp, guard, lat, ws};
use crate::grammar::selectors::{select, step};
use crate::grammar::statement;
use crate::grammar::tokens::{LPAREN, RPAREN};
use crate::graph::{Selector, Thunk};
use crate::query::purpose::Purpose;

fn end_subquery() -> Selector {
    step(|ctx| ctx.end_subquery())
}

fn resume_thunk() -> Thunk {
    dynamic(|ctx: &Context| vec![ctx.resumed()])
}

static BODY: OnceLock<Thunk> = OnceLock::new();

/// Everything after a subquery's `SELECT`, up to its closing bracket - built once.
pub fn body() -> Thunk {
    BODY.get_or_init(|| {
        ws(statement::query(statement::closing(
            RPAREN,
            end_subquery(),
            resume_thunk(),
        )))
    })
    .clone()
}

/// `SELECT ... )` for `purpose`, resuming at `resume`; `commit` hands the result over.
pub fn subquery(purpose: Purpose, resume: Thunk, commit: Option<Commit>) -> Thunk {
    let begin = select(move |ctx, _matched| {
        ctx.begin_subquery(purpose.clone(), resume.clone(), commit.clone())
    });

    guard(
        |ctx| ctx.can_open_subquery(),
        lat("SELECT", begin, Thunk::deferred(body)),
    )
}

/// `( SELECT ... )`, where the bracket opens nothing but the subquery.
pub fn bracketed(
    purpose: Purpose,
    resume: Thunk,
    commit: Option<Commit>,
    opening: Option<&str>,
) -> Thunk {
    let opening = opening.unwrap_or(LPAREN);
    guard(
        |ctx| ctx.can_open_subquery(),
        exp(opening, None, subquery(purpose, resume, commit)),
    )
}
