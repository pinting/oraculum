//! Frame: where a query stands in its statement.
//!
//! A query is written the same way wherever it stands, but what it has to produce
//! depends on where that is:
//!
//! * the **main** query produces whatever it likes;
//! * the body of a **definition** exports a table, so every column it produces
//!   needs a name, and no two the same one - unless the definition's column list
//!   names them instead;
//! * a later **member** of a compound has to produce the shape of the first, and
//!   needs no names at all, since the first member's are the compound's;
//! * a **recursive** member - a member of a `WITH RECURSIVE` definition after a
//!   `UNION` - may read the definition it belongs to, and has to stay a simple
//!   select to do so;
//! * a **subquery** produces what its purpose needs (`purpose.rs`), and its
//!   conditions may read the columns of the queries around it.
//!
//! A frame says which of these a query is, and the virtual table reads off it
//! the rules its parts apply.

use std::sync::Arc;

use rustc_hash::FxHashSet;

use crate::model::Field;
use crate::query::compound::{Compound, SetOperator};
use crate::query::contract::Contract;
use crate::query::operand::Operand;
use crate::query::purpose::{Purpose, NESTING};
use crate::query::shape::Shape;
use crate::query::virtual_table::VirtualTable;

/// Describes where a query stands in its statement and what constraints that implies.
#[derive(Clone, Default, Debug)]
pub struct Frame {
    pub name: Option<String>,
    pub columns: Vec<String>,
    pub compound: Option<Compound>,
    pub recursive: bool,
    pub purpose: Option<Purpose>,
    pub depth: usize,
    pub correlated: Vec<Operand>,
}

impl Frame {
    /// Whether this is a named definition body.
    pub fn is_derived(&self) -> bool {
        self.name.is_some()
    }

    /// Whether the query's result is a table: a definition's, or a derived one's.
    pub fn exports(&self) -> bool {
        self.is_derived() || matches!(self.purpose, Some(Purpose::Derivation(_)))
    }

    /// Whether every column the query produces needs a name of its own.
    pub fn named(&self) -> bool {
        self.exports() && self.columns.is_empty() && self.compound.is_none()
    }

    /// Fixed shape this frame imposes on its projection, if any.
    pub fn shape(&self) -> Option<Shape> {
        if let Some(ref comp) = self.compound {
            let fields: Vec<Field> = comp.result().iter().map(|o| o.field.clone()).collect();
            Some(Shape::of(&fields))
        } else if !self.columns.is_empty() {
            Some(Shape::arity(self.columns.len()))
        } else if let Some(ref purpose) = self.purpose {
            match purpose {
                Purpose::Scalar(s) => Some(Shape::new(vec![Some(s.kinds.clone())])),
                Purpose::Membership(m) => Some(Shape::new(vec![Some(m.kinds.clone())])),
                _ => None,
            }
        } else {
            None
        }
    }

    /// What the query's projection owes this frame; see [`Contract`].
    pub fn contract(&self, provisional: Option<&str>) -> Contract {
        let once: FxHashSet<String> = if self.recursive {
            if let Some(prov) = provisional {
                let mut set = FxHashSet::default();
                set.insert(prov.to_string());
                set
            } else {
                FxHashSet::default()
            }
        } else {
            FxHashSet::default()
        };

        let (required, forbidden) = match &self.purpose {
            Some(Purpose::Derivation(d)) if self.compound.is_none() => {
                (d.required.clone(), d.forbidden.clone())
            }
            _ => (Vec::new(), FxHashSet::default()),
        };

        let single_row = matches!(self.purpose, Some(Purpose::Scalar(_)));

        Contract {
            named: self.named(),
            shape: self.shape(),
            simple: self.recursive,
            once,
            single_row,
            required,
            forbidden,
            derivable: self.depth < NESTING,
        }
    }

    /// What the exported columns are called, where the frame decides it.
    pub fn names(&self) -> Vec<String> {
        if !self.columns.is_empty() {
            self.columns.clone()
        } else if let Some(ref comp) = self.compound {
            comp.result()
                .into_iter()
                .map(|out| out.name.unwrap_or_default())
                .collect()
        } else {
            Vec::new()
        }
    }

    /// The frame of the member `operator` opens after the closed `member`.
    pub fn after(&self, member: Arc<VirtualTable>, operator: SetOperator, recursive: bool) -> Self {
        let compound = match &self.compound {
            None => Compound::starting(member, operator),
            Some(c) => c.joined(member, operator),
        };

        Self {
            name: self.name.clone(),
            columns: self.columns.clone(),
            compound: Some(compound),
            recursive: recursive && self.is_derived() && operator.is_union(),
            purpose: self.purpose.clone(),
            depth: self.depth,
            correlated: self.correlated.clone(),
        }
    }
}
