//! `warden` - keeps a language model inside a language.
//!
//! The model proposes, the parser disposes: at every step the parser says which
//! tokens may follow, and the model picks among those and no others. Which
//! language it is makes no difference here, because everything goes through the
//! [`Language`](common::Language) interface.
//!
//! - [`language`]: the languages there are, and the configuration each starts
//!   with
//! - [`prompt`]: what the model is told
//! - [`generate`]: the loop between a sampler and a parser
//! - [`hub`]: resolving a model from a local path or Hugging Face
//! - [`llama`]: the sampler that is a model run by llama.cpp
//! - [`vocabulary`]: reading and updating a tiktoken vocabulary file
//! - [`debug`]: the same loop with a person in place of the model

pub mod debug;
pub mod generate;
pub mod hub;
pub mod language;
#[cfg(feature = "llama")]
pub mod llama;
pub mod prompt;
pub mod vocabulary;
