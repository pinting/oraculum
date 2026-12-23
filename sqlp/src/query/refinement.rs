//! Everything written against the closed relation: WHERE, GROUP BY, HAVING.
//!
//! Once the FROM clause is closed the relation it produced is fixed, and the
//! clauses that follow only ever read it: a filter cannot require a table, a
//! grouping cannot add one. So they share one part, built when SOURCE is left,
//! that holds the relation and what each of them has written so far.
//!
//! The part is a value. Every operation answers with a new one, so a branch that
//! copies its query shares it until something is written.

use std::fmt;

use crate::model::TypeClass;
use crate::query::expression::Expr;
use crate::query::grouping::Grouping;
use crate::query::operand::Operand;
use crate::query::projection::Projection;
use crate::query::relation::Relation;

/// Refinement clause state: filters, grouping keys, and having predicates over closed relation.
#[derive(Clone, Debug)]
pub struct Refinement {
    pub relation: Relation,
    pub grouping: Grouping,
    pub where_filters: Vec<String>,
    pub having_filters: Vec<String>,
}

impl Refinement {
    /// Create a new refinement over a closed `relation`.
    pub fn new(relation: Relation) -> Self {
        Self {
            relation,
            grouping: Grouping::new(),
            where_filters: Vec::new(),
            having_filters: Vec::new(),
        }
    }

    /// Columns of the relation, optionally only those of one class.
    pub fn operands(&self, kind: Option<TypeClass>) -> Vec<Operand> {
        self.relation.get_operands(kind)
    }

    /// Columns that may be grouped on next: every one not grouped yet.
    pub fn group_candidates(&self) -> Vec<Operand> {
        self.operands(None)
            .into_iter()
            .filter(|op| !self.grouping.contains(op))
            .collect()
    }

    /// Every grouped value: each spelling of a grouped column, and each computed key.
    ///
    /// These are what may be written as a whole wherever only grouped values
    /// may stand - HAVING, and the ORDER BY of a grouped query.
    pub fn grouped(&self, kind: Option<TypeClass>) -> Vec<Operand> {
        let mut columns: Vec<Operand> = self
            .operands(kind)
            .into_iter()
            .filter(|op| self.grouping.contains(op))
            .collect();

        let computed: Vec<Operand> = self
            .grouping
            .keys
            .iter()
            .filter(|key| !key.is_column() && (kind.is_none() || Some(key.kind()) == kind))
            .cloned()
            .collect();

        columns.extend(computed);
        columns
    }

    /// The key an expression of the projection has in this relation.
    pub fn key(&self, expr: &Expr) -> String {
        expr.render(&|col| self.relation.key(col).to_string())
    }

    /// Whether the query folds groups: it groups, or it aggregates without grouping.
    pub fn is_aggregated(&self, projection: &Projection) -> bool {
        !self.grouping.is_empty() || projection.has_aggregates()
    }

    /// Whether every item is single valued, which is only a question once the query aggregates.
    pub fn covers(&self, projection: &Projection) -> bool {
        if !self.is_aggregated(projection) {
            return true;
        }
        projection
            .items
            .iter()
            .all(|item| self.grouping.covers(&item.expr, &|e| self.key(e)))
    }

    /// Add a WHERE filter condition.
    pub fn filter(&self, text: &str) -> Self {
        let mut clone = self.clone();
        clone.where_filters.push(text.to_string());
        clone
    }

    /// Add a grouping key operand.
    pub fn group(&self, key: &Operand) -> Option<Self> {
        let grouped = self.grouping.add(key)?;
        let mut clone = self.clone();
        clone.grouping = grouped;
        Some(clone)
    }

    /// Add a HAVING filter condition.
    pub fn having_filter(&self, text: &str) -> Self {
        let mut clone = self.clone();
        clone.having_filters.push(text.to_string());
        clone
    }
}

impl fmt::Display for Refinement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Used filters     = {}\nGrouped by       = {}\nHaving           = {}",
            self.where_filters.join(", "),
            self.grouping,
            self.having_filters.join(", ")
        )
    }
}
