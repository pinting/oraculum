//! The FROM clause, which is resolved by walking the foreign key graph.
//!
//! ```text
//!     <entry> := <table> [AS <alias>] [<join>]* | ( <subquery> ) AS <alias>
//!     <join>  := <join type> <table> [AS <alias>] ON <column> = <column>
//! ```
//!
//! Two loops shape it: the outer one over entries is `from_entry` plus `finish`,
//! the inner one over joins is `joins`.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{comma, dynamic, keyword, lat, name, ws};
use crate::grammar::selectors::select;
use crate::grammar::subquery::bracketed;
use crate::graph::{Selector, Thunk};
use crate::model::unqualify;
use crate::query::names::NameUse;
use crate::query::purpose::{Derivation, Purpose};
use crate::resolution::{JoinType, Neighbor};

fn select_table(node: String) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().use_table(&node))
}

fn select_join(neighbor: Neighbor, join_type: JoinType) -> Selector {
    select(move |ctx, _matched| ctx.query_mut().join_table(&neighbor, join_type))
}

/// Emit a node as `table` or `table AS alias`, selecting on the last token.
pub fn node_name(node: &str, selector: Selector, next: Thunk) -> Thunk {
    let (table, alias) = unqualify(node);
    if alias.is_empty() {
        return lat(table, selector, next);
    }

    let tail = lat(alias, selector, next);
    let tail = ws(tail);
    let tail = lat("AS", None, tail);
    let tail = ws(tail);

    lat(table, None, tail)
}

/// Place the subquery that just closed as a derived table, called `alias` or what was matched.
fn use_derived(alias: Option<String>) -> Selector {
    select(move |ctx, matched| {
        let name = alias.as_deref().unwrap_or(matched);
        let table = ctx.finished().export();
        ctx.query_mut().use_derived(name, table)
    })
}

/// `(<subquery>) AS <alias>`: for an alias the projection read off, or a new one.
pub fn derived(alias: Option<String>, next: Thunk) -> Thunk {
    let named = match &alias {
        None => name(
            |ctx: &Context| ctx.query().selection.reserved(NameUse::Qualifier, None),
            use_derived(None),
            next,
        ),
        Some(a) => lat(a.clone(), use_derived(Some(a.clone())), next),
    };

    let resume = keyword("AS", None, ws(named));
    bracketed(
        Purpose::Derivation(Derivation::new(alias, Vec::new(), Default::default())),
        resume,
        None,
        None,
    )
}

/// One FROM entry: a table the query may open with, or a derived table, then any joins off it.
pub fn from_entry(next: Thunk) -> Thunk {
    let next = Arc::new(next);
    dynamic(move |ctx: &Context| {
        let n = next.clone();
        let after = Thunk::deferred(move || joins((*n).clone()));

        let sources = ctx.query().sources.as_ref().unwrap();
        let selection = &ctx.query().selection;
        let mut options = Vec::new();

        for node in sources.entries(selection) {
            options.push(node_name(&node, select_table(node.clone()), after.clone()));
        }

        for alias in sources.derivable(selection) {
            options.push(derived(Some(alias), after.clone()));
        }

        if sources.may_derive_freely(selection) {
            options.push(derived(None, after));
        }

        options
    })
}

/// `<join type> <table> [AS <alias>] ON <column> = <column>`.
///
/// The selector sits on the last token, so the join is only committed once the
/// whole clause has been written.
pub fn join_clause(neighbor: Neighbor, join_type: JoinType, next: Thunk) -> Thunk {
    let select = select_join(neighbor.clone(), join_type);
    let tail = lat(neighbor.dst_field.clone(), select, next);
    let tail = ws(tail);
    let tail = lat("=", None, tail);
    let tail = ws(tail);
    let tail = lat(neighbor.src_field.clone(), None, tail);
    let tail = ws(tail);
    let tail = lat("ON", None, tail);
    let tail = ws(tail);
    let tail = node_name(&neighbor.table, None, tail);
    let tail = ws(tail);

    lat(join_type.to_string(), None, tail)
}

/// Zero or more JOINs off the current entry, then finish it.
pub fn joins(next: Thunk) -> Thunk {
    let next = Arc::new(next);
    dynamic(move |ctx: &Context| {
        let n = next.clone();
        let mut options = vec![finish((*n).clone())];

        let sources = ctx.query().sources.as_ref().unwrap();
        let selection = &ctx.query().selection;

        for neighbor in sources.neighbors(selection) {
            for &join_type in sources.join_types() {
                let n2 = next.clone();
                options.push(ws(join_clause(
                    neighbor.clone(),
                    join_type,
                    Thunk::deferred(move || joins((*n2).clone())),
                )));
            }
        }

        options
    })
}

/// End the entry: continue the statement, or start another FROM entry.
pub fn finish(next: Thunk) -> Thunk {
    let next = Arc::new(next);
    dynamic(move |ctx: &Context| {
        let sources = ctx.query().sources.as_ref().unwrap();
        let selection = &ctx.query().selection;

        if sources.is_satisfied(selection) {
            vec![(*next).clone()]
        } else {
            let n = next.clone();
            vec![comma(from_entry((*n).clone()))]
        }
    })
}

/// The entire FROM clause.
pub fn from_clause(next: Thunk) -> Thunk {
    from_entry(next)
}
