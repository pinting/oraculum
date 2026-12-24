//! What the model is told.
//!
//! The parser holds the model to the rules whether it knows them or not. It
//! still does better work when it knows what there is: a mask can keep it from
//! naming a column that does not exist, but not tell it which one was meant.

use std::collections::VecDeque;

use serde_json::Value;

use crate::language::Name;

/// More commands than this say nothing a model could use. A desktop has
/// thousands, and it knows the common ones by name.
const COMMANDS: usize = 200;

/// How many files are named. What is near comes first.
const FILES: usize = 200;

/// `request`, along with the world it is about.
pub fn build(name: Name, config: &Value, request: &str) -> String {
    let (kind, world) = match name {
        Name::Sql => (
            "one SQL SELECT statement that ends in a semicolon",
            schema(config),
        ),
        Name::Bash => (
            "the shortest Bash command or script that does it",
            system(config),
        ),
    };

    format!(
        "{world}\n\n{request}\n\nAnswer with {kind}, in a code block and with nothing else around it."
    )
}

/// What the answer is made to start with. Models are used to writing code in a
/// block, and the smaller ones lose their way when they are kept from it.
pub fn opening(name: Name) -> &'static str {
    match name {
        Name::Sql => "```sql\n",
        Name::Bash => "```bash\n",
    }
}

fn schema(config: &Value) -> String {
    match config["ddl"].as_str() {
        Some(ddl) => format!("The database has this schema:\n\n{}", ddl.trim()),
        None => format!("The database has this schema:\n\n{config:#}"),
    }
}

fn system(config: &Value) -> String {
    let variables: Vec<&str> = config["variables"]
        .as_object()
        .map(|variables| variables.keys().map(String::as_str).collect())
        .unwrap_or_default();

    let binaries: Vec<&str> = config["binaries"]
        .as_array()
        .map(|binaries| binaries.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let mut text = format!(
        "These variables are set, and may be read but not assigned: {}.",
        variables.join(" ")
    );

    if binaries.len() <= COMMANDS {
        text += &format!("\nThese commands are installed: {}.", binaries.join(" "));
    }

    text += "\nAny other variable has to be assigned before it is read.";
    text += "\nInput, arguments and the output of a command are text until they are \
        checked: after [[ $x =~ ^[0-9]+$ ]] || exit 1 there may be a $((10#$x)).";

    let counts: Vec<&str> = config["counts"]
        .as_array()
        .map(|counts| counts.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    if !counts.is_empty() {
        text += &format!(" These print a number: {}.", counts.join(", "));
    }

    let (files, is_all) = files(&config["directory"]);

    if !files.is_empty() {
        let which = match is_all {
            true => "The current directory contains",
            false => "Among others, the current directory contains",
        };

        text += &format!("\n{which}:\n\n{}", files.join("\n"));
    }

    text
}

/// The files of a directory by the way to them, those of an outer one before
/// those of the ones in it, and whether that is all of them.
fn files(directory: &Value) -> (Vec<String>, bool) {
    let mut files = Vec::new();
    let mut pending = VecDeque::from([(String::new(), directory)]);

    while let Some((path, directory)) = pending.pop_front() {
        for (name, entry) in directory.as_object().into_iter().flatten() {
            if files.len() == FILES {
                return (files, false);
            }

            if entry.is_object() {
                files.push(format!("{path}{name}/"));
                pending.push_back((format!("{path}{name}/"), entry));
            } else {
                files.push(format!("{path}{name}"));
            }
        }
    }

    (files, true)
}
