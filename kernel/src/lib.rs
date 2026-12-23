//! kernel - token indexes, and the machinery for walking many of them at once.
//!
//! An *index* is a language over vocabulary tokens. A `Lattice` spells one
//! constant string, an `Expression` a regular expression, and a `Group` is one
//! index minus any number of others. All three are immutable and hold no
//! position of their own, which is what lets a single index back every walk
//! that needs it.
//!
//! The walking is `runtime`. A `Factory` builds indexes and answers with ids,
//! a `Memory` is one walk over one index, a `Head` pairs a walk with whatever
//! the caller attached to it, and a `Runner` advances every head over each
//! token across a worker pool. When a head reaches the end of its index the
//! caller's `Resolver` is asked what may follow.
//!
//! That last question is the whole interface to the language being generated:
//! the crate builds no grammar and never looks inside a payload.
//!
//! Alongside the indexes sit the two structures the *caller's* model is built
//! out of, which have nothing to do with tokens and everything to do with being
//! copied a great many times per generated statement: `algebra`, boolean
//! polynomials over `GF(2)` as zero-suppressed decision diagrams, and `graph`,
//! an undirected multigraph whose only mutation is contraction.

mod number;
mod algebra;
mod dfa;
mod graph;
mod index;
mod runtime;
mod vocabulary;

pub use crate::number::Number;
pub use crate::algebra::ring::Ring;
pub use crate::algebra::zdd::{NodeId, VarId, Zdd};
pub use crate::graph::multigraph::Multigraph;
pub use crate::dfa::dfa::DFA;
pub use crate::dfa::fasthashdfa::FastHashDFA;
pub use crate::dfa::doublehashdfa::DoubleHashDFA;
pub use crate::dfa::flatdfa::FlatDFA;
pub use crate::index::index::Accepting;
pub use crate::index::index::BaseIndex;
pub use crate::index::index::Index;
pub use crate::index::group::Group;
pub use crate::index::unit::Unit;
pub use crate::index::lattice::Lattice;
pub use crate::index::expression::Expression;
pub use crate::runtime::factory::{Draft, Factory, IndexId};
pub use crate::runtime::head::{Head, HeadId};
pub use crate::runtime::memory::Memory;
pub use crate::runtime::pool::{self, Pool};
pub use crate::runtime::resolver::{Expansion, Report, Request, Resolver, Terminal};
pub use crate::runtime::runner::Runner;
pub use crate::vocabulary::Vocabulary;
