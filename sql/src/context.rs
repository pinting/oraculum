//! Generation state shared by the nodes of the syntax graph.
//!
//! A context is what a node of the graph carries: the statement as far as it has
//! been written. That is
//!
//! * the **stack** of virtual tables closed so far, as a `Catalog` - the `WITH`
//!   definitions, each one readable by everything after it;
//! * the **declaration** being written, between a definition's name and the
//!   `SELECT` of its body - its name and its column list;
//! * the **query** being written, a `VirtualTable` over that stack, or nothing
//!   between two definitions. A compound query is written one member at a time,
//!   so this is the member being written, which holds the ones before it;
//! * the statement machine of `state::statement`, which says which of those is
//!   open, and whether the statement is `WITH RECURSIVE`;
//! * the **calls**, the queries suspended while a subquery inside them is
//!   written, innermost last. Each remembers where the grammar resumes once the
//!   subquery closes and what its query does with the result, so one subquery
//!   grammar serves every place a subquery may stand, the way a return address
//!   lets one function serve every caller;
//! * the **capture**, the text of the last token a selector set aside for the one
//!   that commits it - the first bound of a `BETWEEN`, the values of an `IN`, a
//!   literal the projection is about to wrap in an expression - and likewise the
//!   subquery that has just closed. Nothing reads either but the selector they
//!   were set aside for.

use rustc_hash::FxHashSet;
use std::fmt;
use std::sync::Arc;

use crate::graph::Thunk;
use crate::model::Schema;
use crate::query::{Catalog, Exclusion, Frame, Purpose, SetOperator, VirtualTable, NESTING};
use crate::state::{statement_machine, Machine, Phase};

/// A definition as far as it has been declared: `<name> [( <column>, ... )]`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Declaration {
    pub name: String,
    pub columns: Vec<String>,
}

/// Callback executed when a subquery completes to commit its result to outer context.
pub type Commit = Arc<dyn Fn(&mut Context, &VirtualTable) -> bool + Send + Sync>;

/// A query suspended while a subquery inside it is written.
#[derive(Clone)]
pub struct Call {
    pub outer: VirtualTable,
    /// Where the grammar goes on once the subquery has closed.
    pub resume: Thunk,
    pub commit: Option<Commit>,
}

/// Generation context holding overall statement lifecycle, catalog stack, active query, and call stack.
#[derive(Clone)]
pub struct Context {
    pub phase: Machine<Phase>,
    pub recursive: bool,
    pub catalog: Catalog,
    pub declaration: Option<Declaration>,
    pub query: Option<VirtualTable>,
    pub calls: Vec<Call>,
    pub capture: String,
    pub finished: Option<VirtualTable>,
    pub resume: Option<Thunk>,
    pub serial: usize,
}

impl Context {
    /// Create a new generation context for `schema`.
    pub fn new(schema: Arc<Schema>) -> Self {
        Self {
            phase: statement_machine(),
            recursive: false,
            catalog: Catalog::from_schema(schema),
            declaration: None,
            query: None,
            calls: Vec::new(),
            capture: String::new(),
            finished: None,
            resume: None,
            serial: 0,
        }
    }

    /// The query being written; there is one wherever the grammar asks.
    pub fn query(&self) -> &VirtualTable {
        self.query.as_ref().expect("no query is open")
    }

    /// Mutable reference to query being written.
    pub fn query_mut(&mut self) -> &mut VirtualTable {
        self.query.as_mut().expect("no query is open")
    }

    /// Advance statement phase machine.
    pub fn enter(&mut self, phase: Phase) -> bool {
        let advanced = match self.phase.advance(phase) {
            Some(a) => a,
            None => return false,
        };
        if advanced == self.phase {
            return false;
        }
        self.phase = advanced;
        true
    }

    /// Currently captured token text.
    pub fn captured(&self) -> &str {
        &self.capture
    }

    /// Set `text` aside for the selector that commits it.
    pub fn capture(&mut self, text: &str) -> bool {
        self.capture = text.to_string();
        true
    }

    /// Add `text` to what is set aside.
    pub fn append(&mut self, text: &str, separator: &str) -> bool {
        if self.capture.is_empty() {
            self.capture = text.to_string();
        } else {
            self.capture.push_str(separator);
            self.capture.push_str(text);
        }
        true
    }

    /// Make every definition of the statement one that may read itself.
    pub fn use_recursive(&mut self) -> bool {
        if !self.phase.is_at(Phase::Preamble) || self.catalog.top.is_some() {
            return false;
        }
        self.recursive = true;
        true
    }

    /// What a definition's name may not spell: anything the stack defines.
    pub fn get_reserved_names(&self) -> &Exclusion {
        &self.catalog.reserved
    }

    /// What a name in a definition's column list may not spell.
    pub fn get_column_reserved_names(&self) -> Exclusion {
        assert!(self.declaration.is_some());
        let decl = self.declaration.as_ref().unwrap();
        let mut incl = FxHashSet::default();
        incl.insert(decl.name.clone());
        for col in &decl.columns {
            incl.insert(col.clone());
        }
        self.catalog.reserved.including(incl)
    }

    /// Declare the definition `<name>`, whose body comes once it is declared.
    pub fn begin_definition(&mut self, name: &str) -> bool {
        if !self.catalog.reserved.allows(name) || !self.enter(Phase::Declaration) {
            return false;
        }
        self.declaration = Some(Declaration {
            name: name.to_string(),
            columns: Vec::new(),
        });
        true
    }

    /// Add `column` to the column list of the definition being declared.
    pub fn name_column(&mut self, column: &str) -> bool {
        if self.declaration.is_none() || !self.phase.is_at(Phase::Declaration) {
            return false;
        }
        if !self.get_column_reserved_names().allows(column) {
            return false;
        }
        self.declaration
            .as_mut()
            .unwrap()
            .columns
            .push(column.to_string());
        true
    }

    /// Open the body of the definition just declared.
    pub fn open_definition(&mut self) -> bool {
        if self.declaration.is_none() || !self.enter(Phase::Definition) {
            return false;
        }
        let decl = self.declaration.take().unwrap();
        let frame = Frame {
            name: Some(decl.name),
            columns: decl.columns,
            ..Default::default()
        };
        self.query = Some(VirtualTable::new(self.catalog.clone(), frame, None));
        true
    }

    /// Close the open definition and push it onto the stack.
    pub fn end_definition(&mut self) -> bool {
        if self.query.is_none() || !self.calls.is_empty() || !self.phase.is_at(Phase::Definition) {
            return false;
        }
        if !self.query.as_mut().unwrap().close() || !self.enter(Phase::Preamble) {
            return false;
        }
        let query = self.query.take().unwrap();
        self.catalog = self.catalog.push(Arc::new(query));
        true
    }

    /// End the member being written with `operator`, and open the next one.
    pub fn combine(&mut self, operator: SetOperator) -> bool {
        let q = match self.query.take() {
            Some(q) => q,
            None => return false,
        };
        let member = VirtualTable::combine(Arc::new(q), operator, self.recursive);
        match member {
            Some(m) => {
                self.query = Some(m);
                true
            }
            None => false,
        }
    }

    /// Whether a subquery may be opened inside the query being written.
    pub fn can_open_subquery(&self) -> bool {
        self.query.as_ref().is_some_and(|q| q.frame.depth < NESTING)
    }

    /// Suspend the query being written and open a subquery inside it for `purpose`.
    pub fn begin_subquery(
        &mut self,
        mut purpose: Purpose,
        resume: Thunk,
        commit: Option<Commit>,
    ) -> bool {
        if !self.can_open_subquery() {
            return false;
        }
        let outer = self.query().clone();
        let correlated = match &purpose {
            Purpose::Derivation(d) => {
                purpose = Purpose::Derivation(outer.derivation(d.alias.as_deref()));
                Vec::new()
            }
            _ => outer.exposes(),
        };

        let frame = Frame {
            purpose: Some(purpose),
            depth: outer.frame.depth + 1,
            correlated,
            ..Default::default()
        };
        let reserved = outer.selection.enclosing_reserved();
        self.calls.push(Call {
            outer: outer.clone(),
            resume,
            commit,
        });
        self.query = Some(VirtualTable::new(
            (*outer.catalog.base()).clone(),
            frame,
            Some(reserved),
        ));
        self.serial += 1;
        true
    }

    /// Close the subquery being written and resume the query it was written in.
    pub fn end_subquery(&mut self) -> bool {
        if self.query.is_none() || self.calls.is_empty() {
            return false;
        }
        if !self.query.as_mut().unwrap().close() {
            return false;
        }
        let call = self.calls.pop().unwrap();
        self.finished = self.query.take();
        self.resume = Some(call.resume);
        self.query = Some(call.outer);
        let finished = self.finished.as_ref().unwrap().clone();
        if let Some(ref commit) = call.commit {
            commit(self, &finished)
        } else {
            true
        }
    }

    /// The subquery that closed last.
    pub fn finished(&self) -> &VirtualTable {
        self.finished.as_ref().expect("no subquery has closed")
    }

    /// Where the grammar goes on after the subquery that closed last.
    pub fn resumed(&self) -> Thunk {
        self.resume.clone().expect("no subquery has closed")
    }

    /// How many subqueries the statement has opened.
    pub fn serial(&self) -> usize {
        self.serial
    }

    /// Open the main query, over every definition closed so far.
    pub fn begin_main(&mut self) -> bool {
        if !self.enter(Phase::Main) {
            return false;
        }
        self.query = Some(VirtualTable::new(
            self.catalog.clone(),
            Frame::default(),
            None,
        ));
        true
    }
}

impl fmt::Display for Declaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)?;

        if !self.columns.is_empty() {
            write!(f, " ({})", self.columns.join(", "))?;
        }

        Ok(())
    }
}

/// A `SELECT` changes nothing, so there is never anything to warn of.
impl common::Context for Context {}

/// The block `common::trace` prints after every selector.
impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Statement        = {}", self.phase)?;

        if self.recursive {
            write!(f, " (recursive)")?;
        }

        if !self.calls.is_empty() {
            write!(f, ", {} subquery deep", self.calls.len())?;
        }

        write!(f, "\nStack            = {}", self.catalog)?;

        if let Some(declaration) = &self.declaration {
            write!(f, "\nDeclaring        = {declaration}")?;
        }

        if let Some(query) = &self.query {
            write!(f, "\n{query}")?;
        }

        Ok(())
    }
}
