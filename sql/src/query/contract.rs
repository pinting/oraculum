//! Contract: what a projection owes the place its query stands in.
//!
//! The frame of a query (`frame.rs`) says where it stands; the contract is what
//! that means for the items it may select, as three rules over the projection:
//!
//! * **named** - the body of a definition exports its items as the columns of a
//!   table, so every item needs a name and no two may share one. An item that
//!   has none, or whose column's name another item goes by, may only be added
//!   with an `AS`;
//! * **shaped** - a definition with a column list, or a later member of a
//!   compound, has to produce a fixed number of items, each of a fixed class
//!   (`shape.rs`);
//! * **simple** - a recursive member may not aggregate, window or deduplicate,
//!   and the definition it reads may be placed **once** at most.
//!
//! A subquery adds its own (`purpose.rs`):
//!
//! * **single row** - a scalar subquery has to aggregate the whole of what it
//!   reads, so every item is an aggregate expression and nothing is grouped;
//! * **required** - a derived table has to export the columns the projection
//!   around it already read off its alias, each of the classes it read it as.
//!   Those are column names, which no alias may spell, so each is a column item
//!   of that name - and a column of that name that could not be of the class
//!   is offered only with an `AS`;
//! * **forbidden** - nor may it export a name the projection around it uses
//!   bare, which would make that name ambiguous: a column of that name is
//!   offered only with an `AS` too.
//!
//! **derivable** says whether a derived table may still be opened in the query's
//! own FROM clause, which only the nesting limit takes away.
//!
//! A contract is a value and reads the projection it is handed, so the selection
//! asks it and nothing else has to know which rules a frame implies.

use rustc_hash::FxHashSet;

use crate::model::Kinds;
use crate::query::expression::Expr;
use crate::query::projection::{Item, Projection};
use crate::query::shape::Shape;

/// Requirements and constraints imposed on a query's projection.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Contract {
    pub named: bool,
    pub shape: Option<Shape>,
    pub simple: bool,
    pub once: FxHashSet<String>,
    pub single_row: bool,
    pub required: Vec<(String, Option<Kinds>)>,
    pub forbidden: FxHashSet<String>,
    pub derivable: bool,
}

impl Contract {
    /// Whether `name` is required, and of which classes.
    pub fn requirement(&self, name: Option<&str>) -> (bool, Option<Kinds>) {
        if let Some(name) = name {
            for (req, kinds) in &self.required {
                if req == name {
                    return (true, kinds.clone());
                }
            }
        }
        (false, None)
    }

    /// The classes the item at `position` may have, where the shape fixes them.
    pub fn kinds_at(&self, position: usize) -> Option<Kinds> {
        let shape = self.shape.as_ref()?;
        if position >= shape.len() {
            return None;
        }
        shape.at(position).cloned()
    }

    /// Whether `more` items beyond the next one still fit.
    pub fn has_room(&self, projection: &Projection, more: usize) -> bool {
        self.shape
            .as_ref()
            .is_none_or(|s| projection.items.len() + more < s.len())
    }

    /// Whether `expr` may be added as the next item.
    pub fn admits(&self, projection: &Projection, expr: &Expr) -> bool {
        if !self.has_room(projection, 0) {
            return false;
        }
        if self.single_row && !expr.aggregates() {
            return false;
        }
        if self.simple && (expr.aggregates() || expr.windows()) {
            return false;
        }
        true
    }

    /// Whether `expr` may only be added with an `AS`, as far as names alone decide.
    pub fn needs_name(&self, projection: &Projection, expr: &Expr) -> bool {
        if !self.named {
            return false;
        }
        let item = Item::new(expr.clone());
        let output = item.output();
        match output {
            None => true,
            Some(out) => projection.outputs().contains(&out) || self.forbidden.contains(out),
        }
    }

    /// Whether the item being written, going by `output`, may be the last.
    pub fn may_end_with(&self, projection: &Projection, output: Option<&str>) -> bool {
        if let Some(ref shape) = self.shape {
            if projection.items.len() + 1 != shape.len() {
                return false;
            }
        }
        let mut outputs: FxHashSet<Option<&str>> =
            projection.outputs().into_iter().map(Some).collect();
        outputs.insert(output);
        self.required
            .iter()
            .all(|(name, _)| outputs.contains(&Some(name.as_str())))
    }

    /// Whether the projection, as it stands, is all its frame asked for.
    pub fn is_met(&self, projection: &Projection) -> bool {
        if let Some(ref shape) = self.shape {
            if projection.items.len() != shape.len() {
                return false;
            }
        }
        let outputs = projection.outputs();
        if self
            .required
            .iter()
            .any(|(name, _)| !outputs.contains(&name.as_str()))
        {
            return false;
        }
        if !self.named {
            return true;
        }
        let unique: FxHashSet<&str> = outputs.iter().copied().collect();
        outputs.len() == projection.items.len() && unique.len() == outputs.len()
    }
}
