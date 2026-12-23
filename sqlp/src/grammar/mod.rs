//! The SQL SELECT syntax graph.
//!
//! - `tokens`: the patterns separators and identifiers are spelled with
//! - `combinators`: lattices, expressions, branches, guards, and names
//! - `selectors`: matched text into context operations, on a copy
//! - `values`: the values an item is written as, before FROM exists
//! - `operands`: the values of the closed relation, typed as they are written
//! - `projection`: the item list, each item committed on the separator after it
//! - `source`: FROM entries and the joins off them
//! - `conditions`: the condition grammar, over whichever operands a clause names
//! - `filter`: WHERE
//! - `grouping`: GROUP BY and HAVING
//! - `presentation`: ORDER BY and LIMIT
//! - `subquery`: `( SELECT ... )`, one body for every place a subquery may stand
//! - `statement`: the statement, end to end: definitions, compounds, the main query

pub mod combinators;
pub mod conditions;
pub mod filter;
pub mod grouping;
pub mod operands;
pub mod presentation;
pub mod projection;
pub mod selectors;
pub mod source;
pub mod statement;
pub mod subquery;
pub mod tokens;
pub mod values;

pub use statement::root;
