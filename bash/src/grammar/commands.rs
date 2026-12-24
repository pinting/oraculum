//! One command, whatever kind it is.
//!
//! ```text
//! <command> := <setting>* binary <word>* | <setting>* ./program <word>*
//!            | function <word>* | <builtin> | <assignment> | > file
//!            | <test> | (( <arithmetic> )) | <compound>
//! <setting> := name=[<word>]
//! ```
//!
//! This is where the second rule lives: the first word of a command is one the
//! system was found to have, an executable of the directory the script starts
//! in, or a function the script has defined. It is never an expansion, whose
//! value nobody knows, and never any other path.
//!
//! What a command makes of its arguments is its own business. Anything Bash
//! would hand over may be written, because tools and their options change too
//! often for anybody to keep up with.

use std::sync::Arc;

use common::{IndexDraft, Node};

use super::arithmetic;
use super::assignments::{assignment, value};
use super::builtins::builtins;
use super::combinators::*;
use super::compounds::compound;
use super::conditions;
use super::lists;
use super::tokens::*;
use super::words::{number, word, Style};
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::{Number, Value, World};

pub fn command() -> Thunk {
    branch(vec![
        external(),
        call(),
        assignment(),
        builtins(),
        conditions::double(),
        guard(may_open_paren, calculation()),
        compound(),
        lists::emptying(),
    ])
}

/// `$((` and `((` are arithmetic, so what an opening `(` is followed by may not
/// start with another.
pub fn may_open_paren(context: &Context) -> bool {
    !context.list.after_paren
}

/// Any number of arguments, and then `next`.
pub fn arguments(next: Thunk) -> Thunk {
    Thunk::recursive(|rest| branch(vec![next, word(BLANK, Style::Split, rest)]))
}

/// A binary or a program of the directory, with what it is to find in its
/// environment in front.
fn external() -> Thunk {
    let arguments = arguments(pass(Context::end_run, lists::tail()));

    let any_of = |drafts: fn(&World) -> &[IndexDraft], selector: Selector| {
        let next = arguments.clone();

        Thunk::new(move |context: &Arc<Context>, step| {
            for draft in drafts(&context.world) {
                step.nodes.push(Node {
                    draft: draft.clone(),
                    context: context.clone(),
                    selector: selector.clone(),
                    next: next.clone(),
                });
            }
        })
    };

    let found = branch(vec![
        any_of(|world| &world.commands, select(Context::run)),
        guard(
            Context::can_run_programs,
            any_of(|world| &world.programs, select(Context::run_program)),
        ),
    ]);

    // The script does not see these itself, and could not take the name of a
    // variable from outside for its own by leaving the command away.
    let settings = Thunk::recursive(|again| {
        let set = lat(
            "=",
            None,
            value(
                Style::Setting,
                exp(BLANK, None, branch(vec![again, found.clone()])),
            ),
        );

        branch(vec![
            node_from(Context::free_variable, None, set.clone()),
            exp(LOCALE, None, set),
        ])
    });

    branch(vec![found, settings])
}

/// The arguments of a function, and then `end`. What it takes for a number has
/// to be one, and there must be no doubt which of them it is: up to the last of
/// those every word is exactly one.
fn arguments_as_needed(end: Thunk) -> Thunk {
    Thunk::recursive(|rest| {
        let free = word(BLANK, Style::Split, rest.clone());
        let single = word(BLANK, Style::Single, rest.clone());

        let numbers = [Number::Integer, Number::Natural, Number::Positive].map(|wanted| {
            (
                wanted,
                number(BLANK, Value::new(wanted, true), rest.clone()),
            )
        });

        dynamic(move |context: &Context| {
            let Some(function) = context.callee() else {
                return Vec::new();
            };

            let next = context.command.count + 1;

            let argument = match function.needs.range(next..).next() {
                None => &free,
                Some((number, wanted)) if *number == next => numbers
                    .iter()
                    .find(|(number, _)| number == wanted)
                    .map_or(&single, |(_, thunk)| thunk),
                Some(_) => &single,
            };

            vec![end.clone(), argument.clone()]
        })
    })
}

/// A function of the script, with at least the arguments it reads.
fn call() -> Thunk {
    let has_enough = |context: &Context| {
        context
            .callee()
            .is_some_and(|function| context.command.arguments >= function.arity)
    };

    let arguments = arguments_as_needed(guard(has_enough, pass(Context::called, lists::tail())));

    dynamic(move |context: &Context| {
        context
            .flow
            .functions
            .iter()
            .filter(|(_, function)| context.can_call(function))
            .map(|(name, _)| lat(name, select(Context::target), arguments.clone()))
            .collect()
    })
}

/// The name of a function that needs no arguments and may be called from
/// anywhere, for something that will call it later. If it goes to another
/// directory, the script may be there from now on.
pub fn call_without_arguments(next: Thunk) -> Thunk {
    dynamic(move |context: &Context| {
        context
            .flow
            .functions
            .iter()
            .filter(|(_, function)| {
                function.arity == 0
                    && !function.needs_directory
                    && (!function.moves || context.can_move())
            })
            .map(|(name, function)| {
                let moves = function.moves;
                let changes: Vec<String> = function.changes.keys().cloned().collect();

                let moved = step(move |context| {
                    context.flow.moved |= moves;

                    for name in &changes {
                        context.flow.make_unsteady(name);
                    }

                    true
                });

                lat(name, moved, next.clone())
            })
            .collect()
    })
}

/// `(( ... ))`
fn calculation() -> Thunk {
    exp(
        r"\(\([ \t]*",
        None,
        arithmetic::statement(exp(r"[ \t]*\)\)", None, lists::tail())),
    )
}
