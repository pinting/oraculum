//! Drafts in, index ids out.
//!
//! A layer over the kernel's factory. The kernel drafts a group from the ids
//! of its members, so they have to exist first; this resolves them, and
//! remembers the id behind every draft so that a shape seen before costs one
//! lookup.
//!
//! Indexes are immutable and carry no position, so one factory serves every
//! parser over a vocabulary at the same time, whatever language each speaks.

use std::sync::{Arc, RwLock};

use kernel::{pool, Draft, Factory, FlatDFA, IndexId, Pool, Request, Vocabulary};
use rustc_hash::FxHashMap;

use super::draft::{IndexDraft, Shape};

/// The transition table layout the engines run on; see `kernel`'s benchmark.
pub type Table = FlatDFA<u32, u32>;
pub type KernelFactory = Factory<u32, u32, Table>;

pub struct IndexFactory {
    unit: Arc<KernelFactory>,
    pool: Arc<Pool>,
    ids: RwLock<FxHashMap<IndexDraft, IndexId>>,
}

impl IndexFactory {
    /// Scan `vocabulary` and start a pool of `workers` threads.
    ///
    /// `None` if the vocabulary is empty, or the platform refuses the pool.
    pub fn new(vocabulary: Arc<Vocabulary<u32>>, workers: usize) -> Option<Arc<Self>> {
        // The kernel takes an empty vocabulary without complaint, and every
        // engine over it would offer nothing.
        if vocabulary.get_tokens().is_empty() {
            return None;
        }

        Some(Arc::new(Self {
            unit: Arc::new(KernelFactory::new(vocabulary, true)?),
            pool: Arc::new(pool::build(workers)?),
            ids: RwLock::default(),
        }))
    }

    pub fn vocabulary(&self) -> &Arc<Vocabulary<u32>> {
        self.unit.vocabulary()
    }

    pub(super) fn unit(&self) -> &Arc<KernelFactory> {
        &self.unit
    }

    pub(super) fn pool(&self) -> &Arc<Pool> {
        &self.pool
    }

    /// A request for the index `draft` describes, or `None` if it cannot be
    /// built. A flat index not seen before is left to the runner, which builds
    /// its batch in parallel.
    pub(super) fn request<P>(&self, draft: &IndexDraft, payload: P) -> Option<Request<P>> {
        if let Some(id) = self.id(draft) {
            return Some(Request::existing(id, payload));
        }

        let spec = match draft.shape() {
            Shape::Lattice(word) => Draft::Lattice(word.clone()),
            Shape::Expression(pattern) => Draft::Expression(pattern.clone()),
            Shape::Group { .. } => {
                return Some(Request::existing(self.create(draft)?, payload));
            }
        };

        if self.unit.is_cached(&spec) {
            return Some(Request::existing(self.create(draft)?, payload));
        }

        Some(Request::new(spec, payload))
    }

    fn id(&self, draft: &IndexDraft) -> Option<IndexId> {
        self.ids.read().unwrap().get(draft).copied()
    }

    /// Build the index `draft` describes, with whatever members it needs.
    fn create(&self, draft: &IndexDraft) -> Option<IndexId> {
        if let Some(id) = self.id(draft) {
            return Some(id);
        }

        let spec = match draft.shape() {
            Shape::Lattice(word) => Draft::Lattice(word.clone()),
            Shape::Expression(pattern) => Draft::Expression(pattern.clone()),
            Shape::Group { include, excludes } => Draft::Group {
                include: self.create(include)?,
                excludes: excludes
                    .iter()
                    .map(|exclude| self.create(exclude))
                    .collect::<Option<_>>()?,
            },
        };

        let id = self.unit.create(&spec)?;
        self.ids.write().unwrap().insert(draft.clone(), id);

        Some(id)
    }
}
