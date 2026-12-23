//! The edges of the join graph, and the values a join is described by.
//!
//! Nodes are table names - including aliased variants such as `"comments c"` -
//! and an edge is a foreign key between two of them, labelled with the column
//! pair the `ON` clause is written from. A key matches its target by origin (see
//! `Table.links`), so a derived table that projected `posts.user_id` still joins
//! `users`, and one that projected `users.id` is still joined by `posts`.

use std::fmt;

use crate::model::{column_name, reference_name, sql_name, unqualify, Schema, Table};

/// SQL join type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JoinType {
    Inner,
    Left,
    Right,
    Full,
}

impl JoinType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inner => "INNER JOIN",
            Self::Left => "LEFT JOIN",
            Self::Right => "RIGHT JOIN",
            Self::Full => "FULL JOIN",
        }
    }
}

impl fmt::Display for JoinType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// All available join types.
pub const JOIN_TYPES: [JoinType; 4] = [
    JoinType::Inner,
    JoinType::Left,
    JoinType::Right,
    JoinType::Full,
];

/// A candidate neighbor node in the join graph with connecting fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Neighbor {
    pub table: String,
    pub src_field: String,
    pub dst_field: String,
}

impl Neighbor {
    /// Format the neighbor as a full SQL JOIN clause string.
    pub fn format(&self, join_type: JoinType) -> String {
        format!(
            "{} {} ON {} = {}",
            join_type,
            sql_name(&self.table),
            self.src_field,
            self.dst_field
        )
    }
}

impl fmt::Display for Neighbor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ON {} = {}",
            self.table, self.src_field, self.dst_field
        )
    }
}

/// Field reference qualified by its node name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldRef {
    pub node: String,
    pub field: String,
}

/// Label on an edge between two table nodes in the multigraph.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EdgeLabel {
    pub src: FieldRef,
    pub dst: FieldRef,
}

impl EdgeLabel {
    /// Point the edge away from the head, so `src` is the head's column.
    pub fn orient(&self, head_node: &str, neighbor_node: &str) -> Neighbor {
        if self.src.node == head_node || self.dst.node == neighbor_node {
            Neighbor {
                table: neighbor_node.to_string(),
                src_field: self.src.field.clone(),
                dst_field: self.dst.field.clone(),
            }
        } else {
            Neighbor {
                table: neighbor_node.to_string(),
                src_field: self.dst.field.clone(),
                dst_field: self.src.field.clone(),
            }
        }
    }
}

/// Every foreign key from a column of `src` to a column of `dst`.
fn labels(src: &str, src_table: &Table, dst: &str, dst_table: &Table) -> Vec<EdgeLabel> {
    let src_ref = reference_name(src);
    let dst_ref = reference_name(dst);

    src_table
        .links(dst_table)
        .map(|(key, target)| EdgeLabel {
            src: FieldRef {
                node: src.to_string(),
                field: column_name(&src_ref, &key.name),
            },
            dst: FieldRef {
                node: dst.to_string(),
                field: column_name(&dst_ref, &target.name),
            },
        })
        .collect()
}

/// Build edges of the join graph over every table of `schema` and every required node.
pub fn edges(schema: &Schema, required: &[String]) -> Vec<(String, String, EdgeLabel)> {
    let mut node_set: std::collections::BTreeSet<String> = schema.tables.keys().cloned().collect();
    node_set.extend(required.iter().cloned());
    let nodes: Vec<String> = node_set.into_iter().collect();

    let mut result = Vec::new();

    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            let first = &nodes[i];
            let second = &nodes[j];

            let left_name = unqualify(first).0;
            let right_name = unqualify(second).0;

            let (Some(left), Some(right)) = (
                schema.tables.get(&left_name),
                schema.tables.get(&right_name),
            ) else {
                continue;
            };

            let mut fwd = labels(first, left, second, right);
            let rev = labels(second, right, first, left);
            fwd.extend(rev);

            for label in fwd {
                result.push((first.clone(), second.clone(), label));
            }
        }
    }

    result
}
