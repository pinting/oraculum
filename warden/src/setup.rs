//! The screen that opens when warden is run for the first time.

use std::path::PathBuf;

use anyhow::{Context, Result};
use dialoguer::theme::ColorfulTheme;
use dialoguer::{Input, Select};

use crate::hub::{self, Source};
use crate::language::Name;
use crate::settings::Settings;

/// Models that follow instructions well enough, smallest first. A file of four
/// bits is as small as it gets: with two they lose the thread.
pub const MODELS: &[(&str, &str)] = &[
    (
        "Qwen 2.5 Coder 3B, 2.0 GB",
        "Qwen/Qwen2.5-Coder-3B-Instruct-GGUF/blob/main/qwen2.5-coder-3b-instruct-q4_k_m.gguf",
    ),
    ("Gemma 4 E2B, 2.4 GB", hub::DEFAULT_MODEL),
    (
        "Qwen 3.5 4B, 2.7 GB",
        "unsloth/Qwen3.5-4B-GGUF/blob/main/Qwen3.5-4B-UD-Q4_K_XL.gguf",
    ),
    (
        "Gemma 4 E4B, 3.9 GB",
        "unsloth/gemma-4-E4B-it-qat-GGUF/blob/main/gemma-4-E4B-it-qat-UD-Q4_K_XL.gguf",
    ),
    (
        "Qwen 3.5 9B, 5.6 GB",
        "unsloth/Qwen3.5-9B-GGUF/blob/main/Qwen3.5-9B-UD-Q4_K_XL.gguf",
    ),
    (
        "Gemma 4 12B, 6.3 GB",
        "unsloth/gemma-4-12B-it-qat-GGUF/blob/main/gemma-4-12B-it-qat-UD-Q4_K_XL.gguf",
    ),
];

/// Ask for everything there is to settle, starting out from `current`.
pub fn ask(current: Option<&Settings>) -> Result<Settings> {
    eprintln!("Welcome to warden. `warden setup` opens this again.\n");

    let model = ask_model(current)?;
    let language = ask_language(current)?;

    let schema = match language {
        Name::Sql => Some(ask_schema(current)?),
        Name::Bash => current.and_then(|settings| settings.schema.clone()),
    };

    let execute = match language {
        Name::Bash => ask_execute(current)?,
        // There is no database to run it on.
        Name::Sql => false,
    };

    Ok(Settings {
        model,
        language,
        execute,
        schema,
    })
}

/// Have one of `items` picked, by its position.
fn pick(prompt: &str, items: &[String], default: usize) -> Result<usize> {
    Ok(Select::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(items)
        .default(default)
        .max_length(15)
        .interact()?)
}

fn ask_model(current: Option<&Settings>) -> Result<String> {
    let mut models: Vec<(String, String)> = MODELS
        .iter()
        .map(|(label, model)| (label.to_string(), model.to_string()))
        .collect();

    let mut default = models
        .iter()
        .position(|(_, model)| model == hub::DEFAULT_MODEL)
        .unwrap_or_default();

    if let Some(settings) = current {
        let known = models
            .iter()
            .position(|(_, model)| *model == settings.model);

        default = known.unwrap_or_else(|| {
            models.insert(0, (settings.model.clone(), settings.model.clone()));

            0
        });
    }

    let items: Vec<String> = models
        .iter()
        .map(|(label, _)| label.clone())
        .chain([
            "Search Hugging Face".to_string(),
            "Enter a path or a Hugging Face link".to_string(),
        ])
        .collect();

    loop {
        let picked = pick("Which model?", &items, default)?;

        if let Some((_, model)) = models.get(picked) {
            return Ok(model.clone());
        }

        if picked > models.len() {
            return enter_model();
        }

        match search_model() {
            Ok(Some(model)) => return Ok(model),
            Ok(None) => {}
            // Hugging Face being out of reach is no reason to leave.
            Err(error) => eprintln!("{error:#}"),
        }
    }
}

/// Look for a model on Hugging Face. `None` goes back to the list.
fn search_model() -> Result<Option<String>> {
    let query: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Search for")
        .interact_text()?;

    let found = hub::search(&query)?;

    if found.is_empty() {
        eprintln!("There is no GGUF model called {query:?}.");

        return Ok(None);
    }

    let back = || "Go back".to_string();
    let repositories: Vec<String> = found.iter().cloned().chain([back()]).collect();
    let picked = pick("Which one?", &repositories, 0)?;

    let Some(repository) = found.get(picked) else {
        return Ok(None);
    };

    let files = hub::files(repository)?;

    if files.is_empty() {
        eprintln!("{repository} has no file that can be used.");

        return Ok(None);
    }

    let items: Vec<String> = files
        .iter()
        .map(|(file, size)| format!("{file}, {}", hub::format_bytes(*size)))
        .chain([back()])
        .collect();

    // The smallest are too coarse to be of use.
    let default = files
        .iter()
        .position(|(file, _)| file.to_lowercase().contains("q4_"))
        .unwrap_or_default();

    let picked = pick("Which file?", &items, default)?;

    Ok(files
        .get(picked)
        .map(|(file, _)| format!("{repository}/blob/main/{file}")))
}

fn enter_model() -> Result<String> {
    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Path or link")
        .validate_with(|text: &String| check_model(text))
        .interact_text()?;

    match Source::parse(&model)? {
        // It has to be found from anywhere.
        Source::Local(path) => Ok(path.canonicalize()?.display().to_string()),
        Source::HuggingFace(reference) => Ok(reference.to_string()),
    }
}

fn check_model(text: &str) -> Result<(), String> {
    match Source::parse(text) {
        Ok(Source::Local(path)) if !path.is_file() => {
            Err(format!("there is no file at {}", path.display()))
        }
        Ok(_) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn ask_language(current: Option<&Settings>) -> Result<Name> {
    let languages = [Name::Bash, Name::Sql];
    let default = current.map_or(Name::Bash, |settings| settings.language);

    let picked = pick(
        "Which language, unless told otherwise?",
        &["Bash".to_string(), "SQL".to_string()],
        languages
            .iter()
            .position(|language| *language == default)
            .unwrap_or_default(),
    )?;

    Ok(languages[picked])
}

fn ask_schema(current: Option<&Settings>) -> Result<PathBuf> {
    let theme = ColorfulTheme::default();
    let mut input = Input::with_theme(&theme)
        .with_prompt("Schema, as a .sql or .json file")
        .validate_with(|text: &String| {
            Name::Sql
                .configuration(Some(&hub::expand(text)))
                .map(|_| ())
                .map_err(|error| format!("{error:#}"))
        });

    if let Some(schema) = current.and_then(|settings| settings.schema.as_ref()) {
        input = input.with_initial_text(schema.display().to_string());
    }

    hub::expand(&input.interact_text()?)
        .canonicalize()
        .context("the schema is gone")
}

fn ask_execute(current: Option<&Settings>) -> Result<bool> {
    let picked = pick(
        "What to do with a command?",
        &[
            "Print it".to_string(),
            "Print it, and run it if YES is typed".to_string(),
        ],
        usize::from(current.is_some_and(|settings| settings.execute)),
    )?;

    Ok(picked == 1)
}
