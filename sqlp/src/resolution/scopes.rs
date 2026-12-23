//! Registry of alias namespaces.
//!
//! A scope is created lazily the first time an alias is used. Table names are
//! reported qualified as `"<table> <alias>"` (`model.names.qualify`), which is the
//! node naming the join graph in `relationships.rs` expects and what distinguishes `users` from
//! `users u` when both appear in one query.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::sync::Arc;

use super::columns::ColumnIndex;
use super::scope::Scope;
use crate::model::{qualify, Kinds};

/// Registry of alias namespaces.
#[derive(Clone, Debug)]
pub struct Scopes {
    scopes: HashMap<String, Scope>,
    index: Arc<ColumnIndex>,
    derivable: bool,
}

impl Scopes {
    /// Create an empty scope registry over `index`.
    pub fn new(index: Arc<ColumnIndex>, derivable: bool) -> Self {
        Self {
            scopes: HashMap::default(),
            index,
            derivable,
        }
    }

    /// Sorted list of opened alias names.
    pub fn names(&self) -> Vec<String> {
        let mut list: Vec<String> = self.scopes.keys().cloned().collect();
        list.sort();
        list
    }

    /// Whether `alias` is registered.
    pub fn contains(&self, alias: &str) -> bool {
        self.scopes.contains_key(alias)
    }

    /// Every alias not placed yet, with the tables it may still be, sorted.
    pub fn open(&self) -> Vec<(String, HashSet<String>)> {
        let mut list: Vec<(String, HashSet<String>)> = self
            .scopes
            .iter()
            .filter(|(_, scope)| !scope.is_satisfied())
            .map(|(alias, scope)| (alias.clone(), scope.get_required_tables()))
            .collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list
    }

    /// Narrow the alias by `field`, creating the scope on first use.
    pub fn use_field(&mut self, scope: &str, field: &str, kinds: Option<&Kinds>) -> bool {
        if let Some(existing) = self.scopes.get_mut(scope) {
            existing.use_field(field, kinds)
        } else {
            let mut new_scope = Scope::new(Arc::clone(&self.index), self.derivable);
            if !new_scope.use_field(field, kinds) {
                return false;
            }
            self.scopes.insert(scope.to_string(), new_scope);
            true
        }
    }

    /// The fields `scope` still offers, or `None` for an alias not yet opened.
    pub fn get_fields(&self, scope: &str, kinds: Option<&Kinds>) -> Option<HashSet<String>> {
        self.scopes.get(scope).map(|s| s.get_fields(kinds))
    }

    /// The fields `scope` has excluded, or `None` if not opened.
    pub fn get_excluded_fields(&self, scope: &str) -> Option<HashSet<String>> {
        self.scopes.get(scope).map(|s| s.get_excluded_fields())
    }

    /// Required tables across all open alias scopes (qualified as `"table alias"`).
    pub fn get_required_tables(&self) -> HashSet<String> {
        let mut res = HashSet::default();
        for (alias, scope) in &self.scopes {
            for table in scope.get_required_tables() {
                res.insert(qualify(&table, alias));
            }
        }
        res
    }

    /// Excluded tables across all open alias scopes (qualified as `"table alias"`).
    pub fn get_excluded_tables(&self) -> HashSet<String> {
        let mut res = HashSet::default();
        for (alias, scope) in &self.scopes {
            for table in scope.get_excluded_tables() {
                res.insert(qualify(&table, alias));
            }
        }
        res
    }

    /// What `scope` has had selected in it; see [`Scope::demands`].
    pub fn demands(&self, scope: &str) -> HashMap<String, Option<Kinds>> {
        self.scopes
            .get(scope)
            .map(|s| s.demands().clone())
            .unwrap_or_default()
    }

    /// Satisfy `scope` with a derived table.
    pub fn derive(&mut self, scope: &str) -> bool {
        if let Some(s) = self.scopes.get_mut(scope) {
            s.derive()
        } else {
            false
        }
    }

    /// Pin `scope` to `table`.
    pub fn use_table(&mut self, scope: &str, table: &str) -> bool {
        if let Some(s) = self.scopes.get_mut(scope) {
            s.use_table(table)
        } else {
            false
        }
    }

    /// Whether all scopes are satisfied.
    pub fn is_satisfied(&self) -> bool {
        self.scopes.values().all(|s| s.is_satisfied())
    }
}

impl std::fmt::Display for Scopes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.scopes.is_empty() {
            return Ok(());
        }
        let mut parts: Vec<String> = self
            .scopes
            .iter()
            .map(|(name, s)| format!("{name} = {s}"))
            .collect();
        parts.sort();
        write!(f, "{}", parts.join("; "))
    }
}
