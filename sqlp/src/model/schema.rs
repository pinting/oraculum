//! The SQL schema model.
//!
//! Columns keep their type, nullability, uniqueness and - the part the rest of the
//! modelling depends on - their foreign key `Reference` and their `origin`, which
//! between them are what `resolution.joins` builds the join graph from.
//!
//! The resolvers only need the flat `table -> columns` view `get_fields` exposes;
//! everything richer is here for the join graph, the type gating of conditions
//! and the reserved name set an alias has to avoid. Parsing lives in `parser.rs`,
//! so this module is the data alone.

use std::fmt;

use indexmap::IndexMap;
use rustc_hash::FxHashSet as HashSet;

/// A concrete column data type with optional length/precision.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Type {
    pub name: String,
    pub length: Option<usize>,
}

impl Type {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            length: None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(length) = self.length {
            write!(f, "{}({})", self.name, length)
        } else {
            write!(f, "{}", self.name)
        }
    }
}

/// A foreign key target: table and referenced column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Reference {
    pub table: String,
    pub column: String,
}

impl Reference {
    pub fn new(table: impl Into<String>, column: impl Into<String>) -> Self {
        Self {
            table: table.into(),
            column: column.into(),
        }
    }
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.table, self.column)
    }
}

/// A column description within a table or projection.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Field {
    pub name: String,
    pub r#type: Type,
    pub is_nullable: bool,
    pub is_unique: bool,
    pub is_primary_key: bool,
    /// The column this one points at, if it is a foreign key.
    pub reference: Option<Reference>,
    /// The schema column this one *is*: itself for a column the schema
    /// declared, the column it was projected from for one a derived table
    /// exports, and nothing for a value computed from others. A foreign key
    /// points at an origin, which is what lets a join follow a column through
    /// any number of derived tables.
    pub origin: Option<Reference>,
}

impl Field {
    pub fn new(name: impl Into<String>, r#type: Type) -> Self {
        Self {
            name: name.into(),
            r#type,
            is_nullable: true,
            is_unique: false,
            is_primary_key: false,
            reference: None,
            origin: None,
        }
    }

    /// The column as the padded side of an outer join sees it: maybe NULL.
    /// It stops being a key too, since a key is never NULL.
    pub fn optional(&self) -> Self {
        let mut f = self.clone();
        f.is_nullable = true;
        f.is_primary_key = false;
        f
    }
}

/// A table definition with primary keys, unique constraints, and fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub primary_key: Option<String>,
    pub unique: Vec<String>,
    pub fields: IndexMap<String, Field>,
}

impl Table {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every `(foreign_key, target)` pair from a column here to one of `other`.
    ///
    /// A target is matched by its origin rather than by its table's name, so a
    /// key pointing at `users(id)` reaches `users.id` and equally the `id` of
    /// any derived table that projected it.
    pub fn links<'a>(&'a self, other: &'a Table) -> impl Iterator<Item = (&'a Field, &'a Field)> {
        self.fields.values().filter_map(move |col| {
            let ref_target = col.reference.as_ref()?;
            let target = other
                .fields
                .values()
                .find(|tgt| tgt.origin.as_ref() == Some(ref_target))?;
            Some((col, target))
        })
    }
}

/// The collection of tables composing a database schema.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schema {
    pub tables: IndexMap<String, Table>,
}

impl Schema {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_tables(tables: IndexMap<String, Table>) -> Self {
        Self { tables }
    }

    /// The flat `table -> columns` view the resolvers work on.
    pub fn get_fields(&self) -> IndexMap<String, Vec<String>> {
        let mut map = IndexMap::new();
        for (name, table) in &self.tables {
            map.insert(name.clone(), table.fields.keys().cloned().collect());
        }
        map
    }

    /// Every column name in the schema, regardless of table.
    pub fn get_all_fields(&self) -> HashSet<String> {
        let mut names = HashSet::default();
        for table in self.tables.values() {
            names.extend(table.fields.keys().cloned());
        }
        names
    }

    /// Every name the schema defines: table names and column names.
    pub fn get_names(&self) -> HashSet<String> {
        let mut names: HashSet<String> = self.tables.keys().cloned().collect();
        names.extend(self.get_all_fields());
        names
    }

    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }
}
