//! Descriptions of indexes that have not been built yet.
//!
//! Three kinds exist, mirroring the kernel:
//!
//! * a **lattice** matches a constant string;
//! * an **expression** matches a regular expression;
//! * a **group** is one inclusion minus any number of exclusions, and is what
//!   every invented name is built from.
//!
//! A draft is the key an index is cached under and is copied into every node
//! that asks for one, so it is a shared pointer with its hash worked out once.
//! A group over a few hundred reserved words would otherwise hash all of them
//! each time a name is expected.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use rustc_hash::FxHasher;

/// What a draft describes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Lattice(String),
    Expression(String),
    Group {
        include: IndexDraft,
        excludes: Vec<IndexDraft>,
    },
}

/// A cheaply cloned description of an index.
#[derive(Clone)]
pub struct IndexDraft {
    hash: u64,
    shape: Arc<Shape>,
}

impl IndexDraft {
    fn new(shape: Shape) -> Self {
        let mut hasher = FxHasher::default();
        shape.hash(&mut hasher);

        Self {
            hash: hasher.finish(),
            shape: Arc::new(shape),
        }
    }

    /// The constant string `word`.
    pub fn lattice(word: impl Into<String>) -> Self {
        Self::new(Shape::Lattice(word.into()))
    }

    /// Anything matching the regular expression `pattern`.
    pub fn expression(pattern: impl Into<String>) -> Self {
        Self::new(Shape::Expression(pattern.into()))
    }

    /// Whatever `include` matches and none of `excludes` does.
    pub fn group(include: IndexDraft, excludes: Vec<IndexDraft>) -> Self {
        Self::new(Shape::Group { include, excludes })
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// The word or pattern this matches; a group goes by its inclusion's.
    pub fn label(&self) -> &str {
        match &*self.shape {
            Shape::Lattice(word) => word,
            Shape::Expression(pattern) => pattern,
            Shape::Group { include, .. } => include.label(),
        }
    }
}

impl PartialEq for IndexDraft {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shape, &other.shape)
            || (self.hash == other.hash && self.shape == other.shape)
    }
}

impl Eq for IndexDraft {}

impl Hash for IndexDraft {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

impl fmt::Debug for IndexDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.shape.fmt(f)
    }
}
