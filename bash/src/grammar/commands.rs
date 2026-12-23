//! One command, whatever kind it is.
//!
//! ```text
//! <command> := binary <word>* | function <word>* | <builtin> | <assignment>
//!            | <test> | (( <arithmetic> )) | <compound>
//! ```
//!
//! This is where the second rule lives: the first word of a command is one the
//! system was found to have, or a function the script has defined. It is never
//! an expansion, whose value nobody knows, and never a path.

use common::Node;

use super::arithmetic;
use super::assignments::assignment;
use super::builtins::builtins;
use super::combinators::*;
use super::compounds::compound;
use super::conditions::tests;
use super::lists;
use super::tokens::*;
use super::words::{word, Style};
use crate::context::Context;
use crate::graph::Thunk;

pub fn command() -> Thunk {
    branch(vec![
        external(),
        call(),
        assignment(),
        builtins(),
        tests(),
        guard(may_open_paren, calculation()),
        compound(),
    ])
}

/// `$((` and `((` are arithmetic, so what an opening `(` is followed by may not
/// start with another.
pub fn may_open_paren(context: &Context) -> bool {
    !context.list.after_paren
}

/// Any number of arguments, and then `next`.
fn arguments(next: Thunk) -> Thunk {
    Thunk::recursive(|rest| branch(vec![next, word(BLANK, Style::Split, rest)]))
}

/// A binary, or a builtin that takes its arguments the way one does.
fn external() -> Thunk {
    let arguments = arguments(lists::tail());

    Thunk::new(move |context, step| {
        for command in &context.world.commands {
            step.nodes.push(Node {
                draft: command.clone(),
                context: context.clone(),
                selector: None,
                next: arguments.clone(),
            });
        }
    })
}

/// A function of the script, with at least the arguments it reads.
fn call() -> Thunk {
    let has_enough = |context: &Context| {
        context
            .callee()
            .is_some_and(|function| context.command.arguments >= function.arity)
    };

    let arguments = arguments(guard(has_enough, pass(Context::called, lists::tail())));

    dynamic(move |context: &Context| {
        context
            .flow
            .functions
            .keys()
            .map(|name| lat(name, select(Context::target), arguments.clone()))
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
