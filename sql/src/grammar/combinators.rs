//! The combinators every clause of the grammar is built from.
//!
//! The ones that would serve any language come from `common`; what is here
//! knows how SQL spells its whitespace, its separators and its names.

use crate::context::Context;
use crate::grammar::tokens::{insensitive, COMMA, IDENTIFIER, WHITESPACE};
use crate::graph::{Selector, Thunk};
use crate::query::Exclusion;
use common::IndexDraft;

pub use common::grammar::{branch, dynamic, exp, guard, lat, node_from};

/// Match whitespace.
pub fn ws(next: Thunk) -> Thunk {
    exp(WHITESPACE, None, next)
}

/// Match a comma with optional surrounding whitespace.
pub fn comma(next: Thunk) -> Thunk {
    exp(COMMA, None, next)
}

/// Match a dot separator.
pub fn dot(next: Thunk) -> Thunk {
    lat(".", None, next)
}

/// `<ws> WORD`: a keyword stepped up to from whatever precedes it.
pub fn keyword(word: impl Into<String>, selector: Selector, next: Thunk) -> Thunk {
    ws(lat(word, selector, next))
}

/// One draft per reserved name, each matching every spelling it is refused in.
pub fn exclusions(exclusion: &Exclusion) -> Vec<IndexDraft> {
    let mut drafts = Vec::new();

    for word in exclusion.forbidden.iter() {
        drafts.push(IndexDraft::expression(insensitive(word)));
    }

    // A name that may be repeated as written refuses its other spellings only:
    // every case of it, minus the one that is allowed.
    for word in exclusion.respellings.iter() {
        drafts.push(IndexDraft::group(
            IndexDraft::expression(insensitive(word)),
            vec![IndexDraft::lattice(word)],
        ));
    }

    drafts
}

/// Match a name someone invents: an identifier that spells nothing else.
///
/// A name is invented by whoever is generating - nothing in the schema says
/// what an alias should be called - so the only shape available is the
/// identifier pattern. That pattern is too wide on its own: `users` matches
/// it, and so does `SELECT`, which would make `SELECT users.email` open an
/// alias named after a table and `SELECT SELECT.x` legal.
///
/// So the index is a group: the identifier pattern minus one exclusion per
/// reserved name, each spelling that name in any case. While an exclusion
/// still spells what has been matched the group refuses to end, and
/// generation has to go on until the identifier grows past it - `user` is
/// allowed, `users` and `USERS` are blocked, `users2` is allowed again.
///
/// Which names are reserved depends on what the name is for, so the caller
/// says, as a question to the context.
pub fn name<R>(reserved: R, selector: Selector, next: Thunk) -> Thunk
where
    R: Fn(&Context) -> Exclusion + Send + Sync + 'static,
{
    node_from(
        move |ctx| {
            IndexDraft::group(
                IndexDraft::expression(IDENTIFIER),
                exclusions(&reserved(ctx)),
            )
        },
        selector,
        next,
    )
}
