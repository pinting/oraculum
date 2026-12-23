//! ORDER BY and LIMIT: how a complete result is presented.
//!
//! Both are written once the body of the query is complete - its FROM clause
//! placed, its grouping covering its items - and they no longer change what the
//! result holds, only its order and how much of it is returned. They share one
//! part, built when the body is left.
//!
//! What an ORDER BY may sort by depends on what the result is:
//!
//! * an **output name** is on offer for every name exactly one item goes by - a
//!   name two items share would be ambiguous, and SQL refuses it - where it is
//!   an `AS` alias, or a column's own name that, bare, still names that column
//!   (SQLite reads it as a column of the relation otherwise);
//! * over a **plain** query, any value of the relation as well, columns and
//!   scalar functions over them;
//! * over an **aggregated** one only single valued ones: grouped values,
//!   functions over them, and aggregates;
//! * over a `SELECT DISTINCT` or a **compound** query, output names alone. Once
//!   rows have been deduplicated or combined, nothing but the result's own
//!   columns is left to sort by.

use std::fmt;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::model::Kinds;
use crate::query::derivation::Output;
use crate::query::operand::Operand;
use crate::query::projection::Projection;
use crate::query::refinement::Refinement;

/// Sort direction (`ASC` or `DESC`).
pub type Direction = String;

/// Presentation clause managing ordering, limits, and offsets.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Presentation {
    /// The result columns, by name.
    pub outputs: Vec<Operand>,
    /// The values of the relation that may be sorted by, and that functions may be applied to.
    pub leaves: Vec<Operand>,
    /// Whether an aggregate may be sorted by.
    pub aggregates: bool,
    /// Ordering specifications: (operand, direction).
    pub order: Vec<(Operand, Direction)>,
    /// Row count limit.
    pub limit: Option<String>,
    /// Row offset count.
    pub offset: Option<String>,
}

impl Presentation {
    /// Create a new presentation with available output and leaf operands.
    pub fn new(outputs: Vec<Operand>, leaves: Vec<Operand>, aggregates: bool) -> Self {
        Self {
            outputs,
            leaves,
            aggregates,
            order: Vec::new(),
            limit: None,
            offset: None,
        }
    }

    fn is_ordered(&self, operand: &Operand) -> bool {
        self.order.iter().any(|(key, _)| key.same_value(operand))
    }

    /// What may be sorted by as a whole: outputs first, then leaves they do not spell.
    pub fn candidates(&self, kinds: Option<Kinds>) -> Vec<Operand> {
        let spelled: FxHashSet<String> = self
            .outputs
            .iter()
            .map(|out| out.text.to_lowercase())
            .collect();

        let leaves = self
            .leaves
            .iter()
            .filter(|leaf| !spelled.contains(&leaf.text.to_lowercase()));

        self.outputs
            .iter()
            .chain(leaves)
            .filter(|operand| {
                !self.is_ordered(operand)
                    && kinds.as_ref().is_none_or(|k| k.contains(&operand.kind()))
            })
            .cloned()
            .collect()
    }

    /// What a function sorted by may be applied to.
    pub fn arguments(&self) -> &[Operand] {
        &self.leaves
    }

    /// Add an ordering operand.
    pub fn sort(&self, operand: &Operand) -> Option<Self> {
        if (operand.is_column() || self.outputs.contains(operand)) && self.is_ordered(operand) {
            return None;
        }
        let mut clone = self.clone();
        clone.order.push((operand.clone(), String::new()));
        Some(clone)
    }

    /// Give the key just written its direction.
    pub fn direct(&self, direction: &str) -> Option<Self> {
        if self.order.is_empty() || !self.order.last().unwrap().1.is_empty() {
            return None;
        }
        let mut clone = self.clone();
        let last_idx = clone.order.len() - 1;
        clone.order[last_idx].1 = direction.to_string();
        Some(clone)
    }

    /// Set row count limit.
    pub fn limited(&self, count: &str) -> Option<Self> {
        if self.limit.is_some() {
            return None;
        }
        let mut clone = self.clone();
        clone.limit = Some(count.to_string());
        Some(clone)
    }

    /// Set row offset.
    pub fn offset_by(&self, count: &str) -> Option<Self> {
        if self.limit.is_none() || self.offset.is_some() {
            return None;
        }
        let mut clone = self.clone();
        clone.offset = Some(count.to_string());
        Some(clone)
    }

    /// What a compound's result may be sorted by: its output names, as the first member gave them.
    pub fn of_compound(result: &[Output]) -> Self {
        Self::new(
            outputs(result, &|_, name| format!("#{name}")),
            Vec::new(),
            false,
        )
    }

    /// What one query's result may be sorted by, which depends on what the result is.
    pub fn of_query(projection: &Projection, result: &[Output], refinement: &Refinement) -> Self {
        let items = &projection.items;

        let spelled = |position: usize| -> bool {
            let item = &items[position];
            if item.alias.is_some() {
                return true;
            }
            let bare = refinement.relation.resolve(item.output().unwrap_or(""));
            bare.is_some() && bare.unwrap().key == refinement.key(&item.expr)
        };

        let named: Vec<Operand> =
            positions(result, &|position, _| refinement.key(&items[position].expr))
                .into_iter()
                .filter(|(pos, _)| spelled(*pos))
                .map(|(_, output)| output)
                .collect();

        if projection.distinct {
            return Self::new(named, Vec::new(), false);
        }

        if refinement.is_aggregated(projection) {
            return Self::new(named, refinement.grouped(None), true);
        }

        Self::new(named, refinement.operands(None), false)
    }
}

/// Compute available output positions and operands.
pub fn positions<F>(result: &[Output], key: &F) -> Vec<(usize, Operand)>
where
    F: Fn(usize, &str) -> String,
{
    let mut counts: FxHashMap<String, usize> = FxHashMap::default();
    for out in result {
        if let Some(ref name) = out.name {
            *counts.entry(name.to_lowercase()).or_insert(0) += 1;
        }
    }

    let mut res = Vec::new();
    for (position, output) in result.iter().enumerate() {
        if let Some(ref name) = output.name {
            if counts.get(&name.to_lowercase()) == Some(&1) {
                res.push((
                    position,
                    Operand::new("", name, name, output.field.clone(), key(position, name)),
                ));
            }
        }
    }
    res
}

/// The columns of `result` an ORDER BY may name: those exactly one goes by.
pub fn outputs<F>(result: &[Output], key: &F) -> Vec<Operand>
where
    F: Fn(usize, &str) -> String,
{
    positions(result, key)
        .into_iter()
        .map(|(_, op)| op)
        .collect()
}

/// Whether a result has anything to sort by.
pub fn can_sort(projection: &Projection, compound: Option<&[Output]>) -> bool {
    if let Some(comp) = compound {
        return !outputs(comp, &|_, name| name.to_string()).is_empty();
    }
    !projection.distinct || !projection.unique_outputs().is_empty()
}

impl fmt::Display for Presentation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let order = self
            .order
            .iter()
            .map(|(k, d)| format!("{k} {d}").trim().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let limit_str = self.limit.as_deref().unwrap_or("");
        let offset_str = match &self.offset {
            Some(o) => format!(" OFFSET {o}"),
            None => String::new(),
        };
        write!(
            f,
            "Ordered by       = {}\nLimit            = {}{}",
            order, limit_str, offset_str
        )
    }
}
