//! `warden` - keeps a language model inside a language.
//!
//! The model proposes, the parser disposes: at every step the parser says which
//! tokens may follow, and the model picks among those and no others. Which
//! language it is makes no difference here, because everything goes through the
//! [`Language`](common::Language) interface.
//!
//! - [`settings`]: what is kept from one run to the next
//! - [`setup`]: the screen that asks for it
//! - [`language`]: the languages there are, and the configuration each starts
//!   with
//! - [`prompt`]: what the model is told
//! - [`chat`]: how it is told, which every model has its own way of
//! - [`generate`]: the loop between a sampler and a parser
//! - [`run`]: running what was written, once a person has said so
//! - [`hub`]: resolving a model from a local path or Hugging Face
//! - [`llama`]: the sampler that is a model run by llama.cpp
//! - [`debug`]: the same loop with a person in place of the model

pub mod chat;
pub mod debug;
pub mod generate;
pub mod hub;
pub mod language;
pub mod llama;
pub mod prompt;
pub mod run;
pub mod settings;
pub mod setup;
