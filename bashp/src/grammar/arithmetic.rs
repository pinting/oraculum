//! Arithmetic.
//!
//! ```text
//! <expression> := <chain> [? <chain> : <chain>]
//! <chain>      := [- | ! | ~] <operand> [<operator> <operand>]*
//! <operand>    := integer | name | $name | ${#name} | name[index]
//!               | integer ** integer | ( <expression> )
//! ```
//!
//! Bash reads a variable in here as an expression of its own, so one that holds
//! `08` or `a b` is a syntax error at run time. Only integers are offered. What
//! else can go wrong is a division by zero and a negative exponent, so both take
//! a constant on their right.

use super::combinators::*;
use super::expansions::{index, length, named_only};
use super::tokens::*;
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::Kind;

/// How deep the parentheses of a statement may go.
const PARENTHESES: usize = 3;

pub fn expression(depth: usize, next: Thunk) -> Thunk {
    let otherwise = {
        let next = next.clone();
        later(move || chain(depth, next.clone()))
    };

    let ternary = later(move || chain(depth, exp(r"[ \t]*:[ \t]*", None, otherwise.clone())));

    chain(
        depth,
        branch(vec![next, exp(r"[ \t]*\?[ \t]*", None, ternary)]),
    )
}

fn chain(depth: usize, next: Thunk) -> Thunk {
    let start = Thunk::recursive(|start| {
        let after = Thunk::recursive(|after| {
            branch(vec![
                next,
                exp(OPERATOR, None, start),
                exp(DIVISION, None, exp(POSITIVE, None, after)),
            ])
        });

        operand(depth, after)
    });

    branch(vec![start.clone(), exp(UNARY, None, start)])
}

fn operand(depth: usize, next: Thunk) -> Thunk {
    let is_integer = |kind| kind == Kind::Integer;

    let raised = branch(vec![
        next.clone(),
        exp(POWER, None, exp(EXPONENT, None, next.clone())),
    ]);

    let mut operands = vec![
        exp(NATURAL, None, raised.clone()),
        named_only(is_integer, raised.clone()),
        named_only(
            |kind| kind == Kind::Array { integers: true },
            lat("[", None, index(lat("]", None, next.clone()))),
        ),
        exp(r"\$[#?]", None, next.clone()),
        given(
            is_integer,
            branch(vec![
                lat("$", None, named_only(is_integer, raised.clone())),
                lat("${", None, named_only(is_integer, lat("}", None, raised))),
            ]),
        ),
        given(|_| true, lat("${#", None, length(None, next.clone()))),
    ];

    if depth > 0 {
        operands.push(exp(
            r"\([ \t]*",
            None,
            later(move || expression(depth - 1, exp(r"[ \t]*\)", None, next.clone()))),
        ));
    }

    branch(operands)
}

/// What a `(( ))` holds: something to be worked out, or a change to a variable.
pub fn statement(next: Thunk) -> Thunk {
    branch(vec![condition(next.clone()), change(next)])
}

pub fn condition(next: Thunk) -> Thunk {
    expression(PARENTHESES, next)
}

/// `x = 1`, `x += 1`, `x++`, `--x`
pub fn change(next: Thunk) -> Thunk {
    let step_by_one = exp(r"\+\+|--", None, next.clone());

    let changed = branch(vec![
        exp(
            r"[ \t]*(\+|-|\*|<<|>>|&|\||\^)=[ \t]*",
            None,
            condition(next.clone()),
        ),
        exp(
            r"[ \t]*[/%]=[ \t]*",
            None,
            exp(POSITIVE, None, next.clone()),
        ),
        step_by_one,
    ]);

    let has_value = |kind, live| kind == Kind::Integer && live;

    branch(vec![
        assignment(next.clone()),
        assignable(has_value, changed),
        guard(
            move |context: &Context| {
                context
                    .flow
                    .assignable()
                    .any(|(name, kind)| has_value(kind, context.flow.is_live(name)))
            },
            exp(r"\+\+|--", None, assignable(has_value, next)),
        ),
    ])
}

/// `x = 1`, which is also how an integer is made.
pub fn assignment(next: Thunk) -> Thunk {
    let value = exp(
        r"[ \t]*=[ \t]*",
        None,
        condition(pass(
            |context: &mut Context| context.assign(Kind::Integer),
            next,
        )),
    );

    branch(vec![
        assignable(|kind, _| kind == Kind::Integer, value.clone()),
        fresh(value),
    ])
}
