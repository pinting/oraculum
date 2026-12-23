//! Values: a term, and the arithmetic that may extend it.

use std::sync::Arc;

use crate::context::Context;
use crate::grammar::combinators::{branch, dynamic, exp};
use crate::grammar::tokens::ARITHMETIC;
use crate::grammar::values::calls::{aggregate, ranking, scalar};
use crate::grammar::values::cases::case;
use crate::grammar::values::leaves::{column_ref, literal};
use crate::grammar::values::narrow::{can_narrow, narrower};
use crate::grammar::values::position::{Need, Position, Then};
use crate::grammar::values::subqueries::scalar_subquery;
use crate::graph::Thunk;
use crate::model::{TypeClass, AGGREGATES, NUMERIC, RANKINGS, SCALARS};
use crate::query::expression::{narrowing, Expr};

/// One value, without arithmetic around it.
pub fn term(position: Position, then: Then) -> Thunk {
    let mut options = Vec::new();

    // A column is a value of the row, and a literal holds no aggregate.
    if position.reads_row() {
        options.push(column_ref(position.clone(), then.clone()));
    }

    if position.need != Need::Aggregate {
        options.push(literal(position.clone(), then.clone()));
    }

    if position.depth > 0 {
        for func in SCALARS.iter() {
            if let Some(t) = scalar(func, &position, &then) {
                options.push(t);
            }
        }

        if position.aggregates {
            for func in AGGREGATES.iter() {
                if let Some(t) = aggregate(func, &position, &then) {
                    options.push(t);
                }
            }
        }

        if position.windows && position.reads_row() {
            for func in RANKINGS.iter() {
                if let Some(t) = ranking(func, &position, &then) {
                    options.push(t);
                }
            }
        }

        if position.need != Need::Aggregate {
            options.push(case(position.clone(), then.clone()));
        }

        // A subquery is a constant to the row it stands in, so it may stand
        // wherever a constant may - but holds no aggregate of this query.
        if position.aggregates && position.need != Need::Aggregate {
            if let Some(t) = scalar_subquery(position.clone(), then.clone()) {
                options.push(t);
            }
        }
    }

    branch(options)
}

/// `expr`, or `expr <operator> <term>` and onwards, where it may be numeric.
pub fn extend(position: Position, expr: Expr, then: Then) -> Thunk {
    if !position.allows(TypeClass::Numeric) {
        return then(expr);
    }

    let expr_arc = Arc::new(expr);
    let pos_arc = Arc::new(position);
    let then_arc = then;

    let build = move |ctx: &Context| {
        let mut options = vec![then_arc((*expr_arc).clone())];
        let columns = narrowing(&expr_arc, NUMERIC.clone());

        if !can_narrow(ctx, columns.as_deref(), NUMERIC.clone()) {
            return options;
        }

        let columns = columns.unwrap();
        for &(symbol, pattern) in &ARITHMETIC {
            let pos_clone = pos_arc.clone();
            let expr_clone = expr_arc.clone();
            let then_clone = then_arc.clone();
            let sym = symbol.to_string();

            let right_fn = move || {
                let p = (*pos_clone).beside();
                let e = expr_clone.clone();
                let t = then_clone.clone();
                let s = sym.clone();
                let pos_for_after = pos_clone.clone();
                let after = Arc::new(move |operand: Expr| {
                    extend(
                        (*pos_for_after).clone(),
                        Expr::Arithmetic {
                            left: Box::new((*e).clone()),
                            operator: s.clone(),
                            right: Box::new(operand),
                        },
                        t.clone(),
                    )
                });
                term(p, after)
            };

            options.push(exp(
                pattern,
                narrower(&columns, NUMERIC.clone()),
                Thunk::deferred(right_fn),
            ));
        }

        options
    };

    dynamic(build)
}

/// A value at `position`, handed whole to `then`.
pub fn value(position: Position, then: Then) -> Thunk {
    let pos_clone = position.clone();
    let after = Arc::new(move |expr: Expr| extend(pos_clone.clone(), expr, then.clone()));
    term(position, after)
}
