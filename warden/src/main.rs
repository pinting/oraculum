//! The command line; see `warden --help`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Args, Parser as Arguments, Subcommand};
use common::{trace, IndexFactory, TokenId, Vocabulary};
use warden::debug::Debugger;
use warden::language::Name;

/// Keeps a language model inside a language.
#[derive(Arguments)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Have a model write something in a language.
    #[cfg(feature = "llama")]
    Generate(Generate),
    /// Write it yourself, and be shown what may come next.
    Debug(Debug),
    /// Print the configuration a language would start with.
    Config(World),
}

/// The language, and what it is written against.
#[derive(Args)]
struct World {
    language: Name,

    /// A JSON configuration, or a .sql schema. Bash looks at this system if
    /// there is none.
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,
}

#[derive(Args)]
struct Engine {
    /// Threads the token indexes are built and walked on.
    #[arg(long, value_name = "N", default_value_t = 4)]
    workers: usize,

    /// Print the state of the parser to stderr whenever it changes.
    #[arg(long)]
    trace: bool,
}

#[cfg(feature = "llama")]
#[derive(Args)]
struct Generate {
    #[command(flatten)]
    world: World,

    #[command(flatten)]
    engine: Engine,

    /// The model, in GGUF format.
    #[arg(short, long, value_name = "FILE")]
    model: PathBuf,

    /// What to write.
    #[arg(short, long, value_name = "TEXT")]
    prompt: String,

    /// The most tokens to write.
    #[arg(long, value_name = "N", default_value_t = 512)]
    max_tokens: usize,

    /// Zero always takes the likeliest token.
    #[arg(long, default_value_t = 0.7)]
    temperature: f32,

    #[arg(long, default_value_t = 0.9)]
    top_p: f32,

    #[arg(long, default_value_t = 0)]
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
}

#[derive(Args)]
struct Debug {
    #[command(flatten)]
    world: World,

    #[command(flatten)]
    engine: Engine,

    /// Use the vocabulary of this model rather than a file.
    #[cfg(feature = "llama")]
    #[arg(short, long, value_name = "FILE", conflicts_with = "vocabulary")]
    model: Option<PathBuf>,

    /// A vocabulary in tiktoken format.
    #[arg(long, value_name = "FILE", default_value = "vocabulary.tiktoken")]
    vocabulary: PathBuf,

    /// The token that vocabulary ends a text with.
    #[arg(long, value_name = "ID", default_value_t = 1)]
    eos_id: TokenId,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        #[cfg(feature = "llama")]
        Command::Generate(arguments) => generate(arguments),
        Command::Debug(arguments) => debug(arguments).map(|()| ExitCode::SUCCESS),
        Command::Config(world) => print_config(world).map(|()| ExitCode::SUCCESS),
    };

    result.unwrap_or_else(|error| {
        eprintln!("Error: {error:#}");

        ExitCode::FAILURE
    })
}

fn print_config(world: World) -> Result<()> {
    let config = world.language.configuration(world.config.as_deref())?;

    // Whoever reads this may have seen enough before the end.
    match writeln!(io::stdout(), "{config:#}") {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

fn debug(arguments: Debug) -> Result<()> {
    let name = arguments.world.language;
    let config = name.configuration(arguments.world.config.as_deref())?;

    #[cfg(feature = "llama")]
    let vocabulary = match &arguments.model {
        Some(path) => warden::llama::Model::load_vocabulary(path)?.vocabulary(),
        None => read_vocabulary(&arguments.vocabulary, arguments.eos_id)?,
    };
    #[cfg(not(feature = "llama"))]
    let vocabulary = read_vocabulary(&arguments.vocabulary, arguments.eos_id)?;

    let indexes = index(vocabulary, &arguments.engine)?;
    let parser = name.language().open(&config, indexes.clone())?;

    Debugger::new(parser, indexes.vocabulary().clone())
        .run(io::stdin().lock(), &mut io::stdout().lock())?;

    Ok(())
}

#[cfg(feature = "llama")]
fn generate(arguments: Generate) -> Result<ExitCode> {
    use warden::generate::{generate, Ending};
    use warden::llama::{Model, Options};
    use warden::prompt;

    let name = arguments.world.language;
    let config = name.configuration(arguments.world.config.as_deref())?;

    let model = Model::load(&arguments.model, arguments.gpu_layers)?;
    let indexes = index(model.vocabulary(), &arguments.engine)?;
    let mut parser = name.language().open(&config, indexes.clone())?;

    let mut answer = model.answer(
        &prompt::build(name, &config, &arguments.prompt),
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

    let ending = generate(
        parser.as_mut(),
        indexes.vocabulary(),
        &mut answer,
        arguments.max_tokens,
        |piece| {
            print!("{piece}");
            let _ = stdout.flush();
        },
    )?;

    println!();

    if ending == Ending::CutShort {
        eprintln!(
            "Error: unfinished after {} tokens; see --max-tokens",
            arguments.max_tokens
        );

        return Ok(ExitCode::FAILURE);
    }

    Ok(ExitCode::SUCCESS)
}

fn read_vocabulary(path: &Path, eos_id: TokenId) -> Result<Vocabulary<TokenId>> {
    path.to_str()
        .and_then(|path| Vocabulary::from_file_path(path, eos_id))
        .with_context(|| format!("cannot read a vocabulary from {}", path.display()))
}

fn index(vocabulary: Vocabulary<TokenId>, engine: &Engine) -> Result<Arc<IndexFactory>> {
    if engine.trace {
        trace::enable(|block| eprintln!("{block}"));
    }

    IndexFactory::new(Arc::new(vocabulary), engine.workers).context("the vocabulary is empty")
}
