//! GROUP BY: the values a query groups on, and what they cover.
//!
//! Grouping is written against the closed relation, like a filter, so a key is an
//! `Operand`: a column, or a scalar function over columns. Two spellings of one
//! column are one key - `GROUP BY u.email` and `GROUP BY email` say the same thing
//! where one node supplies `email` - and a column is grouped once.
//!
//! What grouping decides is which values the projection may keep. Once a query
//! aggregates, every item has to be single valued per group, and a value is when
//!
//! * it is a grouped key itself, however it is spelled;
//! * it is an aggregate, which folds the group into one value;
//! * it is a constant - a literal, or a subquery that reads nothing of the row;
//! * everything it is computed from is, recursively - `LOWER(email)` over a
//!   grouped `email`, `COUNT(*) + 1`, `ROW_NUMBER() OVER (ORDER BY email)`.
//!
//! A column that is none of these has no single value per group, and SQL refuses
//! it. `covers` is that test, over the projection's expressions rendered to the
//! keys the relation gives them.

use std::fmt;

use crate::query::expression::Expr;
use crate::query::operand::Operand;

/// Grouping clause tracking keys grouped on.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Grouping {
    pub keys: Vec<Operand>,
}

impl Grouping {
    /// Create an empty grouping clause.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether any keys have been grouped on.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Whether `operand` is a grouped value, however it is spelled.
    pub fn contains(&self, operand: &Operand) -> bool {
        self.keys.iter().any(|key| key.same_value(operand))
    }

    /// Group on `key` too; `None` where that column is already grouped.
    pub fn add(&self, key: &Operand) -> Option<Self> {
        if key.is_column() && self.contains(key) {
            return None;
        }
        let mut clone = self.clone();
        clone.keys.push(key.clone());
        Some(clone)
    }

    /// Whether `expr` has a single value per group; `key_fn` renders a value to its key.
    pub fn covers<F>(&self, expr: &Expr, key_fn: &F) -> bool
    where
        F: Fn(&Expr) -> String,
    {
        if expr.is_aggregate()
            || matches!(expr, Expr::Literal(_) | Expr::Star | Expr::Subquery { .. })
        {
            return true;
        }

        let expr_key = key_fn(expr);
        if self.keys.iter().any(|grouped| grouped.key == expr_key) {
            return true;
        }

        if matches!(expr, Expr::Column(_)) {
            return false;
        }

        expr.children()
            .into_iter()
            .all(|child| self.covers(child, key_fn))
    }
}

impl fmt::Display for Grouping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self
            .keys
            .iter()
            .map(|k| k.text.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        write!(f, "{}", text)
    }
}
