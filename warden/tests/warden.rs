//! Warden without a model: a sampler that answers from a script or from chance,
//! and a debugger that is typed at.

use std::sync::Arc;

use anyhow::Result;
use common::testing::indexes;
use common::{Parser, TokenId, Vocabulary};
use serde_json::json;
use warden::debug::{Debugger, Next};
use warden::generate::{generate, Ending, Sampler};
use warden::language::Name;
use warden::prompt;

const SCHEMA: &str = "CREATE TABLE users (id BIGINT PRIMARY KEY, email TEXT);";

fn sql() -> (Box<dyn Parser>, Arc<Vocabulary<TokenId>>) {
    open(Name::Sql, json!({ "ddl": SCHEMA }))
}

fn bash() -> (Box<dyn Parser>, Arc<Vocabulary<TokenId>>) {
    let config = json!({"variables": {"HOME": "string"}, "binaries": ["echo", "ls"]});

    open(Name::Bash, config)
}

fn open(name: Name, config: serde_json::Value) -> (Box<dyn Parser>, Arc<Vocabulary<TokenId>>) {
    let indexes = indexes([
        SCHEMA,
        "SELECT email FROM users;",
        "users",
        "for file in *; do ls \"$file\"; done",
    ]);
    let parser = name.language().open(&config, indexes.clone()).unwrap();

    (parser, indexes.vocabulary().clone())
}

/// Wants to write `text`, whatever is permitted, and takes the longest token
/// that gets it there. Where it is refused it stops wanting anything.
struct Insists {
    text: &'static str,
    vocabulary: Arc<Vocabulary<TokenId>>,
    refused: bool,
}

impl Sampler for Insists {
    fn sample(&mut self, permitted: &[TokenId], parser: &dyn Parser) -> Result<TokenId> {
        let mut wanted: Vec<TokenId> = (1..=self.text.len())
            .filter_map(|end| self.vocabulary.get_id_by_token(self.text.get(..end)?))
            .collect();

        wanted.reverse();

        let wanted = parser
            .permitted_among(&wanted)
            .first()
            .and_then(|id| Some((*id, self.vocabulary.get_token_by_id(*id)?)));

        if let Some((id, token)) = wanted {
            self.text = &self.text[token.len()..];

            return Ok(id);
        }

        self.refused |= !self.text.is_empty();

        Ok(permitted[0])
    }
}

fn insist(
    (mut parser, vocabulary): (Box<dyn Parser>, Arc<Vocabulary<TokenId>>),
    text: &'static str,
    limit: usize,
) -> (String, Ending, bool) {
    let mut sampler = Insists {
        text,
        vocabulary: vocabulary.clone(),
        refused: false,
    };
    let mut written = String::new();

    let ending = generate(parser.as_mut(), &vocabulary, &mut sampler, limit, |piece| {
        written += piece
    })
    .unwrap();

    assert_eq!(written, parser.text());

    (written, ending, sampler.refused)
}

#[test]
fn a_legal_text_is_written_in_whole_tokens() {
    let text = "SELECT email FROM users;";
    assert_eq!(
        insist(sql(), text, 100),
        (text.to_string(), Ending::Complete, false)
    );

    let text = "for file in *; do ls \"$file\"; done";
    let (written, _, refused) = insist(bash(), text, 100);
    assert!(written.starts_with(text) && !refused);
}

#[test]
fn a_model_that_insists_is_refused() {
    let (written, _, refused) = insist(sql(), "SELECT password FROM users;", 12);
    assert!(refused && !written.contains("password "), "{written}");

    let (written, _, refused) = insist(bash(), "echo $SECRET", 12);
    assert!(refused && !written.contains("$SECRET"), "{written}");
}

#[test]
fn a_limit_cuts_it_short() {
    let (written, ending, _) = insist(sql(), "SELECT email FROM users;", 2);

    assert!("SELECT email FROM users;".starts_with(&written));
    assert_eq!(ending, Ending::CutShort);
}

#[test]
fn a_tab_completes_what_there_is_one_way_to_finish() {
    let (parser, vocabulary) = sql();
    let mut debugger = Debugger::new(parser, vocabulary);

    debugger.enter("SEL\t");
    assert_eq!(debugger.text(), "SELECT");

    debugger.enter(" email FROM us\t");
    assert_eq!(debugger.text(), "SELECT email FROM users");

    let (answer, _) = debugger.enter(";");
    assert!(
        answer.starts_with("[complete] SELECT email FROM users;"),
        "{answer}"
    );
}

#[test]
fn a_refused_line_changes_nothing_and_says_where() {
    let (parser, vocabulary) = sql();
    let mut debugger = Debugger::new(parser, vocabulary);

    debugger.enter("SELECT ");

    let (answer, next) = debugger.enter("email FROM posts");
    assert!(
        answer.contains("Refused \"p\" after \"SELECT email FROM \""),
        "{answer}"
    );
    assert!(answer.contains(":users"), "{answer}");
    assert_eq!(next, Next::Continue);
    assert_eq!(debugger.text(), "SELECT ");
}

#[test]
fn steps_can_be_picked_and_taken_back() {
    let (parser, vocabulary) = sql();
    let mut debugger = Debugger::new(parser, vocabulary);

    debugger.enter("SELECT email FROM ");

    let (list, _) = debugger.enter(":find users");
    assert!(list.contains("1:users"), "{list}");

    debugger.enter(":1");
    assert_eq!(debugger.text(), "SELECT email FROM users");
    assert!(debugger.enter(":99").0.contains("no suggestion"));

    debugger.enter(":undo");
    assert_eq!(debugger.text(), "SELECT email FROM ");

    debugger.enter(":reset");
    assert_eq!(debugger.text(), "");

    assert_eq!(debugger.enter(":quit").1, Next::Quit);
}

#[test]
fn a_session_is_read_line_by_line() {
    let (parser, vocabulary) = bash();
    let mut output = Vec::new();

    Debugger::new(parser, vocabulary)
        .run(&b"x=1\n:nl\necho $x\n:quit\nls\n"[..], &mut output)
        .unwrap();

    let output = String::from_utf8(output).unwrap();
    assert!(output.ends_with("> x=1\necho $x\n"), "{output}");
}

#[test]
fn the_model_is_told_what_there_is() {
    let config = json!({ "ddl": SCHEMA });
    let told = prompt::build(Name::Sql, &config, "Every email.");
    assert!(told.contains(SCHEMA) && told.contains("Every email."));

    let config = json!({
        "variables": {"HOME": "string"},
        "binaries": ["ls"],
        "directory": {"src": {"main.rs": "file"}, "run.sh": "executable"},
    });

    let told = prompt::build(Name::Bash, &config, "List it.");
    assert!(told.contains("HOME") && told.contains("ls"));
    assert!(told.contains("\nrun.sh\nsrc/\nsrc/main.rs\n"), "{told}");
}

#[test]
fn sql_cannot_do_without_a_schema() {
    let error = Name::Sql.configuration(None).unwrap_err().to_string();

    assert!(error.contains("--config"), "{error}");
    assert!(Name::Bash.configuration(None).is_ok());
}

#[test]
fn model_references_are_classified() {
    use std::path::PathBuf;
    use warden::hub::{Reference, Source, DEFAULT_MODEL};

    let expected = Source::HuggingFace(Reference {
        owner: "unsloth".to_string(),
        repo: "gemma-4-E2B-it-qat-GGUF".to_string(),
        revision: "main".to_string(),
        filename: "gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf".to_string(),
    });

    for spec in [
        DEFAULT_MODEL,
        "unsloth/gemma-4-E2B-it-qat-GGUF/resolve/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
        "https://huggingface.co/unsloth/gemma-4-E2B-it-qat-GGUF/blob/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
        "https://huggingface.co/unsloth/gemma-4-E2B-it-qat-GGUF/resolve/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf?download=true",
        "https://hf.co/unsloth/gemma-4-E2B-it-qat-GGUF/blob/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
        "hf://unsloth/gemma-4-E2B-it-qat-GGUF/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
        "unsloth/gemma-4-E2B-it-qat-GGUF:gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
        "unsloth/gemma-4-E2B-it-qat-GGUF/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf",
    ] {
        assert_eq!(Source::parse(spec).unwrap(), expected, "{spec}");
    }

    assert_eq!(
        Source::parse("unsloth/gemma-4-E2B-it-qat-GGUF/blob/abc123/MTP/model.gguf").unwrap(),
        Source::HuggingFace(Reference {
            owner: "unsloth".to_string(),
            repo: "gemma-4-E2B-it-qat-GGUF".to_string(),
            revision: "abc123".to_string(),
            filename: "MTP/model.gguf".to_string(),
        })
    );

    assert_eq!(
        Source::parse("unsloth/gemma-4-E2B-it-qat-GGUF@v1:model.gguf").unwrap(),
        Source::HuggingFace(Reference {
            owner: "unsloth".to_string(),
            repo: "gemma-4-E2B-it-qat-GGUF".to_string(),
            revision: "v1".to_string(),
            filename: "model.gguf".to_string(),
        })
    );

    for local in [
        "model.gguf",
        "models/model.gguf",
        "./model.gguf",
        "/tmp/model.gguf",
    ] {
        assert_eq!(
            Source::parse(local).unwrap(),
            Source::Local(PathBuf::from(local)),
            "{local}"
        );
    }

    assert!(Source::parse("https://huggingface.co/unsloth/gemma-4-E2B-it-qat-GGUF").is_err());
}

#[test]
fn only_whole_models_that_write_are_offered() {
    use warden::hub::is_model;

    assert!(is_model("model-Q4_K_M.gguf") && is_model("sub/model.gguf"));

    for other in [
        "README.md",
        "mmproj-F16.gguf",
        "MTP/mtp-model-F16.gguf",
        "model-00001-of-00003.gguf",
    ] {
        assert!(!is_model(other), "{other}");
    }

    for (_, model) in warden::setup::MODELS {
        let source = warden::hub::Source::parse(model).unwrap();
        assert!(matches!(source, warden::hub::Source::HuggingFace(_)));
    }
}

/// What is asked, and what comes of `answer`.
fn ask(answer: &str) -> (bool, String) {
    let mut output = Vec::new();
    let is_confirmed = warden::run::is_confirmed(answer.as_bytes(), &mut output).unwrap();

    (is_confirmed, String::from_utf8(output).unwrap())
}

#[test]
fn only_an_upper_case_yes_runs_a_command() {
    let question = "Type in yes in uppercase to execute\n";

    for answer in ["YES\n", "YES", "YES\r\n"] {
        assert_eq!(ask(answer), (true, question.to_string()), "{answer:?}");
    }

    for answer in [
        "",
        "\n",
        "y\n",
        "Y\n",
        "yes\n",
        "Yes\n",
        "YES!\n",
        "YES YES\n",
        "no\n",
        "\nYES\n",
    ] {
        let canceled = format!("{question}Canceling execution\n");
        assert_eq!(ask(answer), (false, canceled), "{answer:?}");
    }
}

#[test]
fn a_command_answers_for_itself() {
    use std::process::ExitCode;
    use warden::run::run;

    // `ExitCode` can only be compared by what it prints.
    let is = |script: &str, code: u8| {
        let answer = format!("{:?}", run(script).unwrap());
        assert_eq!(answer, format!("{:?}", ExitCode::from(code)), "{script}");
    };

    is("true", 0);
    is("exit 3", 3);
    is("kill -9 $$", 1);
}

#[test]
fn nothing_is_run_unless_it_was_set_up() {
    use warden::settings::Settings;

    let text = r#"{"model": "model.gguf", "language": "bash"}"#;
    let settings: Settings = serde_json::from_str(text).unwrap();
    assert!(!settings.execute);

    assert!(Name::Bash.can_run() && !Name::Sql.can_run());
}

#[test]
fn settings_are_kept() {
    use warden::settings::Settings;

    let directory = std::env::temp_dir().join(format!("warden-settings-{}", std::process::id()));
    let path = directory.join("warden/settings.json");

    assert_eq!(Settings::load(&path).unwrap(), None);

    let settings = Settings {
        model: "model.gguf".to_string(),
        language: Name::Bash,
        execute: true,
        schema: None,
    };

    settings.save(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap(), Some(settings));

    std::fs::write(&path, "{}").unwrap();
    let error = Settings::load(&path).unwrap_err().to_string();
    assert!(error.contains("warden setup"), "{error}");

    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_model_is_spoken_to_by_its_own_template() {
    use warden::chat::{render, Tokens};

    let template = "\
{{ bos_token }}
{%- for message in messages %}
    {%- if message.get('tool_calls') %}{{ raise_exception('no tools') }}{% endif %}
<|turn>{{ message['role'] }}
{{ message['content'].strip() }}<turn|>
{% endfor %}
{% if add_generation_prompt %}<|turn>model
{% if enable_thinking %}<think>{% endif %}
{% endif %}";

    let tokens = Tokens {
        bos: "<bos>",
        eos: "<eos>",
    };

    assert_eq!(
        render(template, " Hi. ", tokens).unwrap(),
        "<bos><|turn>user\nHi.<turn|>\n<|turn>model\n"
    );

    assert!(render("{{ raise_exception('no') }}", "Hi.", tokens).is_err());
}
