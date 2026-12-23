//! CASE: `CASE WHEN <predicate> THEN <value> ... [ELSE <value>] END`.
//!
//! Every branch's value has to be of one class, so a CASE is offered once per
//! class with a literal, the class fixed from its first token on. A predicate
//! compares two values of one class, the left one narrowed to it at the
//! operator, or tests the left one for NULL.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, dynamic, keyword, lat, ws};
use crate::grammar::values::narrow::{can_narrow, narrower};
use crate::grammar::values::position::{Position, Then};
use crate::grammar::values::values;
use crate::graph::Thunk;
use crate::model::{comparisons, Arity, Kinds, TypeClass, LITERAL_CLASSES, NULLITY};
use crate::query::expression::{narrowing, Expr, PredicateExpr};

/// Continuation taking a predicate expression.
pub type PredicateThen = Arc<dyn Fn(PredicateExpr) -> Thunk + Send + Sync>;

/// `<value> IS [NOT] NULL`, or `<value> <operator> <value>` within one class.
pub fn predicate(position: Position, then: PredicateThen) -> Thunk {
    let pos_arc = Arc::new(position.clone());
    let then = then.clone();

    let comparison = {
        let pos_arc = pos_arc.clone();
        move |left: Expr| {
            let left_arc = Arc::new(left);
            let pos_clone = pos_arc.clone();
            let then_clone = then.clone();

            let build = move |ctx: &Context| {
                let mut options = Vec::new();
                for &operator in &NULLITY {
                    let left_box = Box::new((*left_arc).clone());
                    options.push(lat(
                        operator.to_string(),
                        None,
                        then_clone(PredicateExpr {
                            left: left_box,
                            operator,
                            right: None,
                        }),
                    ));
                }

                for &kind in &LITERAL_CLASSES {
                    let kinds = Kinds::from([kind]);
                    let columns = narrowing(&left_arc, kinds.clone());

                    if !can_narrow(ctx, columns.as_deref(), kinds.clone()) {
                        continue;
                    }

                    let columns = columns.unwrap();
                    let mut right = (*pos_clone).clone();
                    right.kinds = Some(kinds.clone());

                    for &operator in comparisons(kind) {
                        if operator.arity() != Arity::Binary {
                            continue;
                        }

                        let then_for_right = then_clone.clone();
                        let left_for_right = left_arc.clone();

                        let after_val = Arc::new(move |expr: Expr| {
                            then_for_right(PredicateExpr {
                                left: Box::new((*left_for_right).clone()),
                                operator,
                                right: Some(Box::new(expr)),
                            })
                        });

                        options.push(lat(
                            operator.to_string(),
                            narrower(&columns, kinds.clone()),
                            ws(values::value(right.clone(), after_val)),
                        ));
                    }
                }

                options
            };

            ws(dynamic(build))
        }
    };

    values::value(position, Arc::new(comparison))
}

/// `CASE WHEN ... THEN ... [ELSE ...] END`, once per class its values may have.
pub fn case(position: Position, then: Then) -> Thunk {
    let mut options = Vec::new();

    for kind in position.classes() {
        let result_pos = position.within(Some(Kinds::from([kind])), None);
        let cond_pos = position.within(None, None);
        let then_for_kind = then.clone();

        let of_fn = move || {
            let res_pos_arc = Arc::new(result_pos.clone());
            let cond_pos_arc = Arc::new(cond_pos.clone());
            let then_arc = then_for_kind.clone();

            fn when_step(
                branches: Vec<(PredicateExpr, Expr)>,
                res_pos: Arc<Position>,
                cond_pos: Arc<Position>,
                then: Then,
                kind: TypeClass,
            ) -> Thunk {
                let branches_arc = Arc::new(branches);
                let res_pos_for_ans = res_pos.clone();
                let cond_pos_for_ans = cond_pos.clone();
                let then_for_ans = then.clone();
                let branches_for_ans = branches_arc.clone();

                let answered = Arc::new(move |test: PredicateExpr| {
                    let test_arc = Arc::new(test);
                    let res_pos_clone = res_pos_for_ans.clone();
                    let cond_pos_clone = cond_pos_for_ans.clone();
                    let then_clone = then_for_ans.clone();
                    let branches_clone = branches_for_ans.clone();

                    let after_expr = Arc::new(move |expr: Expr| {
                        let mut next_branches = (*branches_clone).clone();
                        next_branches.push(((*test_arc).clone(), expr));
                        rest_step(
                            next_branches,
                            res_pos_clone.clone(),
                            cond_pos_clone.clone(),
                            then_clone.clone(),
                            kind,
                        )
                    });

                    keyword(
                        "THEN",
                        None,
                        ws(values::value((*res_pos_for_ans).clone(), after_expr)),
                    )
                });

                keyword("WHEN", None, ws(predicate((*cond_pos).clone(), answered)))
            }

            fn rest_step(
                branches: Vec<(PredicateExpr, Expr)>,
                res_pos: Arc<Position>,
                cond_pos: Arc<Position>,
                then: Then,
                kind: TypeClass,
            ) -> Thunk {
                let branches_arc = Arc::new(branches);

                let when_branches = branches_arc.clone();
                let when_res = res_pos.clone();
                let when_cond = cond_pos.clone();
                let when_then = then.clone();
                let when_opt = Thunk::deferred(move || {
                    when_step(
                        (*when_branches).clone(),
                        when_res.clone(),
                        when_cond.clone(),
                        when_then.clone(),
                        kind,
                    )
                });

                let else_branches = branches_arc.clone();
                let else_then = then.clone();
                let after_else = Arc::new(move |expr: Expr| {
                    let final_branches = (*else_branches).clone();
                    let final_then = else_then.clone();
                    keyword(
                        "END",
                        None,
                        final_then(Expr::Case {
                            of: kind,
                            branches: final_branches,
                            otherwise: Some(Box::new(expr)),
                        }),
                    )
                });
                let else_opt = keyword(
                    "ELSE",
                    None,
                    ws(values::value((*res_pos).clone(), after_else)),
                );

                let end_opt = keyword(
                    "END",
                    None,
                    then(Expr::Case {
                        of: kind,
                        branches: (*branches_arc).clone(),
                        otherwise: None,
                    }),
                );

                branch(vec![when_opt, else_opt, end_opt])
            }

            lat(
                "CASE",
                None,
                Thunk::deferred({
                    let res_pos_arc = res_pos_arc.clone();
                    let cond_pos_arc = cond_pos_arc.clone();
                    let then_arc = then_arc.clone();
                    move || {
                        when_step(
                            Vec::new(),
                            res_pos_arc.clone(),
                            cond_pos_arc.clone(),
                            then_arc.clone(),
                            kind,
                        )
                    }
                }),
            )
        };

        options.push(of_fn());
    }

    branch(options)
}
