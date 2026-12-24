//! Unqualified field resolution.
//!
//! The table space is a boolean function over one variable per table. A field
//! living in tables `{t1..tk}` contributes the mutual exclusion constraint "one of
//! these is the table this field came from, and it is not the others", and a
//! running product `P <- P * C(f)` accumulates the selection: `P = 0` means the
//! selection is contradictory, asserting a table asks whether it is still viable,
//! and the all-zero assignment holding asks whether the query is settled.
//!
//! A field handed to a function is constrained harder. `SUM(id)` says that the
//! table supplying `id` has a numeric `id`, so of the owners `T(f)` only the ones
//! whose column is of an accepted class `K` may be it - and the others may not be
//! in the clause at all, or the bare name would be ambiguous between them:
//!
//! ```text
//! C_K(f) = C(T_K(f)) * prod_{t in T(f) - T_K(f)} (1 + t)
//! ```
//!
//! which is `C(f)` itself when every owner qualifies. One constraint table is
//! built per class set a position asks for, the first time one asks, and shared
//! by every copy from then on.
//!
//! The algebra itself is the business of `common`. What this module does depend on
//! is that the questions come in batches: a selection invalidates every field name
//! and every table at once, so `nonzero` and `viable` ask for the whole answer
//! rather than looping here.
//!
//! Two properties the token driven engine depends on: selections report failure
//! with a bool rather than raising, and `copy()` gives each branch of the syntax
//! graph its own `current` while sharing the algebra and the constraint tables,
//! which are immutable once built.

use common::{NodeId, Ring};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::sync::{Arc, Mutex};

use super::columns::ColumnIndex;
use crate::model::Kinds;

/// One constraint per field name, in the order `nonzero` answers in.
#[derive(Clone, Debug)]
pub struct Constraints {
    pub names: Vec<String>,
    pub polys: Vec<NodeId>,
    pub by_name: HashMap<String, NodeId>,
}

fn build_constraints(ring: &mut Ring, index: &ColumnIndex, kinds: Option<&Kinds>) -> Constraints {
    let mut by_name = HashMap::default();
    let mut names = Vec::new();
    let mut polys = Vec::new();

    let mut sorted_keys: Vec<String> = index.fields(None).into_iter().collect();
    sorted_keys.sort();

    for name in sorted_keys {
        let owners = index.owners(&name, None);
        let accepted = index.owners(&name, kinds);

        if accepted.is_empty() {
            continue;
        }

        let mut accepted_sorted: Vec<String> = accepted.into_iter().collect();
        accepted_sorted.sort();

        let Some(mut poly) = ring.mutual_exclusion(&accepted_sorted) else {
            continue;
        };

        let not_accepted: HashSet<String> = owners
            .difference(&index.owners(&name, kinds))
            .cloned()
            .collect();
        let mut not_accepted_sorted: Vec<String> = not_accepted.into_iter().collect();
        not_accepted_sorted.sort();

        for table in not_accepted_sorted {
            let Some(table_poly) = ring.mutual_exclusion(&[table]) else {
                continue;
            };
            let absent = ring.sum(ring.one(), table_poly);
            poly = ring.product(poly, absent);
        }

        by_name.insert(name.clone(), poly);
        names.push(name);
        polys.push(poly);
    }

    Constraints {
        names,
        polys,
        by_name,
    }
}

/// Unqualified field resolver maintaining a boolean function over table variables.
#[derive(Clone)]
pub struct Root {
    algebra: Arc<Mutex<Ring>>,
    index: Arc<ColumnIndex>,
    tables: HashSet<String>,
    constraints: Arc<Mutex<HashMap<Option<Kinds>, Constraints>>>,
    current: NodeId,
    fields: HashSet<String>,
    excluded_fields: HashSet<String>,
    used_tables: HashSet<String>,
}

impl Root {
    /// Create a new unqualified field resolver over `index`.
    pub fn new(index: Arc<ColumnIndex>) -> Self {
        let mut table_names: Vec<String> = index.tables().iter().cloned().collect();
        table_names.sort();

        let ring = Ring::new(table_names);
        let one = ring.one();
        let algebra = Arc::new(Mutex::new(ring));
        let tables = index.tables().clone();

        let mut root = Self {
            algebra,
            index,
            tables,
            constraints: Arc::new(Mutex::new(HashMap::default())),
            current: one,
            fields: HashSet::default(),
            excluded_fields: HashSet::default(),
            used_tables: HashSet::default(),
        };

        root.refresh_fields();
        root
    }

    /// The constraints of every field as an argument restricted to `kinds`.
    fn table(&self, kinds: Option<&Kinds>) -> Constraints {
        let mut cache = self.constraints.lock().unwrap();
        let key = kinds.cloned();
        if let Some(existing) = cache.get(&key) {
            return existing.clone();
        }

        let mut ring = self.algebra.lock().unwrap();
        let created = build_constraints(&mut ring, &self.index, kinds);
        cache.insert(key, created.clone());
        created
    }

    /// The field names that still have a product, and the ones that do not.
    fn surviving(&self, kinds: Option<&Kinds>) -> (HashSet<String>, HashSet<String>) {
        let table = self.table(kinds);
        let alive = {
            let mut ring = self.algebra.lock().unwrap();
            ring.nonzero(self.current, &table.polys)
        };

        let mut surviving = HashSet::default();
        let mut excluded = HashSet::default();

        for (name, &ok) in table.names.iter().zip(&alive) {
            if ok {
                surviving.insert(name.clone());
            } else {
                excluded.insert(name.clone());
            }
        }

        (surviving, excluded)
    }

    fn refresh_fields(&mut self) {
        let (f, ef) = self.surviving(None);
        self.fields = f;
        self.excluded_fields = ef;
    }

    /// Fields still selectable, optionally as an argument restricted to `kinds`.
    pub fn get_fields(&self, kinds: Option<&Kinds>) -> HashSet<String> {
        if kinds.is_none() {
            self.fields.clone()
        } else {
            self.surviving(kinds).0
        }
    }

    /// Multiply the running product by this field's constraint.
    pub fn use_field(&mut self, field: &str, kinds: Option<&Kinds>) -> bool {
        let table = self.table(kinds);
        let Some(&constraint) = table.by_name.get(field) else {
            return false;
        };

        let next_current = {
            let mut ring = self.algebra.lock().unwrap();
            let prod = ring.product(self.current, constraint);
            if ring.is_zero(prod) {
                return false;
            }
            prod
        };

        self.current = next_current;
        self.refresh_fields();
        true
    }

    /// Assert the table is in the FROM clause.
    pub fn use_table(&mut self, name: &str) -> bool {
        if !self.tables.contains(name) {
            return false;
        }

        let next_current = {
            let mut ring = self.algebra.lock().unwrap();
            let assumed = ring.assume(self.current, name);
            if ring.is_zero(assumed) {
                return false;
            }
            assumed
        };

        self.current = next_current;
        self.used_tables.insert(name.to_string());
        self.refresh_fields();
        true
    }

    /// Tables the running product still depends on and can satisfy.
    pub fn get_required_tables(&self) -> HashSet<String> {
        if self.is_satisfied() {
            return HashSet::default();
        }

        let mut ring = self.algebra.lock().unwrap();
        let constrained: HashSet<String> = ring
            .constrained(self.current)
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        let flags = ring.viable(self.current);
        let viable: HashSet<String> = ring
            .variables()
            .iter()
            .zip(flags)
            .filter(|(_, v)| *v)
            .map(|(s, _)| s.clone())
            .collect();

        constrained.intersection(&viable).cloned().collect()
    }

    /// Tables already used plus those that would collapse the product.
    pub fn get_excluded_tables(&self) -> HashSet<String> {
        let viable: HashSet<String> = {
            let mut ring = self.algebra.lock().unwrap();
            let flags = ring.viable(self.current);
            ring.variables()
                .iter()
                .zip(flags)
                .filter(|(_, v)| *v)
                .map(|(s, _)| s.clone())
                .collect()
        };

        let non_viable: HashSet<String> = self.tables.difference(&viable).cloned().collect();
        self.used_tables.union(&non_viable).cloned().collect()
    }

    /// Fields that can no longer be legally selected without contradiction.
    pub fn get_excluded_fields(&self) -> &HashSet<String> {
        &self.excluded_fields
    }

    /// Clone of the resolver state.
    pub fn copy(&self) -> Self {
        self.clone()
    }

    /// True once the product holds with every table variable at zero.
    pub fn is_satisfied(&self) -> bool {
        self.algebra.lock().unwrap().holds_empty(self.current)
    }
}

impl std::fmt::Debug for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Root")
            .field("current", &self.current)
            .field("used_tables", &self.used_tables)
            .finish()
    }
}

impl std::fmt::Display for Root {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self.algebra.lock().unwrap().render(self.current);
        write!(f, "{text}")
    }
}
