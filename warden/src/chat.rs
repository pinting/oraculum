//! Speaking to a model the way it was taught to be spoken to.
//!
//! A model carries a template for that, written in Jinja. llama.cpp only knows
//! the more common ones by sight, and a model that is spoken to in any other
//! way rambles, so the template itself is rendered here.

use anyhow::Result;
use minijinja::syntax::SyntaxConfig;
use minijinja::{context, Environment, Error, ErrorKind};

/// The special tokens a template may put down, as text.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tokens<'a> {
    pub bos: &'a str,
    pub eos: &'a str,
}

/// `prompt` as the only message, up to where the answer starts.
pub fn render(template: &str, prompt: &str, tokens: Tokens<'_>) -> Result<String> {
    let mut environment = Environment::new();

    // As the library the templates are written for sets it up.
    environment.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .build()?,
    );

    environment.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    environment.add_function("raise_exception", |message: String| -> Result<(), Error> {
        Err(Error::new(ErrorKind::InvalidOperation, message))
    });

    let text = environment.render_str(
        template,
        context! {
            messages => [context! { role => "user", content => prompt }],
            add_generation_prompt => true,
            // The answer has to start with the text itself.
            enable_thinking => false,
            bos_token => tokens.bos,
            eos_token => tokens.eos,
        },
    )?;

    Ok(text)
}
