//! The columns a closed query produces, and the table a definition exports.
//!
//! A closed query's **result** is one `Output` per item, in order: the name the
//! item goes by, if it has one, and the `Field` it is. A derived table is a
//! `Table` like any the schema declared, so everything that reads tables - the
//! resolvers, the join graph, the relation - reads it without knowing it was
//! derived. Its columns are the result's:
//!
//! * a plain column keeps what its source column was: type, foreign key and
//!   origin, so a join can still follow it. It loses being a key - a join or a
//!   grouping may have repeated its values - and keeps being NULL only where its
//!   source could be, which an outer join may have made it;
//! * anything computed is the column its expression produces (`Expr::field`),
//!   with no origin, since it is no schema column at all.
//!
//! A compound query's result is its members' merged: named by the first member,
//! NULL wherever any member may be, and keeping a lineage only where every member
//! agrees on the column its values come from. A member's column either *is* a
//! schema column (its origin) or *points at* one (its reference), and either way
//! its values are that column's.

use rustc_hash::FxHashSet as HashSet;

use crate::model::{is_nullable, Field, Reference, Table};
use crate::query::expression::{Column, Expr};
use crate::query::projection::Projection;
use crate::query::relation::Relation;

/// An output column produced by a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: Option<String>,
    pub field: Field,
}

/// Compute the derived field for an expression against the closed relation.
pub fn column_field(relation: &Relation, expr: &Expr) -> Field {
    if let Expr::Column(col) = expr {
        let source = relation.field(col);
        let is_null = is_nullable(&source);
        Field {
            name: col.name.clone(),
            r#type: source.r#type,
            is_nullable: is_null,
            is_unique: false,
            is_primary_key: false,
            reference: source.reference,
            origin: source.origin,
        }
    } else {
        expr.field(&|q, n| {
            let col = Column::new(q, n);
            relation.field(&col)
        })
    }
}

/// What `projection` produces over `relation`, item by item.
pub fn result(projection: &Projection, relation: &Relation) -> Vec<Output> {
    projection
        .items
        .iter()
        .map(|item| Output {
            name: item.output().map(|s| s.to_string()),
            field: column_field(relation, &item.expr),
        })
        .collect()
}

/// The `(origin, reference)` of a column merged from `fields`.
pub fn lineage(fields: &[Field]) -> (Option<Reference>, Option<Reference>) {
    let first = &fields[0];
    if fields
        .iter()
        .all(|f| f.origin == first.origin && f.reference == first.reference)
    {
        return (first.origin.clone(), first.reference.clone());
    }

    let mut domains: HashSet<Option<Reference>> = HashSet::default();
    for f in fields {
        domains.insert(f.reference.clone().or_else(|| f.origin.clone()));
    }

    if domains.len() != 1 || domains.contains(&None) {
        return (None, None);
    }

    let domain = domains.into_iter().next().unwrap();
    if fields.iter().all(|f| f.reference == domain) {
        (None, domain)
    } else {
        (domain, None)
    }
}

/// The result of a compound of `results`, which all have the same arity.
pub fn merge(results: &[Vec<Output>]) -> Vec<Output> {
    let first = &results[0];
    let mut merged = Vec::with_capacity(first.len());

    for position in 0..first.len() {
        let fields: Vec<Field> = results.iter().map(|r| r[position].field.clone()).collect();
        let (origin, reference) = lineage(&fields);
        let any_nullable = fields.iter().any(is_nullable);

        merged.push(Output {
            name: first[position].name.clone(),
            field: Field {
                name: first[position].field.name.clone(),
                r#type: first[position].field.r#type.clone(),
                is_nullable: any_nullable,
                is_unique: false,
                is_primary_key: false,
                reference,
                origin,
            },
        });
    }

    merged
}

/// The table `result` exports, its columns called `names` where given.
pub fn table(result: &[Output], names: &[String]) -> Table {
    let mut exported = Table::new();

    for (position, output) in result.iter().enumerate() {
        let name = if !names.is_empty() {
            names.get(position).cloned()
        } else {
            output.name.clone()
        };

        let col_name = name.unwrap_or_else(|| format!("col_{}", position + 1));
        let field = &output.field;

        exported.fields.insert(
            col_name.clone(),
            Field {
                name: col_name,
                r#type: field.r#type.clone(),
                is_nullable: field.is_nullable,
                is_unique: false,
                is_primary_key: false,
                reference: field.reference.clone(),
                origin: field.origin.clone(),
            },
        );
    }

    exported
}
