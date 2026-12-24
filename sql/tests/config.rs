//! The JSON a schema arrives as, and the interface it is opened through.

use common::testing::{indexes, Feeder};
use common::{ConfigError, Language};
use serde_json::{json, Value};
use sql::config::read_schema;
use sql::Sql;

fn structured() -> Value {
    json!({"tables": [
        {"name": "users", "columns": [
            {"name": "id", "type": "BIGINT", "primary_key": true},
            {"name": "email", "type": "VARCHAR(255)", "nullable": false, "unique": true}
        ]},
        {"name": "posts", "columns": [
            {"name": "user_id", "type": "BIGINT",
             "references": {"table": "users", "column": "id"}},
            {"name": "title", "type": "TEXT"}
        ]}
    ]})
}

#[test]
fn both_ways_of_writing_a_schema_say_the_same() {
    let ddl = json!({"ddl": "
        CREATE TABLE users (id BIGINT PRIMARY KEY, email VARCHAR(255) UNIQUE NOT NULL);
        CREATE TABLE posts (user_id BIGINT REFERENCES users(id), title TEXT);
    "});

    assert_eq!(read_schema(&structured()), read_schema(&ddl));
}

#[test]
fn a_schema_that_cannot_be_written_over_is_refused() {
    let refused = |config: Value| -> String {
        let error: ConfigError = read_schema(&config).unwrap_err();
        error.to_string()
    };

    let table =
        |name: &str, columns: Value| json!({"tables": [{"name": name, "columns": columns}]});
    let id = json!([{"name": "id", "type": "INT"}]);

    assert!(refused(json!({})).contains("not a schema"));
    assert!(refused(json!({"table": []})).contains("not a schema"));
    assert!(refused(json!({"tables": []})).contains("no tables"));
    assert!(refused(json!({"ddl": "CREATE INDEX"})).len() > 1);
    assert!(refused(table("t", json!([]))).contains("no columns"));
    assert!(refused(table("order items", id)).contains("quotes"));
    assert!(refused(table(
        "t",
        json!([{"name": "a", "type": "INT", "references": {"table": "u", "column": "id"}}])
    ))
    .contains("does not exist"));
}

#[test]
fn a_parser_is_opened_with_it() {
    let joined = "SELECT email, title FROM users INNER JOIN posts ON users.id = posts.user_id;";

    let indexes = indexes([joined]);
    let parser = Sql.open(&structured(), indexes.clone()).unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    assert!(feeder.feed(joined).completed);
    assert_eq!(feeder.parser().text(), joined);

    // `emails` may still be the start of `emails.id`, so it is the space that
    // is refused.
    assert_eq!(
        feeder.feed("SELECT emails FROM users;").consumed,
        "SELECT emails".len()
    );
}
