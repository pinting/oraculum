//! Which tables carry each column name.
//!
//! Both resolvers ask the same question of the schema - where can a field named
//! `f` come from - and differ only in what they do with the answer: `Root` turns
//! it into a polynomial, `Scope` intersects with it. So the answer is computed
//! once, here, and shared by every copy of both.
//!
//! A name is owned per type class as well, because a function argument does not
//! accept every column of a name: `SUM(id)` may only be supplied by a table whose
//! `id` is numeric. `owners(field, kinds)` is that narrower question; leaving
//! `kinds` out asks the plain one.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::model::{classify, Kinds, Schema, TypeClass};

/// Index mapping column names to tables that own them and their type classes.
#[derive(Clone, Debug)]
pub struct ColumnIndex {
    tables: HashSet<String>,
    owners: HashMap<String, HashSet<String>>,
    classes: HashMap<(String, String), TypeClass>,
}

impl ColumnIndex {
    /// Build index from schema tables.
    pub fn new(schema: &Schema) -> Self {
        let mut owners: HashMap<String, HashSet<String>> = HashMap::default();
        let mut classes: HashMap<(String, String), TypeClass> = HashMap::default();

        for (table_name, definition) in &schema.tables {
            for (col_name, column) in &definition.fields {
                owners
                    .entry(col_name.clone())
                    .or_default()
                    .insert(table_name.clone());
                classes.insert(
                    (table_name.clone(), col_name.clone()),
                    classify(&column.r#type),
                );
            }
        }

        let tables: HashSet<String> = schema.tables.keys().cloned().collect();

        Self {
            tables,
            owners,
            classes,
        }
    }

    /// All table names in the schema.
    pub fn tables(&self) -> &HashSet<String> {
        &self.tables
    }

    /// Every column name, whichever table it is on - and optionally of one of `kinds`.
    pub fn fields(&self, kinds: Option<&Kinds>) -> HashSet<String> {
        if kinds.is_none() {
            return self.owners.keys().cloned().collect();
        }
        self.owners
            .keys()
            .filter(|&name| !self.owners(name, kinds).is_empty())
            .cloned()
            .collect()
    }

    /// Iterator over `(field, owners)` for every column name.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &HashSet<String>)> {
        self.owners.iter()
    }

    /// The tables a column named `field` lives on, optionally of one of `kinds`.
    pub fn owners(&self, field: &str, kinds: Option<&Kinds>) -> HashSet<String> {
        let Some(table_set) = self.owners.get(field) else {
            return HashSet::default();
        };

        if let Some(kinds) = kinds {
            table_set
                .iter()
                .filter(|&table| {
                    if let Some(cls) = self.classes.get(&(table.clone(), field.to_string())) {
                        kinds.contains(cls)
                    } else {
                        false
                    }
                })
                .cloned()
                .collect()
        } else {
            table_set.clone()
        }
    }
}
