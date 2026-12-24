//! How a list of commands changes what is declared.
//!
//! ```text
//! <list>     := <pipeline> [(&& | ||) <pipeline>]*
//! <pipeline> := [!] <command> [| <command>]*
//! ```
//!
//! What holds after a command may depend on how it went: a file that cannot be
//! opened keeps it from running at all, and `true` never fails. Both ways out
//! are followed, because `&&` goes on from one and `||` from the other, and the
//! branches of an `if` do the same.
//!
//! The commands of a pipeline each run in a process of their own, and so does
//! anything sent to the background, so neither establishes anything.

use super::flow::{join, Flow, Reach};

/// What holds if something succeeded, and if it failed.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub succeeded: Reach,
    pub failed: Reach,
}

impl Outcome {
    /// Of something that leaves the same behind either way.
    fn either(reach: Reach) -> Self {
        Self {
            succeeded: reach.clone(),
            failed: reach,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connector {
    And,
    Or,
}

#[derive(Clone, Debug, Default)]
pub struct List {
    /// Before the list.
    start: Flow,
    /// Before the pipeline being written.
    stage: Flow,
    /// After the pipelines before it, and how it is connected to them.
    before: Option<(Outcome, Connector)>,
    /// After the command being written, where it matters how it went.
    command: Option<Outcome>,
    /// After the list, once it is written.
    outcome: Outcome,
    /// Whether the pipeline has an `!` in front.
    negated: bool,
    /// Whether the pipeline has more than one command.
    piped: bool,
    /// Whether the pipeline may leave through a `break`, `continue` or
    /// `return`, which it could not do from a process of its own.
    pub jumps: bool,
    /// Whether nothing has been written since an opening `(`. A second one
    /// there would read as arithmetic.
    pub after_paren: bool,
    /// Whether it is the first pipeline of the brackets it is in, and all there
    /// is in them so far.
    pub is_alone: bool,
}

impl List {
    pub fn begin(flow: &Flow, after_paren: bool) -> Self {
        Self {
            start: flow.clone(),
            stage: flow.clone(),
            after_paren,
            is_alone: after_paren,
            ..Self::default()
        }
    }

    pub fn is_piped(&self) -> bool {
        self.piped
    }

    /// Whether what is written here runs in any case, and in this process.
    pub fn is_plain(&self) -> bool {
        !self.piped && self.before.is_none()
    }

    /// `!`
    pub fn negate(&mut self) {
        self.negated = true;
        self.after_paren = false;
    }

    /// The command being written always succeeds, or never does.
    pub fn decide(&mut self, flow: &Flow, succeeds: bool) {
        self.command = Some(match succeeds {
            true => Outcome {
                succeeded: flow.reach(),
                failed: None,
            },
            false => Outcome {
                succeeded: None,
                failed: flow.reach(),
            },
        });
    }

    /// The command being written says something by how it ends.
    pub fn tell(&mut self, succeeded: Reach, failed: Reach) {
        self.command = Some(Outcome { succeeded, failed });
    }

    /// The start of a redirection. Bash opens the file before it runs the
    /// command, so what that establishes is not there yet.
    pub fn begin_redirection(&mut self, flow: &mut Flow) {
        self.command
            .get_or_insert_with(|| Outcome::either(flow.reach()));

        flow.go_on_from(self.stage.reach());
    }

    /// The end of one. If the file could not be opened the command has failed
    /// without having run.
    pub fn end_redirection(&mut self, flow: &mut Flow, is_sure: bool) {
        let Some(command) = &mut self.command else {
            return;
        };

        if !is_sure {
            command.failed = join(&command.failed, &self.stage.reach());
        }

        flow.go_on_from(join(&command.succeeded, &command.failed));
    }

    /// `|`: what the command before it did stays in its own process.
    pub fn pipe(&mut self, flow: &mut Flow) {
        *flow = self.stage.clone();
        self.piped = true;
        self.command = None;
        self.after_paren = false;
    }

    /// `&&` or `||`: what the next pipeline may count on.
    pub fn connect(&mut self, flow: &mut Flow, connector: Connector) {
        let outcome = self.settle(flow);

        flow.go_on_from(match connector {
            Connector::And => outcome.succeeded.clone(),
            Connector::Or => outcome.failed.clone(),
        });

        self.is_alone = false;
        self.before = Some((outcome, connector));
        self.stage = flow.clone();
        self.negated = false;
        self.piped = false;
        self.jumps = false;
        self.after_paren = false;
    }

    /// The end of the list.
    pub fn end(&mut self, flow: &mut Flow) {
        self.outcome = self.settle(flow);

        flow.go_on_from(join(&self.outcome.succeeded, &self.outcome.failed));
    }

    /// `&`: the whole list ran elsewhere.
    pub fn background(&mut self, flow: &mut Flow) {
        self.is_alone = false;
        *flow = self.start.clone();
        flow.set(super::flow::BACKGROUND);

        self.outcome = Outcome::either(flow.reach());
    }

    /// What the text after the list may count on, once it has ended.
    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    /// The end of a pipeline, and of all there are so far.
    fn settle(&mut self, flow: &mut Flow) -> Outcome {
        if self.piped {
            *flow = self.stage.clone();
            self.command = None;
        }

        let command = self.command.take();
        let mut last = command.unwrap_or_else(|| Outcome::either(flow.reach()));

        if self.negated {
            std::mem::swap(&mut last.succeeded, &mut last.failed);
        }

        match self.before.take() {
            None => last,
            Some((before, Connector::And)) => Outcome {
                failed: join(&before.failed, &last.failed),
                ..last
            },
            Some((before, Connector::Or)) => Outcome {
                succeeded: join(&before.succeeded, &last.succeeded),
                ..last
            },
        }
    }
}
