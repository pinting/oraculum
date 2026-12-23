//! The SOURCE part of a query: the FROM clause while it is being written.
//!
//! The selection knows which nodes the projection requires and which it rules
//! out; `Relationships` knows which nodes the foreign keys connect. Placing an
//! entry or a join has to agree with both, and with one more rule neither of them
//! can see: a column the projection names bare may be supplied by one placed node
//! at most. The algebra already guarantees that between two different tables, but
//! two nodes of the *same* table - `users` and `users AS u` - are one variable to
//! it, and SQL would still refuse the bare name between them. And a node may only
//! be placed where the aliases still to come can be placed after it
//! (`placement.rs`).
//!
//! An entry may also be a derived table, `(SELECT ...) AS u`: in place of an
//! alias the projection read off, exporting what it read, or - where the
//! projection reads nothing of any table - under a new alias. A derived table is
//! an entry on its own: it is joined to nothing and nothing joins it, since its
//! columns are only known once its query has closed, after the join graph was
//! built.
//!
//! Everything that might be offered is filtered by the same test that placing it
//! applies, so the grammar never offers a node it would then have to refuse.
//!
//! A recursive member adds two rules of its own: the definition it reads may be
//! placed once at most, and only by inner joins - an outer join could pad the
//! recursion with rows it never produced, and both SQLite and PostgreSQL refuse
//! one there.
//!
//! The part is bound to the selection it was opened over, because placing a node
//! discharges what the selection demanded; the selection stays the owner.

use std::fmt;
use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::model::{qualify, unqualify, Schema, Table, DERIVED};
use crate::query::placement::placeable;
use crate::query::selection::Selection;
use crate::resolution::{Conflicts, JoinType, Neighbor, Relationships, JOIN_TYPES};

/// Sources manager handling FROM entries, JOIN connections, and derived tables.
#[derive(Clone, Debug)]
pub struct Sources {
    pub schema: Arc<Schema>,
    pub relationships: Relationships,
    pub join_types: Vec<JoinType>,
    pub derived: FxHashMap<String, Table>,
}

impl Sources {
    /// Create new sources manager initialized with required tables and optional join type filters.
    pub fn new(
        schema: &Arc<Schema>,
        selection: &Selection,
        join_types: Option<Vec<JoinType>>,
    ) -> Self {
        let required: Vec<String> = selection
            .conflicts
            .get_required_tables()
            .into_iter()
            .collect();
        let relationships = Relationships::new(schema, &required);
        Self {
            schema: schema.clone(),
            relationships,
            join_types: join_types.unwrap_or_else(|| JOIN_TYPES.to_vec()),
            derived: FxHashMap::default(),
        }
    }

    /// Placed nodes so far.
    pub fn nodes(&self) -> &[String] {
        self.relationships.get_used_nodes()
    }

    /// Derived tables placed by node name.
    pub fn derived(&self) -> &FxHashMap<String, Table> {
        &self.derived
    }

    /// Nullable nodes due to outer joins.
    pub fn nullable(&self) -> FxHashSet<String> {
        self.relationships
            .get_nullable_nodes()
            .iter()
            .cloned()
            .collect()
    }

    /// Whether all table requirements in `selection` are satisfied.
    pub fn is_satisfied(&self, selection: &Selection) -> bool {
        selection.conflicts.is_satisfied()
    }

    /// Whether a node of `table` has been placed under any alias.
    pub fn places(&self, table: &str) -> bool {
        self.nodes().iter().any(|node| unqualify(node).0 == table)
    }

    /// Whether placing `node` keeps every rule the clause has.
    pub fn admits(&self, selection: &Selection, node: &str) -> bool {
        let mut trial = selection.conflicts.copy();
        if selection.conflicts.get_required_tables().contains(node) && !trial.use_table(node) {
            return false;
        }
        self.leaves_placeable(selection, &trial, node)
    }

    /// Whether placing `node` leaves remaining tables placeable.
    pub fn leaves_placeable(&self, selection: &Selection, trial: &Conflicts, node: &str) -> bool {
        let mut placed: Vec<String> = self.nodes().to_vec();
        placed.push(node.to_string());
        placeable(
            &self.schema,
            trial,
            selection.bare_columns(),
            &placed,
            selection.once(),
            selection.contract.derivable,
        )
    }

    /// Candidate table nodes that may open a new FROM entry.
    pub fn entries(&self, selection: &Selection) -> Vec<String> {
        let candidates: FxHashSet<String> =
            if self.nodes().is_empty() && selection.conflicts.is_satisfied() {
                let excluded = selection.conflicts.get_excluded_tables();
                self.schema
                    .tables
                    .keys()
                    .filter(|t| !excluded.contains(*t))
                    .cloned()
                    .collect()
            } else {
                selection.conflicts.get_required_tables()
            };

        let mut res: Vec<String> = candidates
            .into_iter()
            .filter(|node| self.admits(selection, node))
            .collect();
        res.sort();
        res
    }

    /// Place a table node as an entry.
    pub fn place(&mut self, selection: &mut Selection, node: &str) -> bool {
        let allowed = self.entries(selection);
        if !allowed.contains(&node.to_string()) || !selection.conflicts.use_table(node) {
            return false;
        }
        self.relationships.use_table(node)
    }

    /// Candidate aliases that can be satisfied with a derived table.
    pub fn derivable(&self, selection: &Selection) -> Vec<String> {
        if !selection.contract.derivable {
            return Vec::new();
        }
        selection
            .conflicts
            .scopes
            .open()
            .into_iter()
            .map(|(alias, _)| alias)
            .filter(|alias| self.admits_derived(selection, alias))
            .collect()
    }

    /// Whether a derived table may open the FROM clause freely under any alias.
    pub fn may_derive_freely(&self, selection: &Selection) -> bool {
        selection.contract.derivable
            && self.nodes().is_empty()
            && selection.conflicts.is_satisfied()
    }

    /// Whether derived table alias is admissible.
    pub fn admits_derived(&self, selection: &Selection, alias: &str) -> bool {
        let mut trial = selection.conflicts.copy();
        if !trial.derive(alias) {
            return false;
        }
        self.leaves_placeable(selection, &trial, &qualify(DERIVED, alias))
    }

    /// Place a derived table under `alias`.
    pub fn place_derived(&mut self, selection: &mut Selection, alias: &str, table: Table) -> bool {
        let derivable = self.derivable(selection);
        if derivable.contains(&alias.to_string()) {
            selection.conflicts.derive(alias);
        } else if !self.may_derive_freely(selection) || selection.conflicts.scopes.contains(alias) {
            return false;
        }

        let node = qualify(DERIVED, alias);
        self.derived.insert(node.clone(), table);
        self.relationships.use_table(&node)
    }

    /// Candidate neighbors that may be joined to current head node.
    pub fn neighbors(&self, selection: &Selection) -> Vec<Neighbor> {
        let excluded = selection.conflicts.get_excluded_tables();
        self.relationships
            .get_joinable_neighbors(&excluded)
            .into_iter()
            .filter(|neighbor| self.admits(selection, &neighbor.table))
            .collect()
    }

    /// Permitted join types.
    pub fn join_types(&self) -> &[JoinType] {
        &self.join_types
    }

    /// Join neighbor with specified join type.
    pub fn join(
        &mut self,
        selection: &mut Selection,
        neighbor: &Neighbor,
        join_type: JoinType,
    ) -> bool {
        if !self.neighbors(selection).contains(neighbor) || !self.join_types.contains(&join_type) {
            return false;
        }
        if selection
            .conflicts
            .get_required_tables()
            .contains(&neighbor.table)
        {
            selection.conflicts.use_table(&neighbor.table);
        }
        self.relationships.join_table(neighbor, join_type)
    }
}

impl fmt::Display for Sources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.relationships)
    }
}
