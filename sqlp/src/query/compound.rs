//! Compound queries: members joined by set operators.
//!
//! ```text
//! <select> UNION [ALL] <select> | <select> INTERSECT <select> | <select> EXCEPT <select>
//! ```
//!
//! Each member is a query of its own - its own projection, FROM clause and
//! grouping - and they are siblings, not a stack: none of them reads another.
//! What ties them is their result. Every member after the first has to produce
//! the first one's shape (`shape.rs`), and the compound's result is theirs merged
//! (`derivation::merge`), which is what an ORDER BY after the last member and the
//! table a definition exports both read.
//!
//! The member being written holds the compound of the ones before it, so a
//! compound is only ever made of closed members and is a value like they are.

use std::fmt;
use std::sync::Arc;

use super::derivation::{merge, Output};
use super::virtual_table::VirtualTable;

/// Set operator connecting members of a compound query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SetOperator {
    Union,
    UnionAll,
    Intersect,
    Except,
}

impl SetOperator {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Union => "UNION",
            Self::UnionAll => "UNION ALL",
            Self::Intersect => "INTERSECT",
            Self::Except => "EXCEPT",
        }
    }

    /// Whether it may join a recursive member to the members before it.
    pub fn is_union(&self) -> bool {
        matches!(self, Self::Union | Self::UnionAll)
    }
}

impl fmt::Display for SetOperator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// All supported set operators.
pub const SET_OPERATORS: [SetOperator; 4] = [
    SetOperator::Union,
    SetOperator::UnionAll,
    SetOperator::Intersect,
    SetOperator::Except,
];

/// A chain of closed query members joined by set operators.
#[derive(Clone, Debug)]
pub struct Compound {
    pub members: Vec<Arc<VirtualTable>>,
    pub operators: Vec<SetOperator>,
}

impl Compound {
    /// Create a compound starting with the first closed member and operator.
    pub fn starting(member: Arc<VirtualTable>, operator: SetOperator) -> Self {
        Self {
            members: vec![member],
            operators: vec![operator],
        }
    }

    /// This compound with another closed `member` and operator appended.
    pub fn joined(&self, member: Arc<VirtualTable>, operator: SetOperator) -> Self {
        let mut members = self.members.clone();
        members.push(member);
        let mut operators = self.operators.clone();
        operators.push(operator);
        Self { members, operators }
    }

    /// Merged result across all member queries.
    pub fn result(&self) -> Vec<Output> {
        let results: Vec<Vec<Output>> = self.members.iter().map(|m| m.own_result()).collect();
        merge(&results)
    }
}

impl fmt::Display for Compound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (member, operator) in self.members.iter().zip(&self.operators) {
            write!(f, "({}) {operator} ", member.selection.projection)?;
        }

        Ok(())
    }
}
