//! What may be relied on about the value of a variable.
//!
//! Every question comes in two parts. Whether something *can* be relied on is
//! asked before it is offered, and relying on it is recorded once it has been
//! written, because it may bind the script: a loop may not take back later what
//! it counted on before, and a function has to be called with what it takes its
//! arguments for.

use super::Context;
use crate::model::{Kind, Number, Value};
use crate::state::{Command, Given, Known, Lesson, Reach, Source, Status};

impl Context {
    /// What `name` holds whatever else is written.
    pub fn value(&self, name: &str) -> Value {
        let settled = match self.kind(name) {
            Some(Kind::Scalar(value)) => value,
            _ => Value::TEXT,
        };

        let Some(known) = self.known(name) else {
            return settled;
        };

        match self.scopes.get(known.scope) {
            None => settled.and(known.value),
            // It was found out before that loop, which may change it, short of
            // what it has relied on.
            Some(scope) => match scope.needs.get(name) {
                Some(needed) => settled.and(*needed),
                None => settled,
            },
        }
    }

    fn kind(&self, name: &str) -> Option<Kind> {
        let outer = || self.world.variables.get(name).copied();

        self.flow.kind(name).or_else(outer)
    }

    fn known(&self, name: &str) -> Option<&Known> {
        self.flow
            .known(name)
            .filter(|_| !self.flow.unsteady.contains(name))
    }

    /// Whether nothing the loops around this point have done so far to `name`
    /// takes back that it is `wanted`.
    fn has_kept(&self, name: &str, known: &Known, wanted: Value) -> bool {
        self.scopes
            .get(known.scope)
            .and_then(|scope| scope.writes.get(name))
            .is_none_or(|written| written.is_at_least(wanted))
    }

    /// Whether `name` may be used as something that has to be `wanted`.
    pub fn can_rely(&self, name: &str, wanted: Value) -> bool {
        if wanted == Value::TEXT {
            return true;
        }

        let value = self.value(name);

        if value.is_at_least(wanted) {
            return true;
        }

        let Some(known) = self.known(name) else {
            return false;
        };

        let is_known = value.and(known.value).is_at_least(wanted);
        let is_asked = known
            .copied
            .is_some_and(|copied| copied.otherwise.is_at_least(wanted.number));

        (is_known || is_asked && self.in_function())
            && self.has_kept(name, known, wanted)
            && (known.scope == self.scopes.len() || !self.is_written(name))
    }

    /// Whether one of the commands being written is about to change `name`.
    /// What it may be given was settled before, so it is too late to ask for
    /// more: `n=$((i % n))` would have `n` keep a promise it breaks itself.
    pub fn is_written(&self, name: &str) -> bool {
        let outer = self.frames.iter().map(|frame| &frame.command);

        outer.chain([&self.command]).any(|command| {
            let is_target = |command: &Command| {
                command.targets.iter().any(|target| target == name)
                    || command.fills == Some(name)
                    || command.promises.iter().any(|(target, _)| target == name)
            };

            let mut callees = command
                .targets
                .iter()
                .filter_map(|target| self.flow.functions.get(target));

            let is_changed = callees.any(|callee| callee.changes.contains_key(name));

            is_changed || is_target(command) || command.outer.as_deref().is_some_and(is_target)
        })
    }

    /// Use `name` as something that has to be `wanted`, and answer what else is
    /// known about it.
    pub fn rely(&mut self, name: &str, wanted: Value) -> Value {
        let value = self.value(name);

        if value.is_at_least(wanted) {
            return value;
        }

        let Some(known) = self.known(name).copied() else {
            return value;
        };

        if !value.and(known.value).is_at_least(wanted) {
            if let Some(copied) = known.copied {
                self.claim(copied.argument, wanted.number);
            }

            let value = known.value.and(wanted);
            self.flow.learn(name, Known { value, ..known });
        }

        if let Some(scope) = self.scopes.get_mut(known.scope) {
            std::sync::Arc::make_mut(scope).need(name, wanted);
        }

        value.and(wanted)
    }

    // -- arguments ----------------------------------------------------------

    /// What argument `number` holds whatever else is written.
    pub fn argument(&self, number: usize) -> Value {
        let learned = self
            .flow
            .known(&number.to_string())
            .map_or(Value::TEXT, |known| known.value);

        let claimed = number
            .checked_add(self.flow.shifted)
            .and_then(|number| self.claims.get(&number));

        claimed.map_or(learned, |number| learned.and(Value::new(*number, true)))
    }

    /// The same as [`Context::can_rely`]. What a function takes an argument for
    /// is up to it.
    pub fn can_rely_on_argument(&self, number: usize, wanted: Value) -> bool {
        self.argument(number).is_at_least(wanted)
            || self.in_function() && self.flow.shifted < usize::MAX && wanted.number != Number::Text
    }

    pub fn rely_on_argument(&mut self, number: usize, wanted: Value) -> Value {
        let value = self.argument(number);

        if value.is_at_least(wanted) {
            return value;
        }

        self.claim(number.saturating_add(self.flow.shifted), wanted.number);

        value.and(Value::new(wanted.number, true))
    }

    /// Have every caller of the function being written hand over a `number` as
    /// argument `argument`, if any.
    fn claim(&mut self, argument: usize, number: Number) {
        // A caller cannot be asked for digits that are no number.
        let number = match number {
            Number::Digits => Number::Natural,
            number => number,
        };

        self.claims
            .entry(argument)
            .and_modify(|before| *before = before.and(number))
            .or_insert(number);
    }

    // -- assignments --------------------------------------------------------

    /// What whatever is assigned to `name` has to be.
    pub fn demand(&self, name: &str) -> Value {
        let kind = match self.flow.kind(name) {
            Some(Kind::Scalar(value)) => value,
            _ => Value::TEXT,
        };

        self.scopes
            .iter()
            .filter_map(|scope| scope.needs.get(name))
            .fold(kind, |demand, needed| demand.and(*needed))
    }

    /// Whether `name` may be given just anything.
    pub fn is_free(&self, name: &str) -> bool {
        self.demand(name) == Value::TEXT
    }

    /// Give `name` a value.
    pub(super) fn write(&mut self, name: &str, given: Given) {
        self.flow.give_kind(name, given.kind);

        let before = self.known(name).copied();

        // `i=$((i + 1))` leaves standing that `i` was never negative, for as
        // long as nothing else takes it back.
        if let Some(known) = before.filter(|known| given.grows && known.scope < self.scopes.len()) {
            let is_kept = known.value.is_at_least(Value::NATURAL)
                && self.has_kept(name, &known, Value::NATURAL);

            if is_kept && !given.value.is_at_least(Value::NATURAL) {
                self.record(name, Value::NATURAL);
                self.flow.learn(
                    name,
                    Known {
                        value: Value::NATURAL,
                        copied: None,
                        ..known
                    },
                );

                return;
            }
        }

        self.record(name, given.value);
        self.flow.learn(
            name,
            Known {
                status: Status::Set,
                value: given.value,
                copied: given.copied,
                scope: self.scopes.len(),
            },
        );
    }

    /// Keep only what is known whatever the loops around this point still do.
    pub(super) fn settle(&mut self) {
        let scope = self.scopes.len();

        let known: Vec<(String, Known)> = self
            .flow
            .facts()
            .filter(|(_, known)| known.scope < scope)
            .map(|(name, known)| {
                let value = self.value(name);
                let copied = None;

                (
                    name.clone(),
                    Known {
                        value,
                        copied,
                        ..*known
                    },
                )
            })
            .collect();

        for (name, known) in known {
            self.flow.learn(&name, known);
        }
    }

    /// Somebody may have given `name` a value, which would be `value`.
    pub(super) fn disturb(&mut self, name: &str, value: Value) {
        self.record(name, value);

        if let Some(known) = self.flow.known(name).copied() {
            self.flow.learn(
                name,
                Known {
                    value: self.value(name).or(value),
                    copied: None,
                    scope: self.scopes.len(),
                    ..known
                },
            );
        }
    }

    /// It turns out that `name` holds a `value`.
    pub(super) fn discover(&mut self, name: &str, value: Value) {
        let sure = self.value(name);

        if let Some(known) = self.flow.known(name).copied() {
            if !sure.is_at_least(value) {
                self.flow.learn(
                    name,
                    Known {
                        value: sure.and(value),
                        copied: None,
                        scope: self.scopes.len(),
                        ..known
                    },
                );
            }
        }
    }

    /// Have every loop and function around this point know that `name` may hold
    /// `value` from now on.
    fn record(&mut self, name: &str, value: Value) {
        for scope in &mut self.scopes {
            std::sync::Arc::make_mut(scope).write(name, value);
        }
    }

    // -- lessons ------------------------------------------------------------

    /// What holds here if all of `lessons` are true.
    pub fn taught(&self, lessons: &[Lesson]) -> Reach {
        let mut flow = self.flow.clone();

        for (source, learned) in lessons {
            let (name, value) = match source {
                Source::Variable(name) => (name.clone(), self.value(name)),
                Source::Argument(number) => (number.to_string(), self.argument(*number)),
            };

            // What is no news would only hide what was known before a loop.
            if value.is_at_least(*learned) {
                continue;
            }

            let known = self.flow.known(&name);
            let copied = known.filter(|known| known.scope == self.scopes.len());

            // Nothing at all counts as a zero.
            let learned = match learned.number {
                Number::Positive => learned.filled(),
                _ => *learned,
            };

            flow.learn(
                &name,
                Known {
                    status: known.map_or(Status::Set, |known| known.status),
                    value: value.and(learned),
                    copied: copied.and_then(|known| known.copied),
                    scope: self.scopes.len(),
                },
            );
        }

        flow.reach()
    }

    /// The end of a `[ ]` or `[[ ]]`: what holds after it depends on how it
    /// went.
    pub fn end_test(&mut self) -> bool {
        let (held, failed) = std::mem::take(&mut self.command.test).lessons();

        if !held.is_empty() || !failed.is_empty() {
            self.list.tell(self.taught(&held), self.taught(&failed));
        }

        true
    }

    /// The end of a `(( ))`, which is a test as well.
    pub fn end_calculation(&mut self) -> bool {
        let (held, failed) = self.end_comparison();

        self.list.tell(held, failed);

        true
    }

    /// The end of a sum that is used as a test: what holds where it is true,
    /// and where it is not.
    pub(super) fn end_comparison(&mut self) -> (Reach, Reach) {
        let learned = self.command.sums.pop().and_then(|sum| sum.learned());

        match learned {
            None => (self.flow.reach(), self.flow.reach()),
            Some((source, held, failed)) => {
                let lesson = |number| [(source.clone(), Value::new(number, false))];

                (self.taught(&lesson(held)), self.taught(&lesson(failed)))
            }
        }
    }

    // -- arithmetic ---------------------------------------------------------

    pub fn begin_sum(&mut self) -> bool {
        self.command.sums.push(Default::default());

        true
    }

    /// Do something to the arithmetic being written.
    pub fn count(&mut self, apply: impl FnOnce(&mut crate::state::Sum)) -> bool {
        if let Some(sum) = self.command.sums.last_mut() {
            apply(sum);
        }

        true
    }

    /// Use a variable in it.
    pub fn count_variable(&mut self, name: &str, wanted: Value) -> bool {
        let value = self.rely(name, wanted);
        let is_target = self.command.target() == name;
        let source = Some(Source::Variable(name.to_string()));

        self.count(|sum| sum.operand(value.number, source, is_target))
    }

    /// The end of it: what the result is worth, and whether it is no more
    /// negative than what it is about to replace.
    pub fn end_sum(&mut self) -> (Value, bool) {
        let sum = self.command.sums.pop().unwrap_or_default();

        (Value::new(sum.result(), true), sum.grows())
    }

    /// The end of the right side of an assignment that is arithmetic.
    pub fn assign_sum(&mut self) -> bool {
        let (value, grows) = self.end_sum();

        self.assign(Given {
            grows,
            ..Kind::Scalar(value).into()
        })
    }
}
