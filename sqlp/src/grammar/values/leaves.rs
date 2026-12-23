//! The leaves of a value: a column, bare or qualified, and a literal.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, dot, dynamic, exp, lat, name};
use crate::grammar::selectors::select;
use crate::grammar::values::position::{Position, Then};
use crate::graph::{Selector, Thunk};
use crate::model::{literal_for, Kinds};
use crate::query::expression::{Column, Expr, Literal};
use crate::query::names::NameUse;

fn open_qualifier() -> Selector {
    select(|ctx, matched| ctx.query_mut().open_qualifier(matched))
}

fn capture() -> Selector {
    select(|ctx, matched| ctx.capture(matched))
}

fn use_column(column: String, kinds: Option<Kinds>) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().use_column(&column, kinds.clone()))
}

/// A column bare, or `<alias>.<column>`, which opens the alias first.
pub fn column_ref(position: Position, then: Then) -> Thunk {
    let position = Arc::new(position);

    let pos_for_bare = position.clone();
    let then_for_bare = then.clone();
    let bare: Thunk = dynamic(move |ctx: &Context| {
        let selection = &ctx.query().selection;
        let qualifier = selection.qualifier().to_string();
        let mut options = Vec::new();

        for col in selection.columns(pos_for_bare.kinds.clone(), None) {
            let expr = Expr::Column(Column {
                qualifier: qualifier.clone(),
                name: col.clone(),
            });
            let following = then_for_bare(expr);
            options.push(lat(
                col.clone(),
                use_column(col, pos_for_bare.kinds.clone()),
                following,
            ));
        }

        options
    });

    let after: Thunk = dot(bare.clone());

    let pos_for_fresh = position.clone();
    let after_for_fresh = after.clone();
    let fresh: Thunk = name(
        move |ctx: &Context| {
            ctx.query()
                .selection
                .reserved(NameUse::Qualifier, pos_for_fresh.kinds.clone())
        },
        open_qualifier(),
        after_for_fresh,
    );

    let pos_for_qual = position.clone();
    let after_for_qual = after;
    let qualifiers: Thunk = dynamic(move |ctx: &Context| {
        let selection = &ctx.query().selection;
        // An invented name is offered where a new alias could still supply a
        // column. Where none could, only the aliases that still can are
        // written, by name - an identifier pattern would take a new one too.
        if selection.can_open(pos_for_qual.kinds.clone()) {
            vec![fresh.clone()]
        } else {
            selection
                .useful(pos_for_qual.kinds.clone())
                .into_iter()
                .map(|alias| lat(alias, open_qualifier(), after_for_qual.clone()))
                .collect()
        }
    });

    branch(vec![qualifiers, bare])
}

/// A literal of every class the position allows.
pub fn literal(position: Position, then: Then) -> Thunk {
    let mut options = Vec::new();
    for kind in position.classes() {
        if let Some(pattern) = literal_for(kind) {
            let then = then.clone();
            let dyn_then = dynamic(move |ctx: &Context| {
                let captured = ctx.captured().to_string();
                let expr = Expr::Literal(Literal {
                    value: captured,
                    kind,
                });
                vec![then(expr)]
            });
            options.push(exp(pattern, capture(), dyn_then));
        }
    }
    branch(options)
}
