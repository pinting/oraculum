//! What is declared at the point being written.
//!
//! Two questions are kept apart. What a name *is* belongs to the text: the
//! first assignment written says whether it is an array, a map or an integer,
//! on every path. Whether a name *has a value* depends on the path taken to get
//! here, so it is worked out the way a compiler does definite assignment: a
//! branch that may not run establishes nothing for the text after it, and one
//! that ends in an `exit` has no say in what does.
//!
//! ```text
//! if [[ -f a ]]; then x=1; y=1; else x=2; fi
//! ```
//!
//! After this `x` and `y` are both integers, `x` may be read, and `y` may not.
//!
//! The same goes for what is in it. That `x` is an integer holds everywhere,
//! that it is not zero only for as long as nobody changes it, so what a test or
//! an assignment said about a value is kept with the paths as well.
//!
//! Every branch of the syntax graph holds one of these, so the sets are shared
//! until one of them changes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::model::{Kind, Number, Value};

/// How far a variable has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// `declare -A m`: elements may be put into it, but there may be none.
    Declared,
    Set,
}

/// An argument some variable is a copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copied {
    pub argument: usize,
    /// What it holds where that was not given: `${1:-5}`.
    pub otherwise: Number,
}

/// What is known about a variable at some point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub status: Status,
    pub value: Value,
    pub copied: Option<Copied>,
    /// How many scopes were open when that was found out. In a loop opened
    /// since it may only hold on the first round.
    pub scope: usize,
}

/// The variables something is known about. An argument goes by its number.
pub type Facts = Arc<BTreeMap<String, Known>>;

/// What holds at a point of the script, on every path that leads there. `None`
/// is a point no path leads to, such as the one after an `exit`.
pub type Reach = Option<Facts>;

/// What holds where two paths meet. One that is never taken has no say.
pub fn join(a: &Reach, b: &Reach) -> Reach {
    match (a, b) {
        (None, other) | (other, None) => other.clone(),
        (Some(a), Some(b)) if a == b => Some(a.clone()),
        (Some(a), Some(b)) => Some(Arc::new(
            a.iter()
                .filter_map(|(name, known)| Some((name.clone(), known.or(b.get(name)?))))
                .collect(),
        )),
    }
}

impl Known {
    /// What is known if either of the two is true.
    fn or(&self, other: &Known) -> Known {
        Known {
            status: self.status.min(other.status),
            value: self.value.or(other.value),
            copied: self.copied.filter(|_| self.copied == other.copied),
            scope: self.scope.min(other.scope),
        }
    }
}

/// A function the script has defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    /// How many arguments its body reads by number.
    pub arity: usize,
    /// What it takes them for, by their numbers.
    pub needs: BTreeMap<usize, Number>,
    /// The variables it may change, with what they may hold afterwards.
    pub changes: BTreeMap<String, Value>,
    /// What it has always established by the time it returns, if it does.
    pub effect: Reach,
    /// Whether it may go to another directory.
    pub moves: bool,
    /// Whether it runs a program of the directory the script started in.
    pub needs_directory: bool,
}

pub type Names = Arc<BTreeSet<String>>;

#[derive(Clone, Debug, Default)]
pub struct Flow {
    /// Every variable the script has given a kind.
    pub kinds: Arc<BTreeMap<String, Kind>>,
    /// The ones that have been declared or set by now.
    facts: Facts,
    /// Whether no path leads here.
    is_dead: bool,
    /// The ones that belong to the function being written.
    pub locals: Names,
    /// The ones that may not be assigned again.
    pub constants: Names,
    pub functions: Arc<BTreeMap<String, Function>>,
    /// The ones a function changes that runs whenever a signal arrives, so that
    /// nothing said about them can be relied on.
    pub unsteady: Names,
    /// Whether a `cd` may have run, which is the end of every way that starts
    /// from here.
    pub moved: bool,
    /// How many arguments may have been shifted away.
    pub shifted: usize,
}

/// Under which name it is kept whether a command runs in the background, as
/// `$!` has no value before. No variable can be called that.
pub const BACKGROUND: &str = "!";

impl Flow {
    pub fn kind(&self, name: &str) -> Option<Kind> {
        self.kinds.get(name).copied()
    }

    pub fn is_set(&self, name: &str) -> bool {
        self.known(name)
            .is_some_and(|known| known.status == Status::Set)
    }

    /// Whether it has at least been declared.
    pub fn is_declared(&self, name: &str) -> bool {
        self.facts.contains_key(name)
    }

    pub fn known(&self, name: &str) -> Option<&Known> {
        self.facts.get(name)
    }

    /// Record what `name` is known to be from here on.
    pub fn learn(&mut self, name: &str, known: Known) {
        if self.known(name) != Some(&known) {
            Arc::make_mut(&mut self.facts).insert(name.to_string(), known);
        }
    }

    pub fn facts(&self) -> impl Iterator<Item = (&String, &Known)> {
        self.facts.iter()
    }

    /// Go over everything that is known, and keep it if `keep` says so.
    pub fn review(&mut self, keep: impl FnMut(&String, &mut Known) -> bool) {
        Arc::make_mut(&mut self.facts).retain(keep);
    }

    /// Say what `name` is, or what else it may be from here on.
    pub fn give_kind(&mut self, name: &str, kind: Kind) {
        let kind = kind.settled();
        let kind = self.kind(name).map_or(kind, |known| known.or(kind));

        if self.kind(name) != Some(kind) {
            Arc::make_mut(&mut self.kinds).insert(name.to_string(), kind);
        }
    }

    /// Record how far `name` has got, which is never back.
    pub fn establish(&mut self, name: &str, status: Status) {
        let known = self.known(name).copied().unwrap_or(Known {
            status,
            value: Value::TEXT,
            copied: None,
            scope: 0,
        });

        self.learn(
            name,
            Known {
                status: known.status.max(status),
                ..known
            },
        );
    }

    pub fn set(&mut self, name: &str) {
        self.establish(name, Status::Set);
    }

    pub fn make_local(&mut self, name: &str) {
        insert(&mut self.locals, name);
    }

    pub fn make_unsteady(&mut self, name: &str) {
        insert(&mut self.unsteady, name);
    }

    pub fn make_constant(&mut self, name: &str) {
        insert(&mut self.constants, name);
    }

    /// Forget a variable altogether, so that the name is free again.
    pub fn forget(&mut self, name: &str) {
        Arc::make_mut(&mut self.kinds).remove(name);
        Arc::make_mut(&mut self.facts).remove(name);
        Arc::make_mut(&mut self.constants).remove(name);
    }

    pub fn reach(&self) -> Reach {
        (!self.is_dead).then(|| self.facts.clone())
    }

    /// Go on from `reach`. Text that no path leads to is written against
    /// whatever held last.
    pub fn go_on_from(&mut self, reach: Reach) {
        self.is_dead = reach.is_none();

        if let Some(facts) = reach {
            self.facts = facts;
        }
    }

    /// Go on as if there were a path here.
    pub fn revive(&mut self) {
        self.is_dead = false;
    }

    /// Nothing after this runs.
    pub fn leave(&mut self) {
        self.is_dead = true;
    }

    /// The variables of the script that may be assigned, with their kinds.
    pub fn assignable(&self) -> impl Iterator<Item = (&str, Kind)> {
        self.kinds
            .iter()
            .filter(|(name, _)| !self.constants.contains(*name))
            .map(|(name, kind)| (name.as_str(), *kind))
    }

    /// The variables of the script that have got as far as `status`, with
    /// their kinds.
    pub fn reached(&self, status: Status) -> impl Iterator<Item = (&str, Kind)> {
        self.facts
            .iter()
            .filter(move |(_, known)| known.status >= status)
            .filter_map(|(name, _)| Some((name.as_str(), self.kind(name)?)))
    }
}

fn insert(names: &mut Names, name: &str) {
    if !names.contains(name) {
        Arc::make_mut(names).insert(name.to_string());
    }
}
