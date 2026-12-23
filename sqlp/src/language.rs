//! SQL behind the interface every language shares.

use std::sync::Arc;

use common::{ConfigError, IndexFactory, Language, Parser, Session};
use serde_json::Value;

use crate::config::read_schema;
use crate::context::Context;
use crate::grammar;

/// `SELECT` statements over the schema it is opened with; see
/// [`config`](crate::config) for how one is written down.
pub struct Sql;

impl Language for Sql {
    fn name(&self) -> &'static str {
        "sql"
    }

    fn open(
        &self,
        config: &Value,
        indexes: Arc<IndexFactory>,
    ) -> Result<Box<dyn Parser>, ConfigError> {
        let schema = Arc::new(read_schema(config)?);
        let context = Arc::new(Context::new(schema));

        Ok(Box::new(Session::new(indexes, context, grammar::root())))
    }
}
