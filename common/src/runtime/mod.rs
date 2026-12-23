//! The graph a grammar is written as, and the walk over it.
//!
//! Nothing in here knows a language. A grammar is built from [`Thunk`]s and
//! [`Node`]s, the [`Engine`] walks them through the kernel, and the context
//! they carry is opaque to all of it.

pub mod draft;
pub mod engine;
pub mod factory;
pub mod thunk;

pub use draft::{IndexDraft, Shape};
pub use engine::Engine;
pub use factory::IndexFactory;
pub use thunk::{Context, Node, Selector, Step, Thunk};
