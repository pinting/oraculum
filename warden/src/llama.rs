//! A model run by llama.cpp.
//!
//! The parser works on the model's own vocabulary, so a permitted token is one
//! the model can produce as it is. Anything else never becomes a candidate:
//! rather than pushing the scores of two hundred thousand tokens to minus
//! infinity, only the permitted ones are handed to the samplers.
//!
//! The parser cannot list every permitted token, because one may span several
//! pieces of the grammar. So it is also asked about the tokens the model likes
//! best, which are the only ones left out that could have been picked.

use std::num::NonZeroU32;
use std::path::Path;

use anyhow::{anyhow, bail, Context as _, Result};
use common::{Parser, TokenId, Vocabulary};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::data::LlamaTokenData;
use llama_cpp_2::token::data_array::LlamaTokenDataArray;
use llama_cpp_2::token::LlamaToken;

use crate::chat::{self, Tokens};
use crate::generate::Sampler;

/// How many of the model's favourites the parser is asked about.
const FAVOURITES: usize = 64;

/// How a model is run.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The longest prompt and answer together, in tokens.
    pub context: NonZeroU32,
    pub threads: i32,
    /// `0` always takes the likeliest token.
    pub temperature: f32,
    pub top_p: f32,
    pub seed: u32,
}

/// A loaded model.
pub struct Model {
    backend: LlamaBackend,
    model: LlamaModel,
    eos: LlamaToken,
}

impl Model {
    /// Load the GGUF file at `path`, with `gpu_layers` of it on the GPU.
    pub fn load(path: &Path, gpu_layers: u32) -> Result<Self> {
        Self::open(
            path,
            LlamaModelParams::default().with_n_gpu_layers(gpu_layers),
        )
    }

    /// Load no more of it than the vocabulary.
    pub fn load_vocabulary(path: &Path) -> Result<Self> {
        Self::open(path, LlamaModelParams::default().with_vocab_only(true))
    }

    fn open(path: &Path, params: LlamaModelParams) -> Result<Self> {
        if !path.is_file() {
            bail!("there is no model at {}", path.display());
        }

        let mut backend = LlamaBackend::init()?;
        backend.void_logs();

        let model = LlamaModel::load_from_file(&backend, path, &params)
            .with_context(|| format!("cannot load {}", path.display()))?;

        let vocab = model.vocab();
        let eos = [vocab.eos(), vocab.eot()]
            .into_iter()
            .find(|token| token.0 >= 0)
            .ok_or_else(|| anyhow!("the model has no token to end with"))?;

        Ok(Self {
            backend,
            model,
            eos,
        })
    }

    /// The tokens as the parser needs them. Control tokens have no text, which
    /// keeps them out.
    pub fn vocabulary(&self) -> Vocabulary<TokenId> {
        Vocabulary::from_tokens(
            self.model
                .tokens(false)
                .map(|(token, text)| (text, token.0 as TokenId)),
            self.eos.0 as TokenId,
        )
    }

    /// Read `prompt`, and stand ready to answer it with what comes after
    /// `opening`.
    pub fn answer(&self, prompt: &str, opening: &str, options: Options) -> Result<Answer<'_>> {
        let vocab = self.model.vocab();
        let conversation = self.converse(prompt)? + opening;
        let mut tokens = vocab.tokenize(conversation.as_bytes(), true, true);

        // The template puts one down, and so may the tokenizer.
        if tokens.starts_with(&[vocab.bos(), vocab.bos()]) {
            tokens.remove(0);
        }

        if tokens.len() >= options.context.get() as usize {
            bail!(
                "the prompt is {} tokens long, and the context only {}",
                tokens.len(),
                options.context
            );
        }

        let params = LlamaContextParams::default()
            .with_n_ctx(Some(options.context))
            .with_n_threads(options.threads)
            .with_n_threads_batch(options.threads);

        let endings = self
            .model
            .tokens(false)
            .filter(|(token, text)| vocab.is_eog(*token) || *token == self.eos || is_closing(text))
            .map(|(token, _)| token);

        let mut answer = Answer {
            endings: endings.collect(),
            eos: self.eos,
            context: self.model.new_context(&self.backend, params)?,
            chain: chain(options),
            position: 0,
            pending: None,
        };

        answer.read(&tokens)?;

        Ok(answer)
    }

    /// `prompt` the way the model expects to be spoken to. One that says
    /// nothing about that reads it as it is.
    fn converse(&self, prompt: &str) -> Result<String> {
        let Ok(template) = self.model.chat_template(None) else {
            return Ok(format!("{prompt}\n\n"));
        };

        let vocab = self.model.vocab();

        let text = |token: LlamaToken| match token.0 {
            ..0 => String::new(),
            _ => String::from_utf8_lossy(&vocab.token_to_piece(token, true, None)).into_owned(),
        };

        let (bos, eos) = (text(vocab.bos()), text(vocab.eos()));

        let conversation = chat::render(
            template.to_str()?,
            prompt,
            Tokens {
                bos: &bos,
                eos: &eos,
            },
        )
        .context("cannot follow the chat template of the model")?;

        Ok(conversation)
    }
}

/// Whether a token ends the code block the answer is in.
fn is_closing(token: &[u8]) -> bool {
    token.trim_ascii_start().starts_with(b"```")
}

fn chain(options: Options) -> LlamaSampler {
    if options.temperature <= 0.0 {
        return LlamaSampler::greedy();
    }

    LlamaSampler::chain_simple([
        LlamaSampler::top_p(options.top_p, 1),
        LlamaSampler::temp(options.temperature),
        LlamaSampler::dist(options.seed),
    ])
}

/// The tokens with the highest scores, apart from those in `permitted`.
fn favourites(scores: &[f32], permitted: &[TokenId]) -> Vec<TokenId> {
    let mut tokens: Vec<TokenId> = (0..scores.len() as TokenId).collect();
    let by_score = |a: &TokenId, b: &TokenId| scores[*b as usize].total_cmp(&scores[*a as usize]);

    if tokens.len() > FAVOURITES {
        tokens.select_nth_unstable_by(FAVOURITES, by_score);
        tokens.truncate(FAVOURITES);
    }

    tokens.retain(|token| permitted.binary_search(token).is_err());

    tokens
}

/// An answer in progress.
pub struct Answer<'a> {
    context: LlamaContext<'a>,
    chain: LlamaSampler,
    /// Every token the model may end with. The parser knows one.
    endings: Vec<LlamaToken>,
    eos: LlamaToken,
    position: i32,
    /// The token sampled last, which the model has not read yet.
    pending: Option<LlamaToken>,
}

impl Answer<'_> {
    /// Have the model read `tokens`, leaving the scores of what follows.
    fn read(&mut self, tokens: &[LlamaToken]) -> Result<()> {
        let size = self.context.n_batch() as usize;
        let mut batch = LlamaBatch::new(size.min(tokens.len()), 1);

        for chunk in tokens.chunks(size) {
            batch.clear();

            for (offset, token) in chunk.iter().enumerate() {
                let is_last = offset + 1 == chunk.len();

                batch.add(*token, self.position, &[0], is_last)?;
                self.position += 1;
            }

            self.context.decode(&mut batch)?;
        }

        Ok(())
    }
}

impl Sampler for Answer<'_> {
    fn sample(&mut self, permitted: &[TokenId], parser: &dyn Parser) -> Result<TokenId> {
        if let Some(token) = self.pending.take() {
            if self.position as u32 >= self.context.n_ctx() {
                bail!("the context is full");
            }

            self.read(&[token])?;
        }

        let scores = self.context.get_logits();
        let eos = self.eos;
        let unlisted = parser.permitted_among(&favourites(scores, permitted));

        let candidates = permitted
            .iter()
            .chain(&unlisted)
            .map(|token| LlamaToken(*token as i32))
            .filter(|token| *token != eos)
            .chain(
                permitted
                    .binary_search(&(eos.0 as TokenId))
                    .is_ok()
                    .then_some(&self.endings)
                    .into_iter()
                    .flatten()
                    .copied(),
            )
            .map(|token| LlamaTokenData::new(token, scores[token.0 as usize], 0.0))
            .collect();

        let mut candidates = LlamaTokenDataArray::new(candidates, false);
        self.chain.apply(&mut candidates);

        let token = candidates
            .selected_token()
            .ok_or_else(|| anyhow!("the samplers picked nothing"))?;

        if self.endings.contains(&token) {
            return Ok(eos.0 as TokenId);
        }

        self.chain.accept(token);
        self.pending = Some(token);

        Ok(token.0 as TokenId)
    }
}
