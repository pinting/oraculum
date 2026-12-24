//! The builtins with a syntax of their own.
//!
//! ```text
//! :  type  wait              any arguments
//! command (-v | -V) <word>+
//! printf <format> <word>*    printf -v name <format> <word>*
//! read <option>* name*       read <option>* -a name
//! mapfile [-t] [-d <word>] name
//! getopts <word> name <word>*
//! cd [<word>]   shift [n]    trap (function | -) <signal>+
//! exit [n]      return [n]   break     continue
//! set (-e | -u | -x | -o pipefail)
//! ```
//!
//! A builtin runs inside the shell, so what it does to the script has to be
//! known. That goes for the ones in [`SYNTAX`]. Of the others, those that are
//! also a binary do what the binary does, and are written like any command:
//! `echo`, `test` and `kill` are found on the `PATH`. What is left is not
//! offered. `eval` and `source` run text nobody has read, `unset` takes back a
//! declaration, and `shopt` changes the language.
//!
//! Which of them there are is for the configuration to say; see
//! [`config`](crate::config).

use super::assignments;
use super::combinators::*;
use super::commands::{arguments, call_without_arguments};
use super::conditions;
use super::lists;
use super::tokens::*;
use super::words::{number, number_like, word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::{Kind, Number, Value};
use crate::state::Status;

/// What a command may exit with.
const STATUS: &str = "[0-9]|[1-9][0-9]|1[0-9][0-9]|2[0-4][0-9]|25[0-5]";

/// What `set` may be told. None of it changes how a script is read.
const SETTINGS: &str = concat!(
    r"[-+](eu?x?|ux?|x)|",
    r"[-+](e?u?x?)o[ \t]+(pipefail|errexit|nounset|noglob)"
);

const SIGNALS: &str = "EXIT|HUP|INT|QUIT|TERM";

/// A builtin, where it may be written, and what follows its name.
type Syntax = (&'static str, fn(&Context) -> bool, fn() -> Thunk);

const SYNTAX: &[Syntax] = &[
    (":", always, nothing),
    ("[", always, conditions::single),
    ("break", in_loop, || leaving(Context::break_loop)),
    ("cd", Context::can_move, cd),
    ("command", always, command),
    ("continue", in_loop, || leaving(Context::continue_loop)),
    ("declare", always, assignments::declaration),
    ("exit", always, || leaving_with_status(Context::exit)),
    ("export", always, assignments::export),
    ("getopts", always, getopts),
    ("local", Context::in_function, assignments::declaration),
    ("mapfile", always, mapfile),
    ("printf", always, printf),
    ("read", always, read),
    ("readarray", always, mapfile),
    ("readonly", Context::at_top, assignments::constants),
    ("return", in_function, || {
        leaving_with_status(Context::return_from)
    }),
    ("set", always, set),
    ("shift", Context::can_shift, shift),
    ("trap", Context::at_top, trap),
    ("type", always, some_arguments),
    ("wait", always, || arguments(lists::tail())),
];

/// Every builtin that is written here, and so is no plain command.
pub fn names() -> Vec<&'static str> {
    SYNTAX.iter().map(|(name, ..)| *name).collect()
}

pub fn builtins() -> Thunk {
    let written = SYNTAX.iter().map(|&(name, is_allowed, after)| {
        guard(
            move |context: &Context| context.world.has_builtin(name) && is_allowed(context),
            lat(name, None, after()),
        )
    });

    // `read` is told what separates its fields in front of it.
    let separated = guard(
        |context: &Context| context.world.has_builtin("read"),
        lat(
            "IFS=",
            None,
            assignments::value(Style::Setting, exp(format!("{BLANK}read"), None, read())),
        ),
    );

    branch(written.chain([separated]).collect())
}

fn always(_: &Context) -> bool {
    true
}

fn in_loop(context: &Context) -> bool {
    context.enclosing_loop().is_some()
}

fn in_function(context: &Context) -> bool {
    context.enclosing_function().is_some()
}

fn some_arguments() -> Thunk {
    word(BLANK, Style::Split, arguments(lists::tail()))
}

/// `:`, which always succeeds.
fn nothing() -> Thunk {
    pass(
        |context: &mut Context| context.run(":"),
        arguments(pass(Context::end_run, lists::tail())),
    )
}

fn command() -> Thunk {
    exp(format!("{BLANK}-[vV]"), None, some_arguments())
}

fn leaving(leave: fn(&mut Context) -> bool) -> Thunk {
    pass(leave, lists::tail())
}

fn leaving_with_status(leave: fn(&mut Context) -> bool) -> Thunk {
    let end = leaving(leave);

    branch(vec![
        end.clone(),
        number_like(BLANK, STATUS, Value::INTEGER, end),
    ])
}

/// `printf` and its format, which must not be written like an option.
fn printf() -> Thunk {
    let format = |end: Thunk| word(BLANK, Style::Operand, arguments(end));

    // `-v` puts the text into a variable, where it can be seen by the script.
    let kept = pass(
        |context: &mut Context| context.promise(Kind::Scalar(Value::TEXT)),
        format(pass(Context::keep_promises, lists::tail())),
    );

    branch(vec![
        format(lists::tail()),
        exp(format!("{BLANK}-v{BLANK}"), None, scalar_name(kept)),
    ])
}

/// A variable a builtin gives text to.
fn scalar_name(next: Thunk) -> Thunk {
    branch(vec![fresh(next.clone()), assignable_text(next)])
}

/// The array a builtin fills with lines or fields.
fn array_name(next: Thunk) -> Thunk {
    let named = pass(
        |context: &mut Context| context.promise(Kind::Array(Number::Text)),
        next,
    );

    branch(vec![
        fresh(named.clone()),
        assignable_where(
            |context, name, kind| {
                let is_text = kind == Kind::EMPTY || kind == Kind::Array(Number::Text);

                is_text && context.is_free(name)
            },
            named,
        ),
    ])
}

fn read() -> Thunk {
    let done = pass(Context::keep_promises, lists::tail());

    let names = Thunk::recursive(|again| {
        let named = pass(
            |context: &mut Context| context.promise(Kind::Scalar(Value::TEXT)),
            branch(vec![again, done.clone()]),
        );

        exp(BLANK, None, scalar_name(named))
    });

    // Told no name, it uses one of its own.
    let reply = guard(
        |context: &Context| context.is_free("REPLY"),
        pass(
            |context: &mut Context| {
                context.provide("REPLY", Kind::Scalar(Value::TEXT), Status::Set)
            },
            lists::tail(),
        ),
    );

    let array = exp(
        format!("{BLANK}-[ers]*a{BLANK}"),
        None,
        array_name(done.clone()),
    );

    Thunk::recursive(|options| {
        branch(vec![
            names,
            array,
            reply,
            exp(format!("{BLANK}-[ers]+"), None, options.clone()),
            exp(
                format!(r"{BLANK}-[ers]*(n|N|t)[ \t]*[1-9][0-9]{{0,3}}"),
                None,
                options.clone(),
            ),
            exp(
                format!("{BLANK}-[ers]*[dp]"),
                None,
                word(BLANK, Style::Single, options),
            ),
        ])
    })
}

fn mapfile() -> Thunk {
    let done = pass(Context::keep_promises, lists::tail());

    Thunk::recursive(|options| {
        branch(vec![
            exp(BLANK, None, array_name(done)),
            exp(format!("{BLANK}-t"), None, options.clone()),
            exp(
                format!("{BLANK}-t?d"),
                None,
                word(BLANK, Style::Single, options),
            ),
        ])
    })
}

/// `getopts`, which fails after the last option, but names one all the same.
///
/// Whether there is an `OPTARG` depends on the option. That it takes one is
/// written in front, with a colon.
fn getopts() -> Thunk {
    let done = pass(
        |context: &mut Context| {
            context.provide("OPTARG", Kind::Scalar(Value::TEXT), Status::Set);
            context.provide("OPTIND", Kind::Scalar(Value::POSITIVE), Status::Set);

            context.keep_promises()
        },
        lists::tail(),
    );

    let named = pass(
        |context: &mut Context| context.promise(Kind::Scalar(Value::TEXT)),
        arguments(done),
    );

    guard(
        |context: &Context| context.is_free("OPTARG"),
        pass(
            |context: &mut Context| {
                context.command.fills = Some("OPTARG");

                true
            },
            word(BLANK, Style::Operand, exp(BLANK, None, scalar_name(named))),
        ),
    )
}

/// Nothing in the directory the script started in is found by its name after
/// this.
fn cd() -> Thunk {
    // It stays where it is if there is no such directory.
    let end = pass(Context::moved, lists::tail());

    branch(vec![
        guard(
            |context: &Context| context.world.variables.contains_key("HOME"),
            end.clone(),
        ),
        word(BLANK, Style::Operand, end),
    ])
}

fn shift() -> Thunk {
    let by = |count| {
        pass(
            move |context: &mut Context| context.shift(count),
            lists::tail(),
        )
    };

    branch(vec![
        by(Some(1)),
        exp(
            format!("{BLANK}[1-9]"),
            select(|context, matched| context.shift(matched.trim().parse().ok())),
            lists::tail(),
        ),
        number(BLANK, Value::NATURAL, by(None)),
    ])
}

fn set() -> Thunk {
    exp(format!("{BLANK}({SETTINGS})"), None, lists::tail())
}

/// `trap`, with a function of the script to run. Any other text would be one
/// that nobody has read.
fn trap() -> Thunk {
    let signals = Thunk::recursive(|again| {
        exp(
            format!("{BLANK}({SIGNALS})"),
            None,
            branch(vec![again, lists::tail()]),
        )
    });

    exp(
        BLANK,
        None,
        branch(vec![
            lat("-", None, signals.clone()),
            call_without_arguments(signals),
        ]),
    )
}
