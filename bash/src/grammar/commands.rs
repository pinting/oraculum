//! One command, whatever kind it is.
//!
//! ```text
//! <command> := binary <word>* | ./program <word>* | function <word>* | <builtin> | <assignment>
//!            | <test> | (( <arithmetic> )) | <compound>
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
use super::assignments::assignment;
use super::builtins::builtins;
use super::combinators::*;
use super::compounds::compound;
use super::conditions::tests;
use super::lists;
use super::tokens::*;
use super::words::{word, Style};
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::World;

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
pub fn arguments(next: Thunk) -> Thunk {
    Thunk::recursive(|rest| branch(vec![next, word(BLANK, Style::Split, rest)]))
}

/// A binary, a program of the directory, or a builtin that takes its arguments the way one does.
fn external() -> Thunk {
    let arguments = arguments(pass(Context::judge, lists::tail()));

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

    branch(vec![
        any_of(|world| &world.commands, select(Context::run)),
        guard(
            Context::can_run_programs,
            any_of(|world| &world.programs, select(Context::run_program)),
        ),
    ])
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
