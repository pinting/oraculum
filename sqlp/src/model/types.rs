//! Type classes: the coarse partition of SQL types the generator reasons in.
//!
//! SQL's own type system is a lattice of implicit coercions no two dialects agree
//! on; what a generator needs is only enough structure to refuse `id LIKE 'a%'`
//! and `email < 5`, and one flat classification gives that. `UNKNOWN` is a class
//! of its own rather than a wildcard, so a type the parser did not recognise
//! compares to nothing but another of its kind - a refusal is the safe direction
//! to be wrong in.

use std::collections::BTreeSet;
use std::fmt;

use super::schema::Type;

/// The coarse classification of SQL data types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeClass {
    Numeric,
    Text,
    Temporal,
    Boolean,
    Binary,
    Unknown,
}

impl fmt::Display for TypeClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Numeric => write!(f, "numeric"),
            Self::Text => write!(f, "text"),
            Self::Temporal => write!(f, "temporal"),
            Self::Boolean => write!(f, "boolean"),
            Self::Binary => write!(f, "binary"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// A set of classes a value may have, which is how a position that takes only
/// some of them - a function argument, a side of a comparison - is described.
pub type Kinds = BTreeSet<TypeClass>;

/// Reusable singleton set containing only `TypeClass::Numeric`.
pub static NUMERIC: std::sync::LazyLock<Kinds> =
    std::sync::LazyLock::new(|| Kinds::from([TypeClass::Numeric]));

/// Classifies a schema `Type` into its coarse `TypeClass`; `UNKNOWN` for an unrecognised type.
pub fn classify(r#type: &Type) -> TypeClass {
    match r#type.name.to_ascii_uppercase().as_str() {
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "INTEGER" | "BIGINT" | "DECIMAL"
        | "NUMERIC" | "FLOAT" | "DOUBLE" | "REAL" | "MONEY" | "SERIAL" | "SMALLSERIAL"
        | "BIGSERIAL" => TypeClass::Numeric,

        "CHAR" | "NCHAR" | "VARCHAR" | "NVARCHAR" | "TEXT" | "TINYTEXT" | "MEDIUMTEXT"
        | "LONGTEXT" | "CLOB" | "UUID" => TypeClass::Text,

        "DATE" | "DATETIME" | "DATETIME64" | "TIME" | "TIMESTAMP" | "TIMESTAMPTZ"
        | "TIMESTAMPLTZ" | "TIMESTAMPNTZ" => TypeClass::Temporal,

        "BOOLEAN" | "BOOL" | "BIT" => TypeClass::Boolean,

        "BINARY" | "VARBINARY" | "BYTEA" | "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" => {
            TypeClass::Binary
        }

        _ => TypeClass::Unknown,
    }
}
