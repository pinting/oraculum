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
//!
//! A token of the vocabulary knows nothing of where one node of the graph ends
//! and the next begins: ` email` is one token, and a blank and a column. So a
//! token is walked one character at a time, which reaches every way the graph
//! can be read, and is permitted exactly when all of its characters are.

use std::sync::{Arc, Mutex};

use kernel::{Expansion, Report, Resolver, Runner};
use rustc_hash::FxHashMap;

use super::draft::Shape;
use super::factory::{IndexFactory, Table};
use super::thunk::{Context, Node, Thunk};
use crate::language::{Hint, TokenId};
use crate::trace;

/// Answers the kernel's reports out of the grammar.
struct Bridge<C> {
    factory: Arc<IndexFactory>,
    /// Whether this only looks ahead. What it finds has not happened, and is
    /// neither traced nor kept.
    is_ahead: bool,
    /// The contexts the text may end in where it stands, one for each way of
    /// reading it.
    endings: Mutex<Vec<Arc<C>>>,
}

impl<C: Context> Bridge<C> {
    fn new(factory: Arc<IndexFactory>, is_ahead: bool) -> Self {
        Self {
            factory,
            is_ahead,
            endings: Mutex::default(),
        }
    }

    fn follow(&self, context: &Arc<C>, next: &Thunk<C>) -> Expansion<Node<C>> {
        let step = next.call(context);

        let requests = step
            .nodes
            .into_iter()
            .filter_map(|node| {
                let draft = node.draft.clone();
                self.factory.request(&draft, node)
            })
            .collect();

        if step.endings.is_empty() {
            return Expansion::Children(requests);
        }

        if !self.is_ahead {
            self.endings.lock().unwrap().extend(step.endings);
        }

        Expansion::Optional(requests)
    }
}

impl<C: Context> Resolver<Node<C>> for Bridge<C> {
    fn resolve(&self, report: &Report<'_, Node<C>>) -> Expansion<Node<C>> {
        let node = report.payload;

        let Some(selector) = &node.selector else {
            return self.follow(&node.context, &node.next);
        };

        let Some(context) = selector(&node.context, &report.matched) else {
            return Expansion::Children(Vec::new());
        };

        if !self.is_ahead {
            trace::state(&report.matched, &context);
        }

        self.follow(&Arc::new(context), &node.next)
    }
}

type Walk<C> = Runner<u32, u32, Table, Node<C>>;

/// One generation over a grammar.
pub struct Engine<C: Context> {
    runner: Walk<C>,
    bridge: Bridge<C>,
    eos: TokenId,
    /// What has been taken. The runner is no judge of that: it has already
    /// walked the beginning of a token by the time it refuses the rest.
    text: String,
    ended: bool,
}

impl<C: Context> Engine<C> {
    /// Stand at the beginning of the sentence `root` describes.
    pub fn new(factory: Arc<IndexFactory>, context: &Arc<C>, root: &Thunk<C>) -> Self {
        let mut runner = Runner::with_pool(factory.unit().clone(), factory.pool().clone());
        let eos = factory.vocabulary().get_eos_id();
        let bridge = Bridge::new(factory, false);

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
            text: String::new(),
            ended: false,
        }
    }

    /// Every token that may come next and lies within one node of the graph,
    /// ascending; the end of the sequence only where the sentence may end.
    ///
    /// Every character that may come next is among them, so there is always a
    /// way on. The tokens that span several nodes are too many to look for;
    /// [`routes_among`](Self::routes_among) answers for given ones.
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

    /// The tokens among `candidates` that may come next, in the same order,
    /// however many nodes of the graph each of them spans.
    pub fn routes_among(&self, candidates: &[TokenId]) -> Vec<TokenId> {
        if self.ended {
            return Vec::new();
        }

        let ahead = Bridge::new(self.bridge.factory.clone(), true);

        // Where each beginning leads, since many candidates share theirs.
        let mut walks: FxHashMap<Vec<TokenId>, Option<Walk<C>>> = FxHashMap::default();

        candidates
            .iter()
            .copied()
            .filter(|&token| {
                if token == self.eos {
                    return self.is_completed();
                }

                let pieces = self.pieces(token);

                (1..=pieces.len()).all(|length| {
                    if !walks.contains_key(&pieces[..length]) {
                        let (last, before) = pieces[..length].split_last().unwrap();

                        let from = match before {
                            [] => Some(&self.runner),
                            before => walks[before].as_ref(),
                        };

                        let walk = from.and_then(|walk| walk.fork(*last, &ahead));
                        walks.insert(pieces[..length].to_vec(), walk);
                    }

                    walks[&pieces[..length]].is_some()
                })
            })
            .collect()
    }

    /// The characters of `token` as tokens of their own. One with a character
    /// the vocabulary does not have by itself can only be taken whole.
    fn pieces(&self, token: TokenId) -> Vec<TokenId> {
        let vocabulary = self.bridge.factory.vocabulary();
        let text = vocabulary.get_token_by_id(token).unwrap_or_default();

        let characters: Option<Vec<TokenId>> = text
            .char_indices()
            .map(|(start, character)| {
                vocabulary.get_id_by_token(&text[start..start + character.len_utf8()])
            })
            .collect();

        match characters {
            Some(characters) if characters.len() > 1 => characters,
            _ => vec![token],
        }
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

        let accepted = self.pieces(token).into_iter().all(|piece| {
            self.bridge.endings.lock().unwrap().clear();
            self.runner.feed(piece, &self.bridge)
        });

        if accepted {
            let vocabulary = self.bridge.factory.vocabulary();
            self.text += vocabulary.get_token_by_id(token).unwrap_or_default();
        }

        self.ended = !accepted;

        accepted
    }

    pub fn is_completed(&self) -> bool {
        self.runner.is_completed()
    }

    /// Whether running the text could change something. A text that can be read
    /// in more than one way is as dangerous as the worst of them, and one that
    /// is unfinished as what is being written.
    pub fn is_dangerous(&self) -> bool {
        let endings = self.bridge.endings.lock().unwrap();

        if !endings.is_empty() {
            return endings.iter().any(|context| context.is_dangerous());
        }

        self.runner
            .heads()
            .iter()
            .any(|head| head.payload().context.is_dangerous())
    }

    /// The text so far.
    pub fn matched(&self) -> String {
        self.text.clone()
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
