//! The engines in a browser.
//!
//! One class, and nothing about any language in it: whatever implements
//! [`Language`] is listed in [`LANGUAGES`] and opened with the JSON it is
//! configured with. The page keeps no state of its own, so everything it draws
//! comes from [`Playground::view`] in one crossing of the boundary.

use std::sync::Arc;

use bash::Bash;
use common::suggest::{self, Routes};
use common::{gguf, IndexFactory, Language, Parser, TokenId};
use serde_json::json;
use sql::Sql;
use wasm_bindgen::prelude::*;

const LANGUAGES: &[&dyn Language] = &[&Sql, &Bash];

/// A vocabulary, and the parser that is open over it.
#[wasm_bindgen]
pub struct Playground {
    indexes: Arc<IndexFactory>,
    parser: Option<Box<dyn Parser>>,
    /// The tokens permitted at this position. Kept, because the filter asks for
    /// them on every key that is pressed.
    routes: Routes,
}

#[wasm_bindgen]
impl Playground {
    /// Read the vocabulary out of the beginning of a GGUF file, whose texts end
    /// with `eos_id`.
    #[wasm_bindgen(constructor)]
    pub fn new(model: &[u8], eos_id: TokenId) -> Result<Playground, JsError> {
        let vocabulary = gguf::read_vocabulary(model, eos_id)
            .map_err(|error| JsError::new(&error.to_string()))?;

        let indexes = IndexFactory::new(Arc::new(vocabulary), 1)
            .ok_or_else(|| JsError::new("the vocabulary is empty"))?;

        Ok(Self {
            indexes,
            parser: None,
            routes: Routes::default(),
        })
    }

    /// Start a text in `language`, configured with the JSON in `config`.
    ///
    /// Indexes are kept from one text to the next, so opening the same language
    /// again is quick.
    pub fn open(&mut self, language: &str, config: &str) -> Result<(), JsError> {
        let language = LANGUAGES
            .iter()
            .find(|known| known.name() == language)
            .ok_or_else(|| JsError::new(&format!("there is no language called {language}")))?;

        let config = serde_json::from_str(config)
            .map_err(|error| JsError::new(&format!("the configuration is not JSON: {error}")))?;

        let parser = language
            .open(&config, self.indexes.clone())
            .map_err(|error| JsError::new(&error.to_string()))?;

        self.parser = Some(parser);
        self.refresh();

        Ok(())
    }

    /// Everything there is to draw, as JSON: at most `limit` of the tokens that
    /// may come next and start with `prefix`, and where the text stands.
    pub fn view(&self, prefix: &str, limit: usize) -> String {
        let shown = self.routes.suggest(prefix, limit);

        let routes: Vec<_> = shown
            .routes
            .iter()
            .map(|route| json!([route.id, route.text]))
            .collect();

        json!({
            "routes": routes,
            "hidden": shown.hidden,
            "matching": shown.matching,
            "total": shown.total,
            "exact": self.routes.exact(prefix),
            "text": self.parser.as_ref().map(|parser| parser.text()),
            "complete": self.parser.as_ref().is_some_and(|parser| parser.is_complete()),
        })
        .to_string()
    }

    /// Take a token. A refused one ends the text, so only those on offer should
    /// be fed.
    pub fn feed(&mut self, token: TokenId) -> bool {
        let taken = self
            .parser
            .as_mut()
            .is_some_and(|parser| parser.feed(token));

        self.refresh();

        taken
    }

    /// Take `text` one character at a time, and answer how much of it was
    /// taken. What was refused changes nothing.
    pub fn write(&mut self, text: &str) -> usize {
        let taken = self.parser.as_mut().map_or(0, |parser| {
            suggest::write(parser.as_mut(), self.indexes.vocabulary(), text)
        });

        self.refresh();

        taken
    }

    /// Go back to the beginning.
    pub fn reset(&mut self) {
        if let Some(parser) = &mut self.parser {
            parser.reset();
        }

        self.refresh();
    }

    fn refresh(&mut self) {
        self.routes = match &self.parser {
            Some(parser) => Routes::read(parser.as_ref(), self.indexes.vocabulary()),
            None => Routes::default(),
        };
    }
}
