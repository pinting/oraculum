//! Functions: what each accepts, what it produces, and where it may stand.
//!
//! A function is a typed map from values to a value. What it accepts is a set of
//! type classes per argument, because summing text or lower casing a timestamp is
//! not a statement about anything; what it produces is a `Field`, so the result
//! can be compared, grouped on and exported as the column of a derived table
//! exactly like a column the schema declared.
//!
//! Every function has a role, which is what decides where it may be written:
//!
//! * an **aggregate** folds the rows of a group into one value. It may not be
//!   nested in another aggregate, and it makes the query an aggregated one;
//! * a **scalar** function maps the values of one row to one, and may stand
//!   anywhere a value may;
//! * a **ranking** function numbers the rows of a window, and means nothing
//!   outside one - it is only ever written with `OVER`.
//!
//! ```text
//!     AVG([DISTINCT] <numeric>)          DECIMAL
//!     COUNT(*) | COUNT([DISTINCT] <any>) BIGINT, never NULL
//!     MAX(<ordered>), MIN(<ordered>)     the argument's type
//!     SUM([DISTINCT] <numeric>)          the argument's type
//!
//!     ABS(<numeric>), ROUND(<numeric>)   the argument's type
//!     CAST(<any> AS TEXT)                TEXT
//!     COALESCE(<x>, <x>)                 the first argument's type, of one class
//!     LENGTH(<text>)                     BIGINT
//!     LOWER, UPPER, TRIM(<text>)         TEXT
//!
//!     ROW_NUMBER() | RANK() | DENSE_RANK()   BIGINT, never NULL
//! ```
//!
//! Every one of them exists, spelled the same way, in SQLite and PostgreSQL.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::LazyLock;

use super::operators::is_nullable;
use super::schema::{Field, Type};
use super::types::{classify, Kinds, TypeClass};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Aggregate,
    Scalar,
    Ranking,
}

/// When the function's result may be NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nulls {
    Never,
    /// An aggregate: NULL over a group with nothing to fold.
    Empty,
    /// NULL where any argument is.
    Any,
    /// NULL only where every argument is - `COALESCE`.
    All,
}

/// A SQL function definition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Function {
    /// How it is spelled, upper case like every keyword.
    pub name: &'static str,
    pub role: Role,
    /// The classes each argument may have; `None` for every class.
    pub parameters: Vec<Option<Kinds>>,
    /// The result type; `None` for the first argument's own.
    pub returns: Option<Type>,
    pub nulls: Nulls,
    /// Whether `*` may stand for the argument: `COUNT(*)`.
    pub star: bool,
    /// Whether the argument may be preceded by `DISTINCT`.
    pub distinct: bool,
    /// Whether every argument has to be of one class, which is the result's.
    pub uniform: bool,
    /// Whether its window has to be ordered, which ranking is meaningless without.
    pub ordered: bool,
    /// The type a cast spells after its `AS`, which makes it a cast.
    pub target: Option<&'static str>,
}

impl Function {
    /// The class of the result, or `None` where it is the argument's.
    pub fn kind(&self) -> Option<TypeClass> {
        self.returns.as_ref().map(classify)
    }

    pub fn is_aggregate(&self) -> bool {
        self.role == Role::Aggregate
    }

    pub fn accepts(&self, position: usize) -> Option<&Kinds> {
        self.parameters.get(position).and_then(|p| p.as_ref())
    }

    pub fn admits(&self, field: &Field, position: usize) -> bool {
        match self.accepts(position) {
            None => true,
            Some(accepted) => accepted.contains(&classify(&field.r#type)),
        }
    }

    /// The column `FN(arguments)` produces, called `name`.
    /// `None` stands for the `*` of `COUNT(*)`, which has no column.
    pub fn apply(&self, arguments: &[Option<&Field>], name: &str) -> Field {
        let r#type = if let Some(ref ret) = self.returns {
            ret.clone()
        } else {
            let first = arguments.first().and_then(|&f| f);
            first
                .map(|f| f.r#type.clone())
                .unwrap_or_else(|| Type::new("UNKNOWN"))
        };

        let columns: Vec<&Field> = arguments.iter().filter_map(|&f| f).collect();

        let nullable = match self.nulls {
            Nulls::Never => false,
            Nulls::Empty => true,
            Nulls::Any => columns.iter().any(|c| is_nullable(c)),
            Nulls::All => !columns.is_empty() && columns.iter().all(|c| is_nullable(c)),
        };

        Field {
            name: name.to_string(),
            r#type,
            is_nullable: nullable,
            is_unique: false,
            is_primary_key: false,
            reference: None,
            origin: None,
        }
    }

    /// Format `COUNT(*)`, `SUM(DISTINCT posts.id)`, `CAST(id AS TEXT)`, `RANK()`.
    pub fn spell(&self, arguments: &[&str], distinct: bool) -> String {
        let inner = arguments.join(", ");
        if let Some(target) = self.target {
            return format!("{}({inner} AS {target})", self.name);
        }
        if distinct {
            format!("{}(DISTINCT {inner})", self.name)
        } else {
            format!("{}({inner})", self.name)
        }
    }
}

impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

fn aggregate_fn(
    name: &'static str,
    accepts: Option<Kinds>,
    returns: Option<Type>,
    distinct: bool,
) -> Function {
    Function {
        name,
        role: Role::Aggregate,
        parameters: vec![accepts],
        returns,
        nulls: Nulls::Empty,
        star: false,
        distinct,
        uniform: false,
        ordered: false,
        target: None,
    }
}

fn scalar_fn(
    name: &'static str,
    parameters: Vec<Option<Kinds>>,
    returns: Option<Type>,
    uniform: bool,
    nulls: Nulls,
    target: Option<&'static str>,
) -> Function {
    Function {
        name,
        role: Role::Scalar,
        parameters,
        returns,
        nulls,
        star: false,
        distinct: false,
        uniform,
        ordered: false,
        target,
    }
}

fn ranking_fn(name: &'static str, ordered: bool) -> Function {
    Function {
        name,
        role: Role::Ranking,
        parameters: Vec::new(),
        returns: Some(Type::new("BIGINT")),
        nulls: Nulls::Never,
        star: false,
        distinct: false,
        uniform: false,
        ordered,
        target: None,
    }
}

pub static AGGREGATES: LazyLock<Vec<Function>> = LazyLock::new(|| {
    let numeric = Kinds::from([TypeClass::Numeric]);
    let ordered = Kinds::from([TypeClass::Numeric, TypeClass::Text, TypeClass::Temporal]);

    vec![
        aggregate_fn(
            "AVG",
            Some(numeric.clone()),
            Some(Type::new("DECIMAL")),
            true,
        ),
        Function {
            name: "COUNT",
            role: Role::Aggregate,
            parameters: vec![None],
            returns: Some(Type::new("BIGINT")),
            nulls: Nulls::Never,
            star: true,
            distinct: true,
            uniform: false,
            ordered: false,
            target: None,
        },
        aggregate_fn("MAX", Some(ordered.clone()), None, false),
        aggregate_fn("MIN", Some(ordered), None, false),
        aggregate_fn("SUM", Some(numeric), None, true),
    ]
});

pub static SCALARS: LazyLock<Vec<Function>> = LazyLock::new(|| {
    let numeric = Kinds::from([TypeClass::Numeric]);
    let text = Kinds::from([TypeClass::Text]);

    vec![
        scalar_fn(
            "ABS",
            vec![Some(numeric.clone())],
            None,
            false,
            Nulls::Any,
            None,
        ),
        scalar_fn(
            "CAST",
            vec![None],
            Some(Type::new("TEXT")),
            false,
            Nulls::Any,
            Some("TEXT"),
        ),
        scalar_fn("COALESCE", vec![None, None], None, true, Nulls::All, None),
        scalar_fn(
            "LENGTH",
            vec![Some(text.clone())],
            Some(Type::new("BIGINT")),
            false,
            Nulls::Any,
            None,
        ),
        scalar_fn(
            "LOWER",
            vec![Some(text.clone())],
            Some(Type::new("TEXT")),
            false,
            Nulls::Any,
            None,
        ),
        scalar_fn("ROUND", vec![Some(numeric)], None, false, Nulls::Any, None),
        scalar_fn(
            "TRIM",
            vec![Some(text.clone())],
            Some(Type::new("TEXT")),
            false,
            Nulls::Any,
            None,
        ),
        scalar_fn(
            "UPPER",
            vec![Some(text)],
            Some(Type::new("TEXT")),
            false,
            Nulls::Any,
            None,
        ),
    ]
});

pub static RANKINGS: LazyLock<Vec<Function>> = LazyLock::new(|| {
    vec![
        ranking_fn("DENSE_RANK", true),
        ranking_fn("RANK", true),
        ranking_fn("ROW_NUMBER", false),
    ]
});

/// All supported SQL functions.
pub fn all_functions() -> Vec<Function> {
    let mut list = Vec::new();
    list.extend(AGGREGATES.iter().cloned());
    list.extend(SCALARS.iter().cloned());
    list.extend(RANKINGS.iter().cloned());
    list
}

/// The classes a value folding a group into one can have: what an aggregate
/// produces, or every class it accepts where it keeps its argument's. A scalar
/// over an aggregate adds none, so nothing of another class - a boolean, a
/// binary value - can ever be one row of a whole query.
pub static AGGREGATED: LazyLock<Kinds> = LazyLock::new(|| {
    let mut kinds = BTreeSet::new();
    for func in AGGREGATES.iter() {
        if let Some(k) = func.kind() {
            kinds.insert(k);
        } else if let Some(accepted) = func.accepts(0) {
            kinds.extend(accepted.iter().copied());
        }
    }
    kinds
});

pub fn function_names() -> Vec<String> {
    all_functions()
        .into_iter()
        .map(|f| f.name.to_string())
        .collect()
}
