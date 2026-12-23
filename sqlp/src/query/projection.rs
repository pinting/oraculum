//! The projection: what a query has selected, item by item.
//!
//! An item is an expression (`expression.rs`), optionally named by `AS`. The
//! projection records the items in order and answers the questions the later
//! clauses ask about them:
//!
//! * which names it outputs, which is what a derived table's columns are called
//!   and what an ORDER BY may refer to;
//! * which columns it names bare, which no two FROM nodes may then both supply;
//! * whether it aggregates, which decides whether the rest of it has to be
//!   grouped.
//!
//! It also holds the one piece of state that spans two tokens: the qualifier an
//! `<alias>.` opens, which the column after the dot consumes.

use std::fmt;

use rustc_hash::FxHashSet;

use crate::query::expression::{Column, Expr};

/// A projected item, consisting of an expression and optional alias.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    pub expr: Expr,
    pub alias: Option<String>,
}

impl Item {
    /// Create a new item with no alias.
    pub fn new(expr: Expr) -> Self {
        Self { expr, alias: None }
    }

    /// The name the item's column goes by in the result, if it has one.
    pub fn output(&self) -> Option<&str> {
        if let Some(ref alias) = self.alias {
            return Some(alias.as_str());
        }
        if let Expr::Column(Column { ref name, .. }) = self.expr {
            return Some(name.as_str());
        }
        None
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.alias {
            Some(alias) => write!(f, "{} AS {}", self.expr, alias),
            None => write!(f, "{}", self.expr),
        }
    }
}

/// The projection list of a SELECT query.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Projection {
    pub items: Vec<Item>,
    pub qualifier: String,
    pub distinct: bool,
}

impl Projection {
    /// Create an empty projection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Open an alias qualifier prefix.
    pub fn open(&self, qualifier: &str) -> Self {
        let mut clone = self.clone();
        clone.qualifier = qualifier.to_string();
        clone
    }

    /// Close the qualifier, consumed by the column just written.
    pub fn consume(&self) -> Self {
        let mut clone = self.clone();
        clone.qualifier.clear();
        clone
    }

    /// Mark projection as `SELECT DISTINCT`.
    pub fn deduplicate(&self) -> Self {
        let mut clone = self.clone();
        clone.distinct = true;
        clone
    }

    /// Add an expression as the next projected item.
    pub fn add(&self, expr: Expr) -> Self {
        let mut clone = self.clone();
        clone.items.push(Item::new(expr));
        clone
    }

    /// Name the item just written; `None` where it is named already.
    pub fn name_last(&self, alias: &str) -> Option<Self> {
        if self.items.is_empty() || self.items.last().unwrap().alias.is_some() {
            return None;
        }
        let mut clone = self.clone();
        let last_idx = clone.items.len() - 1;
        clone.items[last_idx].alias = Some(alias.to_string());
        Some(clone)
    }

    /// The output names of the items that have one, in order.
    pub fn outputs(&self) -> Vec<&str> {
        self.items.iter().filter_map(|it| it.output()).collect()
    }

    /// The output names exactly one item goes by, which is what a name may refer to.
    pub fn unique_outputs(&self) -> FxHashSet<String> {
        use rustc_hash::FxHashMap;
        let mut counts = FxHashMap::default();
        for out in self.outputs() {
            *counts.entry(out.to_lowercase()).or_insert(0) += 1;
        }
        self.outputs()
            .into_iter()
            .filter(|out| counts.get(&out.to_lowercase()) == Some(&1))
            .map(|s| s.to_string())
            .collect()
    }

    /// The names `AS` introduced.
    pub fn aliases(&self) -> FxHashSet<String> {
        self.items
            .iter()
            .filter_map(|it| it.alias.clone())
            .collect()
    }

    /// Whether any item aggregates.
    pub fn has_aggregates(&self) -> bool {
        self.items.iter().any(|it| it.expr.aggregates())
    }
}

impl fmt::Display for Projection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self
            .items
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        if self.distinct {
            write!(f, "DISTINCT {text}")
        } else {
            write!(f, "{text}")
        }
    }
}
