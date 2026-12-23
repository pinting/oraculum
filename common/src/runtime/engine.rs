//! The generation engine: a grammar walked through the kernel.
//!
//! The graph itself is made of the [`Thunk`]s and [`Node`]s of `thunk`; the
//! walking happens in the kernel. The division of labour is:
//!
//! * the **kernel** owns the indexes and the heads, advances every head over
//!   each token, and builds the indexes the next heads need;
//! * the **language** owns the modelling. When a head reaches the end of its
//!   index the kernel reports it with its payload - the [`Node`] it was spawned
//!   from - and whatever it matched. That is enough to find the right context,
//!   apply the selector to it, run the thunk, and answer with the indexes that
//!   may follow.
//!
//! The end of the sequence is settled here rather than in the grammar. A
//! regular expression in an accepting state offers the terminating token
//! whatever comes after it in the sentence, so it is dropped from the routes
//! and put back only where the whole sentence may end.

use std::sync::Arc;

use kernel::{Expansion, Report, Resolver, Runner};

use super::draft::Shape;
use super::factory::{IndexFactory, Table};
use super::thunk::{Context, Node, Thunk};
use crate::language::{Hint, TokenId};
use crate::trace;

/// Answers the kernel's reports out of the grammar.
struct Bridge {
    factory: Arc<IndexFactory>,
}

impl Bridge {
    fn follow<C: Context>(&self, context: &Arc<C>, next: &Thunk<C>) -> Expansion<Node<C>> {
        let step = next.call(context);

        let requests = step
            .nodes
            .into_iter()
            .filter_map(|node| {
                let draft = node.draft.clone();
                self.factory.request(&draft, node)
            })
            .collect();

        if step.complete {
            Expansion::Optional(requests)
        } else {
            Expansion::Children(requests)
        }
    }
}

impl<C: Context> Resolver<Node<C>> for Bridge {
    fn resolve(&self, report: &Report<'_, Node<C>>) -> Expansion<Node<C>> {
        let node = report.payload;

        let Some(selector) = &node.selector else {
            return self.follow(&node.context, &node.next);
        };

        let Some(context) = selector(&node.context, &report.matched) else {
            return Expansion::Children(Vec::new());
        };

        trace::state(&report.matched, &context);

        self.follow(&Arc::new(context), &node.next)
    }
}

/// One generation over a grammar.
pub struct Engine<C: Context> {
    runner: Runner<u32, u32, Table, Node<C>>,
    bridge: Bridge,
    eos: TokenId,
    ended: bool,
}

impl<C: Context> Engine<C> {
    /// Stand at the beginning of the sentence `root` describes.
    pub fn new(factory: Arc<IndexFactory>, context: &Arc<C>, root: &Thunk<C>) -> Self {
        let mut runner = Runner::with_pool(factory.unit().clone(), factory.pool().clone());
        let eos = factory.vocabulary().get_eos_id();
        let bridge = Bridge { factory };

        if let Expansion::Children(requests) | Expansion::Optional(requests) =
            bridge.follow(context, root)
        {
            runner.spawn_many(requests);
            runner.settle(&bridge);
        }

        Self {
            runner,
            bridge,
            eos,
            ended: false,
        }
    }

    /// Every token that may come next, ascending; the end of the sequence only
    /// where the sentence may end.
    pub fn routes(&self) -> Vec<TokenId> {
        if self.ended {
            return Vec::new();
        }

        let mut routes = self.runner.routes();

        match (routes.binary_search(&self.eos), self.is_completed()) {
            (Ok(position), false) => {
                routes.remove(position);
            }
            (Err(position), true) => routes.insert(position, self.eos),
            _ => {}
        }

        routes
    }

    /// Take a token. A refused one leaves nothing to go on with.
    pub fn feed(&mut self, token: TokenId) -> bool {
        if self.ended {
            return false;
        }

        if token == self.eos {
            let completed = self.is_completed();

            // The runner is left where it stands: the text is what it was, and
            // whether it is whole does not change by saying so.
            self.ended = true;

            return completed;
        }

        let accepted = self.runner.feed(token, &self.bridge);
        self.ended = !accepted;

        accepted
    }

    pub fn is_completed(&self) -> bool {
        self.runner.is_completed()
    }

    /// The text so far.
    pub fn matched(&self) -> String {
        self.runner.matched()
    }

    /// How many alternatives are being walked at once.
    pub fn heads(&self) -> usize {
        self.runner.len()
    }

    /// What each head has still to match, sorted and without repeats.
    pub fn hints(&self) -> Vec<Hint> {
        let vocabulary = self.bridge.factory.vocabulary();

        let mut hints: Vec<Hint> = self
            .runner
            .heads()
            .iter()
            .filter_map(|head| match head.payload().draft.shape() {
                Shape::Lattice(word) => {
                    let rest = &word[head.matched(vocabulary).len()..];
                    (!rest.is_empty()).then(|| Hint::Word(rest.to_string()))
                }
                _ => Some(Hint::Pattern(head.payload().draft.label().to_string())),
            })
            .collect();

        hints.sort();
        hints.dedup();

        hints
    }
}
