//! FROM / JOIN resolution: walking the foreign key graph of `joins.rs`.
//!
//! Once `conflicts.rs` knows which tables the query needs, they have to be
//! connected by foreign keys.
//!
//! Joining merges the neighbour into the head via the graph's `merge_vertices`, so
//! the head's neighbourhood becomes the union of both. That models SQL: once two
//! tables are joined, every column of either is reachable, and the pair behaves as
//! one node for further joins.
//!
//! Neighbour queries answer with sorted collections rather than sets, because the
//! syntax graph must expand the same way on every run.

use common::Multigraph;
use rustc_hash::FxHashSet as HashSet;
use std::collections::BTreeSet;

use super::joins::{edges, EdgeLabel, JoinType, Neighbor};
use crate::model::{sql_name, Schema};

/// The FROM clause state: pick a required table, then walk the foreign keys.
pub struct Relationships {
    graph: Multigraph<EdgeLabel>,
    head: Option<String>,
    used_references: Vec<String>,
    used_nodes: Vec<String>,
    entry: Vec<String>,
    nullable: HashSet<String>,
}

impl Clone for Relationships {
    fn clone(&self) -> Self {
        Self {
            graph: self.graph.copy(),
            head: self.head.clone(),
            used_references: self.used_references.clone(),
            used_nodes: self.used_nodes.clone(),
            entry: self.entry.clone(),
            nullable: self.nullable.clone(),
        }
    }
}

impl Relationships {
    /// Create new FROM/JOIN relationship resolver.
    pub fn new(schema: &Schema, required: &[String]) -> Self {
        let edge_list = edges(schema, required);
        let graph = Multigraph::new(edge_list);

        Self {
            graph,
            head: None,
            used_references: Vec::new(),
            used_nodes: Vec::new(),
            entry: Vec::new(),
            nullable: HashSet::default(),
        }
    }

    /// Every node the clause has placed, as `"table"` or `"table alias"`.
    ///
    /// `_used_references` is the same history rendered as SQL, which is what
    /// the debug block prints; this is the structural half, and it is what the
    /// closed relation of `query.relation` is built over. Contraction destroys the
    /// vertices as it goes, so the record has to be kept rather than read back
    /// off the graph.
    pub fn get_used_nodes(&self) -> &[String] {
        &self.used_nodes
    }

    /// The nodes an outer join may have padded with NULLs.
    ///
    /// A `LEFT JOIN` pads the node it brings in, a `RIGHT JOIN` everything
    /// the entry held before it, a `FULL JOIN` both. Comma separated entries
    /// are a cross product, so a node is only ever padded within its own.
    pub fn get_nullable_nodes(&self) -> &HashSet<String> {
        &self.nullable
    }

    /// Open a new FROM entry at `node`, which becomes the head.
    pub fn use_table(&mut self, node: &str) -> bool {
        self.head = Some(node.to_string());
        self.used_references.push(sql_name(node));
        self.used_nodes.push(node.to_string());
        self.entry = vec![node.to_string()];
        true
    }

    /// Neighbours of the head that are not excluded, in a stable order.
    pub fn get_joinable_neighbors(&self, excluded: &HashSet<String>) -> Vec<Neighbor> {
        let Some(ref head) = self.head else {
            return Vec::new();
        };

        if !self.graph.contains(head) {
            return Vec::new();
        }

        let mut joinable: BTreeSet<Neighbor> = BTreeSet::new();

        for (neighbor_node, label) in self.graph.edges(head) {
            let neighbor = label.orient(head, neighbor_node);

            if excluded.contains(&neighbor.table) {
                continue;
            }

            joinable.insert(neighbor);
        }

        joinable.into_iter().collect()
    }

    /// Merge `neighbor` into the head and record the join.
    pub fn join_table(&mut self, neighbor: &Neighbor, join_type: JoinType) -> bool {
        let Some(ref head) = self.head else {
            return false;
        };

        self.graph.merge_vertices(head, &neighbor.table);

        if matches!(join_type, JoinType::Left | JoinType::Full) {
            self.nullable.insert(neighbor.table.clone());
        }

        if matches!(join_type, JoinType::Right | JoinType::Full) {
            for node in &self.entry {
                self.nullable.insert(node.clone());
            }
        }

        self.used_nodes.push(neighbor.table.clone());
        self.entry.push(neighbor.table.clone());

        if let Some(last) = self.used_references.last_mut() {
            *last = format!("{last} {}", neighbor.format(join_type));
        }

        true
    }
}

impl std::fmt::Debug for Relationships {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relationships")
            .field("head", &self.head)
            .field("used_references", &self.used_references)
            .field("used_nodes", &self.used_nodes)
            .finish()
    }
}

impl std::fmt::Display for Relationships {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.used_references.join(", "))
    }
}
