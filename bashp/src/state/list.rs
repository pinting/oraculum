//! How a list of commands changes what is declared.
//!
//! ```text
//! <list>     := <pipeline> [(&& | ||) <pipeline>]*
//! <pipeline> := <command> [| <command>]*
//! ```
//!
//! Of a list only the first pipeline is sure to run. A chain of nothing but
//! `&&` establishes the rest too, but only for text that is reached when the
//! chain succeeded: the next link, or the body of an `if` it is the condition
//! of. The commands of a pipeline each run in a process of their own, and so
//! does anything sent to the background, so neither establishes anything.

use super::flow::{meet, Flow, Names};

#[derive(Clone, Debug, Default)]
pub struct List {
    /// Before the list.
    start: Flow,
    /// Before the pipeline being written.
    stage: Flow,
    /// What the first pipeline established.
    first: Option<Names>,
    /// What holds if the list succeeded, once it is written.
    success: Names,
    /// Whether an `||` has been written.
    mixed: bool,
    /// Whether the pipeline has more than one command.
    piped: bool,
    /// Whether the pipeline may leave through a `break`, `continue` or
    /// `return`, which it could not do from a process of its own.
    pub jumps: bool,
    /// Whether nothing has been written since an opening `(`. A second one
    /// there would read as arithmetic.
    pub after_paren: bool,
}

impl List {
    pub fn begin(flow: &Flow, after_paren: bool) -> Self {
        Self {
            start: flow.clone(),
            stage: flow.clone(),
            after_paren,
            ..Self::default()
        }
    }

    pub fn is_piped(&self) -> bool {
        self.piped
    }

    /// Whether a declaration written here would still be the script's own.
    pub fn is_plain(&self) -> bool {
        !self.piped && self.first.is_none()
    }

    /// `|`: what the command before it did stays in its own process.
    pub fn pipe(&mut self, flow: &mut Flow) {
        *flow = self.stage.clone();
        self.piped = true;
        self.after_paren = false;
    }

    /// `&&` or `||`: what the next pipeline may count on.
    pub fn connect(&mut self, flow: &mut Flow, and: bool) {
        self.settle(flow);
        self.mixed |= !and;

        if self.mixed {
            self.fall_back(flow);
        }

        self.stage = flow.clone();
        self.piped = false;
        self.jumps = false;
        self.after_paren = false;
    }

    /// The end of the list.
    pub fn end(&mut self, flow: &mut Flow) {
        self.settle(flow);
        self.success = flow.live.clone();
        self.fall_back(flow);

        if self.mixed {
            self.success = flow.live.clone();
        }
    }

    /// `&`: the whole list ran elsewhere.
    pub fn background(&mut self, flow: &mut Flow) {
        *flow = self.start.clone();
        self.success = flow.live.clone();
    }

    /// What was declared before the pipeline being written.
    pub fn before_command(&self) -> Names {
        self.stage.live.clone()
    }

    /// What the body of an `if` or a `while` over this list may count on.
    pub fn success(&self) -> Names {
        self.success.clone()
    }

    fn settle(&mut self, flow: &mut Flow) {
        if self.piped {
            *flow = self.stage.clone();
        }

        if self.first.is_none() {
            self.first = Some(flow.live.clone());
        }
    }

    fn fall_back(&self, flow: &mut Flow) {
        if let Some(first) = &self.first {
            flow.live = meet(first, &flow.live);
        }
    }
}
