//! The virtual table: the data structure of one SELECT, as it is written.
//!
//! Everything a query commits to lives here and nowhere else - the items it
//! projects, the tables those items demand, the FROM nodes that supply them, the
//! relation those nodes produce, the values it groups on, the conditions it
//! writes and the order it presents its result in. It is held in one part per
//! stretch of the lifecycle:
//!
//! ```text
//! Selection      PROJECTION  the items, and what they demand     (selection.rs)
//! Sources        SOURCE      the FROM clause being placed        (sources.rs)
//! Refinement     the body    WHERE, GROUP BY, HAVING             (refinement.rs)
//! Presentation   after it    ORDER BY, LIMIT                     (presentation.rs)
//! ```
//!
//! and this struct is what binds them to the clause machine of `state::clause`:
//!
//! * which operation a clause allows is checked at each mutation;
//! * what a transition builds is handled in `on_enter` and `on_exit`;
//! * which transitions the query may take is `can_enter`, which asks the rules
//!   that span parts (`lifecycle.rs`) - the projection complete before FROM, the
//!   body complete before anything after it.

use rustc_hash::FxHashSet;
use std::fmt;
use std::sync::Arc;

use crate::model::{reference_name, Kinds, Schema, Table, TypeClass};
use crate::query::catalog::Catalog;
use crate::query::compound::SetOperator;
use crate::query::derivation::{merge, result, table, Output};
use crate::query::expression::{Column, Expr};
use crate::query::frame::Frame;
use crate::query::lifecycle::may_enter;
use crate::query::names::Exclusion;
use crate::query::operand::Operand;
use crate::query::presentation::{can_sort, Presentation};
use crate::query::purpose::Derivation;
use crate::query::refinement::Refinement;
use crate::query::relation::Relation;
use crate::query::selection::Selection;
use crate::query::sources::Sources;
use crate::resolution::{JoinType, Neighbor};
use crate::state::{clause_machine, Clause, Machine, BODY, PRESENTATION};

/// The virtual table representing a single SELECT query being assembled.
#[derive(Clone, Debug)]
pub struct VirtualTable {
    pub catalog: Catalog,
    pub frame: Frame,
    pub base: Exclusion,
    pub clause: Machine<Clause>,
    pub selection: Selection,
    pub sources: Option<Sources>,
    pub refinement: Option<Refinement>,
    pub presentation: Option<Presentation>,
    pub result: Option<Vec<Output>>,
}

impl VirtualTable {
    /// Create a new virtual table over `catalog` with `frame` and optional name exclusion set.
    pub fn new(catalog: Catalog, frame: Frame, reserved: Option<Exclusion>) -> Self {
        let mut base = reserved.unwrap_or_else(|| catalog.reserved.clone());
        if let Some(ref name) = frame.name {
            let mut incl = FxHashSet::default();
            incl.insert(name.clone());
            base = base.including(incl);
        }

        let contract = frame.contract(catalog.provisional_name());
        let selection = Selection::new(catalog.schema.clone(), base.clone(), contract);

        Self {
            catalog,
            frame,
            base,
            clause: clause_machine(),
            selection,
            sources: None,
            refinement: None,
            presentation: None,
            result: None,
        }
    }

    /// Name of the definition, or `None` if this is the main query.
    pub fn name(&self) -> Option<&str> {
        self.frame.name.as_deref()
    }

    /// Virtual table stacked immediately below this one, if any.
    pub fn below(&self) -> Option<Arc<VirtualTable>> {
        self.catalog.top.clone()
    }

    /// Whether the query lifecycle has reached [`Clause::Closed`].
    pub fn is_closed(&self) -> bool {
        self.clause.is_at(Clause::Closed)
    }

    /// Result columns produced by this member query alone.
    pub fn own_result(&self) -> Vec<Output> {
        self.result
            .clone()
            .expect("a query has no result before its body is complete")
    }

    /// Result columns produced by the compound (or own result if not compound).
    pub fn result(&self) -> Vec<Output> {
        if self.frame.compound.is_none() {
            return self.own_result();
        }

        let mut results: Vec<Vec<Output>> = self
            .frame
            .compound
            .as_ref()
            .unwrap()
            .members
            .iter()
            .map(|m| m.own_result())
            .collect();
        results.push(self.own_result());
        merge(&results)
    }

    /// Export this closed query as a schema [`Table`].
    pub fn export(&self) -> Table {
        assert!(
            self.is_closed() && self.frame.exports(),
            "only a closed definition or derived table exports one"
        );
        table(&self.result(), &self.frame.names())
    }

    /// Active schema for this query.
    pub fn schema(&self) -> &Arc<Schema> {
        &self.catalog.schema
    }

    fn advance(&mut self, target: Clause) -> bool {
        if !self.can_enter(target) {
            return false;
        }

        let advanced = match self.clause.advance(target) {
            Some(a) => a,
            None => return false,
        };

        if advanced != self.clause {
            let leaving = self.clause.state;
            self.clause = advanced;
            self.on_exit(leaving);
            self.on_enter(target);
        }

        true
    }

    fn on_enter(&mut self, clause: Clause) {
        if clause == Clause::Source {
            self.sources = Some(self.open_sources());
        }

        if PRESENTATION.contains(&clause) && self.result.is_none() {
            let rel = self.refinement.as_ref().unwrap().relation.clone();
            self.result = Some(result(&self.selection.projection, &rel));
        }

        if (clause == Clause::Ordering || clause == Clause::Limiting) && self.presentation.is_none()
        {
            self.presentation = Some(self.present());
        }
    }

    fn on_exit(&mut self, clause: Clause) {
        if clause == Clause::Source {
            self.refinement = Some(Refinement::new(self.relation()));
        }
    }

    /// Build the closed relation from placed FROM sources.
    pub fn relation(&self) -> Relation {
        let sources = self.sources.as_ref().expect("no FROM clause");
        Relation::new(
            self.schema(),
            sources.nodes(),
            &sources.nullable(),
            sources.derived(),
        )
    }

    fn open_sources(&self) -> Sources {
        let join_types = if self.frame.recursive {
            Some(vec![JoinType::Inner])
        } else {
            None
        };
        Sources::new(self.schema(), &self.selection, join_types)
    }

    fn present(&self) -> Presentation {
        if self.frame.compound.is_some() {
            Presentation::of_compound(&self.result())
        } else {
            Presentation::of_query(
                &self.selection.projection,
                &self.own_result(),
                self.refinement.as_ref().unwrap(),
            )
        }
    }

    /// Whether the query may transition to `clause`.
    pub fn can_enter(&self, clause: Clause) -> bool {
        may_enter(
            clause,
            &self.clause,
            &self.frame,
            &self.selection,
            self.sources.as_ref(),
            self.refinement.as_ref(),
        )
    }

    /// Whether the query can enter ORDER BY.
    pub fn can_order(&self) -> bool {
        if !self.can_enter(Clause::Ordering) {
            return false;
        }

        let projection = &self.selection.projection;
        if let Some(ref comp) = self.frame.compound {
            return can_sort(projection, Some(&comp.result()));
        }

        if !projection.distinct {
            return true;
        }

        let refinement = match &self.refinement {
            Some(r) => r.clone(),
            None => Refinement::new(self.relation()),
        };

        let preview = Presentation::of_query(
            projection,
            &result(projection, &refinement.relation),
            &refinement,
        );

        !preview.candidates(None).is_empty()
    }

    /// Advance into SOURCE clause (`FROM`).
    pub fn enter_source(&mut self) -> bool {
        self.advance(Clause::Source)
    }

    /// Advance into FILTER clause (`WHERE`).
    pub fn enter_filter(&mut self) -> bool {
        self.advance(Clause::Filter)
    }

    /// Advance into GROUPING clause (`GROUP BY`).
    pub fn enter_grouping(&mut self) -> bool {
        self.advance(Clause::Grouping)
    }

    /// Advance into HAVING clause (`HAVING`).
    pub fn enter_having(&mut self) -> bool {
        self.advance(Clause::Having)
    }

    /// Advance into ORDERING clause (`ORDER BY`).
    pub fn enter_ordering(&mut self) -> bool {
        self.advance(Clause::Ordering)
    }

    /// Advance into LIMITING clause (`LIMIT`).
    pub fn enter_limiting(&mut self) -> bool {
        self.advance(Clause::Limiting)
    }

    /// Close query.
    pub fn close(&mut self) -> bool {
        self.advance(Clause::Closed)
    }

    /// Whether query can be closed.
    pub fn can_close(&self) -> bool {
        !self.is_closed() && self.can_enter(Clause::Closed)
    }

    /// Whether query can be combined with a set operator.
    pub fn can_combine(&self) -> bool {
        if !BODY.contains(&self.clause.state) || !self.can_close() {
            return false;
        }
        if self.selection.contract.single_row {
            return false;
        }
        if let Some(prov) = self.catalog.provisional_name() {
            if self.frame.recursive && self.sources.as_ref().is_some_and(|s| s.places(prov)) {
                return false;
            }
        }
        true
    }

    /// Combine this member into a compound query joined by `operator`.
    pub fn combine(
        self_arc: Arc<Self>,
        operator: SetOperator,
        recursive: bool,
    ) -> Option<VirtualTable> {
        let mut clone = (*self_arc).clone();
        if !clone.can_combine() || !clone.close() {
            return None;
        }

        let closed_arc = Arc::new(clone);
        let frame = self_arc.frame.after(closed_arc, operator, recursive);
        let mut catalog = (*self_arc.catalog.base()).clone();

        if frame.recursive {
            assert!(frame.name.is_some() && frame.compound.is_some());
            let name = frame.name.as_ref().unwrap();
            let table = table(&frame.compound.as_ref().unwrap().result(), &frame.names());
            catalog = catalog.reading(name, table);
        }

        Some(VirtualTable::new(
            catalog,
            frame,
            Some(self_arc.base.clone()),
        ))
    }

    /// Operands exposed for correlation by inner subqueries.
    pub fn exposes(&self) -> Vec<Operand> {
        let own: Vec<Operand> = if self.clause.is_at(Clause::Filter) {
            self.refinement.as_ref().unwrap().operands(None)
        } else if self.clause.is_at(Clause::Having) {
            self.refinement
                .as_ref()
                .unwrap()
                .grouped(None)
                .into_iter()
                .filter(|op| op.is_column())
                .collect()
        } else {
            return Vec::new();
        };

        let mut res: Vec<Operand> = own.into_iter().filter(|op| op.text.contains('.')).collect();
        res.extend(self.correlated(None));
        res
    }

    /// Correlated operands available from enclosing query scopes.
    pub fn correlated(&self, kind: Option<TypeClass>) -> Vec<Operand> {
        let mut shadowed = FxHashSet::default();
        if let Some(ref r) = self.refinement {
            for node in r.relation.get_nodes() {
                shadowed.insert(reference_name(node));
            }
        }

        self.frame
            .correlated
            .iter()
            .filter(|op| {
                let prefix = op.text.split('.').next().unwrap_or("");
                !shadowed.contains(prefix) && (kind.is_none() || Some(op.kind()) == kind)
            })
            .cloned()
            .collect()
    }

    /// Candidate operands for WHERE/HAVING conditions.
    pub fn condition_operands(&self, kind: Option<TypeClass>) -> Vec<Operand> {
        let mut ops = self.refinement.as_ref().unwrap().operands(kind);
        ops.extend(self.correlated(kind));
        ops
    }

    /// Derivation contract specification for subquery under optional alias.
    pub fn derivation(&self, alias: Option<&str>) -> Derivation {
        let demands = match alias {
            Some(a) => self.selection.conflicts.scopes.demands(a),
            None => Default::default(),
        };

        let mut required: Vec<(String, Option<Kinds>)> = demands.into_iter().collect();
        required.sort_by(|a, b| a.0.cmp(&b.0));

        Derivation::new(alias, required, self.selection.bare_columns().clone())
    }

    // -- Writes methods --

    /// Write `DISTINCT` keyword.
    pub fn use_distinct(&mut self) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.deduplicate()
    }

    /// Open qualifier in projection.
    pub fn open_qualifier(&mut self, qualifier: &str) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.open(qualifier)
    }

    /// Demand column in projection.
    pub fn use_column(&mut self, column: &str, kinds: Option<Kinds>) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.column(column, kinds)
    }

    /// Narrow column type constraint in projection.
    pub fn narrow(&mut self, columns: &[Column], kinds: Kinds) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.narrow(columns, kinds)
    }

    /// Add expression item to projection.
    pub fn add_item(&mut self, expr: Expr) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.add(expr)
    }

    /// Name most recent item with alias.
    pub fn name_item(&mut self, alias: &str) -> bool {
        if !self.clause.is_at(Clause::Projection) {
            return false;
        }
        self.selection.name(alias)
    }

    /// Place a table node in FROM clause.
    pub fn use_table(&mut self, node: &str) -> bool {
        if !self.clause.is_at(Clause::Source) {
            return false;
        }
        if let Some(ref mut sources) = self.sources {
            sources.place(&mut self.selection, node)
        } else {
            false
        }
    }

    /// Join neighbor table node in FROM clause.
    pub fn join_table(&mut self, neighbor: &Neighbor, join_type: JoinType) -> bool {
        if !self.clause.is_at(Clause::Source) {
            return false;
        }
        if let Some(ref mut sources) = self.sources {
            sources.join(&mut self.selection, neighbor, join_type)
        } else {
            false
        }
    }

    /// Place a derived table under alias in FROM clause.
    pub fn use_derived(&mut self, alias: &str, table: Table) -> bool {
        if !self.clause.is_at(Clause::Source) {
            return false;
        }
        if let Some(ref mut sources) = self.sources {
            sources.place_derived(&mut self.selection, alias, table)
        } else {
            false
        }
    }

    /// Add a filter condition string (WHERE or HAVING depending on clause).
    pub fn use_filter(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self.clause.is_at(Clause::Filter) {
            let r = self.refinement.take().unwrap();
            self.refinement = Some(r.filter(text));
            true
        } else if self.clause.is_at(Clause::Having) {
            let r = self.refinement.take().unwrap();
            self.refinement = Some(r.having_filter(text));
            true
        } else {
            false
        }
    }

    /// Add grouping key operand.
    pub fn use_group_key(&mut self, key: &Operand) -> bool {
        if !self.clause.is_at(Clause::Grouping) {
            return false;
        }
        let r = self.refinement.as_ref().unwrap();
        if let Some(grouped) = r.group(key) {
            self.refinement = Some(grouped);
            true
        } else {
            false
        }
    }

    /// Add ordering key operand.
    pub fn use_order_key(&mut self, key: &Operand) -> bool {
        if !self.clause.is_at(Clause::Ordering) {
            return false;
        }
        let p = self.presentation.as_ref().unwrap();
        if let Some(sorted) = p.sort(key) {
            self.presentation = Some(sorted);
            true
        } else {
            false
        }
    }

    /// Set sort direction on last order key.
    pub fn use_order_direction(&mut self, direction: &str) -> bool {
        if !self.clause.is_at(Clause::Ordering) {
            return false;
        }
        let p = self.presentation.as_ref().unwrap();
        if let Some(directed) = p.direct(direction) {
            self.presentation = Some(directed);
            true
        } else {
            false
        }
    }

    /// Set row count limit.
    pub fn use_limit(&mut self, count: &str) -> bool {
        if !self.clause.is_at(Clause::Limiting) {
            return false;
        }
        let p = self.presentation.as_ref().unwrap();
        if let Some(limited) = p.limited(count) {
            self.presentation = Some(limited);
            true
        } else {
            false
        }
    }

    /// Set row offset.
    pub fn use_offset(&mut self, count: &str) -> bool {
        if !self.clause.is_at(Clause::Limiting) {
            return false;
        }
        let p = self.presentation.as_ref().unwrap();
        if let Some(offset) = p.offset_by(count) {
            self.presentation = Some(offset);
            true
        } else {
            false
        }
    }
}

impl fmt::Display for VirtualTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Query            = {}", self.name().unwrap_or("(main)"))?;

        for layer in self.catalog.layers() {
            write!(f, " -> {}", layer.name().unwrap_or("(main)"))?;
        }

        if let Some(compound) = &self.frame.compound {
            write!(f, "\nCompound         = {compound}")?;
        }

        write!(
            f,
            "\nClause           = {}\n{}",
            self.clause, self.selection
        )?;
        write!(f, "\nUsed references  = ")?;

        if let Some(sources) = &self.sources {
            write!(f, "{sources}")?;
        }

        if let Some(refinement) = &self.refinement {
            write!(f, "\n{refinement}")?;
        }

        if let Some(presentation) = &self.presentation {
            write!(f, "\n{presentation}")?;
        }

        Ok(())
    }
}
