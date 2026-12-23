//! Calls: scalar functions, casts, aggregates, and ranking functions.
//!
//! Each emitter answers with `None` where the position does not allow what the
//! function produces, which is how `LOWER(` is never offered where a number is
//! wanted. Arguments are values themselves, so this module and `values.rs` call
//! each other; it reads `value` through the module, once both are loaded.

use std::sync::Arc;

use crate::grammar::combinators::{branch, comma, exp, keyword, lat, ws};
use crate::grammar::tokens::{EMPTY_ARGUMENTS, LPAREN, RPAREN};
use crate::grammar::values::position::{meet, Need, Position, Then};
use crate::grammar::values::values;
use crate::grammar::values::windows::over;
use crate::graph::Thunk;
use crate::model::{Function, Kinds};
use crate::query::expression::{CallExpr, Expr, WindowExpr};

/// `<value> [, <value>]* )`, one per position, then `then` of the call.
pub fn arguments(
    function: Function,
    positions: Vec<Position>,
    then: Then,
    distinct: bool,
) -> Thunk {
    let positions = Arc::new(positions);

    fn at(
        index: usize,
        written: Vec<Expr>,
        function: Function,
        positions: Arc<Vec<Position>>,
        then: Then,
        distinct: bool,
    ) -> Thunk {
        let written_arc = Arc::new(written);
        let pos_clone = positions.clone();
        let then_clone = then.clone();
        let func_clone = function.clone();

        let after = Arc::new(move |expr: Expr| {
            let mut done = (*written_arc).clone();
            done.push(expr);

            if index + 1 < pos_clone.len() {
                let done_clone = done.clone();
                let f_clone = func_clone.clone();
                let p_clone = pos_clone.clone();
                let t_clone = then_clone.clone();
                comma(Thunk::deferred(move || {
                    at(
                        index + 1,
                        done_clone.clone(),
                        f_clone.clone(),
                        p_clone.clone(),
                        t_clone.clone(),
                        distinct,
                    )
                }))
            } else {
                exp(
                    RPAREN,
                    None,
                    then_clone(Expr::Call(CallExpr {
                        function: func_clone.clone(),
                        arguments: done,
                        distinct,
                    })),
                )
            }
        });

        values::value(positions[index].clone(), after)
    }

    at(0, Vec::new(), function, positions, then, distinct)
}

/// `FN(...)` where the position allows what it produces, else `None`.
pub fn scalar(function: &Function, position: &Position, then: &Then) -> Option<Thunk> {
    if function.target.is_some() {
        return cast(function, position, then);
    }

    let make_call = |positions: Vec<Position>| -> Option<Thunk> {
        if !positions[0].is_open() {
            return None;
        }
        let func = function.clone();
        let then = then.clone();
        Some(lat(
            function.name,
            None,
            exp(
                LPAREN,
                None,
                Thunk::deferred(move || {
                    arguments(func.clone(), positions.clone(), then.clone(), false)
                }),
            ),
        ))
    };

    let build_positions = |first: Option<Kinds>, rest: &[Option<Kinds>]| -> Vec<Position> {
        let mut list = vec![position.carrying(first)];
        for k in rest {
            list.push(position.within(k.clone(), None));
        }
        list
    };

    if function.uniform {
        let mut calls = Vec::new();
        for kind in position.classes() {
            let kinds = Some(Kinds::from([kind]));
            let rest: Vec<Option<Kinds>> = (1..function.parameters.len())
                .map(|_| kinds.clone())
                .collect();
            if let Some(t) = make_call(build_positions(kinds.clone(), &rest)) {
                calls.push(t);
            }
        }
        return if calls.is_empty() {
            None
        } else {
            Some(branch(calls))
        };
    }

    if let Some(kind) = function.kind() {
        if !position.allows(kind) {
            return None;
        }
        let rest: Vec<Option<Kinds>> = function.parameters.iter().skip(1).cloned().collect();
        return make_call(build_positions(function.accepts(0).cloned(), &rest));
    }

    let first = meet(function.accepts(0).cloned(), position.kinds.clone());
    if let Some(ref f) = first {
        if f.is_empty() {
            return None;
        }
    }
    let rest: Vec<Option<Kinds>> = function.parameters.iter().skip(1).cloned().collect();
    make_call(build_positions(first, &rest))
}

/// `CAST(<value> AS <target>)`.
pub fn cast(function: &Function, position: &Position, then: &Then) -> Option<Thunk> {
    let target = function.target.as_ref()?;
    let kind = function.kind()?;

    if !position.allows(kind) {
        return None;
    }

    let argument = position.carrying(function.accepts(0).cloned());
    if !argument.is_open() {
        return None;
    }

    let func = function.clone();
    let target = *target;
    let then = then.clone();

    let after = Arc::new(move |expr: Expr| {
        let func_call = func.clone();
        let then_call = then.clone();
        keyword(
            "AS",
            None,
            ws(lat(
                target,
                None,
                exp(
                    RPAREN,
                    None,
                    then_call(Expr::Call(CallExpr {
                        function: func_call,
                        arguments: vec![expr],
                        distinct: false,
                    })),
                ),
            )),
        )
    });

    Some(lat(
        function.name,
        None,
        exp(
            LPAREN,
            None,
            Thunk::deferred(move || values::value(argument.clone(), after.clone())),
        ),
    ))
}

/// `AGG([DISTINCT] <value>)`, `COUNT(*)`, optionally over a window.
pub fn aggregate(function: &Function, position: &Position, then: &Then) -> Option<Thunk> {
    let accepted = if let Some(kind) = function.kind() {
        if !position.allows(kind) {
            return None;
        }
        function.accepts(0).cloned()
    } else {
        let a = meet(function.accepts(0).cloned(), position.kinds.clone());
        if let Some(ref acc) = a {
            if acc.is_empty() {
                return None;
            }
        }
        a
    };

    // Nothing nests inside an aggregate but plain values of the row: no
    // aggregate, no window - and the row is readable again, whatever the
    // position outside it needed.
    let mut inner = position.within(accepted, Some(false));
    inner.need = Need::Row;

    let func = function.clone();
    let then = then.clone();
    let pos_windows = position.windows;

    let after = Arc::new(move |call: CallExpr| {
        if !pos_windows || call.distinct {
            return then(Expr::Call(call));
        }

        let ordered = call.function.ordered;
        let call_for_win = call.clone();
        let then_for_win = then.clone();
        let then_for_call = then.clone();

        branch(vec![
            then_for_call(Expr::Call(call)),
            over(
                ordered,
                Arc::new(move |p, o| {
                    then_for_win(Expr::Window(WindowExpr {
                        call: call_for_win.clone(),
                        partition: p,
                        order: o,
                    }))
                }),
            ),
        ])
    });

    let func_for_opt = func.clone();
    let after_for_opt = after.clone();
    let inner_for_opt = inner.clone();

    let options_fn = move || {
        let mut choices = Vec::new();

        let func1 = func_for_opt.clone();
        let after1 = after_for_opt.clone();
        let after_expr1 = Arc::new(move |expr: Expr| {
            let f = func1.clone();
            let aft = after1.clone();
            exp(
                RPAREN,
                None,
                aft(CallExpr {
                    function: f,
                    arguments: vec![expr],
                    distinct: false,
                }),
            )
        });
        choices.push(values::value(inner_for_opt.clone(), after_expr1));

        if func_for_opt.distinct {
            let func2 = func_for_opt.clone();
            let after2 = after_for_opt.clone();
            let after_expr2 = Arc::new(move |expr: Expr| {
                let f = func2.clone();
                let aft = after2.clone();
                exp(
                    RPAREN,
                    None,
                    aft(CallExpr {
                        function: f,
                        arguments: vec![expr],
                        distinct: true,
                    }),
                )
            });
            choices.push(lat(
                "DISTINCT",
                None,
                ws(values::value(inner_for_opt.clone(), after_expr2)),
            ));
        }

        if func_for_opt.star {
            let func3 = func_for_opt.clone();
            let after3 = after_for_opt.clone();
            choices.push(lat(
                "*",
                None,
                exp(
                    RPAREN,
                    None,
                    after3(CallExpr {
                        function: func3,
                        arguments: vec![Expr::Star],
                        distinct: false,
                    }),
                ),
            ));
        }

        branch(choices)
    };

    Some(lat(
        function.name,
        None,
        exp(LPAREN, None, Thunk::deferred(options_fn)),
    ))
}

/// `RANK() OVER (...)`, which only exists over a window.
pub fn ranking(function: &Function, position: &Position, then: &Then) -> Option<Thunk> {
    if !position.reads_row() {
        return None;
    }
    if let Some(kind) = function.kind() {
        if !position.allows(kind) {
            return None;
        }
    }

    let call = CallExpr {
        function: function.clone(),
        arguments: Vec::new(),
        distinct: false,
    };

    let ordered = function.ordered;
    let then = then.clone();

    Some(lat(
        function.name,
        None,
        exp(
            EMPTY_ARGUMENTS,
            None,
            Thunk::deferred(move || {
                let call = call.clone();
                let then = then.clone();
                over(
                    ordered,
                    Arc::new(move |p, o| {
                        then(Expr::Window(WindowExpr {
                            call: call.clone(),
                            partition: p,
                            order: o,
                        }))
                    }),
                )
            }),
        ),
    ))
}
