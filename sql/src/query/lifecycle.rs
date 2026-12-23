//! The rules that decide whether a query may move from one clause to the next.
//!
//! The clause machine (`state::clause`) says which moves exist; these say which of
//! them the query may make, which is where the rules that span parts live:
//!
//! * the projection has to be complete before FROM - as many items as its shape
//!   asks for, each named where its frame needs names;
//! * the body has to be complete before anything after it - the FROM clause
//!   placing everything the projection demanded, and the grouping covering every
//!   item of a query that aggregates;
//! * a recursive member stays a simple select, so it never groups, sorts or
//!   limits;
//! * a scalar subquery is one row, so it never groups.
//!
//! They are pure functions of the query's parts, so the virtual table asks them
//! and nothing else has to know how the parts fit.

use crate::query::frame::Frame;
use crate::query::grouping::Grouping;
use crate::query::refinement::Refinement;
use crate::query::selection::Selection;
use crate::query::sources::Sources;
use crate::state::{Clause, Machine, BODY, PRESENTATION};

/// Whether a clause is disallowed in a recursive member query.
pub fn not_simple(clause: Clause) -> bool {
    matches!(
        clause,
        Clause::Grouping | Clause::Having | Clause::Ordering | Clause::Limiting
    )
}

/// Whether the result is complete: FROM supplies everything, grouping covers it.
pub fn body_is_complete(
    selection: &Selection,
    sources: Option<&Sources>,
    refinement: Option<&Refinement>,
) -> bool {
    let sources = match sources {
        Some(s) => s,
        None => return false,
    };
    if sources.nodes().is_empty() || !sources.is_satisfied(selection) {
        return false;
    }

    let projection = &selection.projection;
    if refinement.is_none() {
        return !projection.has_aggregates()
            || projection
                .items
                .iter()
                .all(|item| Grouping::new().covers(&item.expr, &|_| String::new()));
    }

    refinement.unwrap().covers(projection)
}

/// Whether a query standing at `machine` may move to `clause`.
pub fn may_enter(
    clause: Clause,
    machine: &Machine<Clause>,
    frame: &Frame,
    selection: &Selection,
    sources: Option<&Sources>,
    refinement: Option<&Refinement>,
) -> bool {
    if machine.is_at(clause) {
        return true;
    }
    if !machine.can_advance(clause) {
        return false;
    }
    if frame.recursive && not_simple(clause) {
        return false;
    }
    if clause == Clause::Grouping && selection.contract.single_row {
        return false;
    }
    if clause == Clause::Source {
        return selection.is_complete();
    }
    if PRESENTATION.contains(&clause) && BODY.contains(&machine.state) {
        return body_is_complete(selection, sources, refinement);
    }
    true
}
