//! The JSON a schema is configured with.
//!
//! Either the tables spelled out:
//!
//! ```json
//! {"tables": [{"name": "posts", "columns": [
//!     {"name": "id", "type": "BIGINT", "primary_key": true},
//!     {"name": "user_id", "type": "BIGINT", "nullable": false,
//!      "references": {"table": "users", "column": "id"}}
//! ]}]}
//! ```
//!
//! or the `CREATE TABLE` statements that would build them:
//!
//! ```json
//! {"ddl": "CREATE TABLE users (id BIGINT PRIMARY KEY);"}
//! ```
//!
//! Names are written into queries as they are, without quotes, so a name that
//! would need them is refused here rather than spelled wrong later.

use common::ConfigError;
use serde::Deserialize;
use serde_json::Value;

use crate::model::{parse_schema, Field, Reference, Schema, Table, Type};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Config {
    Ddl(String),
    Tables(Vec<TableConfig>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TableConfig {
    name: String,
    columns: Vec<ColumnConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnConfig {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    primary_key: bool,
    #[serde(default = "yes")]
    nullable: bool,
    #[serde(default)]
    unique: bool,
    references: Option<ReferenceConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferenceConfig {
    table: String,
    column: String,
}

fn yes() -> bool {
    true
}

/// The schema `config` describes.
pub fn read_schema(config: &Value) -> Result<Schema, ConfigError> {
    let config = Config::deserialize(config)
        .map_err(|error| ConfigError::new(format!("not a schema: {error}")))?;

    let schema = match config {
        Config::Ddl(ddl) => parse_schema(&ddl).map_err(ConfigError::new)?,
        Config::Tables(tables) => build(tables)?,
    };

    check(&schema)?;

    Ok(schema)
}

fn build(tables: Vec<TableConfig>) -> Result<Schema, ConfigError> {
    let mut schema = Schema::new();

    for config in tables {
        let mut table = Table::new();

        for column in config.columns {
            let field = Field {
                r#type: read_type(&column.kind),
                is_nullable: column.nullable,
                is_unique: column.unique || column.primary_key,
                is_primary_key: column.primary_key,
                reference: column
                    .references
                    .map(|target| Reference::new(target.table, target.column)),
                origin: Some(Reference::new(&config.name, &column.name)),
                name: column.name,
            };

            if field.is_primary_key {
                table.primary_key = Some(field.name.clone());
            }

            if field.is_unique {
                table.unique.push(field.name.clone());
            }

            if let Some(twice) = table.fields.insert(field.name.clone(), field) {
                return Err(ConfigError::new(format!(
                    "{}.{} is declared twice",
                    config.name, twice.name
                )));
            }
        }

        if schema.tables.insert(config.name.clone(), table).is_some() {
            return Err(ConfigError::new(format!(
                "table {} is declared twice",
                config.name
            )));
        }
    }

    Ok(schema)
}

/// `VARCHAR(255)`: a name, and a length where there is one.
fn read_type(text: &str) -> Type {
    let (name, arguments) = text.split_once('(').unwrap_or((text, ""));

    let length = arguments
        .split([',', ')'])
        .next()
        .and_then(|length| length.trim().parse().ok());

    Type {
        name: name.trim().to_ascii_uppercase(),
        length,
    }
}

/// What has to hold of any schema before a query is written over it.
fn check(schema: &Schema) -> Result<(), ConfigError> {
    if schema.is_empty() {
        return Err(ConfigError::new("the schema has no tables"));
    }

    for (name, table) in &schema.tables {
        check_name(name)?;

        if table.fields.is_empty() {
            return Err(ConfigError::new(format!("table {name} has no columns")));
        }

        for field in table.fields.values() {
            check_name(&field.name)?;

            let Some(target) = &field.reference else {
                continue;
            };

            let exists = schema
                .tables
                .get(&target.table)
                .is_some_and(|table| table.fields.contains_key(&target.column));

            if !exists {
                return Err(ConfigError::new(format!(
                    "{name}.{} references {target}, which does not exist",
                    field.name
                )));
            }
        }
    }

    Ok(())
}

fn check_name(name: &str) -> Result<(), ConfigError> {
    let starts = |c: char| c.is_ascii_alphabetic() || c == '_';
    let goes_on = |c: char| c.is_ascii_alphanumeric() || c == '_';

    if name.starts_with(starts) && name.chars().all(goes_on) {
        return Ok(());
    }

    Err(ConfigError::new(format!(
        "{name:?} cannot be written without quotes, which is not supported"
    )))
}
