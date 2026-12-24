//! A parser over any grammar.
//!
//! What a language has to supply is a context, a grammar and a way to read its
//! configuration into the first; the rest of the [`Parser`] interface is this.

use std::sync::Arc;

use crate::language::{Hint, Parser, TokenId};
use crate::runtime::{Context, Engine, IndexFactory, Thunk};

pub struct Session<C: Context> {
    indexes: Arc<IndexFactory>,
    context: Arc<C>,
    root: Thunk<C>,
    engine: Engine<C>,
}

impl<C: Context> Session<C> {
    /// Start at `root`, in the state `context`.
    pub fn new(indexes: Arc<IndexFactory>, context: Arc<C>, root: Thunk<C>) -> Self {
        let engine = Engine::new(indexes.clone(), &context, &root);

        Self {
            indexes,
            context,
            root,
            engine,
        }
    }
}

impl<C: Context> Parser for Session<C> {
    fn permitted(&self) -> Vec<TokenId> {
        self.engine.routes()
    }

    fn permitted_among(&self, candidates: &[TokenId]) -> Vec<TokenId> {
        self.engine.routes_among(candidates)
    }

    fn feed(&mut self, token: TokenId) -> bool {
        self.engine.feed(token)
    }

    fn is_complete(&self) -> bool {
        self.engine.is_completed()
    }

    fn is_dangerous(&self) -> bool {
        self.engine.is_dangerous()
    }

    fn text(&self) -> String {
        self.engine.matched()
    }

    fn hints(&self) -> Vec<Hint> {
        self.engine.hints()
    }

    fn reset(&mut self) {
        self.engine = Engine::new(self.indexes.clone(), &self.context, &self.root);
    }
}
