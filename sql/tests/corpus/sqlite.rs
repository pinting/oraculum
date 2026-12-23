//! Running a finished query in SQLite.
//!
//! What running a query proves is that it is SQL: every name resolves, every
//! function exists with the arguments it was given, the syntax is the
//! database's own. The database is in memory, built once with its foreign keys
//! enforced while the data goes in, and read-only afterwards.
//!
//! Every query runs on a time budget: a recursive definition that never stops
//! is a statement that does not work, and the budget reports it as one instead
//! of hanging the suite.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::Connection;

/// Virtual machine instructions between two looks at the clock.
const CHECK_EVERY: i32 = 1000;

const BUDGET: Duration = Duration::from_secs(2);

pub struct Sqlite {
    connection: Connection,
    started: Arc<Mutex<Instant>>,
}

impl Sqlite {
    pub fn new(schema: &str, data: &str) -> rusqlite::Result<Self> {
        let connection = Connection::open_in_memory()?;

        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        connection.execute_batch(schema)?;
        connection.execute_batch(data)?;
        connection.execute_batch("PRAGMA query_only = ON;")?;

        let started = Arc::new(Mutex::new(Instant::now()));
        let clock = started.clone();

        // A true answer aborts the statement.
        connection.progress_handler(
            CHECK_EVERY,
            Some(move || clock.lock().unwrap().elapsed() > BUDGET),
        )?;

        Ok(Self {
            connection,
            started,
        })
    }

    /// Run `query` to its last row.
    pub fn run(&self, query: &str) -> Result<(), String> {
        *self.started.lock().unwrap() = Instant::now();

        let count = || -> rusqlite::Result<usize> {
            let mut statement = self.connection.prepare(query)?;
            let mut rows = statement.query([])?;
            let mut count = 0;

            while rows.next()?.is_some() {
                count += 1;
            }

            Ok(count)
        };

        count().map(|_| ()).map_err(|error| error.to_string())
    }
}
