//! The languages there are, and the configuration each starts with.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use bash::Bash;
use clap::ValueEnum;
use common::Language;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sql::Sql;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Name {
    Sql,
    Bash,
}

impl Name {
    pub fn language(self) -> &'static dyn Language {
        match self {
            Self::Sql => &Sql,
            Self::Bash => &Bash,
        }
    }

    /// Whether what was written can be run right here.
    pub fn can_run(self) -> bool {
        self == Self::Bash
    }

    /// The configuration in the file at `path`, or that of this system where
    /// the language can find one out.
    ///
    /// A `.sql` file is a schema as a database would take it; anything else is
    /// the JSON the language reads.
    pub fn configuration(self, path: Option<&Path>) -> Result<Value> {
        let language = self.language();

        let Some(path) = path else {
            return match language.discover() {
                Some(found) => Ok(found?),
                None => bail!(
                    "{} needs to be told what it is written against: use --config",
                    language.name()
                ),
            };
        };

        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;

        if self == Self::Sql && path.extension().is_some_and(|extension| extension == "sql") {
            return Ok(json!({ "ddl": text }));
        }

        serde_json::from_str(&text).with_context(|| format!("{} is not JSON", path.display()))
    }
}
