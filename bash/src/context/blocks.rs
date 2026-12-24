//! Opening and closing the compound commands.
//!
//! What a block establishes for the text after it is worked out here: the
//! branches of an `if` meet at its `fi`, the body of a loop may never have run,
//! and a subshell leaves nothing behind.

use std::sync::Arc;

use super::Context;
use crate::graph::Thunk;
use crate::model::{Kind, Printed, Value};
use crate::state::flow::join;
use crate::state::{Block, Branch, Flow, Frame, Function, Reach, Scope, Stage};

/// How many blocks may be open at once. The graph is generative, so without a
/// cap nothing would ever stop offering another `if`.
const BLOCKS: usize = 6;

/// How many command substitutions may be open at once.
const SUBSTITUTIONS: usize = 2;

impl Context {
    pub fn block(&self) -> Option<&Block> {
        self.frames.last().map(|frame| &frame.block)
    }

    pub(super) fn frame_mut(&mut self, position: usize) -> &mut Frame {
        Arc::make_mut(&mut self.frames[position])
    }

    fn block_mut(&mut self) -> Option<&mut Block> {
        self.frames
            .last_mut()
            .map(|frame| &mut Arc::make_mut(frame).block)
    }

    fn is_in(&self, wanted: impl Fn(&Block) -> bool) -> bool {
        self.frames.iter().any(|frame| wanted(&frame.block))
    }

    pub fn can_open(&self) -> bool {
        self.frames.len() < BLOCKS
    }

    pub fn can_substitute(&self) -> bool {
        let is_open = |frame: &&Arc<Frame>| matches!(frame.block, Block::Substitution { .. });

        self.frames.iter().filter(is_open).count() < SUBSTITUTIONS
    }

    pub fn is_substituting(&self) -> bool {
        self.is_in(|block| matches!(block, Block::Substitution { .. }))
    }

    /// Whether the command being written has a here-document, which is not over
    /// before the command is.
    pub fn is_documenting(&self) -> bool {
        !self.command.delimiter.word.is_empty()
    }

    /// Whether a bracket or a line of its own could be taken for one of the
    /// arithmetic or the here-document around this.
    fn is_confined(&self) -> bool {
        self.is_in(|block| {
            matches!(
                block,
                Block::Substitution {
                    is_confined: true,
                    ..
                }
            )
        })
    }

    /// Whether a here-document may be written. In a command substitution
    /// nothing but its end may follow.
    pub fn can_document(&self) -> bool {
        let is_last = matches!(self.block(), Some(Block::Substitution { .. }));

        !self.is_confined() && !self.is_counting() && (is_last || !self.is_substituting())
    }

    /// Whether what is being written has to leave a number behind, which only
    /// the end of a single pipeline can.
    pub fn is_counting(&self) -> bool {
        matches!(
            self.block(),
            Some(Block::Substitution { wanted, .. }) if *wanted != Value::TEXT
        )
    }

    /// Whether the command substitution being written may end here.
    pub fn has_printed(&self) -> bool {
        match self.block() {
            Some(Block::Substitution { wanted, .. }) if *wanted != Value::TEXT => self
                .prints()
                .is_some_and(|printed| !printed.is_many && printed.value.is_at_least(*wanted)),
            _ => true,
        }
    }

    /// The numbers the brackets around this leave behind, if they end here.
    fn prints(&self) -> Option<Printed> {
        self.command.prints.filter(|_| self.list.is_alone)
    }

    /// Whether a `case` may, whose patterns end in a bracket nothing opens.
    pub fn can_open_case(&self) -> bool {
        !self.is_confined()
    }

    pub fn in_function(&self) -> bool {
        self.is_in(|block| matches!(block, Block::Function { .. }))
    }

    pub(super) fn in_loop(&self) -> bool {
        self.is_in(|block| matches!(block, Block::Loop { .. }))
    }

    /// Whether nothing around this point can keep it from running, or have it
    /// run twice.
    pub fn at_top(&self) -> bool {
        self.frames.is_empty() && self.list.is_plain()
    }

    /// The same, seen from inside the function being written.
    pub fn at_top_of_function(&self) -> bool {
        self.frames.len() == 1 && self.in_function() && self.list.is_plain()
    }

    /// Open `block`, whose text is a list of commands, and go on at `resume`
    /// once it closes.
    pub fn open(&mut self, block: Block, resume: Thunk) -> bool {
        let after_paren = matches!(block, Block::Subshell | Block::Substitution { .. });

        self.frames.push(Arc::new(Frame {
            block,
            resume,
            flow: self.flow.clone(),
            command: std::mem::take(&mut self.command),
            list: std::mem::take(&mut self.list),
            jump: self.jump.take(),
        }));

        self.begin_list(after_paren)
    }

    /// Enter something that may run more than once, or later.
    pub fn begin_scope(&mut self) -> bool {
        self.scopes.push(Arc::new(Scope::default()));

        true
    }

    /// Open an `if`, at its condition.
    pub fn open_if(&mut self, resume: Thunk) -> bool {
        let block = Block::If {
            branch: Branch::Condition,
            refused: None,
            joined: None,
        };

        self.open(block, resume)
    }

    /// Open a `while` or an `until`, at its condition.
    pub fn open_loop(&mut self, until: bool, resume: Thunk) -> bool {
        let block = Block::Loop {
            stage: Stage::Condition,
            until,
            after: None,
            variable: None,
        };

        self.open(block, resume) && self.begin_scope()
    }

    /// Open the body of a `for name in ...`, over the words just written.
    pub fn open_for(&mut self, resume: Thunk) -> bool {
        let name = self.command.take_target();
        let words = self.command.words.unwrap_or(Value::TEXT);

        // Where the loop is the only thing that can touch its variable, a later
        // one may use the name for something else. A function runs whenever it
        // is called, and has to say what it writes.
        let is_own = !self.in_function() || self.flow.locals.contains(&name);
        let fresh = self.flow.kind(&name).is_none() && is_own;

        let block = Block::Loop {
            stage: Stage::Body,
            until: false,
            after: self.flow.reach(),
            variable: fresh.then(|| name.clone()),
        };

        self.open(block, resume);
        self.begin_scope();
        self.command.targets.push(name);

        self.assign(Kind::Scalar(words)) && self.begin_list(false)
    }

    /// Remember what holds after the condition of a `for ((...))`. Its last
    /// part is written next but runs after the body, which may have changed
    /// whatever the condition said.
    pub fn begin_step(&mut self) -> bool {
        self.command.before = self.end_comparison();

        true
    }

    /// Open the body of a `for ((...))`, whose first part has always run.
    pub fn open_counting(&mut self, resume: Thunk) -> bool {
        let (inside, after) = std::mem::take(&mut self.command.before);

        let block = Block::Loop {
            stage: Stage::Body,
            until: false,
            after,
            variable: None,
        };

        self.flow.go_on_from(inside);
        self.open(block, resume)
    }

    pub fn open_case(&mut self, resume: Thunk) -> bool {
        let block = Block::Case {
            before: self.flow.reach(),
            joined: None,
            exhaustive: false,
        };

        self.open(block, resume)
    }

    pub fn open_function(&mut self, resume: Thunk) -> bool {
        let block = Block::Function {
            name: self.command.take_target(),
            returned: None,
        };

        self.open(block, resume);

        self.begin_scope();

        self.arity = 0;
        self.claims.clear();
        self.needs_directory = false;

        // Nobody knows what is in the variables by then.
        let scope = self.scopes.len();

        self.flow.review(|name, known| {
            known.value = Value::TEXT;
            known.copied = None;
            known.scope = scope;

            !name.starts_with(|first: char| first.is_ascii_digit())
        });
        self.flow.shifted = 0;

        // It runs where it is called, even if nothing gets to where it stands.
        self.flow.revive();
        self.begin_list(false)
    }

    /// `then`: the condition held.
    pub fn enter_then(&mut self) -> bool {
        let outcome = self.list.outcome().clone();

        let Some(Block::If {
            branch: branch @ Branch::Condition,
            refused,
            ..
        }) = self.block_mut()
        else {
            return false;
        };

        *branch = Branch::Then;
        *refused = outcome.failed;

        self.flow.go_on_from(outcome.succeeded);
        self.begin_list(false)
    }

    /// `elif` or `else`: every condition so far has failed.
    pub fn enter_alternative(&mut self, next: Branch) -> bool {
        let reach = self.flow.reach();

        let Some(Block::If {
            branch: branch @ Branch::Then,
            refused,
            joined,
        }) = self.block_mut()
        else {
            return false;
        };

        *branch = next;
        *joined = join(joined, &reach);

        let refused = refused.clone();

        self.flow.go_on_from(refused);
        self.begin_list(false)
    }

    /// `do`: the condition said to go round.
    pub fn enter_do(&mut self) -> bool {
        let outcome = self.list.outcome().clone();

        let Some(Block::Loop {
            stage: stage @ Stage::Condition,
            until,
            after,
            ..
        }) = self.block_mut()
        else {
            return false;
        };

        let (inside, outside) = match *until {
            true => (outcome.failed, outcome.succeeded),
            false => (outcome.succeeded, outcome.failed),
        };

        *stage = Stage::Body;
        *after = outside;

        self.flow.go_on_from(inside);
        self.begin_list(false)
    }

    /// A pattern of a `case`, up to its bracket.
    pub fn enter_pattern(&mut self, everything: bool) -> bool {
        let Some(Block::Case {
            before, exhaustive, ..
        }) = self.block_mut()
        else {
            return false;
        };

        let before = before.clone();

        *exhaustive |= everything;

        self.flow.go_on_from(before);
        self.begin_list(false)
    }

    /// `;;`: the end of what a pattern does.
    pub fn leave_pattern(&mut self) -> bool {
        let reach = self.flow.reach();

        let Some(Block::Case { joined, .. }) = self.block_mut() else {
            return false;
        };

        *joined = join(joined, &reach);

        true
    }

    /// Close the innermost block, and leave behind what it established.
    pub fn close(&mut self) -> bool {
        let prints = self.prints();

        let Some(frame) = self.frames.pop() else {
            return false;
        };

        let frame = Arc::unwrap_or_clone(frame);
        let depth = self.frames.len();
        let outside = self.jump.filter(|target| *target < depth);

        self.command = frame.command;
        self.list = frame.list;
        self.list.jumps |= outside.is_some();
        self.list.after_paren = false;
        self.jump = frame.jump.into_iter().chain(outside).min();
        self.resume = Some(frame.resume);

        let reach = self.flow.reach();

        match frame.block {
            Block::Group => {}
            Block::Subshell => self.flow = frame.flow,
            Block::Substitution { .. } => {
                self.flow = frame.flow;
                self.printed = prints;
            }
            Block::If {
                branch,
                refused,
                joined,
            } => {
                let joined = join(&joined, &reach);

                self.flow.go_on_from(match branch {
                    Branch::Else => joined,
                    _ => join(&joined, &refused),
                });
            }
            Block::Loop {
                after, variable, ..
            } => {
                self.flow.go_on_from(after);
                self.anchored &= self.in_loop();
                self.leave_loop();

                if let Some(name) = variable {
                    self.flow.forget(&name);

                    for scope in &mut self.scopes {
                        Arc::make_mut(scope).forget(&name);
                    }
                }
            }
            Block::Case {
                before,
                joined,
                exhaustive,
            } => {
                self.flow.go_on_from(match exhaustive {
                    true => joined,
                    false => join(&joined, &before),
                });
            }
            Block::Function { name, returned } => {
                self.define(name, join(&returned, &reach), frame.flow);
            }
        }

        true
    }

    /// What was known before a loop is only still known after it as far as
    /// nothing in it says otherwise.
    fn leave_loop(&mut self) {
        let Some(scope) = self.scopes.pop() else {
            return;
        };

        let depth = self.scopes.len();

        self.flow.review(|name, known| {
            if known.scope > depth {
                known.scope = depth;
            } else if let Some(written) = scope.writes.get(name) {
                known.value = known.value.or(*written);
                known.copied = None;
            }

            true
        });
    }

    /// The end of a function: nothing has run yet, but what it is and what it
    /// will do is known.
    fn define(&mut self, name: String, effect: Reach, before: Flow) {
        let mut inside = std::mem::replace(&mut self.flow, before);
        let scope = self.scopes.pop().unwrap_or_default();

        // A local is gone with its function, and its name is free again.
        for local in inside.locals.clone().iter() {
            inside.forget(local);
        }

        let function = Function {
            arity: std::mem::take(&mut self.arity),
            needs: std::mem::take(&mut self.claims),
            changes: scope
                .writes
                .iter()
                .filter(|(name, _)| !inside.locals.contains(*name))
                .map(|(name, value)| (name.clone(), *value))
                .collect(),
            effect: effect.map(|facts| {
                let mut facts = Arc::unwrap_or_clone(facts);
                facts.retain(|name, _| {
                    let is_argument = name.starts_with(|first: char| first.is_ascii_digit());

                    !is_argument && !inside.locals.contains(name)
                });

                Arc::new(facts)
            }),
            moves: inside.moved && !self.flow.moved,
            needs_directory: std::mem::take(&mut self.needs_directory),
        };

        // What the function gives its globals they may hold whenever it is
        // called, so what they are is settled for the whole script.
        self.flow.kinds = inside.kinds;
        self.flow.constants = inside.constants;

        Arc::make_mut(&mut self.flow.functions).insert(name, function);
    }

    /// Where the grammar goes on after the block that closed last.
    pub fn resumed(&self) -> Thunk {
        self.resume.clone().expect("no block has closed")
    }
}
