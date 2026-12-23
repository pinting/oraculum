//! Forward resolution: from what the projection names to what FROM must supply.
//!
//! * `columns.rs` - which tables carry each column name, shared by both resolvers
//! * `root.rs` - unqualified fields, as a polynomial over GF(2)
//! * `scope.rs` - one alias, narrowed by set intersection
//! * `scopes.rs` - the registry of alias scopes
//! * `conflicts.rs` - root and scopes behind one interface
//! * `joins.rs` - the edges of the join graph, following keys through lineage
//! * `relationships.rs` - the walk the FROM clause takes over that graph

pub mod columns;
pub mod conflicts;
pub mod joins;
pub mod relationships;
pub mod root;
pub mod scope;
pub mod scopes;

pub use conflicts::*;
pub use joins::*;
pub use relationships::*;
pub use root::*;
