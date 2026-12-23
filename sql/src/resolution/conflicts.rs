//! Field selection state.
//!
//! The facade that merges `Root` (unqualified fields) and `Scopes` (aliased
//! fields) into one interface for the required and excluded table queries the FROM
//! clause needs. This is what the projection of a query is resolved against.
//!
//! Two properties the token driven engine depends on:
//!
//! * Selections report failure with a bool instead of raising, because a selector
//!   runs while the engine is speculatively expanding nodes and a rejected
//!   alternative is ordinary rather than exceptional.
//! * `copy()` gives every branch of the syntax graph its own state, sharing the
//!   parts that are immutable once built.
//!
//! What was selected is not recorded here - the projection of the query keeps
//! the items, this keeps only what they imply about the tables.

use rustc_hash::FxHashSet as HashSet;
use std::sync::Arc;

use super::columns::ColumnIndex;
use super::root::Root;
use super::scopes::Scopes;
use crate::model::{unqualify, Kinds, Schema};

/// Combined field selection and conflict tracking facade.
#[derive(Clone, Debug)]
pub struct Conflicts {
    index: Arc<ColumnIndex>,
    pub root: Root,
    pub scopes: Scopes,
}

impl Conflicts {
    /// Resolution over `schema`; `derivable` where an alias may still turn out a derived table.
    pub fn new(schema: &Schema, derivable: bool) -> Self {
        let index = Arc::new(ColumnIndex::new(schema));
        let root = Root::new(Arc::clone(&index));
        let scopes = Scopes::new(Arc::clone(&index), derivable);

        Self {
            index,
            root,
            scopes,
        }
    }

    /// Clone of the conflict state.
    pub fn copy(&self) -> Self {
        self.clone()
    }

    /// Select `field`, qualified by `scope` when it is not empty.
    ///
    /// `kinds` restricts the classes the column may have, which is what
    /// handing it to a function does.
    pub fn use_field(&mut self, scope: &str, field: &str, kinds: Option<&Kinds>) -> bool {
        if scope.is_empty() {
            self.root.use_field(field, kinds)
        } else {
            self.scopes.use_field(scope, field, kinds)
        }
    }

    /// Fields still selectable in `scope`.
    ///
    /// An alias that has not been used yet may still become any table, so it
    /// offers every field in the schema - of an accepted class, for an
    /// argument.
    pub fn get_fields(&self, scope: &str, kinds: Option<&Kinds>) -> HashSet<String> {
        if scope.is_empty() {
            self.root.get_fields(kinds)
        } else if let Some(fields) = self.scopes.get_fields(scope, kinds) {
            fields
        } else {
            self.index.fields(kinds)
        }
    }

    /// Excluded fields in `scope`.
    pub fn get_excluded_fields(&self, scope: &str) -> HashSet<String> {
        if scope.is_empty() {
            self.root.get_excluded_fields().clone()
        } else {
            self.scopes.get_excluded_fields(scope).unwrap_or_default()
        }
    }

    /// Nodes the FROM clause still has to supply, as `"table"` or `"table alias"`.
    pub fn get_required_tables(&self) -> HashSet<String> {
        let mut req = self.root.get_required_tables();
        req.extend(self.scopes.get_required_tables());
        req
    }

    /// Tables that cannot be used.
    pub fn get_excluded_tables(&self) -> HashSet<String> {
        let mut exc = self.root.get_excluded_tables();
        exc.extend(self.scopes.get_excluded_tables());
        exc
    }

    /// Satisfy a node, named `"table"` or `"table alias"`.
    pub fn use_table(&mut self, node: &str) -> bool {
        let (table, alias) = unqualify(node);
        if alias.is_empty() {
            return self.root.use_table(&table);
        }

        if !self.scopes.use_table(&alias, &table) {
            return false;
        }

        // The table is present under an alias, so root constraints naming it
        // are satisfied too.
        if !self.root.is_satisfied() {
            self.root.use_table(&table);
        }

        true
    }

    /// Satisfy `alias` with a derived table, which supplies no table the root needs.
    pub fn derive(&mut self, alias: &str) -> bool {
        self.scopes.derive(alias)
    }

    /// Whether both root and all scopes are satisfied.
    pub fn is_satisfied(&self) -> bool {
        self.root.is_satisfied() && self.scopes.is_satisfied()
    }
}

impl std::fmt::Display for Conflicts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut exc_fields: Vec<String> = self.get_excluded_fields("").into_iter().collect();
        exc_fields.sort();
        let mut exc_tables: Vec<String> = self.get_excluded_tables().into_iter().collect();
        exc_tables.sort();

        write!(
            f,
            "Satisfied        = {}\nExcluded fields  = {}\nRoot tables      = {}\nScopes tables    = {}\nExcluded tables  = {}",
            self.is_satisfied(),
            exc_fields.join(", "),
            self.root,
            self.scopes,
            exc_tables.join(", ")
        )
    }
}
