//! Aliased field resolution.
//!
//! An alias refers to exactly one table, so unlike `root.rs` there is no
//! cross-talk to model: plain set intersection narrows the candidates as fields
//! are selected. A field handed to a function intersects with the owners whose
//! column is of an accepted class, which is the whole of typing here. As in
//! `root.rs`, failures are reported with a bool rather than raised, because
//! selections are applied speculatively during expansion.
//!
//! Where the query may still open a derived table, an alias may also turn out to
//! be one, `(SELECT ...) AS u`, and a derived table can export any column some
//! table has - `u.email` beside `u.title` is a join written inside it. So a
//! **derivable** alias keeps every field on offer, and its candidates may run out
//! without it failing: then only a derived table can be it. Whether an alias has
//! been placed is its own state, apart from its candidates, for that reason.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::sync::Arc;

use super::columns::ColumnIndex;
use crate::model::Kinds;

/// Resolver for a single alias namespace.
#[derive(Clone, Debug)]
pub struct Scope {
    index: Arc<ColumnIndex>,
    derivable: bool,
    candidates: HashSet<String>,
    fields: HashSet<String>,
    demands: HashMap<String, Option<Kinds>>,
    placed: bool,
}

impl Scope {
    /// Create a new alias scope over `index`.
    pub fn new(index: Arc<ColumnIndex>, derivable: bool) -> Self {
        let candidates = index.tables().clone();
        let mut scope = Self {
            index,
            derivable,
            candidates,
            fields: HashSet::default(),
            demands: HashMap::default(),
            placed: false,
        };
        scope.refresh_fields();
        scope
    }

    fn refresh_fields(&mut self) {
        if self.placed {
            self.fields = HashSet::default();
        } else if self.derivable {
            self.fields = self.index.fields(None);
        } else {
            self.fields = self
                .index
                .iter()
                .filter(|(_, owners)| owners.iter().any(|o| self.candidates.contains(o)))
                .map(|(name, _)| name.clone())
                .collect();
        }
    }

    /// Fields still selectable, optionally as an argument restricted to `kinds`.
    pub fn get_fields(&self, kinds: Option<&Kinds>) -> HashSet<String> {
        if kinds.is_none() {
            return self.fields.clone();
        }

        if self.derivable && !self.placed {
            return self.index.fields(kinds);
        }

        self.fields
            .iter()
            .filter(|name| {
                let owners = self.index.owners(name, kinds);
                owners.iter().any(|o| self.candidates.contains(o))
            })
            .cloned()
            .collect()
    }

    /// Narrow candidates by requiring `field` (with optional class constraints `kinds`).
    pub fn use_field(&mut self, field: &str, kinds: Option<&Kinds>) -> bool {
        if self.placed {
            return false;
        }

        let owners = self.index.owners(field, kinds);
        let next_candidates: HashSet<String> =
            self.candidates.intersection(&owners).cloned().collect();

        // A derived table can supply what no single table can, as long as
        // some table has the column for it to select.
        if next_candidates.is_empty() && !(self.derivable && !owners.is_empty()) {
            return false;
        }

        self.candidates = next_candidates;

        if let Some(known) = self.demands.get_mut(field) {
            let combined = match (known.take(), kinds) {
                (None, None) => None,
                (Some(k), None) => Some(k),
                (None, Some(k)) => Some(k.clone()),
                (Some(k1), Some(k2)) => {
                    let inter: Kinds = k1.intersection(k2).cloned().collect();
                    Some(inter)
                }
            };
            *known = combined;
        } else {
            self.demands.insert(field.to_string(), kinds.cloned());
        }

        self.refresh_fields();
        true
    }

    /// The fields selected in the alias, each with the classes it has to have.
    pub fn demands(&self) -> &HashMap<String, Option<Kinds>> {
        &self.demands
    }

    /// Satisfy the alias with a derived table rather than one of its candidates.
    pub fn derive(&mut self) -> bool {
        if self.placed || !self.derivable {
            return false;
        }
        self.placed = true;
        self.refresh_fields();
        true
    }

    /// Pin the alias to `name`, which satisfies the scope.
    pub fn use_table(&mut self, name: &str) -> bool {
        if self.placed || !self.candidates.contains(name) {
            return false;
        }
        self.placed = true;
        self.refresh_fields();
        true
    }

    /// The tables the alias may still be; none once it is placed.
    pub fn get_required_tables(&self) -> HashSet<String> {
        if self.placed {
            HashSet::default()
        } else {
            self.candidates.clone()
        }
    }

    /// Tables that cannot satisfy this alias.
    pub fn get_excluded_tables(&self) -> HashSet<String> {
        let req = self.get_required_tables();
        self.index.tables().difference(&req).cloned().collect()
    }

    /// Fields that this alias can no longer provide.
    pub fn get_excluded_fields(&self) -> HashSet<String> {
        self.index
            .fields(None)
            .difference(&self.fields)
            .cloned()
            .collect()
    }

    /// Whether this scope has been placed/satisfied.
    pub fn is_satisfied(&self) -> bool {
        self.placed
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.placed {
            return write!(f, "1");
        }
        if self.candidates.is_empty() {
            return write!(f, "(derived)");
        }
        let mut sorted: Vec<String> = self.candidates.iter().cloned().collect();
        sorted.sort();
        write!(f, "{}", sorted.join(" ^ "))
    }
}
