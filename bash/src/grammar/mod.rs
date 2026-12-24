//! The Bash syntax graph.
//!
//! - `tokens`: the patterns blanks, separators and literals are spelled with
//! - `combinators`: selectors and names over this language's context
//! - `words`: what a word is made of: text, quotes, and expansions
//! - `expansions`: everything a `$` starts
//! - `arithmetic`: what stands inside `$(( ))` and `(( ))`
//! - `assignments`: giving a variable a value, declared or not
//! - `conditions`: `[[ ]]` and `[ ]`
//! - `builtins`: the builtins with a syntax of their own
//! - `commands`: the simple command, whatever kind it is
//! - `documents`: here-documents
//! - `compounds`: loops, branches, groups, and functions
//! - `lists`: how commands are strung together, and how a block ends
//!
//! Compound commands nest, and so do command substitutions, so what follows a
//! block is not known where its text is written. It is kept in the context: a
//! block is opened with the thunk to go on with, and one grammar for a list of
//! commands, `lists::statement`, serves them all.

mod arithmetic;
mod assignments;
mod builtins;
mod combinators;
mod commands;
mod compounds;
mod conditions;
mod documents;
mod expansions;
mod lists;
mod tokens;
mod words;

pub use builtins::names as written_builtins;
pub use lists::script as root;
