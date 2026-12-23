//! The PROJECTION part of a query: what is selected, and what that demands.
//!
//! `Projection` records the items; `Conflicts` turns each column into a demand on
//! the tables. They change together - every column narrows the table space - so
//! they are one part, and this is the only place either is written.
//!
//! An item is an expression, and its columns are demanded as they are written,
//! before the item is complete: `LOWER(` has to know that what follows is text,
//! and the column inside it narrows the tables the moment it is taken. A column
//! written where nothing fixed its class may be narrowed afterwards - `id + 1`
//! only learns `id` is numeric at the `+` - and narrowing it is demanding it
//! again under the narrower class, which the algebra takes as one more factor.

use std::fmt;
use std::sync::Arc;

use rustc_hash::FxHashSet;

use crate::model::{Kinds, Schema, LITERAL_CLASSES};
use crate::query::contract::Contract;
use crate::query::expression::{Column, Expr};
use crate::query::names::{Exclusion, NameUse};
use crate::query::placement::placeable;
use crate::query::projection::Projection;
use crate::resolution::Conflicts;

/// Fresh marker for an uncommitted alias name during lookup.
pub const FRESH: &str = "\0";

/// Selection state combining projection items and conflict constraints.
#[derive(Clone, Debug)]
pub struct Selection {
    pub schema: Arc<Schema>,
    pub projection: Projection,
    pub conflicts: Conflicts,
    pub bare: FxHashSet<String>,
    pub reserved: Exclusion,
    pub contract: Contract,
}

impl Selection {
    /// Create a new selection state.
    pub fn new(schema: Arc<Schema>, base: Exclusion, contract: Contract) -> Self {
        let conflicts = Conflicts::new(&schema, contract.derivable);
        Self {
            schema,
            projection: Projection::new(),
            conflicts,
            bare: FxHashSet::default(),
            reserved: base,
            contract,
        }
    }

    /// The alias an `<alias>.` has opened, until the next column consumes it.
    pub fn qualifier(&self) -> &str {
        &self.projection.qualifier
    }

    /// Whether this selection must remain a simple select.
    pub fn is_simple(&self) -> bool {
        self.contract.simple
    }

    /// What a name invented in a subquery of this one may not spell.
    pub fn enclosing_reserved(&self) -> Exclusion {
        let aliases = self.projection.aliases();
        let scopes = self.conflicts.scopes.names();
        let mut all = aliases;
        all.extend(scopes);
        self.reserved.including(all)
    }

    /// The tables the FROM clause may place one node of at most.
    pub fn once(&self) -> &FxHashSet<String> {
        &self.contract.once
    }

    /// Every column named without a qualifier so far, the item being written's too.
    pub fn bare_columns(&self) -> &FxHashSet<String> {
        &self.bare
    }

    /// Columns that may be written next, of `kinds` where given, sorted.
    pub fn columns(&self, kinds: Option<Kinds>, qualifier: Option<&str>) -> Vec<String> {
        let scope = qualifier.unwrap_or(&self.projection.qualifier);
        let columns = self.conflicts.get_fields(scope, kinds.as_ref());
        let mut valid: Vec<String> = columns
            .into_iter()
            .filter(|col| self.keeps_placeable(scope, col, kinds.clone()))
            .collect();
        valid.sort();
        valid
    }

    /// Whether selecting `column` in `scope` leaves a FROM clause to write; see `placement.rs`.
    pub fn keeps_placeable(&self, scope: &str, column: &str, kinds: Option<Kinds>) -> bool {
        if scope.is_empty() && self.conflicts.scopes.names().is_empty() {
            return true;
        }

        let mut trial = self.conflicts.copy();
        if !trial.use_field(scope, column, kinds.as_ref()) {
            return false;
        }

        let bare = if !scope.is_empty() {
            self.bare.clone()
        } else {
            let mut b = self.bare.clone();
            b.insert(column.to_string());
            b
        };

        placeable(
            &self.schema,
            &trial,
            &bare,
            &[],
            &self.contract.once,
            self.contract.derivable,
        )
    }

    /// Whether a new alias would have a column to offer here.
    pub fn can_open(&self, kinds: Option<Kinds>) -> bool {
        !self.columns(kinds, Some(FRESH)).is_empty()
    }

    /// The aliases already opened that still have a column to offer here.
    pub fn useful(&self, kinds: Option<Kinds>) -> Vec<String> {
        self.conflicts
            .scopes
            .names()
            .into_iter()
            .filter(|scope| !self.columns(kinds.clone(), Some(scope)).is_empty())
            .collect()
    }

    /// What a name invented for `use_kind` may not spell; see `names.rs`.
    pub fn reserved(&self, use_kind: NameUse, kinds: Option<Kinds>) -> Exclusion {
        let aliases = self.projection.aliases();
        let scopes = self.conflicts.scopes.names();

        if use_kind == NameUse::Qualifier {
            let useful_scopes = self.useful(kinds);
            let useless: Vec<String> = scopes
                .iter()
                .filter(|s| !useful_scopes.contains(s))
                .cloned()
                .collect();
            let mut combined = aliases;
            combined.extend(useless);
            self.reserved.including(combined).respelling(useful_scopes)
        } else {
            let mut combined = aliases;
            combined.extend(scopes);
            self.reserved.including(combined)
        }
    }

    /// Whether `<alias>.` may be written here: some alias has a column to offer.
    pub fn can_qualify(&self, kinds: Option<Kinds>) -> bool {
        self.can_open(kinds.clone()) || !self.useful(kinds).is_empty()
    }

    /// Whether a value of `kinds` can be written at all: a literal, or some column.
    pub fn can_supply(&self, kinds: Option<Kinds>) -> bool {
        if let Some(ref kinds_set) = kinds {
            if LITERAL_CLASSES.iter().any(|k| kinds_set.contains(k)) {
                return true;
            }
        } else {
            return true;
        }

        !self.columns(kinds.clone(), Some("")).is_empty() || self.can_qualify(kinds)
    }

    /// Whether every one of `columns` can still be of `kinds`, all at once.
    pub fn can_narrow(&self, columns: &[Column], kinds: Kinds) -> bool {
        let mut trial = self.conflicts.copy();
        for col in columns {
            if !trial.use_field(&col.qualifier, &col.name, Some(&kinds)) {
                return false;
            }
        }

        placeable(
            &self.schema,
            &trial,
            &self.bare,
            &[],
            &self.contract.once,
            self.contract.derivable,
        )
    }

    /// Whether this selection allows aggregates.
    pub fn allows_aggregates(&self) -> bool {
        !self.contract.simple
    }

    /// The classes the next item may have, where the shape fixes them.
    pub fn item_kinds(&self) -> Option<Kinds> {
        self.contract.kinds_at(self.projection.items.len())
    }

    /// Whether `expr` may be added as the next item.
    pub fn admits(&self, expr: &Expr) -> bool {
        self.contract.admits(&self.projection, expr)
    }

    fn requirement(&self, expr: &Expr) -> Option<(Column, Kinds)> {
        if let Expr::Column(ref col) = expr {
            let (required, kinds) = self.contract.requirement(Some(&col.name));
            if required {
                if let Some(k) = kinds {
                    return Some((col.clone(), k));
                }
            }
        }
        None
    }

    /// Whether `expr` may only be added with an `AS`; see `contract.rs`.
    pub fn needs_name(&self, expr: &Expr) -> bool {
        if self.contract.needs_name(&self.projection, expr) {
            return true;
        }
        if let Some((col, kinds)) = self.requirement(expr) {
            if !self.can_narrow(&[col], kinds) {
                return true;
            }
        }
        false
    }

    /// Whether another item may come after the one being written.
    pub fn can_follow(&self) -> bool {
        let following = self.contract.kinds_at(self.projection.items.len() + 1);
        self.contract.has_room(&self.projection, 1) && self.can_supply(following)
    }

    /// Whether the item being written, going by `output`, may be the last.
    pub fn can_end(&self, output: Option<&str>) -> bool {
        self.contract.may_end_with(&self.projection, output)
    }

    /// Whether the projection may be left for the FROM clause.
    pub fn is_complete(&self) -> bool {
        if self.projection.items.is_empty() || !self.projection.qualifier.is_empty() {
            return false;
        }
        self.contract.is_met(&self.projection)
    }

    /// Open qualifier namespace.
    pub fn open(&mut self, qualifier: &str) -> bool {
        if !self.reserved(NameUse::Qualifier, None).allows(qualifier) {
            return false;
        }
        self.projection = self.projection.open(qualifier);
        true
    }

    /// Demand `column`, under the open qualifier, as a value of `kinds`.
    pub fn column(&mut self, col: &str, kinds: Option<Kinds>) -> bool {
        let q = self.projection.qualifier.clone();
        if !self.conflicts.use_field(&q, col, kinds.as_ref()) {
            return false;
        }
        if q.is_empty() {
            self.bare.insert(col.to_string());
        }
        self.projection = self.projection.consume();
        true
    }

    /// Demand `columns` again, now that their value has to be of `kinds`.
    pub fn narrow(&mut self, columns: &[Column], kinds: Kinds) -> bool {
        for col in columns {
            if !self
                .conflicts
                .use_field(&col.qualifier, &col.name, Some(&kinds))
            {
                return false;
            }
        }
        true
    }

    /// Add an expression as a projected item.
    pub fn add(&mut self, expr: Expr) -> bool {
        if !self.admits(&expr) {
            return false;
        }
        if let Some((col, kinds)) = self.requirement(&expr) {
            if !self.narrow(&[col], kinds) {
                return false;
            }
        }
        self.projection = self.projection.add(expr);
        true
    }

    /// Name the item just written.
    pub fn name(&mut self, alias: &str) -> bool {
        if !self.reserved(NameUse::Output, None).allows(alias) {
            return false;
        }
        if let Some(named) = self.projection.name_last(alias) {
            self.projection = named;
            true
        } else {
            false
        }
    }

    /// Deduplicate projection (`SELECT DISTINCT`).
    pub fn deduplicate(&mut self) -> bool {
        if self.contract.simple || !self.projection.items.is_empty() {
            return false;
        }
        self.projection = self.projection.deduplicate();
        true
    }
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Selected items   = {}\n{}",
            self.projection, self.conflicts
        )
    }
}
