//! Conditions: what WHERE writes, and whatever else compares typed operands.
//!
//! ```text
//!     <filters>   := <predicate> [(AND | OR) <predicate>]*
//!     <predicate> := [NOT] (<condition> | "(" <filters> ")")
//!     <condition> := <operand> <operator> <operand | literal | subquery>
//!                  | <operand> [NOT] BETWEEN <operand | literal> AND <operand | literal>
//!                  | <operand> [NOT] IN "(" <literal> [, <literal>]* | <subquery> ")"
//!                  | <operand> IS [NOT] NULL
//!                  | EXISTS "(" <subquery> ")"
//! ```
//!
//! The shape is the same wherever conditions are written; what differs is which
//! operands a clause may name, and that is a `Domain`. The domain emits the left
//! operand - it may take several tokens, `LOWER(email)` - and hands each one it
//! produced to the continuation, which is where the operator choices open. The
//! type never enters the context: an operand knows its own `Field`, so the
//! restriction rides in the continuation the way a join clause carries its
//! `Neighbor`.
//!
//! A condition is recorded once written whole, on its last token. Where it took
//! more than one value - the bounds of a `BETWEEN`, the list of an `IN` - the
//! values before the last are set aside in the context's capture until then.
//!
//! A subquery stands where a value of the left side's class may: as the one value
//! a comparison takes (`Scalar`), as the list of an `IN` (`Membership`), and on its
//! own after `EXISTS`. It is recorded when it closes, and it may read the columns
//! of the clause it stands in (`VirtualTable::exposes`), which is what makes a
//! subquery correlated.
//!
//! Nothing is offered that leads nowhere. An operator is only offered where
//! something can stand opposite it, and an operand only where it takes some
//! operator: a class with no literal - a binary column, one of a type nobody
//! recognised - is compared with another column of its class or not at all, and
//! no subquery folds a query into one value of it.

use std::sync::Arc;

use crate::context::{Commit, Context};
use crate::grammar::combinators::{branch, comma, dynamic, exp, guard, keyword, lat, ws};
use crate::grammar::operands::Leaves;
use crate::grammar::selectors::select;
use crate::grammar::subquery::{bracketed, subquery};
use crate::grammar::tokens::{LPAREN, RPAREN, SPACED_LPAREN};
use crate::graph::{Selector, Thunk};
use crate::model::{
    classify, is_nullable, literal_for, operators_for, Arity, Operator, TypeClass, AGGREGATED,
    EQUALITY, ORDERING,
};
use crate::query::purpose::{Existence, Membership, Purpose, Scalar};
use crate::query::Operand;

/// Continuation taking a left operand and producing the following thunk.
pub type Continuation = Arc<dyn Fn(Operand) -> Thunk + Send + Sync>;
/// The columns that may stand opposite a left operand of a given class.
pub type Right = Arc<dyn Fn(&Context, TypeClass) -> Vec<Operand> + Send + Sync>;
/// Commit a condition once it has been written whole.
pub type Record = Arc<dyn Fn(&mut Context, &str) -> bool + Send + Sync>;

/// What one condition clause may compare.
#[derive(Clone)]
pub struct Domain {
    /// Emit every left operand, continuing each with the thunk it is handed.
    pub left: Arc<dyn Fn(Continuation) -> Thunk + Send + Sync>,
    /// The columns that may stand opposite a left operand of a class.
    pub right: Right,
    /// Commit a condition once it has been written whole.
    pub record: Record,
}

/// Whether anything can stand opposite `left`: a literal of its class, or another value of it.
pub fn opposable(right: &Right, ctx: &Context, left: &Operand) -> bool {
    if literal_for(left.kind()).is_some() {
        return true;
    }
    right(ctx, left.kind())
        .iter()
        .any(|other| !left.same_value(other))
}

/// `leaves`, without the ones no condition can be written about.
pub fn comparable(right: Right, leaves: Leaves) -> Leaves {
    Arc::new(move |ctx: &Context| {
        leaves(ctx)
            .into_iter()
            .filter(|leaf| is_nullable(&leaf.field) || opposable(&right, ctx, leaf))
            .collect()
    })
}

/// Function producing text for condition commit.
pub type ConditionTextFn = Arc<dyn Fn(&Context, &str) -> String + Send + Sync>;

fn record_selector(domain: &Domain, text_fn: ConditionTextFn) -> Selector {
    let domain = domain.clone();
    select(move |ctx, matched| {
        let text = text_fn(ctx, matched);
        (domain.record)(ctx, &text)
    })
}

fn capture() -> Selector {
    select(|ctx, matched| ctx.capture(matched))
}

fn append() -> Selector {
    select(|ctx, matched| ctx.append(matched, ", "))
}

/// What may stand opposite `left`: a column of its class, or a literal.
///
/// This is the whole of the restriction. `left` was fixed by the caller, so
/// its class is a constant here and the alternatives are simply the operands
/// that share it - plus the pattern that spells a literal of that class, where
/// the class has one. A class with no pattern, and `UNKNOWN` above all, is
/// comparable to columns only.
///
/// The matched text *is* the value, whether that was a column spelling or a
/// literal, so one selector covers both.
pub fn opposite(domain: Domain, left: Operand, selector: Selector, next: Thunk) -> Thunk {
    let kind = classify(&left.field.r#type);
    let pattern = literal_for(kind);
    let left_arc = Arc::new(left);

    dynamic(move |ctx: &Context| {
        let mut options = Vec::new();
        for right in (domain.right)(ctx, kind) {
            if !left_arc.same_value(&right) {
                options.push(lat(right.text.clone(), selector.clone(), next.clone()));
            }
        }
        if let Some(pat) = pattern {
            options.push(exp(pat, selector.clone(), next.clone()));
        }
        options
    })
}

fn recorded_commit(domain: Domain, text: String) -> Commit {
    Arc::new(move |ctx, _inner| (domain.record)(ctx, &text))
}

/// `( <literal> [, <literal>]* )` recorded on the closing bracket, or `( <subquery> )`.
pub fn listed(domain: Domain, left: Operand, operator: Operator, next: Thunk) -> Thunk {
    let kind = classify(&left.field.r#type);
    let pattern = literal_for(kind).expect("operator offered over a class with no literals");

    let left_str = left.text.clone();
    let op_str = operator.to_string();
    let text_fn = Arc::new(move |ctx: &Context, _m: &str| {
        format!("{} {} ({})", left_str, op_str, ctx.captured())
    });

    let closing = exp(RPAREN, record_selector(&domain, text_fn), next.clone());
    let closing_arc = Arc::new(closing);

    fn more_fn(pattern: &'static str, closing: Arc<Thunk>) -> Thunk {
        let closing_clone = closing.clone();
        branch(vec![
            (*closing).clone(),
            comma(exp(
                pattern,
                append(),
                Thunk::deferred(move || more_fn(pattern, closing_clone.clone())),
            )),
        ])
    }

    let inner_text = format!("{} {} (SELECT …)", left.text, operator);
    let inner = subquery(
        Purpose::Membership(Membership {
            kinds: crate::model::Kinds::from([kind]),
        }),
        next,
        Some(recorded_commit(domain, inner_text)),
    );

    exp(
        LPAREN,
        None,
        branch(vec![
            exp(
                pattern,
                capture(),
                Thunk::deferred(move || more_fn(pattern, closing_arc.clone())),
            ),
            inner,
        ]),
    )
}

/// `( <subquery> )`, one value of `left`'s class, as the right side of a comparison.
pub fn scalar(domain: Domain, left: Operand, operator: Operator, next: Thunk) -> Thunk {
    let kind = classify(&left.field.r#type);
    let purpose = Purpose::Scalar(Scalar {
        kinds: crate::model::Kinds::from([kind]),
    });
    let text = format!("{} {} (SELECT …)", left.text, operator);

    bracketed(purpose, next, Some(recorded_commit(domain, text)), None)
}

/// The operators `left`'s type admits, each carrying what stands on its right.
///
/// A unary operator ends the condition, so it takes the selector itself; the
/// others defer it to the last value they are followed by.
pub fn operator_choices(domain: Domain, left: Operand, next: Thunk) -> Thunk {
    let mut unary = Vec::new();
    let mut binary = Vec::new();

    for &operator in &operators_for(&left.field) {
        if operator.is_unary() {
            let left_str = left.text.clone();
            let op_str = operator.to_string();
            let text_fn =
                Arc::new(move |_ctx: &Context, _m: &str| format!("{} {}", left_str, op_str));
            let commit = record_selector(&domain, text_fn);
            unary.push(lat(operator.to_string(), commit, next.clone()));
        } else {
            let d = domain.clone();
            let l = left.clone();
            let n = next.clone();
            let op = operator;

            let right_thunk = Thunk::deferred(move || {
                let arity = op.arity();
                if arity == Arity::Binary {
                    let left_str = l.text.clone();
                    let op_str = op.to_string();
                    let text_fn = Arc::new(move |_ctx: &Context, matched: &str| {
                        format!("{} {} {}", left_str, op_str, matched)
                    });
                    let commit = record_selector(&d, text_fn);

                    let mut sides = vec![opposite(d.clone(), l.clone(), commit, n.clone())];

                    if (EQUALITY.contains(&op) || ORDERING.contains(&op))
                        && AGGREGATED.contains(&l.kind())
                    {
                        sides.push(scalar(d.clone(), l.clone(), op, n.clone()));
                    }
                    branch(sides)
                } else if arity == Arity::Range {
                    let left_str = l.text.clone();
                    let op_str = op.to_string();
                    let text_fn = Arc::new(move |ctx: &Context, matched: &str| {
                        format!("{} {} {} AND {}", left_str, op_str, ctx.captured(), matched)
                    });
                    let commit = record_selector(&d, text_fn);
                    let upper = keyword(
                        "AND",
                        None,
                        ws(opposite(d.clone(), l.clone(), commit, n.clone())),
                    );
                    opposite(d.clone(), l.clone(), capture(), upper)
                } else {
                    listed(d.clone(), l.clone(), op, n.clone())
                }
            });

            binary.push(lat(operator.to_string(), None, ws(right_thunk)));
        }
    }

    let domain_for_guard = domain.clone();
    let left_for_guard = left.clone();
    let binary_branch = guard(
        move |ctx| opposable(&domain_for_guard.right, ctx, &left_for_guard),
        branch(binary),
    );

    let mut all = unary;
    all.push(binary_branch);
    branch(all)
}

/// One comparison.
///
/// The operand is emitted once and its operators open only behind it, so a
/// step here costs a head per operand rather than a head per operand and
/// operator pair.
pub fn condition(domain: Domain, next: Thunk) -> Thunk {
    let d = domain.clone();
    (domain.left)(Arc::new(move |left: Operand| {
        ws(operator_choices(d.clone(), left, next.clone()))
    }))
}

/// One condition, optionally parenthesised, optionally negated.
pub fn predicate(domain: Domain, next: Thunk, depth: usize) -> Thunk {
    let d = domain.clone();
    let exists_text = "EXISTS (SELECT …)".to_string();
    let exists = guard(
        |ctx| ctx.can_open_subquery(),
        lat(
            "EXISTS",
            None,
            bracketed(
                Purpose::Existence(Existence),
                next.clone(),
                Some(recorded_commit(domain.clone(), exists_text)),
                Some(SPACED_LPAREN),
            ),
        ),
    );

    let mut options = vec![condition(d.clone(), next.clone()), exists];

    if depth > 0 {
        let closing = exp(RPAREN, None, next.clone());
        let d_clone = d.clone();
        options.push(exp(
            LPAREN,
            None,
            Thunk::deferred(move || filters(d_clone.clone(), closing.clone(), depth - 1)),
        ));
    }

    let inner = branch(options);
    let inner_clone = inner.clone();
    branch(vec![inner, lat("NOT", None, ws(inner_clone))])
}

/// Logical connective `AND` or `OR`.
pub fn connective(next: Thunk) -> Thunk {
    branch(vec![
        lat("AND", None, ws(next.clone())),
        lat("OR", None, ws(next)),
    ])
}

/// `<predicate> [(AND | OR) <predicate>]*`, flat on purpose.
///
/// Precedence is a parser's problem. Layering disjunction over conjunction
/// would produce exactly the strings this one loop produces, since nothing
/// here has to recover the tree afterwards; the parentheses of `predicate` are
/// what add structure a reader can see, and they are where the cost is.
pub fn filters(domain: Domain, next: Thunk, depth: usize) -> Thunk {
    let d_fork = domain.clone();
    let next_fork = next.clone();
    let fork = branch(vec![
        next,
        Thunk::deferred(move || {
            let next_flt = next_fork.clone();
            let d_flt = d_fork.clone();
            ws(connective(filters(d_flt, next_flt, depth)))
        }),
    ]);

    predicate(domain, fork, depth)
}
