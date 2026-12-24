//! What a loop or a function does to the variables around it.
//!
//! The body of a loop is written once and runs any number of times, so what is
//! known before the loop holds in it only if nothing in it takes it back. That
//! is not known until all of it has been written. A [`Scope`] therefore keeps
//! both sides: what has been relied on, which no later assignment may take
//! back, and what has been assigned, which nothing after it may rely on.
//!
//! ```text
//! n=5; for i in 1 2; do echo $((i % n)); n=...; done
//! ```
//!
//! Here `n` may still be given any number that is not zero. Had it been given
//! a zero before the `echo`, there would have been no `% n`.

use std::collections::BTreeMap;

use crate::model::Value;

#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// What has been relied on.
    pub needs: BTreeMap<String, Value>,
    /// The least of what every variable may have been given.
    pub writes: BTreeMap<String, Value>,
}

impl Scope {
    pub fn write(&mut self, name: &str, value: Value) {
        let value = self
            .writes
            .get(name)
            .map_or(value, |before| before.or(value));

        self.writes.insert(name.to_string(), value);
    }

    pub fn need(&mut self, name: &str, value: Value) {
        let value = self
            .needs
            .get(name)
            .map_or(value, |before| before.and(value));

        self.needs.insert(name.to_string(), value);
    }

    pub fn forget(&mut self, name: &str) {
        self.needs.remove(name);
        self.writes.remove(name);
    }
}
