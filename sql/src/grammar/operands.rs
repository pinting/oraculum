//! Values of the closed relation: what WHERE, GROUP BY, HAVING, and ORDER BY write.
//!
//! ```text
//!     <operand>   := <leaf> | FN "(" <operand> ")"
//!     <aggregate> := AGG "(" [DISTINCT] <operand> ")" | COUNT "(" "*" ")"
//! ```
//!
//! Once the FROM clause is closed every column is an `Operand` with a type, so a
//! value written after it is typed as it is written - nothing is demanded and
//! nothing narrowed, unlike the projection's. A function over operands is an
//! operand itself (`Operand::call`), which is all a condition, a grouping key, or
//! a sort key needs to be.
//!
//! Which leaves are on offer is the caller's: every column for a WHERE, the
//! grouped values for a HAVING, the outputs and whatever the result allows for an
//! ORDER BY. The leaves a function may be applied to are the caller's too, since
//! they are not always the same - GROUP BY offers each column once as a whole,
//! but `LOWER(email)` over an `email` already grouped is a key of its own.
//!
//! Only scalar functions of one argument are applied here, and only where some
//! value it accepts can be written inside it: `F(` is offered once the classes
//! the arguments can produce, `depth` levels down, meet what `F` takes, so the
//! bracket never opens onto nothing. `offers` asks the same of a whole list, so
//! the comma before another key is only offered where there is one.
//!
//! Every emitter hands what it wrote to `then`, which answers with the selector
//! the last token takes and what follows - the selector is how a grouping key or a
//! sort key is committed on the token that completes it.

use std::sync::Arc;

use rustc_hash::FxHashSet;

use crate::context::Context;
use crate::grammar::combinators::{branch, dynamic, exp, guard, lat, ws};
use crate::grammar::tokens::{LPAREN, RPAREN};
use crate::grammar::values::position::meet;
use crate::graph::{Selector, Thunk};
use crate::model::{Function, Kinds, TypeClass, AGGREGATES, SCALARS};
use crate::query::Operand;

/// Leaf provider callback extracting operands from context.
pub type Leaves = Arc<dyn Fn(&Context) -> Vec<Operand> + Send + Sync>;
/// Continuation taking an operand and returning its selector and following thunk.
pub type OperandThen = Arc<dyn Fn(Operand) -> (Selector, Thunk) + Send + Sync>;

/// The functions applied to operands: one argument, spelled `FN(x)`.
pub fn unary_scalars() -> Vec<Function> {
    SCALARS
        .iter()
        .filter(|f| f.parameters.len() == 1 && f.target.is_none())
        .cloned()
        .collect()
}

/// Compute the resulting TypeClass when applying `function` to `argument`.
pub fn result_kind(function: &Function, argument: TypeClass) -> TypeClass {
    function.kind().unwrap_or(argument)
}

/// Every class a value built from `arguments` can have, nesting `depth` calls deep.
pub fn producible(arguments: &[Operand], depth: usize) -> FxHashSet<TypeClass> {
    let mut kinds: FxHashSet<TypeClass> = arguments.iter().map(|arg| arg.kind()).collect();
    let unary = unary_scalars();

    for _ in 0..depth {
        let mut next = kinds.clone();
        for func in &unary {
            for &k in &kinds {
                if func.accepts(0).is_none_or(|acc| acc.contains(&k)) {
                    next.insert(result_kind(func, k));
                }
            }
        }
        kinds = next;
    }

    kinds
}

fn admitted(kinds: Option<Kinds>, produced: &FxHashSet<TypeClass>) -> bool {
    match kinds {
        None => !produced.is_empty(),
        Some(k) => !produced.iter().all(|p| !k.contains(p)),
    }
}

/// Every function that produces one of `kinds` over a class in `produced`, with what it accepts there.
fn calls_for(
    kinds: Option<Kinds>,
    produced: &FxHashSet<TypeClass>,
) -> Vec<(Function, Option<Kinds>)> {
    let mut res = Vec::new();
    for func in unary_scalars() {
        let accepted = if let Some(k) = func.kind() {
            if let Some(target_kinds) = kinds.as_ref() {
                if !target_kinds.contains(&k) {
                    continue;
                }
            }
            func.accepts(0).cloned()
        } else {
            meet(func.accepts(0).cloned(), kinds.clone())
        };

        if admitted(accepted.clone(), produced) {
            res.push((func, accepted));
        }
    }
    res
}

/// Whether `operands` over the same leaves and arguments would offer anything at all.
pub fn offers(
    leaves: Leaves,
    arguments: Leaves,
    kinds: Option<Kinds>,
    depth: usize,
) -> Arc<dyn Fn(&Context) -> bool + Send + Sync> {
    Arc::new(move |ctx: &Context| {
        let l = leaves(ctx);
        if l.iter()
            .any(|leaf| kinds.as_ref().is_none_or(|k| k.contains(&leaf.kind())))
        {
            return true;
        }

        if depth > 0 {
            let prod = producible(&arguments(ctx), depth - 1);
            !calls_for(kinds.clone(), &prod).is_empty()
        } else {
            false
        }
    })
}

/// A leaf of `kinds`, or a function of `kinds` over `arguments`, nested up to `depth`.
pub fn operands(
    leaves: Leaves,
    arguments: Leaves,
    kinds: Option<Kinds>,
    then: OperandThen,
    depth: usize,
) -> Thunk {
    let leaves_clone = leaves;
    let args_clone = arguments;
    let then_clone = then;

    dynamic(move |ctx: &Context| {
        let mut options = Vec::new();

        for leaf in leaves_clone(ctx) {
            if kinds.as_ref().is_none_or(|k| k.contains(&leaf.kind())) {
                let (selector, following) = then_clone(leaf.clone());
                options.push(lat(leaf.text.clone(), selector, following));
            }
        }

        if depth > 0 {
            let prod = producible(&args_clone(ctx), depth - 1);
            for (func, accepted) in calls_for(kinds.clone(), &prod) {
                options.push(call(
                    func,
                    args_clone.clone(),
                    accepted,
                    then_clone.clone(),
                    depth - 1,
                ));
            }
        }

        options
    })
}

/// `FN(<operand>)`, committed on its closing bracket.
pub fn call(
    function: Function,
    arguments_leaves: Leaves,
    accepted: Option<Kinds>,
    then: OperandThen,
    depth: usize,
) -> Thunk {
    let func = Arc::new(function);
    let func_name = func.name.to_string();

    let inner = Arc::new(move |argument: Operand| {
        let f = func.clone();
        let t = then.clone();
        let (selector, following) = t(Operand::call(&f, &[argument], false));
        (None, exp(RPAREN, selector, following))
    });

    lat(
        func_name,
        None,
        exp(
            LPAREN,
            None,
            Thunk::deferred(move || {
                operands(
                    arguments_leaves.clone(),
                    arguments_leaves.clone(),
                    accepted.clone(),
                    inner.clone(),
                    depth,
                )
            }),
        ),
    )
}

/// Every aggregate of `kinds` over `arguments`: `FN([DISTINCT] <operand>)`, `COUNT(*)`.
pub fn aggregates(
    arguments_leaves: Leaves,
    kinds: Option<Kinds>,
    then: OperandThen,
    depth: usize,
) -> Thunk {
    let mut options = Vec::new();

    for func in AGGREGATES.iter() {
        let accepted = if let Some(k) = func.kind() {
            if let Some(target_kinds) = kinds.as_ref() {
                if !target_kinds.contains(&k) {
                    continue;
                }
            }
            func.accepts(0).cloned()
        } else {
            let a = meet(func.accepts(0).cloned(), kinds.clone());
            if let Some(ref acc) = a {
                if acc.is_empty() {
                    continue;
                }
            }
            a
        };

        let func_arc = Arc::new(func.clone());
        let args_for_fits = arguments_leaves.clone();
        let acc_for_fits = accepted.clone();
        let fits = Arc::new(move |ctx: &Context| {
            let prod = producible(&args_for_fits(ctx), depth - 1);
            admitted(acc_for_fits.clone(), &prod)
        });

        let func_for_closed = func_arc.clone();
        let then_for_closed = then.clone();
        let closed = move |distinct: bool| {
            let f = func_for_closed.clone();
            let t = then_for_closed.clone();
            Arc::new(move |argument: Operand| {
                let (selector, following) = t(Operand::call(&f, &[argument], distinct));
                (None, exp(RPAREN, selector, following))
            }) as OperandThen
        };

        let mut choices = Vec::new();
        choices.push(guard(
            {
                let fits = fits.clone();
                move |ctx| fits(ctx)
            },
            operands(
                arguments_leaves.clone(),
                arguments_leaves.clone(),
                accepted.clone(),
                closed(false),
                depth - 1,
            ),
        ));

        if func_arc.distinct {
            choices.push(guard(
                {
                    let fits = fits.clone();
                    move |ctx| fits(ctx)
                },
                lat(
                    "DISTINCT",
                    None,
                    ws(operands(
                        arguments_leaves.clone(),
                        arguments_leaves.clone(),
                        accepted.clone(),
                        closed(true),
                        depth - 1,
                    )),
                ),
            ));
        }

        if func_arc.star {
            let f = func_arc.clone();
            let t = then.clone();
            let (selector, following) = t(Operand::star(&f));
            choices.push(lat("*", None, exp(RPAREN, selector, following)));
        }

        let opening = lat(
            func_arc.name.to_string(),
            None,
            exp(LPAREN, None, branch(choices)),
        );

        if func_arc.star {
            options.push(opening);
        } else {
            options.push(guard(move |ctx| fits(ctx), opening));
        }
    }

    branch(options)
}
