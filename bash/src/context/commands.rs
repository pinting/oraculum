//! What a command does to the script besides giving a variable a value.

use super::Context;
use crate::model::Printed;
use crate::state::flow::join;
use crate::state::{Block, Connector, Function, List, Stage};

impl Context {
    // -- lists --------------------------------------------------------------

    pub fn begin_list(&mut self, after_paren: bool) -> bool {
        self.list = List::begin(&self.flow, after_paren);

        true
    }

    /// Start another command in the same list.
    pub fn begin_command(&mut self) -> bool {
        self.command = Default::default();

        true
    }

    pub fn pipe(&mut self) -> bool {
        self.list.pipe(&mut self.flow);

        !self.list.jumps
    }

    pub fn connect(&mut self, connector: Connector) -> bool {
        self.list.connect(&mut self.flow, connector);

        true
    }

    pub fn end_list(&mut self) -> bool {
        self.list.end(&mut self.flow);

        true
    }

    pub fn background(&mut self) -> bool {
        self.list.background(&mut self.flow);

        !self.list.jumps
    }

    // -- redirections -------------------------------------------------------

    /// Where the output of a command goes, which leaves none for whoever wants
    /// to read it. Anything may be mixed into it as well.
    pub fn divert(&mut self) -> bool {
        self.command.prints = None;

        true
    }

    pub fn begin_redirection(&mut self) -> bool {
        self.list.begin_redirection(&mut self.flow);

        true
    }

    /// The end of a redirection. `is_there` says that what it reads from is
    /// sure to exist. Of files only those the script found around it are, for
    /// as long as it stays where it is.
    pub fn end_redirection(&mut self, is_there: bool) -> bool {
        let is_known = self.command.word.text.as_deref().is_some_and(|path| {
            path == "/dev/null" || (!self.flow.moved && self.world.has_file(path))
        });

        // A command that cannot be started prints nothing.
        if !is_there && !is_known {
            self.command.prints = self.command.prints.map(|printed| Printed {
                value: printed.value.unsure(),
                ..printed
            });
        }

        self.list
            .end_redirection(&mut self.flow, is_there || is_known);

        true
    }

    // -- commands of the system ----------------------------------------------

    /// Start a command of the system. A few are only there for how they end.
    pub fn run(&mut self, name: &str) -> bool {
        self.command.verdict = match name {
            "true" | ":" => Some(true),
            "false" => Some(false),
            _ => None,
        };

        self.command.targets.push(name.to_string());
        self.command.matches = self.world.counts.begin(name);

        true
    }

    /// The end of a command of the system.
    pub fn end_run(&mut self) -> bool {
        let matches = std::mem::take(&mut self.command.matches);
        self.command.prints = self.world.counts.end(self.command.target(), &matches);

        if let Some(succeeds) = self.command.verdict {
            self.list.decide(&self.flow, succeeds);
        }

        true
    }

    // -- directories ---------------------------------------------------------

    /// Start a program of the directory the script was started in, by the way
    /// that leads to it from there.
    pub fn run_program(&mut self, _path: &str) -> bool {
        self.need_directory();

        true
    }

    fn need_directory(&mut self) {
        self.needs_directory = true;
        self.anchored |= self.in_loop();
    }

    /// Whether a program of the directory would still be found.
    pub fn can_run_programs(&self) -> bool {
        !self.flow.moved
    }

    /// Whether going somewhere else would leave no program behind that is
    /// still to be run.
    pub fn can_move(&self) -> bool {
        !self.anchored
    }

    /// `cd`
    pub fn moved(&mut self) -> bool {
        self.flow.moved = true;

        true
    }

    // -- arguments ----------------------------------------------------------

    /// The highest argument that may be read by number: any of them in a
    /// function, whose callers are then held to it, and in the script itself
    /// the ones it was promised.
    pub fn arguments(&self) -> usize {
        let given = match self.in_function() {
            true => 9,
            false => self.world.arguments.min(9),
        };

        given.saturating_sub(self.flow.shifted)
    }

    /// Read argument `number`, which has to be there.
    pub fn need_argument(&mut self, number: usize) -> bool {
        let is_there = number <= self.arguments();

        self.arity = self.arity.max(number.saturating_add(self.flow.shifted));

        is_there
    }

    /// `shift`. In a loop nobody could tell how often it has run.
    pub fn can_shift(&self) -> bool {
        !self.in_loop()
    }

    pub fn shift(&mut self, by: Option<usize>) -> bool {
        // Shifting by a number that is worked out leaves nothing certain.
        self.flow.shifted = match by {
            Some(by) => self.flow.shifted.saturating_add(by),
            None => usize::MAX,
        };

        // What was known about them goes by the wrong number now.
        self.flow
            .review(|name, _| !name.starts_with(|first: char| first.is_ascii_digit()));

        true
    }

    // -- functions ----------------------------------------------------------

    /// Whether what `function` needs from here is still there, and what it
    /// changes is not needed any more.
    pub fn can_call(&self, function: &Function) -> bool {
        let finds_it = !function.needs_directory || !self.flow.moved;
        let is_free = !function.moves || self.can_move();
        let comes_again = self.in_loop() && function.needs_directory && function.moves;

        // A loop may have counted on what is in a variable it changes.
        let keeps_all = function
            .changes
            .iter()
            .all(|(name, value)| value.is_at_least(self.demand(name)));

        finds_it && is_free && !comes_again && keeps_all
    }

    /// The function being called, which is named by the target.
    pub fn callee(&self) -> Option<&Function> {
        self.flow.functions.get(self.command.target())
    }

    /// The end of a call: the function has run.
    pub fn called(&mut self) -> bool {
        let Some(function) = self.callee().cloned() else {
            return false;
        };

        if function.needs_directory {
            self.need_directory();
        }

        self.flow.moved |= function.moves;

        for (name, value) in &function.changes {
            self.disturb(name, *value);
        }

        match function.effect {
            None => self.flow.leave(),
            Some(effect) => {
                for (name, known) in effect.iter() {
                    self.flow.establish(name, known.status);
                    self.discover(name, known.value);
                }
            }
        }

        true
    }

    // -- jumps --------------------------------------------------------------

    /// The loop a `break` or `continue` written here would act on.
    pub fn enclosing_loop(&self) -> Option<usize> {
        self.enclosing(|block| {
            matches!(
                block,
                Block::Loop {
                    stage: Stage::Body,
                    ..
                }
            )
        })
    }

    /// The function a `return` written here would leave.
    pub fn enclosing_function(&self) -> Option<usize> {
        self.enclosing(|block| matches!(block, Block::Function { .. }))
    }

    /// The nearest block `wanted` picks, unless a process boundary or the
    /// condition of a loop is in the way.
    fn enclosing(&self, wanted: impl Fn(&Block) -> bool) -> Option<usize> {
        if self.list.is_piped() {
            return None;
        }

        for (position, frame) in self.frames.iter().enumerate().rev() {
            if wanted(&frame.block) {
                return Some(position);
            }

            let bounded = matches!(
                frame.block,
                Block::Subshell
                    | Block::Substitution { .. }
                    | Block::Function { .. }
                    | Block::Loop {
                        stage: Stage::Condition,
                        ..
                    }
            );

            if bounded || frame.list.is_piped() {
                return None;
            }
        }

        None
    }

    /// `break`: what holds here holds after the loop as well.
    pub fn break_loop(&mut self) -> bool {
        self.jump(self.enclosing_loop())
    }

    /// `continue`: the loop goes on with its condition, which was reached
    /// before with no more than what is known here.
    pub fn continue_loop(&mut self) -> bool {
        let Some(target) = self.enclosing_loop() else {
            return false;
        };

        self.leave_to(target);

        true
    }

    pub fn return_from(&mut self) -> bool {
        self.jump(self.enclosing_function())
    }

    /// `exit`, which leaves only the process it is in: a subshell is gone with
    /// everything it knew, and the script goes on without it.
    pub fn exit(&mut self) -> bool {
        self.flow.leave();

        true
    }

    /// Leave the block at `target`, and have the text after it know.
    fn jump(&mut self, target: Option<usize>) -> bool {
        let Some(target) = target else {
            return false;
        };

        // The loops a `return` leaves are gone by the time anybody asks.
        if matches!(self.frames[target].block, Block::Function { .. }) {
            self.settle();
        }

        let reach = self.flow.reach();

        match &mut self.frame_mut(target).block {
            Block::Loop { after: end, .. } | Block::Function { returned: end, .. } => {
                *end = join(end, &reach);
            }
            _ => return false,
        }

        self.leave_to(target);

        true
    }

    fn leave_to(&mut self, target: usize) {
        self.list.jumps = true;
        self.jump = Some(self.jump.map_or(target, |jump| jump.min(target)));
        self.flow.leave();
    }
}
