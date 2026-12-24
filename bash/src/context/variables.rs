//! Names, and giving them a value.

use common::IndexDraft;

use super::Context;
use crate::model::{Argument, Kind, Number, Value};
use crate::state::{Copied, Given, Known, Source, Status, Word};

impl Context {
    /// Every variable that has a value here, with its kind.
    pub fn readable(&self) -> impl Iterator<Item = (&str, Kind)> {
        let outer = self.world.variables.iter();

        outer
            .map(|(name, kind)| (name.as_str(), *kind))
            .chain(self.flow.reached(Status::Set))
    }

    /// Every array and map that has at least been declared. Bash goes over the
    /// elements of an empty one without complaint, but does not count them.
    pub fn listable(&self) -> impl Iterator<Item = (&str, Kind)> {
        let outer = self.world.variables.iter();

        outer
            .map(|(name, kind)| (name.as_str(), *kind))
            .chain(self.flow.reached(Status::Declared))
            .filter(|(_, kind)| !kind.is_scalar())
    }

    /// A name for a new variable: one that neither the system nor the script
    /// has given a meaning.
    pub fn free_variable(&self) -> IndexDraft {
        let own = self.flow.kinds.keys().map(IndexDraft::lattice);

        IndexDraft::group(self.world.free_variable.clone(), own.collect())
    }

    /// A name for a new function.
    pub fn free_function(&self) -> IndexDraft {
        let own = self.flow.functions.keys().map(IndexDraft::lattice);

        IndexDraft::group(self.world.free_function.clone(), own.collect())
    }

    /// Name the variable the command being written assigns.
    pub fn target(&mut self, name: &str) -> bool {
        self.command.targets.push(name.to_string());

        true
    }

    /// Give the target a value. It may be read from here on.
    pub fn assign(&mut self, given: impl Into<Given>) -> bool {
        let name = self.command.take_target();

        self.write(&name, given.into());

        true
    }

    /// Put something into the array or map that is the target, which takes
    /// nothing away. `is_filled` says that there is something in it now.
    pub fn put_in(&mut self, kind: Kind, is_filled: bool) -> bool {
        let name = self.command.take_target();

        self.flow.give_kind(&name, kind);
        self.flow.set(&name);

        if is_filled {
            let scope = self.scopes.len();

            self.flow.learn(
                &name,
                Known {
                    status: Status::Set,
                    value: Value::FILLED,
                    copied: None,
                    scope,
                },
            );
        }

        true
    }

    /// Have the command give the target a value once it runs, which
    /// is after all of its words have been read: `local a=1 b=$a` does not see
    /// the new `a`.
    pub fn promise(&mut self, given: impl Into<Given>) -> bool {
        let name = self.command.take_target();
        let given = given.into();

        self.flow.give_kind(&name, given.kind);
        self.command.promises.push((name, given));

        true
    }

    /// The end of a command that makes promises.
    pub fn keep_promises(&mut self) -> bool {
        for (name, given) in std::mem::take(&mut self.command.promises) {
            self.write(&name, given);
        }

        true
    }

    /// The same, and none of them may be assigned again.
    pub fn keep_constants(&mut self) -> bool {
        for (name, _) in &self.command.promises {
            self.flow.make_constant(name);
        }

        self.keep_promises()
    }

    /// Make the target a local of the function being written, if there is one.
    /// Outside of one `declare` is an ordinary assignment.
    pub fn reserve(&mut self) -> bool {
        if self.in_function() {
            self.flow.make_local(self.command.target());
        }

        true
    }

    /// Declare the target without giving it a value.
    pub fn leave_unset(&mut self, kind: Kind) -> bool {
        let name = self.command.take_target();

        self.flow.give_kind(&name, kind);
        self.flow.establish(&name, Status::Declared);

        true
    }

    /// A variable Bash sets itself, which the script may read but not assign.
    pub fn provide(&mut self, name: &str, kind: Kind, status: Status) -> bool {
        let is_set = self.flow.is_set(name) || status == Status::Set;

        self.write(name, kind.into());
        self.flow.make_constant(name);

        if !is_set {
            self.flow.review(|known, about| {
                if known == name {
                    about.status = Status::Declared;
                }

                true
            });
        }

        true
    }

    // -- words --------------------------------------------------------------

    pub fn begin_word(&mut self) -> bool {
        self.command.word = Word::default();

        true
    }

    /// The end of a word, which joins the others of its command.
    pub fn end_word(&mut self) -> bool {
        let worth = self.command.word.worth();
        let words = self.command.words.map_or(worth, |words| words.or(worth));

        self.command.words = Some(words);
        self.command.count += 1;
        self.command.arguments += usize::from(self.command.word.is_solid);

        if !self.command.matches.is_empty() {
            let mut matches = std::mem::take(&mut self.command.matches);
            let word = &self.command.word;

            let argument = Argument {
                text: word.text.as_deref(),
                is_single: word.is_single,
                is_plain: word.is_plain == Some(true),
                value: word.worth(),
            };

            self.world
                .counts
                .go_on(self.command.target(), &mut matches, argument, |path| {
                    !self.flow.moved && self.world.has_file(path)
                });
            self.command.matches = matches;
        }

        true
    }

    /// What a variable holds once it is given the word just written.
    pub fn as_scalar(&self) -> Given {
        let word = &self.command.word;

        Given {
            copied: word.copied,
            grows: word.grows,
            ..Kind::Scalar(word.worth()).into()
        }
    }

    /// Start the words of an array.
    pub fn begin_array(&mut self) -> bool {
        self.command.words = None;
        self.command.arguments = 0;

        true
    }

    /// What an array holds once it is given the words just written.
    pub fn as_array(&self) -> Given {
        let kind = self
            .command
            .words
            .map_or(Kind::EMPTY, |words| Kind::Array(element(words)));

        Given {
            value: Value::new(Number::Text, self.command.arguments > 0),
            ..kind.into()
        }
    }

    /// What an array holds once the word just written is one of its elements.
    pub fn as_element(&self) -> Kind {
        Kind::Array(element(self.command.word.worth()))
    }

    // -- expansions ---------------------------------------------------------

    /// The argument `source` is the value of, whoever holds it here.
    pub fn copied(&self, source: Option<&Source>) -> Option<Copied> {
        match source? {
            // What a loop did to it since is not looked into.
            Source::Variable(name) => self
                .flow
                .known(name)
                .filter(|known| known.scope == self.scopes.len())
                .and_then(|known| known.copied),
            Source::Argument(number) => Some(Copied {
                argument: number.checked_add(self.flow.shifted)?,
                otherwise: Number::Positive,
            }),
        }
    }
}

/// What the elements of an array are if one of them is `value`. One that is not
/// there is no number.
fn element(value: Value) -> Number {
    match value.is_at_least(Value::INTEGER) {
        true => Number::Integer,
        false => Number::Text,
    }
}
