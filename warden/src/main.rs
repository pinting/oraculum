//! The command line; see `warden --help`.

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser as Arguments, Subcommand};
use common::{trace, IndexFactory, TokenId, Vocabulary};
use serde_json::Value;
use warden::debug::Debugger;
use warden::generate::{generate, Ending};
use warden::language::Name;
use warden::llama::{Model, Options};
use warden::settings::{self, Settings};
use warden::{hub, prompt, run, setup};

/// Has a language model write a command, and holds it to the language.
///
///     warden Count all the files in this directory
#[derive(Arguments)]
#[command(version, verbatim_doc_comment, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    write: Request,
}

#[derive(Subcommand)]
enum Command {
    /// Choose the model, the language and whether to run what was written.
    Setup,
    /// Write it yourself, and be shown what may come next.
    Debug(Debug),
    /// Print the configuration a language starts with.
    Config(World),
}

/// The language, and what it is written against.
#[derive(Args)]
struct World {
    /// The language, if not the one that was set up.
    #[arg(short, long, value_name = "NAME")]
    language: Option<Name>,

    /// A JSON configuration, or a .sql schema. Bash looks at this system if
    /// there is none.
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,
}

#[derive(Args)]
struct Engine {
    /// A local GGUF file or a Hugging Face model, if not the one that was set
    /// up.
    #[arg(short, long, value_name = "MODEL")]
    model: Option<String>,

    /// Threads the token indexes are built and walked on.
    #[arg(long, value_name = "N", default_value_t = 4)]
    workers: usize,

    /// Print the state of the parser to stderr whenever it changes.
    #[arg(long)]
    trace: bool,
}

#[derive(Args)]
struct Request {
    #[command(flatten)]
    world: World,

    #[command(flatten)]
    engine: Engine,

    /// Offer to run it. A `y` does, or an upper case `Y` if it may delete or
    /// change something.
    #[arg(short = 'x', long, conflicts_with = "print")]
    execute: bool,

    /// Only print it, whatever was set up.
    #[arg(short, long)]
    print: bool,

    /// The most tokens to write.
    #[arg(long, value_name = "N", default_value_t = 512)]
    max_tokens: usize,

    /// Zero always takes the likeliest token.
    #[arg(long, value_name = "T", default_value_t = 0.0)]
    temperature: f32,

    #[arg(long, value_name = "P", default_value_t = 0.9)]
    top_p: f32,

    #[arg(long, value_name = "N", default_value_t = 0)]
    seed: u32,

    /// The longest prompt and answer together, in tokens.
    #[arg(long, value_name = "N", default_value = "8192")]
    context: std::num::NonZeroU32,

    /// Threads the model runs on.
    #[arg(long, value_name = "N", default_value_t = 4)]
    threads: i32,

    /// Layers of the model to keep on the GPU, in a build that can use one.
    #[arg(long, value_name = "N", default_value_t = 999)]
    gpu_layers: u32,

    /// What to write, in plain words. Options go before it.
    #[arg(trailing_var_arg = true)]
    request: Vec<String>,
}

#[derive(Args)]
struct Debug {
    #[command(flatten)]
    world: World,

    #[command(flatten)]
    engine: Engine,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        Some(Command::Setup) => set_up().map(|_| ExitCode::SUCCESS),
        Some(Command::Debug(arguments)) => debug(arguments).map(|()| ExitCode::SUCCESS),
        Some(Command::Config(world)) => print_config(world).map(|()| ExitCode::SUCCESS),
        None => write(cli.write),
    };

    result.unwrap_or_else(|error| {
        eprintln!("Error: {error:#}");

        ExitCode::FAILURE
    })
}

/// Open the setup screen, and keep what comes of it.
fn set_up() -> Result<Settings> {
    let path = settings::path()?;

    // One that makes no sense is about to be replaced.
    let current = Settings::load(&path).unwrap_or_default();
    let settings = setup::ask(current.as_ref())?;

    settings.save(&path)?;
    eprintln!("Saved to {}\n", path.display());

    Ok(settings)
}

/// What was set up, which is done now if it never was and there is somebody to
/// ask.
fn settings() -> Result<Option<Settings>> {
    if let Some(settings) = Settings::load(&settings::path()?)? {
        return Ok(Some(settings));
    }

    match io::stdin().is_terminal() && io::stderr().is_terminal() {
        true => set_up().map(Some),
        false => Ok(None),
    }
}

impl World {
    fn language(&self, settings: Option<&Settings>) -> Result<Name> {
        self.language
            .or(settings.map(|settings| settings.language))
            .context("there is no language set up: use --language, or run `warden setup`")
    }

    fn configuration(&self, language: Name, settings: Option<&Settings>) -> Result<Value> {
        let schema = settings
            .and_then(|settings| settings.schema.as_deref())
            .filter(|_| language == Name::Sql);

        language.configuration(self.config.as_deref().or(schema))
    }
}

impl Engine {
    /// The file of the model, which is downloaded if it has to be.
    fn model(&self, settings: Option<&Settings>) -> Result<PathBuf> {
        let model = self
            .model
            .as_deref()
            .or(settings.map(|settings| settings.model.as_str()))
            .unwrap_or(hub::DEFAULT_MODEL);

        hub::resolve(model)
    }

    fn index(&self, vocabulary: Vocabulary<TokenId>) -> Result<Arc<IndexFactory>> {
        if self.trace {
            trace::enable(|block| eprintln!("{block}"));
        }

        IndexFactory::new(Arc::new(vocabulary), self.workers).context("the vocabulary is empty")
    }
}

fn print_config(world: World) -> Result<()> {
    // Nothing is asked for something to be piped elsewhere.
    let settings = Settings::load(&settings::path()?)?;
    let language = world.language(settings.as_ref())?;
    let config = world.configuration(language, settings.as_ref())?;

    // Whoever reads this may have seen enough before the end.
    match writeln!(io::stdout(), "{config:#}") {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

fn debug(arguments: Debug) -> Result<()> {
    let settings = settings()?;
    let language = arguments.world.language(settings.as_ref())?;
    let config = arguments.world.configuration(language, settings.as_ref())?;

    let path = arguments.engine.model(settings.as_ref())?;
    let vocabulary = Model::load_vocabulary(&path)?.vocabulary();

    let indexes = arguments.engine.index(vocabulary)?;
    let parser = language.language().open(&config, indexes.clone())?;

    Debugger::new(parser, indexes.vocabulary().clone())
        .run(io::stdin().lock(), &mut io::stdout().lock())?;

    Ok(())
}

fn write(arguments: Request) -> Result<ExitCode> {
    let settings = settings()?;
    let settings = settings.as_ref();
    let request = arguments.request.join(" ");

    if request.trim().is_empty() {
        bail!("there is nothing to write: try `warden Count all the files in this directory`");
    }

    let language = arguments.world.language(settings)?;
    let config = arguments.world.configuration(language, settings)?;

    if arguments.execute && !language.can_run() {
        bail!("{} cannot be run from here", language.language().name());
    }

    let execute = language.can_run()
        && !arguments.print
        && (arguments.execute || settings.is_some_and(|settings| settings.execute));

    let path = arguments.engine.model(settings)?;
    let model = Model::load(&path, arguments.gpu_layers)?;
    let indexes = arguments.engine.index(model.vocabulary())?;
    let mut parser = language.language().open(&config, indexes.clone())?;

    let mut answer = model.answer(
        &prompt::build(language, &config, &request),
        prompt::opening(language),
        Options {
            context: arguments.context,
            threads: arguments.threads,
            temperature: arguments.temperature,
            top_p: arguments.top_p,
            seed: arguments.seed,
        },
    )?;

    // Only the text goes to stdout, so it can be sent somewhere.
    let mut stdout = io::stdout();

    // Blanks are held back until something follows them.
    let mut blanks = String::new();

    let ending = generate(
        parser.as_mut(),
        indexes.vocabulary(),
        &mut answer,
        arguments.max_tokens,
        |piece| {
            blanks += piece;

            let end = blanks.trim_end().len();
            let text: String = blanks.drain(..end).collect();

            print!("{text}");
            let _ = stdout.flush();
        },
    )?;

    println!();

    if ending == Ending::CutShort {
        bail!(
            "unfinished after {} tokens; see --max-tokens",
            arguments.max_tokens
        );
    }

    match execute {
        true => run::offer(&parser.text(), parser.is_dangerous()),
        false => Ok(ExitCode::SUCCESS),
    }
}
