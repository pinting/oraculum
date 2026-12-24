//! How commands are strung together, and how a block ends.
//!
//! ```text
//! <script>    := [<comment>] [<body>]
//! <body>      := <statement> [<separator> <statement>]* [<separator>]
//! <statement> := <definition> | <pipeline> [(&& | ||) <pipeline>]* [&]
//! <pipeline>  := [! | time] <command> <redirection>* [| <command> <redirection>*]*
//! ```
//!
//! Everything recursive about the language meets here: a command goes on with
//! [`tail`], and the body of every block is a [`statement`]. Both are built
//! once and shared, because what is different about each block is kept in the
//! context rather than in the graph.

use std::sync::LazyLock;

use super::combinators::*;
use super::commands::command;
use super::compounds::{branches, definition};
use super::documents::document;
use super::expansions::process;
use super::tokens::*;
use super::words::{word, Style};
use crate::context::Context;
use crate::graph::Thunk;
use crate::state::{Block, Branch, Connector, Stage};

static SCRIPT: LazyLock<Thunk> = LazyLock::new(build_script);
static STATEMENT: LazyLock<Thunk> = LazyLock::new(build_statement);
static COMMAND: LazyLock<Thunk> = LazyLock::new(command);
static TAIL: LazyLock<Thunk> = LazyLock::new(build_tail);
static CLOSING: LazyLock<Thunk> = LazyLock::new(build_closing);

/// A whole script.
pub fn script() -> Thunk {
    SCRIPT.clone()
}

/// A statement, and everything after it.
pub fn statement() -> Thunk {
    later(|| STATEMENT.clone())
}

/// What may follow a command: redirections, another command, or the end of the
/// block it is in.
pub fn tail() -> Thunk {
    later(|| TAIL.clone())
}

/// What may follow the definition of a function.
pub fn end_of_definition() -> Thunk {
    branch(separators())
}

fn build_script() -> Thunk {
    branch(vec![statement(), exp(LEADING, None, statement())])
}

fn build_statement() -> Thunk {
    branch(vec![definition(), pipeline()])
}

fn any_command() -> Thunk {
    later(|| COMMAND.clone())
}

fn pipeline() -> Thunk {
    branch(vec![
        any_command(),
        exp(
            format!("!{BLANK}"),
            step(|context| {
                context.list.negate();

                true
            }),
            any_command(),
        ),
        exp(
            format!("time{BLANK}"),
            step(|context| {
                context.list.after_paren = false;

                true
            }),
            any_command(),
        ),
    ])
}

fn build_tail() -> Thunk {
    let connector = |operator: &str, connector| {
        exp(
            format!(r"[ \t]*{operator}[ \t]*(\n[ \t\n]*)?"),
            step(move |context| context.connect(connector) && context.begin_command()),
            pipeline(),
        )
    };

    // Two commands print more than a number.
    let may_go_on = |context: &Context| !context.is_counting();

    // What runs in a process of its own cannot leave a loop of this one.
    let stays = |context: &Context| !context.list.jumps;

    let mut after = vec![
        redirections(),
        guard(may_go_on, connector("&&", Connector::And)),
        guard(may_go_on, connector(r"\|\|", Connector::Or)),
        guard(
            stays,
            exp(
                r"[ \t]*\|&?[ \t]*(\n[ \t\n]*)?",
                step(|context| context.pipe() && context.begin_command()),
                any_command(),
            ),
        ),
        guard(
            move |context: &Context| stays(context) && may_go_on(context),
            exp(
                r"[ \t]+&",
                step(Context::background),
                branch(vec![closing(Position::Command), more_after_line()]),
            ),
        ),
    ];

    after.extend(separators());

    branch(after)
}

/// The end of a list of commands: the end of the block, or a separator.
fn separators() -> Vec<Thunk> {
    vec![
        guard(
            Context::has_printed,
            pass(Context::end_list, closing(Position::Command)),
        ),
        guard(
            |context: &Context| !context.is_counting(),
            branch(vec![
                exp(
                    SEMICOLON,
                    step(Context::end_list),
                    more(Position::Semicolon),
                ),
                exp(LINE, step(Context::end_list), more(Position::Line)),
            ]),
        ),
        guard(
            |context: &Context| context.block().is_none(),
            exp(LAST_COMMENT, None, Thunk::terminal()),
        ),
    ]
}

/// What follows a here-document.
pub fn next_line() -> Thunk {
    pass(
        Context::end_list,
        branch(vec![
            guard(
                |context: &Context| context.block().is_none(),
                Thunk::terminal(),
            ),
            // Bash loses the `;` between two commands after one of these when it
            // reads a command substitution again, so it has to be the last.
            guard(
                Context::is_substituting,
                exp(format!("\n{LINES}"), None, closing(Position::Line)),
            ),
            guard(
                |context: &Context| !context.is_substituting(),
                exp(format!("\n{LINES}"), None, more(Position::Line)),
            ),
        ]),
    )
}

/// What a background command is set apart from the next one by: the `&` is a
/// separator already.
fn more_after_line() -> Thunk {
    exp(AFTER_KEYWORD, None, more(Position::Line))
}

/// Another statement, or the end of the block.
fn more(position: Position) -> Thunk {
    branch(vec![
        pass(
            |context: &mut Context| context.begin_list(false) && context.begin_command(),
            statement(),
        ),
        closing(position),
    ])
}

/// What the end of a block is written after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Position {
    Command,
    Semicolon,
    Line,
}

/// Whatever ends the innermost block, or moves on to its next part.
fn closing(position: Position) -> Thunk {
    let brackets = later(|| CLOSING.clone());

    match position {
        // A keyword is only one at the start of a command.
        Position::Command => dynamic(move |context: &Context| match context.block() {
            None => vec![Thunk::terminal()],
            Some(Block::Subshell | Block::Substitution { .. }) => vec![closed(r"[ \t]*\)")],
            Some(Block::Case { .. }) => vec![end_of_pattern(r"[ \t]*")],
            Some(_) => Vec::new(),
        }),
        // `; ;;` is an error.
        Position::Semicolon => guard(
            |context: &Context| !matches!(context.block(), Some(Block::Case { .. })),
            brackets,
        ),
        Position::Line => brackets,
    }
}

/// `closing`, where a command could start.
fn build_closing() -> Thunk {
    let then = exp(
        format!("then{AFTER_KEYWORD}"),
        step(Context::enter_then),
        statement(),
    );
    let elif = exp(
        format!("elif{AFTER_KEYWORD}"),
        step(|context| context.enter_alternative(Branch::Condition)),
        statement(),
    );
    let otherwise = exp(
        format!("else{AFTER_KEYWORD}"),
        step(|context| context.enter_alternative(Branch::Else)),
        statement(),
    );
    let run = exp(
        format!("do{AFTER_KEYWORD}"),
        step(Context::enter_do),
        statement(),
    );

    let fi = closed("fi");
    let done = closed("done");
    let brace = closed(r"\}");
    let paren = closed(r"\)");
    let next_pattern = end_of_pattern("");

    dynamic(move |context: &Context| match context.block() {
        None => vec![Thunk::terminal()],
        Some(Block::Group | Block::Function { .. }) => vec![brace.clone()],
        Some(Block::Subshell | Block::Substitution { .. }) => vec![paren.clone()],
        Some(Block::Case { .. }) => vec![next_pattern.clone()],
        Some(Block::If { branch, .. }) => match branch {
            Branch::Condition => vec![then.clone()],
            Branch::Then => vec![elif.clone(), otherwise.clone(), fi.clone()],
            Branch::Else => vec![fi.clone()],
        },
        Some(Block::Loop { stage, .. }) => match stage {
            Stage::Condition => vec![run.clone()],
            Stage::Body => vec![done.clone()],
        },
    })
}

/// Close the innermost block, and go on with what it interrupted.
fn closed(pattern: &'static str) -> Thunk {
    exp(
        pattern,
        step(Context::close),
        dynamic(|context: &Context| vec![context.resumed()]),
    )
}

/// `;;`, and then another pattern or the end of the `case`.
pub fn end_of_pattern(lead: &'static str) -> Thunk {
    exp(
        format!("{lead};;{LINES}"),
        step(Context::leave_pattern),
        later(|| branch(vec![branches(), closed("esac")])),
    )
}

/// ```text
/// <redirection> := (< | > | >> | 2> | 2>> | &> | &>> | >|) <word> | <<< <word>
///                | < <(<commands>) | <document> | 2>&1 | >&2 | 1>&2
/// ```
fn redirections() -> Thunk {
    let end = |is_there| {
        pass(
            move |context: &mut Context| context.end_redirection(is_there),
            tail(),
        )
    };

    let begin = || step(Context::begin_redirection);

    branch(vec![
        exp(
            format!(r"{BLANK}(2>&1|1?>&2)"),
            step(Context::divert),
            tail(),
        ),
        exp(
            format!(r"{BLANK}([1&]?>|[1&]?>>|>\|)[ \t]*"),
            step(|context| context.divert() && context.begin_redirection()),
            word("", Style::Single, end(false)),
        ),
        exp(
            format!(r"{BLANK}(2>|2>>|<)[ \t]*"),
            begin(),
            word("", Style::Single, end(false)),
        ),
        exp(
            format!(r"{BLANK}<<<[ \t]*"),
            begin(),
            word("", Style::Whole, end(true)),
        ),
        // What it reads from is a command, which is always there.
        exp(
            format!(r"{BLANK}<[ \t]+"),
            begin(),
            process("<".to_string(), end(true)),
        ),
        document(),
    ])
}

/// `> file` on its own, which empties it.
pub fn emptying() -> Thunk {
    exp(
        r">>?[ \t]*",
        step(Context::begin_redirection),
        word(
            "",
            Style::Single,
            pass(
                |context: &mut Context| context.end_redirection(false),
                tail(),
            ),
        ),
    )
}
