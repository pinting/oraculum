//! The virtual table: the data structure of the query being written.
//!
//! * `expression.rs` - the values an item is written as, as a tree
//! * `projection.rs` - the items selected, and the qualifier one has opened
//! * `shape.rs` - what a projection has to produce, where its frame decides
//! * `contract.rs` - what a projection owes its frame: names, a shape, simplicity
//! * `selection.rs` - PROJECTION: the projection and what it demands of the tables
//! * `placement.rs` - whether a FROM clause can still be written beside the aliases
//! * `sources.rs` - SOURCE: the FROM clause, placed against the selection
//! * `operand.rs` - a value of the closed relation, and the key its spellings share
//! * `relation.rs` - the values a closed FROM clause offers, and their spellings
//! * `grouping.rs` - the grouped values, and what they cover
//! * `refinement.rs` - the body after SOURCE: WHERE, GROUP BY and HAVING over the relation
//! * `presentation.rs` - after the body: ORDER BY and LIMIT
//! * `names.rs` - what an invented name may not spell
//! * `derivation.rs` - the result a closed query produces, and the table it exports
//! * `compound.rs` - members joined by set operators
//! * `purpose.rs` - what a subquery is written for
//! * `frame.rs` - where a query stands in its statement
//! * `catalog.rs` - the stack of virtual tables a query is written over
//! * `lifecycle.rs` - the rules for moving a query from one clause to the next
//! * `virtual_table.rs` - the virtual table: the parts, bound to the clause machine

pub mod catalog;
pub mod compound;
pub mod contract;
pub mod derivation;
pub mod expression;
pub mod frame;
pub mod grouping;
pub mod lifecycle;
pub mod names;
pub mod operand;
pub mod placement;
pub mod presentation;
pub mod projection;
pub mod purpose;
pub mod refinement;
pub mod relation;
pub mod selection;
pub mod shape;
pub mod sources;
pub mod virtual_table;

pub use catalog::*;
pub use compound::*;
pub use frame::*;
pub use names::*;
pub use operand::*;
pub use purpose::*;
pub use virtual_table::*;
