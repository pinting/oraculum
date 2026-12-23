//! Windows: `OVER ([PARTITION BY ...] [ORDER BY ...])`.
//!
//! A window's keys are plain columns of the row - nothing nested, nothing
//! aggregated - and a ranking function demands the ORDER BY, which ranking means
//! nothing without.

use std::sync::Arc;

use crate::grammar::combinators::{branch, comma, exp, keyword, lat, ws};
use crate::grammar::tokens::{RPAREN, SPACED_LPAREN};
use crate::grammar::values::leaves::column_ref;
use crate::grammar::values::position::{Need, Position};
use crate::graph::Thunk;
use crate::query::expression::Expr;
use crate::query::presentation::Direction;

/// Continuation taking partition keys and ordered keys with direction.
pub type WindowThen = Arc<dyn Fn(Vec<Expr>, Vec<(Expr, Direction)>) -> Thunk + Send + Sync>;
/// Continuation taking partition keys to construct ordering.
pub type WindowOrderingFn = Arc<dyn Fn(Vec<Expr>) -> Thunk + Send + Sync>;

/// What a window's keys are: columns, of any class, and nothing nested.
fn key_pos() -> Position {
    Position::new(None, 0, false, false, Need::Row)
}

/// ` OVER ([PARTITION BY ...] [ORDER BY ...])`; `ordered` demands the ORDER BY.
pub fn over(ordered: bool, then: WindowThen) -> Thunk {
    let then_closing = then.clone();
    let closing = move |partition: Vec<Expr>, order: Vec<(Expr, Direction)>| {
        let then = then_closing.clone();
        exp(RPAREN, None, then(partition, order))
    };

    let closing_arc: WindowThen = Arc::new(closing);

    let closing_for_ord = closing_arc.clone();
    let ordering = move |partition: Vec<Expr>| {
        let closing = closing_for_ord.clone();
        let partition = Arc::new(partition);

        fn keys_step(
            written: Vec<(Expr, Direction)>,
            partition: Arc<Vec<Expr>>,
            closing: WindowThen,
        ) -> Thunk {
            let written_arc = Arc::new(written);
            let part_for_col = partition.clone();
            let closing_for_col = closing.clone();
            let written_for_col = written_arc.clone();

            let after = move |column: Expr| {
                let part = part_for_col.clone();
                let closing = closing_for_col.clone();
                let written = written_for_col.clone();

                let directed = move |key: (Expr, Direction)| {
                    let mut done = (*written).clone();
                    done.push(key);
                    let done_arc = Arc::new(done.clone());
                    let part_clone = part.clone();
                    let closing_clone = closing.clone();

                    branch(vec![
                        closing((*part).clone(), done),
                        comma(Thunk::deferred(move || {
                            keys_step(
                                (*done_arc).clone(),
                                part_clone.clone(),
                                closing_clone.clone(),
                            )
                        })),
                    ])
                };

                let directed_arc = Arc::new(directed);
                let dir1 = directed_arc.clone();
                let dir2 = directed_arc.clone();
                let dir3 = directed_arc.clone();
                let col1 = column.clone();
                let col2 = column.clone();

                branch(vec![
                    dir1((column, String::new())),
                    ws(branch(vec![
                        lat("ASC", None, dir2((col1, "ASC".to_string()))),
                        lat("DESC", None, dir3((col2, "DESC".to_string()))),
                    ])),
                ])
            };

            column_ref(key_pos(), Arc::new(after))
        }

        let p = partition.clone();
        let c = closing.clone();
        lat(
            "ORDER",
            None,
            ws(lat("BY", None, ws(keys_step(Vec::new(), p, c)))),
        )
    };

    let ordering_arc = Arc::new(ordering);

    let ordering_for_part = ordering_arc.clone();
    let closing_for_part = closing_arc.clone();
    let partitioning = move || {
        let ordering = ordering_for_part.clone();
        let closing = closing_for_part.clone();

        fn keys_part(
            written: Vec<Expr>,
            ordering: WindowOrderingFn,
            closing: WindowThen,
            ordered: bool,
        ) -> Thunk {
            let written_arc = Arc::new(written);
            let ord_clone = ordering.clone();
            let cls_clone = closing.clone();

            let after = move |column: Expr| {
                let mut done = (*written_arc).clone();
                done.push(column);
                let done_arc = Arc::new(done.clone());

                let mut options = vec![ws(Thunk::deferred({
                    let done = done.clone();
                    let ord = ord_clone.clone();
                    move || ord(done.clone())
                }))];

                if !ordered {
                    options.push(cls_clone(done.clone(), Vec::new()));
                }

                let ord2 = ord_clone.clone();
                let cls2 = cls_clone.clone();
                options.push(comma(Thunk::deferred(move || {
                    keys_part((*done_arc).clone(), ord2.clone(), cls2.clone(), ordered)
                })));

                branch(options)
            };

            column_ref(key_pos(), Arc::new(after))
        }

        let ord = ordering.clone();
        let cls = closing.clone();
        lat(
            "PARTITION",
            None,
            ws(lat(
                "BY",
                None,
                ws(keys_part(Vec::new(), ord, cls, ordered)),
            )),
        )
    };

    let part_thunk = Thunk::deferred(partitioning);
    let ord_for_spec = ordering_arc.clone();
    let ord_thunk = Thunk::deferred(move || ord_for_spec(Vec::new()));

    let mut spec = vec![part_thunk, ord_thunk];
    if !ordered {
        spec.push(closing_arc(Vec::new(), Vec::new()));
    }

    keyword("OVER", None, exp(SPACED_LPAREN, None, branch(spec)))
}
