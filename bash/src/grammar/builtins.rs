//! The builtins with a syntax of their own.
//!
//! ```text
//! printf '<format>' <word>*          read [-r] [-s] [-p <word>] name+
//! mapfile [-t] name                  read [-r] -a name
//! cd [<word>]   pwd   wait           exit [n]   return [n]   break   continue
//! command (-v | -V) <word>+
//! ```

use super::assignments::declarations;
use super::combinators::*;
use super::commands::arguments;
use super::expansions::integer_expansion;
use super::lists;
use super::tokens::*;
use super::words::{integer, word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::model::Kind;
use crate::state::Last;

/// What a command may exit with.
const STATUS: &str = "[0-9]|[1-9][0-9]|1[0-9][0-9]|2[0-4][0-9]|25[0-5]";

pub fn builtins() -> Thunk {
    branch(vec![
        declarations(),
        printf(),
        read(),
        mapfile(),
        cd(),
        exp(
            format!("command{BLANK}-[vV]"),
            None,
            word(BLANK, Style::Split, arguments(lists::tail())),
        ),
        lat("pwd", None, lists::tail()),
        lat("wait", None, lists::tail()),
        leaving("exit", true, |_| true, |_| true),
        leaving(
            "return",
            true,
            |context| context.enclosing_function().is_some(),
            |context| jump(context, Context::enclosing_function),
        ),
        leaving(
            "break",
            false,
            |context| context.enclosing_loop().is_some(),
            |context| jump(context, Context::enclosing_loop),
        ),
        leaving(
            "continue",
            false,
            |context| context.enclosing_loop().is_some(),
            |context| jump(context, Context::enclosing_loop),
        ),
    ])
}

fn jump(context: &mut Context, target: fn(&Context) -> Option<usize>) -> bool {
    match target(context) {
        Some(target) => context.jump(target),
        None => false,
    }
}

/// A builtin that leaves something, with a status or without.
fn leaving(
    keyword: &'static str,
    has_status: bool,
    allowed: fn(&Context) -> bool,
    leave: fn(&mut Context) -> bool,
) -> Thunk {
    let end = pass(leave, lists::tail());

    let after = match has_status {
        true => branch(vec![
            end.clone(),
            exp(format!("{BLANK}({STATUS})"), None, end.clone()),
            integer_expansion(BLANK, end),
        ]),
        false => end,
    };

    guard(allowed, lat(keyword, None, after))
}

/// `printf` with its format written out, so that every argument is known to
/// fit: a `%d` takes an integer. Formats are reused as long as there are
/// arguments, so which specifier one meets is a matter of counting.
fn printf() -> Thunk {
    let arguments = Thunk::recursive(|arguments| {
        // One that may turn into several words, or none, cannot be counted.
        let counted = |context: &Context| context.command.format.contains(&true);

        let expects_number = |context: &Context| {
            let format = &context.command.format;

            !format.is_empty() && format[context.command.arguments % format.len()]
        };

        branch(vec![
            lists::tail(),
            guard(
                move |context: &Context| !counted(context) && !context.command.format.is_empty(),
                word(BLANK, Style::Split, arguments.clone()),
            ),
            guard(
                move |context: &Context| counted(context) && !expects_number(context),
                word(BLANK, Style::Single, arguments.clone()),
            ),
            guard(expects_number, integer(BLANK, arguments)),
        ])
    });

    lat(
        "printf",
        None,
        branch(vec![
            format(
                "'",
                r#"[^'%\\\x00-\x1f\x7f]|\\[abefnrtv\\"]|%%"#,
                r#"[^'%\\\x00-\x1f\x7f-]|\\[abefnrtv\\"]|%%"#,
                arguments.clone(),
            ),
            format(
                "\"",
                r#"[^"%\\$`\x00-\x1f\x7f]|\\[abefnrtv"]|%%"#,
                r#"[^"%\\$`\x00-\x1f\x7f-]|\\[abefnrtv"]|%%"#,
                arguments,
            ),
        ]),
    )
}

/// A format between two `quote`s. It is an option if it starts with a dash.
fn format(quote: &'static str, text: &str, first: &str, next: Thunk) -> Thunk {
    let at = |last| move |context: &Context| context.command.last == last;

    let inside = Thunk::recursive(|inside| {
        let written = step(|context| {
            context.command.last = Last::Literal;

            true
        });

        let specifier = |is_number| {
            step(move |context| {
                context.command.last = Last::Closed;
                context.command.format.push(is_number);

                true
            })
        };

        branch(vec![
            lat(quote, None, next),
            guard(
                at(Last::Nothing),
                exp(
                    std::format!("({first})({text})*"),
                    written.clone(),
                    inside.clone(),
                ),
            ),
            guard(
                at(Last::Closed),
                exp(std::format!("({text})+"), written, inside.clone()),
            ),
            exp(
                r"%-?([1-9][0-9]?)?(\.[0-9]{1,2})?[bqs]",
                specifier(false),
                inside.clone(),
            ),
            exp(
                r"%[-+ 0]?([1-9][0-9]?)?(\.[0-9]{1,2})?[diouxXeEfgG]",
                specifier(true),
                inside,
            ),
        ])
    });

    exp(std::format!("({BLANK}){quote}"), None, inside)
}

fn read() -> Thunk {
    let done = pass(Context::declared, lists::tail());

    let names = Thunk::recursive(|again| {
        let named = pass(
            |context: &mut Context| context.promise(Kind::String),
            branch(vec![again, done.clone()]),
        );

        exp(
            BLANK,
            None,
            branch(vec![
                fresh(named.clone()),
                assignable(|kind, _| kind == Kind::String, named),
            ]),
        )
    });

    let array = exp(format!("{BLANK}-r?a{BLANK}"), None, array_name(done));
    let targets = branch(vec![names, array]);

    let prompt = exp(
        format!("{BLANK}-r?s?p"),
        None,
        word(BLANK, Style::Single, targets.clone()),
    );

    let after = branch(vec![targets, prompt]);

    lat(
        "read",
        None,
        branch(vec![
            after.clone(),
            exp(format!("{BLANK}-(r|s|rs|sr|r{BLANK}-s)"), None, after),
        ]),
    )
}

fn mapfile() -> Thunk {
    let done = pass(Context::declared, lists::tail());

    exp(
        format!("(mapfile|readarray)({BLANK}-t)?{BLANK}"),
        None,
        array_name(done),
    )
}

/// The array a builtin fills with lines or fields.
fn array_name(next: Thunk) -> Thunk {
    let named = pass(|context: &mut Context| context.promise(Kind::ARRAY), next);

    branch(vec![
        fresh(named.clone()),
        assignable(|kind, _| kind == Kind::ARRAY, named),
    ])
}

/// Nothing in the directory the script started in is found by its name after
/// this.
fn cd() -> Thunk {
    guard(
        Context::can_move,
        lat(
            "cd",
            step(Context::moved),
            branch(vec![
                guard(
                    |context: &Context| context.world.variables.contains_key("HOME"),
                    lists::tail(),
                ),
                word(BLANK, Style::Operand, lists::tail()),
            ]),
        ),
    )
}
