//! The relation a closed FROM clause produces.
//!
//! Up to the `FROM` keyword the modelling runs forwards: `Conflicts` decides which
//! tables the selected fields demand and `Relationships` connects them by
//! contracting the foreign key graph. A WHERE clause runs the other way. Its FROM
//! clause is already closed, so the columns a filter may name are not a constraint
//! to be solved - they are a fixed set, the one relation the entries and their
//! joins produced. Building it is what leaving the SOURCE clause does.
//!
//! Closing the clause makes the two things SQL leaves to a resolver decidable by
//! counting:
//!
//! * a column is always reachable **qualified**, by its node's reference name -
//!   the alias where the node carries one, the table name otherwise;
//! * it is reachable **bare** exactly when one node in the clause supplies that
//!   name, which is SQL's own ambiguity rule and now a question about a finite
//!   set rather than about the schema.

use std::fmt;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::model::{column_name, reference_name, unqualify, Field, Schema, Table, TypeClass};
use crate::query::expression::Column;
use crate::query::operand::Operand;

/// The columns a closed FROM clause offers, and how each may be spelled.
#[derive(Clone, Default, Debug)]
pub struct Relation {
    pub nodes: Vec<String>,
    pub operands: Vec<Operand>,
    pub by_text: FxHashMap<String, Operand>,
}

impl Relation {
    /// Build relation from schema, placed nodes, nullable nodes, and derived tables.
    pub fn new(
        schema: &Schema,
        nodes: &[String],
        nullable: &FxHashSet<String>,
        derived: &FxHashMap<String, Table>,
    ) -> Self {
        let mut deduped_nodes: Vec<String> = Vec::new();
        let mut seen = FxHashSet::default();
        for n in nodes {
            if seen.insert(n.clone()) {
                deduped_nodes.push(n.clone());
            }
        }

        let operands = Self::build_operands(schema, &deduped_nodes, nullable, derived);
        let by_text: FxHashMap<String, Operand> = operands
            .iter()
            .map(|op| (op.text.clone(), op.clone()))
            .collect();

        Self {
            nodes: deduped_nodes,
            operands,
            by_text,
        }
    }

    /// Every way a column of the clause may be named, sorted by spelling.
    fn build_operands(
        schema: &Schema,
        nodes: &[String],
        nullable: &FxHashSet<String>,
        derived: &FxHashMap<String, Table>,
    ) -> Vec<Operand> {
        let mut operands = Vec::new();
        let mut owners: FxHashMap<String, Vec<(String, Field)>> = FxHashMap::default();

        for node in nodes {
            let (name, _) = unqualify(node);
            let table = match derived.get(node) {
                Some(t) => Some(t),
                None => schema.tables.get(&name),
            };

            let table = match table {
                Some(t) => t,
                None => continue,
            };

            let qualifier = reference_name(node);

            for (column, field) in &table.fields {
                let mut field = field.clone();
                if nullable.contains(node) {
                    field = field.optional();
                }

                operands.push(Operand::column(
                    node,
                    column,
                    column_name(&qualifier, column),
                    field.clone(),
                ));

                owners
                    .entry(column.clone())
                    .or_default()
                    .push((node.clone(), field));
            }
        }

        for (column, supplying) in owners {
            if supplying.len() != 1 {
                continue;
            }
            let (node, field) = &supplying[0];
            operands.push(Operand::column(node, &column, &column, field.clone()));
        }

        operands.sort_by(|a, b| a.text.cmp(&b.text));
        operands
    }

    /// The FROM nodes the relation was built over.
    pub fn get_nodes(&self) -> &[String] {
        &self.nodes
    }

    /// Every operand, or only those of one type class.
    pub fn get_operands(&self, kind: Option<TypeClass>) -> Vec<Operand> {
        match kind {
            None => self.operands.clone(),
            Some(k) => self
                .operands
                .iter()
                .filter(|op| op.kind() == k)
                .cloned()
                .collect(),
        }
    }

    /// The column a spelling names here, or `None` where it names nothing.
    pub fn resolve(&self, text: &str) -> Option<&Operand> {
        self.by_text.get(text)
    }

    /// The operand a column of the projection is, now the clause is closed.
    pub fn operand(&self, column: &Column) -> &Operand {
        self.resolve(&column.text())
            .expect("column does not resolve in the closed relation")
    }

    /// Field for the given column in the relation.
    pub fn field(&self, column: &Column) -> Field {
        self.operand(column).field.clone()
    }

    /// Key for the given column in the relation.
    pub fn key(&self, column: &Column) -> &str {
        &self.operand(column).key
    }
}

impl fmt::Display for Relation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Relation(nodes={:?})", self.nodes)
    }
}
