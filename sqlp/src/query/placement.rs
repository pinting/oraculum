//! Placement: whether a FROM clause can still be written at all.
//!
//! The algebra of `resolution::root` decides which tables the bare columns of the
//! projection need, and the alias scopes which table each alias may be. What
//! neither of them sees is the rule SQL applies across both: a bare column has to
//! be supplied by exactly one node of the FROM clause - and every alias is a node
//! that will be placed. So
//!
//! ```text
//! SELECT email, u.first_name FROM ...
//! ```
//!
//! needs `u` to be `users`, which supplies `email` as well, and the only FROM
//! clause left is `users AS u` alone: a bare `users` beside it would make
//! `email` ambiguous. And
//!
//! ```text
//! SELECT id, title, u.email FROM ...
//! ```
//!
//! has none at all - `title` needs `posts`, `u.email` needs `users`, and both
//! supply `id`.
//!
//! `placeable` is that question: is there a table for every alias not placed
//! yet, and a set of bare tables for the algebra still to be satisfied with, such
//! that no bare column has two suppliers among them and the nodes already
//! placed. Placing an alias asserts its table to the algebra too
//! (`Conflicts::use_table`), so the search assumes each alias's table before it
//! completes the rest. The projection only offers a column that keeps the answer
//! yes, and the FROM clause only places a node that does, so a statement is never
//! written into a corner it cannot leave.

use std::collections::BTreeSet;

use rustc_hash::FxHashSet;

use crate::model::{unqualify, Schema};
use crate::resolution::{Conflicts, Root};

/// The bare columns a node of `table` would supply.
pub fn supplied(schema: &Schema, table: &str, bare: &FxHashSet<String>) -> FxHashSet<String> {
    match schema.tables.get(table) {
        None => FxHashSet::default(),
        Some(definition) => bare
            .iter()
            .filter(|col| definition.fields.contains_key(*col))
            .cloned()
            .collect(),
    }
}

/// Whether some set of the tables `root` still requires satisfies it.
fn completions(
    root: &Root,
    bare: &FxHashSet<String>,
    schema: &Schema,
    claimed: &FxHashSet<String>,
    spent: &FxHashSet<String>,
) -> bool {
    if root.is_satisfied() {
        return true;
    }

    let mut required: Vec<String> = root
        .get_required_tables()
        .into_iter()
        .filter(|t| !spent.contains(t))
        .collect();
    required.sort();

    fn search(
        start: usize,
        required: &[String],
        trial: &Root,
        claimed: &FxHashSet<String>,
        bare: &FxHashSet<String>,
        schema: &Schema,
    ) -> bool {
        for position in start..required.len() {
            let supplies = supplied(schema, &required[position], bare);
            if supplies.iter().any(|c| claimed.contains(c)) {
                continue;
            }

            let mut grown = trial.copy();
            if !grown.use_table(&required[position]) {
                continue;
            }

            let mut next_claimed = claimed.clone();
            next_claimed.extend(supplies);

            if grown.is_satisfied()
                || search(position + 1, required, &grown, &next_claimed, bare, schema)
            {
                return true;
            }
        }
        false
    }

    search(0, &required, root, claimed, bare, schema)
}

/// Whether every alias can be given one of the tables in `scopes`, and the algebra completed beside them.
fn assignments(
    root: &Root,
    bare: &FxHashSet<String>,
    schema: &Schema,
    scopes: &[FxHashSet<String>],
    claimed: &FxHashSet<String>,
    spent: &FxHashSet<String>,
    once: &FxHashSet<String>,
) -> bool {
    let mut failed: FxHashSet<(usize, BTreeSet<String>)> = FxHashSet::default();

    #[allow(clippy::too_many_arguments)]
    fn search(
        position: usize,
        tables: &BTreeSet<String>,
        trial: &Root,

        claimed: &FxHashSet<String>,
        spent: &FxHashSet<String>,
        scopes: &[FxHashSet<String>],
        bare: &FxHashSet<String>,
        schema: &Schema,
        once: &FxHashSet<String>,
        failed: &mut FxHashSet<(usize, BTreeSet<String>)>,
    ) -> bool {
        if position == scopes.len() {
            return completions(trial, bare, schema, claimed, spent);
        }

        let key = (position, tables.clone());
        if failed.contains(&key) {
            return false;
        }

        let mut sorted_scope: Vec<&String> = scopes[position].iter().collect();
        sorted_scope.sort();

        for table in sorted_scope {
            let supplies = supplied(schema, table, bare);
            if supplies.iter().any(|c| claimed.contains(c)) || spent.contains(table.as_str()) {
                continue;
            }

            let mut assumed = trial.copy();
            if !tables.contains(table) && !assumed.use_table(table) {
                continue;
            }

            let mut next_tables = tables.clone();
            next_tables.insert(table.clone());

            let mut next_claimed = claimed.clone();
            next_claimed.extend(supplies);

            let mut next_spent = spent.clone();
            if once.contains(table.as_str()) {
                next_spent.insert(table.clone());
            }

            if search(
                position + 1,
                &next_tables,
                &assumed,
                &next_claimed,
                &next_spent,
                scopes,
                bare,
                schema,
                once,
                failed,
            ) {
                return true;
            }
        }

        failed.insert(key);
        false
    }

    search(
        0,
        &BTreeSet::new(),
        root,
        claimed,
        spent,
        scopes,
        bare,
        schema,
        once,
        &mut failed,
    )
}

/// Whether the rest of the FROM clause can be placed beside `placed`, every bare column supplied once.
pub fn placeable(
    schema: &Schema,
    conflicts: &Conflicts,
    bare: &FxHashSet<String>,
    placed: &[String],
    once: &FxHashSet<String>,
    derivable: bool,
) -> bool {
    let mut taken: FxHashSet<String> = FxHashSet::default();

    for node in placed {
        let (tbl, _) = unqualify(node);
        let supplies = supplied(schema, &tbl, bare);
        if supplies.iter().any(|c| taken.contains(c)) {
            return false;
        }
        taken.extend(supplies);
    }

    let mut placed_tables: Vec<String> = Vec::new();
    for node in placed {
        let (tbl, _) = unqualify(node);
        if once.contains(&tbl) {
            placed_tables.push(tbl);
        }
    }

    let placed_unique: FxHashSet<&String> = placed_tables.iter().collect();
    if placed_tables.len() != placed_unique.len() {
        return false;
    }

    let spent: FxHashSet<String> = placed_tables.into_iter().collect();

    // Every alias left may be a derived table, which supplies nothing and
    // assumes nothing, so none of them can do better than to be one.
    if derivable {
        return completions(&conflicts.root, bare, schema, &taken, &spent);
    }

    let scopes: Vec<FxHashSet<String>> = conflicts
        .scopes
        .open()
        .into_iter()
        .map(|(_, candidates)| candidates)
        .collect();

    assignments(&conflicts.root, bare, schema, &scopes, &taken, &spent, once)
}
