//! What is declared at the point being written.
//!
//! Two questions are kept apart. What a name *is* only ever grows: the first
//! assignment written fixes the kind of a variable, on every path. Whether a
//! name *has a value* depends on the path taken to get here, so it is worked
//! out the way a compiler does definite assignment: a branch that may not run
//! establishes nothing for the text after it.
//!
//! ```text
//! if [[ -f a ]]; then x=1; y=1; else x=2; fi
//! ```
//!
//! After this `x` and `y` are both integers, `x` may be read, and `y` may not.
//!
//! Every branch of the syntax graph holds one of these, so the sets are shared
//! until one of them changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::model::Kind;

pub type Names = Arc<BTreeSet<String>>;

/// What both paths establish.
pub fn meet(a: &Names, b: &Names) -> Names {
    if a == b {
        return a.clone();
    }

    Arc::new(a.intersection(b).cloned().collect())
}

/// A function the script has defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    /// How many arguments its body reads by number.
    pub arity: usize,
    /// The global variables it has always assigned by the time it returns.
    pub exports: Names,
}

#[derive(Clone, Debug, Default)]
pub struct Flow {
    /// Every variable the script has given a kind.
    pub kinds: Arc<BTreeMap<String, Kind>>,
    /// The ones that have a value here.
    pub live: Names,
    /// The ones that belong to the function being written.
    pub locals: Names,
    /// The ones that may not be assigned again.
    pub constants: Names,
    pub functions: Arc<BTreeMap<String, Function>>,
    /// Whether a `cd` may have run, which is the end of every way that starts
    /// from here.
    pub moved: bool,
}

impl Flow {
    pub fn kind(&self, name: &str) -> Option<Kind> {
        self.kinds.get(name).copied()
    }

    pub fn is_live(&self, name: &str) -> bool {
        self.live.contains(name)
    }

    /// Fix what `name` is, which changes nothing about whether it has a value.
    pub fn give_kind(&mut self, name: &str, kind: Kind) {
        if self.kind(name) != Some(kind) {
            Arc::make_mut(&mut self.kinds).insert(name.to_string(), kind);
        }
    }

    pub fn make_live(&mut self, name: &str) {
        insert(&mut self.live, name);
    }

    pub fn make_local(&mut self, name: &str) {
        insert(&mut self.locals, name);
    }

    pub fn make_constant(&mut self, name: &str) {
        insert(&mut self.constants, name);
    }

    /// Forget a variable altogether, so that the name is free again.
    pub fn forget(&mut self, name: &str) {
        Arc::make_mut(&mut self.kinds).remove(name);
        Arc::make_mut(&mut self.live).remove(name);
    }

    /// The variables of the script that may be assigned, with their kinds.
    pub fn assignable(&self) -> impl Iterator<Item = (&str, Kind)> {
        self.kinds
            .iter()
            .filter(|(name, _)| !self.constants.contains(*name))
            .map(|(name, kind)| (name.as_str(), *kind))
    }

    /// The variables of the script that may be read, with their kinds.
    pub fn readable(&self) -> impl Iterator<Item = (&str, Kind)> {
        self.live
            .iter()
            .filter_map(|name| Some((name.as_str(), self.kind(name)?)))
    }
}

fn insert(names: &mut Names, name: &str) {
    if !names.contains(name) {
        Arc::make_mut(names).insert(name.to_string());
    }
}
