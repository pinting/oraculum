//! The values the syntax graph is made of.
//!
//! A [`Thunk`] is a lazily evaluated piece of the graph: given a context it
//! produces the [`Node`]s that may follow. A node pairs an [`IndexDraft`] with
//! the context, the selector that records what was matched, and the thunk for
//! whatever comes next.
//!
//! A selector is the only thing that changes a context, and it never does so in
//! place: it answers with a modified copy, or with `None` when the selection is
//! one the context refuses - which ends that branch of the graph there. Between
//! selectors the context is shared, so offering a hundred alternatives costs a
//! hundred pointers.

use std::fmt;
use std::sync::{Arc, OnceLock};

use super::draft::IndexDraft;

/// The semantic state a language carries along every branch.
///
/// `Display` is what the tracer prints.
pub trait Context: fmt::Display + Send + Sync + 'static {
    /// Whether running the text so far could delete or change something, as
    /// far as the language can tell.
    fn is_dangerous(&self) -> bool {
        false
    }
}

/// `(context, matched text) -> context`, or `None` if the context refuses it.
/// No selector at all means the text says nothing new.
pub type Selector<C> = Option<Arc<dyn Fn(&C, &str) -> Option<C> + Send + Sync>>;

type Expand<C> = dyn Fn(&Arc<C>, &mut Step<C>) + Send + Sync;
type Build<C> = dyn Fn() -> Thunk<C> + Send + Sync;

/// What a thunk answers: the nodes that may follow, and the contexts the
/// sentence may end in instead, if it may.
pub struct Step<C> {
    pub nodes: Vec<Node<C>>,
    pub endings: Vec<Arc<C>>,
}

impl<C> Default for Step<C> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            endings: Vec::new(),
        }
    }
}

/// A node generator: the end of the sentence, ready, or deferred until first
/// use.
pub struct Thunk<C>(Arc<Inner<C>>);

enum Inner<C> {
    Terminal,
    Ready(Box<Expand<C>>),
    Deferred {
        built: OnceLock<Thunk<C>>,
        build: Box<Build<C>>,
    },
}

impl<C> Clone for Thunk<C> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<C> Thunk<C> {
    /// The end of the sentence.
    ///
    /// On its own it means nothing follows. As one alternative of a branch it
    /// means the sentence may end here or go on with the others.
    pub fn terminal() -> Self {
        Self(Arc::new(Inner::Terminal))
    }

    /// A thunk that adds what may follow to the step it is handed.
    pub fn new<F>(expand: F) -> Self
    where
        F: Fn(&Arc<C>, &mut Step<C>) + Send + Sync + 'static,
    {
        Self(Arc::new(Inner::Ready(Box::new(expand))))
    }

    /// A thunk built on first use and kept.
    ///
    /// This is what lets a grammar refer to itself without being built all at
    /// once.
    pub fn deferred<F>(build: F) -> Self
    where
        F: Fn() -> Thunk<C> + Send + Sync + 'static,
    {
        Self(Arc::new(Inner::Deferred {
            built: OnceLock::new(),
            build: Box::new(build),
        }))
    }

    /// A thunk that refers to itself: `build` is handed the thunk it is about
    /// to return.
    ///
    /// A loop written this way is one piece of graph however often it is taken,
    /// where a deferred thunk would be built again on every round. It is never
    /// freed, so it belongs in a grammar that is built once.
    pub fn recursive<F>(build: F) -> Self
    where
        C: 'static,
        F: FnOnce(Thunk<C>) -> Thunk<C>,
    {
        let knot: Arc<OnceLock<Thunk<C>>> = Arc::default();

        let end = knot.clone();
        let this = Self::new(move |context, step| {
            end.get()
                .expect("a recursive thunk was expanded while it was built")
                .expand(context, step)
        });

        knot.get_or_init(|| build(this)).clone()
    }

    /// Add everything that may follow `context` to `step`.
    pub fn expand(&self, context: &Arc<C>, step: &mut Step<C>) {
        match &*self.0 {
            Inner::Terminal => step.endings.push(context.clone()),
            Inner::Ready(expand) => expand(context, step),
            Inner::Deferred { built, build } => built.get_or_init(build).expand(context, step),
        }
    }

    /// Everything that may follow `context`.
    pub fn call(&self, context: &Arc<C>) -> Step<C> {
        let mut step = Step::default();
        self.expand(context, &mut step);

        step
    }
}

/// A graph node waiting for its index.
///
/// This is what a head carries as its payload, and what comes back when the
/// kernel reports that head as finished.
pub struct Node<C> {
    pub draft: IndexDraft,
    pub context: Arc<C>,
    pub selector: Selector<C>,
    pub next: Thunk<C>,
}

impl<C> Clone for Node<C> {
    fn clone(&self) -> Self {
        Self {
            draft: self.draft.clone(),
            context: self.context.clone(),
            selector: self.selector.clone(),
            next: self.next.clone(),
        }
    }
}
