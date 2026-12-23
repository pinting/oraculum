//! What the model is told.
//!
//! The parser holds the model to the rules whether it knows them or not. It
//! still does better work when it knows what there is: a mask can keep it from
//! naming a column that does not exist, but not tell it which one was meant.

use serde_json::Value;

use crate::language::Name;

/// More commands than this say nothing a model could use. A desktop has
/// thousands, and it knows the common ones by name.
const COMMANDS: usize = 200;

/// `request`, along with the world it is about.
pub fn build(name: Name, config: &Value, request: &str) -> String {
    let (kind, world) = match name {
        Name::Sql => (
            "one SQL SELECT statement that ends in a semicolon",
            schema(config),
        ),
        Name::Bash => ("one Bash script", system(config)),
    };

    format!(
        "{world}\n\n{request}\n\nAnswer with {kind} and nothing else: no explanation, no Markdown."
    )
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

    text + "\nAny other variable has to be assigned before it is read."
}
