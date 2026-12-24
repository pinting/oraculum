//! The corpus, fed into the parser one character at a time.
//!
//! Every record has to end the way it declares, and every legal one that
//! completes is then checked twice: SQLite has to run it, and PostgreSQL's
//! stricter rules have to hold of it (see `postgres.rs`). The engine generates
//! over `schema.sql` and both checks read the same file, so they cannot
//! disagree about what exists; `data.sql` fills SQLite.

use common::testing::{corpus, indexes, run, Feeder};
use common::Language;
use serde_json::json;
use sql::Sql;

mod postgres;
mod sqlite;

use postgres::Postgres;
use sqlite::Sqlite;

const SCHEMA: &str = include_str!("../../schema.sql");
const CASES: &str = include_str!("cases.yaml");
const DATA: &str = include_str!("data.sql");

#[test]
fn every_record_behaves_as_declared() {
    let records = corpus::read(CASES).unwrap();
    let indexes = indexes(records.iter().map(|record| record.text.as_str()));
    let parser = Sql
        .open(&json!({ "ddl": SCHEMA }), indexes.clone())
        .unwrap();
    let mut feeder = Feeder::new(parser, indexes.vocabulary().clone());

    let sqlite = Sqlite::new(SCHEMA, DATA).unwrap();
    let postgres = Postgres::new(SCHEMA).unwrap();

    run(
        &records,
        &mut feeder,
        &[
            ("SQLite", Box::new(|query| sqlite.run(query))),
            ("PostgreSQL", Box::new(|query| postgres.check(query))),
        ],
    );
}
