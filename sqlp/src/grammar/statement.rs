//! The statement, end to end.
//!
//! ```text
//!     <statement>  := [WITH [RECURSIVE] <definition> [, <definition>]*] <query> ;
//!     <definition> := <name> [( <name> [, <name>]* )] AS ( <query> )
//!     <query>      := <member> [<set operator> <member>]* [ORDER BY ...] [LIMIT ...]
//!     <member>     := SELECT [DISTINCT] <items> FROM <entry> [, <entry>]*
//!                     [WHERE <filters>] [GROUP BY <keys> [HAVING <filters>]]
//! ```
//!
//! A definition and the main query are the same `<query>`, ended differently: a
//! definition by its closing bracket, which pushes it onto the stack, the main
//! query by the terminator. Either is only offered where the virtual table says
//! the query may end, which is where the rules that span clauses - GROUP BY owed
//! by an aggregating projection, values it has to cover - are enforced.
//!
//! A compound is its members one after another, each ended by the set operator
//! that opens the next; ORDER BY and LIMIT come after the last, and apply to all
//! of them.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, comma, exp, guard, keyword, lat, name, ws};
use crate::grammar::filter::where_clause;
use crate::grammar::grouping::grouping_clause;
use crate::grammar::presentation::presentation;
use crate::grammar::projection::projection;
use crate::grammar::selectors::{select, step};
use crate::grammar::source::from_clause;
use crate::grammar::tokens::{LPAREN, RPAREN, TERMINATOR};
use crate::graph::{Selector, Thunk};
use crate::query::compound::{SetOperator, SET_OPERATORS};

fn begin_main() -> Selector {
    step(|ctx| ctx.begin_main())
}

fn begin_definition() -> Selector {
    select(|ctx, matched| ctx.begin_definition(matched))
}

fn name_column() -> Selector {
    select(|ctx, matched| ctx.name_column(matched))
}

fn open_definition() -> Selector {
    step(|ctx| ctx.open_definition())
}

fn end_definition() -> Selector {
    step(|ctx| ctx.end_definition())
}

fn use_recursive() -> Selector {
    step(|ctx| ctx.use_recursive())
}

fn enter_source() -> Selector {
    step(|ctx| ctx.query_mut().enter_source())
}

fn close_query() -> Selector {
    step(|ctx| ctx.query_mut().close())
}

fn combine(operator: SetOperator) -> Selector {
    step(move |ctx| ctx.combine(operator))
}

/// The token that ends a query, offered only once the query may end.
pub fn closing(pattern: impl Into<String>, selector: Selector, next: Thunk) -> Thunk {
    guard(|ctx| ctx.query().can_close(), exp(pattern, selector, next))
}

/// One member, from its items up to the end of its body, then `after`.
pub fn member(after: Thunk) -> Thunk {
    let tail = where_clause(grouping_clause(after));
    projection(lat("FROM", enter_source(), ws(from_clause(tail))))
}

/// Everything after the first `SELECT`: members, the presentation, and `end`.
pub fn query(end: Thunk) -> Thunk {
    let end = Arc::new(end);

    let end_for_after = end.clone();
    let member_ref: Arc<std::sync::Mutex<Option<Thunk>>> = Arc::new(std::sync::Mutex::new(None));

    let member_ref_clone = member_ref.clone();
    let after_fn = move || {
        let pres = presentation((*end_for_after).clone());
        let m_clone = member_ref_clone.clone();

        let mut combination_options = Vec::new();
        for &operator in &SET_OPERATORS {
            let m_rec = m_clone.clone();
            let following = Thunk::deferred(move || m_rec.lock().unwrap().clone().unwrap());

            combination_options.push(keyword(
                operator.as_str(),
                combine(operator),
                ws(lat("SELECT", None, ws(following))),
            ));
        }

        let combination = guard(|ctx| ctx.query().can_combine(), branch(combination_options));

        branch(vec![pres, combination])
    };

    let after_arc = Arc::new(after_fn);
    let after_thunk = Thunk::deferred({
        let after_arc = after_arc.clone();
        move || after_arc()
    });

    let mem = member(after_thunk.clone());
    *member_ref.lock().unwrap() = Some(mem.clone());

    mem
}

/// The main query starting at `SELECT`.
pub fn main_query() -> Thunk {
    let end = closing(TERMINATOR, close_query(), Thunk::terminal());
    lat("SELECT", begin_main(), ws(query(end)))
}

/// `<name> [(<columns>)] AS ( <query> )`, then another definition or `next`.
pub fn definitions(next: Thunk) -> Thunk {
    let next_arc = Arc::new(next);

    let after = branch(vec![
        {
            let n = next_arc.clone();
            Thunk::deferred(move || comma(definitions((*n).clone())))
        },
        ws((*next_arc).clone()),
    ]);

    let body = lat(
        "SELECT",
        open_definition(),
        ws(query(closing(RPAREN, end_definition(), after))),
    );

    let opening = keyword("AS", None, ws(exp(LPAREN, None, body)));
    let opening_arc = Arc::new(opening);

    fn columns_fn(opening: Arc<Thunk>) -> Thunk {
        let open_clone = opening.clone();
        let listed = branch(vec![
            exp(RPAREN, None, (*opening).clone()),
            Thunk::deferred(move || comma(columns_fn(open_clone.clone()))),
        ]);

        name(
            |ctx: &Context| ctx.get_column_reserved_names(),
            name_column(),
            listed,
        )
    }

    let open_for_branch = opening_arc.clone();
    let columns_opt = exp(
        LPAREN,
        None,
        Thunk::deferred(move || columns_fn(open_for_branch.clone())),
    );

    name(
        |ctx: &Context| ctx.get_reserved_names().clone(),
        begin_definition(),
        branch(vec![(*opening_arc).clone(), columns_opt]),
    )
}

/// Root rule of the grammar: optional CTEs (`WITH [RECURSIVE] ...`) followed by main query.
pub fn root() -> Thunk {
    let main = main_query();
    let listed = definitions(main.clone());

    branch(vec![
        main,
        lat(
            "WITH",
            None,
            ws(branch(vec![
                listed.clone(),
                lat("RECURSIVE", use_recursive(), ws(listed)),
            ])),
        ),
    ])
}
