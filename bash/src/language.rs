//! Bash behind the interface every language shares.

use std::sync::Arc;

use common::{ConfigError, IndexFactory, Language, Parser, Session};
use serde_json::Value;

use crate::config;
use crate::context::Context;
use crate::grammar;

/// Bash scripts for the system it is opened with; see
/// [`config`](crate::config) for how one is written down.
pub struct Bash;

impl Language for Bash {
    fn name(&self) -> &'static str {
        "bash"
    }

    #[cfg(not(target_family = "wasm"))]
    fn discover(&self) -> Option<Result<Value, ConfigError>> {
        Some(crate::system::discover())
    }

    fn open(
        &self,
        config: &Value,
        indexes: Arc<IndexFactory>,
    ) -> Result<Box<dyn Parser>, ConfigError> {
        let world = Arc::new(config::read_world(config, &grammar::written_builtins())?);
        let context = Arc::new(Context::new(world));

        Ok(Box::new(Session::new(indexes, context, grammar::root())))
    }
}
