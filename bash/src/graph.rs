//! The syntax graph of `common`, over this language's context.

use crate::context::Context;

/// What may follow a context; see [`common::Thunk`].
pub type Thunk = common::Thunk<Context>;

/// What the text just matched does to a context; see [`common::Selector`].
pub type Selector = common::Selector<Context>;
