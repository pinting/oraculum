//! The command line; see `warden --help`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Args, Parser as Arguments, Subcommand};
use common::{trace, IndexFactory, TokenId, Vocabulary};
use warden::debug::Debugger;
#[cfg(feature = "llama")]
use warden::hub;
use warden::language::Name;
use warden::vocabulary;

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

    /// A local GGUF file, or a Hugging Face model reference.
    #[arg(short, long, value_name = "MODEL", default_value = hub::DEFAULT_MODEL)]
    model: String,

    /// Where the model's vocabulary is saved in tiktoken format
    /// [default: vocabulary.tiktoken].
    #[arg(long, value_name = "FILE")]
    vocabulary: Option<PathBuf>,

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

    /// Use the vocabulary of this local GGUF file or Hugging Face model, and
    /// update the vocabulary file from it.
    #[cfg(feature = "llama")]
    #[arg(short, long, value_name = "MODEL")]
    model: Option<String>,

    /// A vocabulary in tiktoken format [default: vocabulary.tiktoken].
    #[arg(long, value_name = "FILE")]
    vocabulary: Option<PathBuf>,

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
    let vocabulary = debug_vocabulary(&arguments)?;

    let indexes = index(vocabulary, &arguments.engine)?;
    let parser = name.language().open(&config, indexes.clone())?;

    Debugger::new(parser, indexes.vocabulary().clone())
        .run(io::stdin().lock(), &mut io::stdout().lock())?;

    Ok(())
}

fn debug_vocabulary(arguments: &Debug) -> Result<Vocabulary<TokenId>> {
    #[cfg(feature = "llama")]
    if let Some(spec) = &arguments.model {
        let path = hub::resolve(spec)?;
        let vocabulary = warden::llama::Model::load_vocabulary(&path)?.vocabulary();

        sync_vocabulary(arguments.vocabulary.as_deref(), &vocabulary)?;

        return Ok(vocabulary);
    }

    if let Some(path) = &arguments.vocabulary {
        return vocabulary::read(path, arguments.eos_id);
    }

    let default = Path::new(vocabulary::DEFAULT_PATH);

    if default.is_file() {
        return vocabulary::read(default, arguments.eos_id);
    }

    #[cfg(feature = "llama")]
    {
        let path = hub::resolve(hub::DEFAULT_MODEL)?;
        let vocabulary = warden::llama::Model::load_vocabulary(&path)?.vocabulary();

        sync_vocabulary(None, &vocabulary)?;

        Ok(vocabulary)
    }

    #[cfg(not(feature = "llama"))]
    vocabulary::read(default, arguments.eos_id)
}

#[cfg(feature = "llama")]
fn generate(arguments: Generate) -> Result<ExitCode> {
    use warden::generate::{generate, Ending};
    use warden::llama::{Model, Options};
    use warden::prompt;

    let name = arguments.world.language;
    let config = name.configuration(arguments.world.config.as_deref())?;

    let path = hub::resolve(&arguments.model)?;
    let model = Model::load(&path, arguments.gpu_layers)?;
    let vocab = model.vocabulary();

    sync_vocabulary(arguments.vocabulary.as_deref(), &vocab)?;

    let indexes = index(vocab, &arguments.engine)?;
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

#[cfg(feature = "llama")]
fn sync_vocabulary(explicit: Option<&Path>, vocab: &Vocabulary<TokenId>) -> Result<()> {
    match explicit {
        Some(path) => {
            if vocabulary::update(path, vocab)? {
                eprintln!("Updated {}", path.display());
            }
        }
        None => {
            let path = Path::new(vocabulary::DEFAULT_PATH);

            match vocabulary::update(path, vocab) {
                Ok(true) => eprintln!("Updated {}", path.display()),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("Warning: could not update {}: {error:#}", path.display());
                }
            }
        }
    }

    Ok(())
}

fn index(vocabulary: Vocabulary<TokenId>, engine: &Engine) -> Result<Arc<IndexFactory>> {
    if engine.trace {
        trace::enable(|block| eprintln!("{block}"));
    }

    IndexFactory::new(Arc::new(vocabulary), engine.workers).context("the vocabulary is empty")
}
