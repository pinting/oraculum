//! Reserved names: what an invented name may not spell.
//!
//! Every name the generator invents - an alias opened in the projection, the name
//! `AS` gives an aggregate, the name of a `WITH` definition - is an identifier
//! minus a reserved set, and the set is what keeps the statement readable one way
//! only. A name that spelled a keyword, a function, a table or a column would be
//! ambiguous with the token it shadows: `SELECT users.email` would open an alias
//! called `users`, `COUNT(*) AS COUNT` would name a column after the function
//! computing it, `WITH users AS (...)` would hide a table behind a query.
//!
//! SQL compares unquoted identifiers **ignoring case**, so a reserved name is
//! reserved in every spelling: `USERS`, `Users` and `users` are one name, and two
//! definitions called `T` and `t` collide. An `Exclusion` stores its names lower
//! cased and the grammar excludes each of them case-insensitively.
//!
//! The base set is the same for every use:
//!
//! * the SQL keywords and every function name;
//! * every table and column name the query can see, through the whole stack.
//!
//! Beyond it each use adds the names the query itself has introduced that the new
//! name could collide with:
//!
//! * a **qualifier** may not be an item's output alias. It may repeat an alias
//!   already opened, since that is the same scope written again - but only as it
//!   was written, because any other spelling would be the same alias to SQL and a
//!   second scope to the resolver;
//! * an **output** alias may not be another output alias, nor an opened alias;
//! * a **definition** may not be named after anything the stack defines, which
//!   includes every definition before it.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::model::{function_names, Schema, KEYWORDS};

/// Role of an invented name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameUse {
    /// An alias opened by `<alias>.` in the projection.
    Qualifier,
    /// The name `AS` gives a projected item.
    Output,
}

/// What an invented name may not be.
///
/// Every branch of the graph carries a few of these and they hold every word
/// SQL reserves, so the sets are shared until one has to grow. They are ordered
/// because a draft is built from them, and equal exclusions have to draft equal
/// indexes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exclusion {
    /// Folded names refused in every spelling.
    pub forbidden: Arc<BTreeSet<String>>,
    /// Names that may be written again exactly as they are, and in no other spelling.
    pub respellings: Arc<BTreeSet<String>>,
}

impl Exclusion {
    /// Whether `name` is acceptable according to forbidden and respelling rules.
    pub fn allows(&self, name: &str) -> bool {
        let folded = name.to_ascii_lowercase();

        if self.forbidden.contains(&folded) {
            return false;
        }

        self.respellings.contains(name)
            || !self
                .respellings
                .iter()
                .any(|respelling| respelling.to_ascii_lowercase() == folded)
    }

    /// This exclusion, refusing every spelling of `names` too.
    pub fn including<T: AsRef<str>>(&self, names: impl IntoIterator<Item = T>) -> Self {
        let mut including = self.clone();

        for name in names {
            let folded = name.as_ref().to_ascii_lowercase();

            if !including.forbidden.contains(&folded) {
                Arc::make_mut(&mut including.forbidden).insert(folded);
            }
        }

        including
    }

    /// This exclusion, allowing `names` only as written.
    pub fn respelling<T: AsRef<str>>(&self, names: impl IntoIterator<Item = T>) -> Self {
        let mut respelling = self.clone();

        for name in names {
            Arc::make_mut(&mut respelling.respellings).insert(name.as_ref().to_string());
        }

        respelling
    }
}

/// Keywords, functions, and every name `schema` defines.
pub fn base_reserved(schema: &Schema) -> Exclusion {
    let forbidden = KEYWORDS
        .iter()
        .map(|keyword| keyword.to_ascii_lowercase())
        .chain(
            function_names()
                .iter()
                .map(|name| name.to_ascii_lowercase()),
        )
        .chain(
            schema
                .get_names()
                .iter()
                .map(|name| name.to_ascii_lowercase()),
        )
        .collect();

    Exclusion {
        forbidden: Arc::new(forbidden),
        respellings: Arc::default(),
    }
}
