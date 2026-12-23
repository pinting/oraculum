//! What a query can see: the schema, and every virtual table stacked below it.
//!
//! `WITH a AS (...), b AS (...) SELECT ...` is a stack. Each definition is a
//! virtual table of its own, written over everything defined before it, and once
//! it is closed it is pushed under whatever comes next:
//!
//! ```text
//! main  ->  b  ->  a  ->  (the schema)
//! ```
//!
//! Every virtual table holds the stack below it as a `Catalog`, and the catalog is
//! how the stack is read. It folds the stack into the two things a query needs:
//!
//! * one `Schema` holding the physical tables and every export below, so each
//!   resolver works over derived tables exactly as over declared ones;
//! * the reserved names of the whole stack - every table and column any layer
//!   defines - which an invented name may spell none of.
//!
//! A closed virtual table never changes, so a stack is persistent: pushing builds
//! a new catalog over the old one, and every branch of the syntax graph shares the
//! layers below it.
//!
//! A recursive definition reads itself before it is closed, which a stack of
//! closed layers cannot express. So a catalog may carry one **provisional**
//! table besides its layers - the definition, as the members written so far
//! export it - which its schema and reserved names include, but which is no
//! layer: pushing the definition once it closes stacks it on the catalog without
//! the provisional table, `base`.

use std::sync::Arc;

use crate::model::{Schema, Table};
use crate::query::names::{base_reserved, Exclusion};
use crate::query::virtual_table::VirtualTable;

/// Stack of schemas and virtual tables visible to a query.
#[derive(Clone, Debug)]
pub struct Catalog {
    pub physical: Arc<Schema>,
    pub top: Option<Arc<VirtualTable>>,
    pub provisional: Option<(String, Table)>,
    pub base: Option<Arc<Catalog>>,
    pub schema: Arc<Schema>,
    pub reserved: Exclusion,
}

impl Catalog {
    /// Build catalog with physical schema, optional top layer, provisional table, and base catalog.
    pub fn new(
        physical: Arc<Schema>,
        top: Option<Arc<VirtualTable>>,
        provisional: Option<(String, Table)>,
        base: Option<Arc<Catalog>>,
    ) -> Self {
        let mut tables = physical.tables.clone();

        let mut layers = Vec::new();
        let mut curr = top.clone();
        while let Some(layer) = curr {
            let next = layer.below();
            layers.push(layer);
            curr = next;
        }

        for layer in layers.into_iter().rev() {
            if let Some(ref name) = layer.name() {
                tables.insert(name.to_string(), layer.export());
            }
        }

        if let Some((ref name, ref tbl)) = provisional {
            tables.insert(name.clone(), tbl.clone());
        }

        let schema = Arc::new(Schema::from_tables(tables));
        let reserved = base_reserved(&schema);

        Self {
            physical,
            top,
            provisional,
            base,
            schema,
            reserved,
        }
    }

    /// Build catalog solely from a physical schema with no layers.
    pub fn from_schema(physical: Arc<Schema>) -> Self {
        Self::new(physical, None, None, None)
    }

    /// This catalog without its provisional table, which is where a layer is pushed.
    pub fn base(&self) -> Arc<Catalog> {
        match &self.base {
            Some(b) => b.clone(),
            None => Arc::new(self.clone()),
        }
    }

    /// The name of the definition being read before it is closed, if any.
    pub fn provisional_name(&self) -> Option<&str> {
        self.provisional.as_ref().map(|(n, _)| n.as_str())
    }

    /// This catalog, with definition `name` readable as `table` before it closes.
    pub fn reading(&self, name: &str, table: Table) -> Self {
        Self::new(
            self.physical.clone(),
            self.top.clone(),
            Some((name.to_string(), table)),
            Some(self.base()),
        )
    }

    /// Every stacked virtual table, the most recent first.
    pub fn layers(&self) -> Vec<Arc<VirtualTable>> {
        let mut res = Vec::new();
        let mut curr = self.top.clone();
        while let Some(layer) = curr {
            let next = layer.below();
            res.push(layer);
            curr = next;
        }
        res
    }

    /// The names the stack exports under, in definition order.
    pub fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = self
            .layers()
            .into_iter()
            .filter_map(|l| l.name().map(|s| s.to_string()))
            .collect();
        n.reverse();
        n
    }

    /// The catalog with the closed, named `query` stacked on top.
    pub fn push(&self, query: Arc<VirtualTable>) -> Self {
        assert!(query.name().is_some() && query.is_closed());
        let base_cat = self.base();
        Self::new(base_cat.physical.clone(), Some(query), None, None)
    }
}

impl std::fmt::Display for Catalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self
            .names()
            .iter()
            .map(|name| {
                let fields: Vec<&str> = self
                    .schema
                    .tables
                    .get(name)
                    .map(|t| t.fields.keys().map(|s| s.as_str()).collect())
                    .unwrap_or_default();
                format!("{name}({})", fields.join(", "))
            })
            .collect();
        write!(f, "{}", parts.join(", "))
    }
}
