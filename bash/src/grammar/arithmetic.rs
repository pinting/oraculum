//! Arithmetic.
//!
//! ```text
//! <expression> := <chain> [? <chain> : <chain>]
//! <chain>      := [- | ! | ~] <operand> [<operator> <operand>]*
//! <operand>    := integer | name | name[index] | ( <expression> ) | <expansion>
//!               | 10#<expansion> | <operand> ** <operand>
//! ```
//!
//! Bash reads a variable in here as an expression of its own, so one that holds
//! `08` or `a b` is an error at run time. Only what is known to be an integer
//! is offered. The operand of a `/` has to be more than that, namely positive,
//! and so does whatever is assigned to a variable the script divides by. That
//! goes for a whole expression at a time, so there is one for each:
//!
//! * an integer may be made of anything;
//! * a natural number of natural numbers, without anything that subtracts but
//!   the 1 that a positive one can spare;
//! * a positive one of a sum with something positive in it.
//!
//! What overflows is left alone. It is no error, and only numbers no script
//! has any use for get there.

use super::combinators::*;
use super::expansions::{expansion, index, Place};
use super::tokens::*;
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::{Kind, Number, Value};

/// How deep the parentheses of an expression may go.
const PARENTHESES: usize = 3;

/// What an operand may be: how it is written out, and what a variable has to
/// hold. Asked for by its name, one with nothing in it is a zero.
fn constant(wanted: Number) -> &'static str {
    match wanted {
        Number::Positive => POSITIVE,
        _ => NATURAL,
    }
}

fn named(wanted: Number) -> Value {
    match wanted {
        Number::Positive => Value::POSITIVE,
        Number::Natural => Value::NATURAL.unsure(),
        _ => Value::COUNT,
    }
}

/// A selector for an operator.
fn operator() -> Selector {
    select(|context, matched| context.count(|sum| sum.operator(matched)))
}

fn expression(wanted: Number, depth: usize, next: Thunk) -> Thunk {
    if wanted != Number::Integer {
        return chain(wanted, depth, next);
    }

    let long = || step(|context| context.count(|sum| sum.lengthen()));

    let otherwise = {
        let next = next.clone();
        later(move || chain(wanted, depth, next.clone()))
    };

    let ternary = later(move || {
        let after = exp(r"[ \t]*:[ \t]*", None, otherwise.clone());

        chain(wanted, depth, after)
    });

    chain(
        wanted,
        depth,
        branch(vec![next, exp(r"[ \t]*\?[ \t]*", long(), ternary)]),
    )
}

fn chain(wanted: Number, depth: usize, next: Thunk) -> Thunk {
    match wanted {
        Number::Positive => positive_chain(depth, next),
        Number::Natural => Thunk::recursive(|start| {
            let plus = exp(r"[ \t]*\+[ \t]*", operator(), start);

            let after = Thunk::recursive(|after| {
                let factor = {
                    let after = after.clone();
                    later(move || operand(Number::Natural, depth, after.clone(), after.clone()))
                };

                branch(vec![
                    next.clone(),
                    plus.clone(),
                    exp(r"[ \t]*\*[ \t]*", operator(), factor),
                    divided(depth, after.clone(), after),
                ])
            });

            let less = exp(
                r"[ \t]*-[ \t]*1",
                step(|context| context.count(|sum| sum.lessen())),
                branch(vec![next, plus]),
            );

            branch(vec![
                operand(Number::Natural, depth, after.clone(), after),
                operand(Number::Positive, 0, less.clone(), less),
            ])
        }),
        _ => integer_chain(depth, next),
    }
}

/// `/` or `%`, and what may stand after it.
fn divided(depth: usize, after: Thunk, after_name: Thunk) -> Thunk {
    exp(
        DIVISION,
        operator(),
        later(move || operand(Number::Positive, depth, after.clone(), after_name.clone())),
    )
}

fn integer_chain(depth: usize, next: Thunk) -> Thunk {
    let start = Thunk::recursive(|start| {
        // `x-$y` is put together before it is read, and with something negative
        // in `y` it becomes `x--5`, which counts `x` down.
        let after_name = Thunk::recursive(|after_name| {
            let any = after_anything(depth, &next, &start, &after_name);

            let glued = {
                let after_name = after_name.clone();
                later(move || glued_operand(depth, any.clone(), after_name.clone()))
            };

            let any = after_anything(depth, &next, &start, &after_name);

            branch(vec![
                next.clone(),
                exp(OPERATOR, operator(), start.clone()),
                exp(r"[ \t]*-[ \t]+", operator(), start.clone()),
                exp(r"[ \t]*-", operator(), glued),
                divided(depth, any, after_name),
            ])
        });

        let any = after_anything(depth, &next, &start, &after_name);

        operand(Number::Integer, depth, any, after_name)
    });

    let unary = select(|context, matched| {
        context.count(|sum| match matched.trim() {
            "!" => sum.lengthen(),
            _ => sum.spoil(),
        })
    });

    branch(vec![start.clone(), exp(UNARY, unary, start)])
}

/// What follows an operand that is not a name.
fn after_anything(depth: usize, next: &Thunk, start: &Thunk, after_name: &Thunk) -> Thunk {
    Thunk::recursive(|any| {
        branch(vec![
            next.clone(),
            exp(OPERATOR, operator(), start.clone()),
            exp(MINUS, operator(), start.clone()),
            divided(depth, any, after_name.clone()),
        ])
    })
}

/// `a + b + 1`: anything that is not negative, with something in it that is
/// positive.
fn positive_chain(depth: usize, next: Thunk) -> Thunk {
    let plus = |next| exp(r"[ \t]*\+[ \t]*", operator(), next);

    let after = Thunk::recursive(|after| {
        let more = later(move || operand(Number::Natural, 0, after.clone(), after.clone()));

        branch(vec![next, plus(more)])
    });

    Thunk::recursive(|start| {
        let more = plus(start);

        branch(vec![
            operand(Number::Positive, depth, after.clone(), after),
            operand(Number::Natural, 0, more.clone(), more),
        ])
    })
}

/// An operand that has to be `wanted`. After the name of a variable the
/// expression goes on with `after_name`.
fn operand(wanted: Number, depth: usize, after: Thunk, after_name: Thunk) -> Thunk {
    let is_free = wanted == Number::Integer;

    let raised = |next: Thunk| match is_free {
        true => branch(vec![next, power(after.clone(), after_name.clone())]),
        false => next,
    };

    let mut operands = written(wanted, raised(after.clone()), raised(after_name.clone()));

    operands.push(expansion(
        "",
        Place::arithmetic(Value::new(wanted, true)),
        raised(after.clone()),
    ));

    if is_free {
        operands.push(element(after_name));
        operands.push(decimal(after.clone()));
    }

    if depth > 0 {
        let long = step(|context| context.count(|sum| sum.lengthen()));

        operands.push(exp(
            r"\([ \t]*",
            long,
            later(move || expression(wanted, depth - 1, exp(r"[ \t]*\)", None, after.clone()))),
        ));
    }

    branch(operands)
}

/// `a[0]`
fn element(next: Thunk) -> Thunk {
    let used = step(|context| context.count(|sum| sum.operand(Number::Integer, None, false)));

    counting_array(lat(
        "[",
        None,
        later(move || index(lat("]", used.clone(), next.clone()))),
    ))
}

/// A constant or the name of a variable.
fn written(wanted: Number, after: Thunk, after_name: Thunk) -> Vec<Thunk> {
    vec![
        exp(
            constant(wanted),
            select(|context, matched| context.count(|sum| sum.literal(matched))),
            after,
        ),
        variable(wanted, after_name),
    ]
}

fn variable(wanted: Number, next: Thunk) -> Thunk {
    let wanted = named(wanted);
    let used = select(move |context, name| context.count_variable(name, wanted));

    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(name, kind)| kind.is_scalar() && context.can_rely(name, wanted))
            .map(|(name, _)| lat(name, used.clone(), next.clone()))
            .collect()
    })
}

/// What may stand right after the `-` of a `name-`.
fn glued_operand(depth: usize, after: Thunk, after_name: Thunk) -> Thunk {
    let mut operands = written(Number::Integer, after.clone(), after_name.clone());

    operands.push(element(after_name));
    operands.push(expansion(
        "",
        Place::arithmetic(Value::NATURAL),
        after.clone(),
    ));

    if depth > 0 {
        operands.push(exp(
            r"\([ \t]*",
            None,
            later(move || {
                expression(
                    Number::Integer,
                    depth - 1,
                    exp(r"[ \t]*\)", None, after.clone()),
                )
            }),
        ));
    }

    branch(operands)
}

/// `** 2`, where nothing negative may follow.
fn power(after: Thunk, after_name: Thunk) -> Thunk {
    let exponent = branch(vec![
        exp(EXPONENT, None, after),
        named_only(Value::NATURAL, after_name),
    ]);

    exp(POWER, operator(), exponent)
}

/// `10#$x`, which reads any digits there are, `08` as well.
fn decimal(next: Thunk) -> Thunk {
    let spoil = step(|context| context.count(|sum| sum.spoil()));

    exp(
        "10#",
        spoil,
        expansion("", Place::arithmetic(Value::DIGITS), next),
    )
}

/// What a `(( ))` holds: something to be worked out, or a change to a variable.
pub fn statement(next: Thunk) -> Thunk {
    branch(vec![
        condition(pass(Context::end_calculation, next.clone())),
        change(next),
    ])
}

/// What a `$(( ))` that has to be `wanted` holds: the same, short of giving a
/// variable its first value. Its sum is still open at the end.
pub fn value(wanted: Number, next: Thunk) -> Thunk {
    let sum = pass(
        Context::begin_sum,
        expression(wanted, PARENTHESES, next.clone()),
    );

    if wanted != Number::Integer {
        return sum;
    }

    let unknown = pass(
        |context: &mut Context| context.begin_sum() && context.count(|sum| sum.spoil()),
        next,
    );

    branch(vec![sum, stepped(unknown)])
}

/// An expression whose sum is still open at the end.
pub fn condition(next: Thunk) -> Thunk {
    pass(
        Context::begin_sum,
        expression(Number::Integer, PARENTHESES, next),
    )
}

/// What is in the brackets after the name of an array.
pub fn subscript(next: Thunk) -> Thunk {
    pass(
        Context::begin_sum,
        expression(
            Number::Natural,
            1,
            pass(
                |context: &mut Context| {
                    context.end_sum();

                    true
                },
                next,
            ),
        ),
    )
}

/// What a variable that may be counted has to stay. Any other text is free, but
/// has to be a number by now.
fn counter(context: &Context, name: &str, kind: Kind) -> Option<Number> {
    let is_counter =
        kind.is_scalar() && context.flow.is_set(name) && context.can_rely(name, Value::COUNT);

    is_counter
        .then(|| context.demand(name))
        .and_then(|demand| match demand.number {
            Number::Digits => None,
            Number::Text if demand.is_filled => None,
            Number::Text => Some(Number::Integer),
            number => Some(number),
        })
}

/// `x++`, `--x`
fn stepped(next: Thunk) -> Thunk {
    let by_one = |text: &'static str, can_shrink: bool| {
        let counts = move |context: &Context, name: &str, kind: Kind| {
            counter(context, name, kind)
                .is_some_and(|wanted| !can_shrink || wanted == Number::Integer)
        };

        let apply = pass(
            move |context: &mut Context| {
                let name = context.command.target().to_string();

                context.begin_sum()
                    && context.count_variable(&name, Value::COUNT)
                    && context.count(|sum| {
                        sum.operator(if can_shrink { "-" } else { "+" });
                        sum.literal("1");
                    })
                    && context.assign_sum()
            },
            next.clone(),
        );

        branch(vec![
            assignable_where(counts, lat(text, None, apply.clone())),
            guard(
                move |context: &Context| {
                    context
                        .flow
                        .assignable()
                        .any(|(name, kind)| counts(context, name, kind))
                },
                lat(text, None, assignable_where(counts, apply)),
            ),
        ])
    };

    branch(vec![by_one("++", false), by_one("--", true)])
}

/// `x = 1`, `x += 1`, `x++`, `--x`
pub fn change(next: Thunk) -> Thunk {
    let end = pass(Context::assign_sum, next.clone());

    // `x += y` is `x = x + (y)`.
    let begin = select(|context, matched| {
        let name = context.command.target().to_string();
        let sign = matched.trim().trim_end_matches('=').to_string();

        context.begin_sum()
            && context.count_variable(&name, Value::COUNT)
            && context.count(|sum| sum.change(&sign))
    });

    let changed = |wanted: Number, operators: &str| {
        let right = expression(wanted, PARENTHESES, end.clone());

        assignable_where(
            move |context, name, kind| counter(context, name, kind) == Some(wanted),
            exp(format!(r"[ \t]*({operators})=[ \t]*"), begin.clone(), right),
        )
    };

    let divided = assignable_where(
        |context, name, kind| {
            counter(context, name, kind).is_some_and(|wanted| wanted != Number::Positive)
        },
        exp(
            r"[ \t]*[/%]=[ \t]*",
            begin.clone(),
            operand(Number::Positive, PARENTHESES, end.clone(), end.clone()),
        ),
    );

    branch(vec![
        assignment(next.clone()),
        changed(Number::Integer, r"\+|-|\*|<<|>>|&|\||\^"),
        changed(Number::Natural, r"\+|\*"),
        changed(Number::Positive, r"\+"),
        divided,
        stepped(next),
    ])
}

/// `x = 1`, which is also how an integer is made.
pub fn assignment(next: Thunk) -> Thunk {
    let value = |wanted: Number| {
        exp(
            r"[ \t]*=[ \t]*",
            step(Context::begin_sum),
            expression(wanted, PARENTHESES, pass(Context::assign_sum, next.clone())),
        )
    };

    let element = exp(
        r"[ \t]*=[ \t]*",
        step(Context::begin_sum),
        expression(
            Number::Integer,
            PARENTHESES,
            pass(
                |context: &mut Context| {
                    context.end_sum();
                    context.put_in(Kind::Array(Number::Integer), true)
                },
                next.clone(),
            ),
        ),
    );

    branch(vec![
        assignable_text(value(Number::Integer)),
        assignable_number(|wanted| value(wanted.number)),
        // An element, of an array that is one already.
        assignable_where(
            |context, name, kind| kind.is_array() && context.flow.is_declared(name),
            lat("[", None, index(lat("]", None, element))),
        ),
        fresh(value(Number::Integer)),
    ])
}
