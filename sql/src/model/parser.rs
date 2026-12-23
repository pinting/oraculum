//! `CREATE TABLE` statements into a `Schema`, parsed with `sqlparser`.

use sqlparser::ast::{
    ColumnDef, ColumnOption, CreateTable, DataType, ExactNumberInfo, ObjectName, Statement,
    TableConstraint,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

use super::schema::{Field, Reference, Schema, Table, Type};

/// Map an AST data type to a model [`Type`].
fn parse_type(data_type: &DataType) -> Type {
    match data_type {
        DataType::Varchar(len) => {
            let length = len.as_ref().and_then(|l| match l {
                sqlparser::ast::CharacterLength::IntegerLength { length, .. } => {
                    Some(*length as usize)
                }
                _ => None,
            });
            Type {
                name: "VARCHAR".to_string(),
                length,
            }
        }
        DataType::Char(len) | DataType::Character(len) => {
            let length = len.as_ref().and_then(|l| match l {
                sqlparser::ast::CharacterLength::IntegerLength { length, .. } => {
                    Some(*length as usize)
                }
                _ => None,
            });
            Type {
                name: "CHAR".to_string(),
                length,
            }
        }
        DataType::Numeric(info) | DataType::Decimal(info) => {
            let length = match info {
                ExactNumberInfo::PrecisionAndScale(p, _) => Some(*p as usize),
                ExactNumberInfo::Precision(p) => Some(*p as usize),
                _ => None,
            };
            Type {
                name: "NUMERIC".to_string(),
                length,
            }
        }
        DataType::BigInt(_) => Type::new("BIGINT"),
        DataType::Int(_) | DataType::Integer(_) => Type::new("INT"),
        DataType::SmallInt(_) => Type::new("SMALLINT"),
        DataType::TinyInt(_) => Type::new("TINYINT"),
        DataType::Text => Type::new("TEXT"),
        DataType::Boolean | DataType::Bool => Type::new("BOOLEAN"),
        DataType::Date => Type::new("DATE"),
        DataType::Timestamp(_, _) => Type::new("TIMESTAMP"),
        DataType::Bytea => Type::new("BYTEA"),
        DataType::Custom(name, _) => {
            let s = name.to_string();
            Type::new(s.to_ascii_uppercase())
        }
        other => {
            let s = other.to_string();
            let base = s
                .split('(')
                .next()
                .unwrap_or(&s)
                .trim()
                .to_ascii_uppercase();
            Type::new(base)
        }
    }
}

/// Extract string value from an AST ObjectName.
fn ident_to_string(obj: &ObjectName) -> String {
    obj.0.last().map(|id| id.value.clone()).unwrap_or_default()
}

/// Parse a single column definition into a [`Field`].
fn parse_column(column: &ColumnDef, table_name: &str, table: &mut Table) -> Field {
    let mut is_nullable = true;
    let mut is_unique = false;
    let mut is_primary_key = false;
    let mut reference: Option<Reference> = None;

    for opt in &column.options {
        match &opt.option {
            ColumnOption::NotNull => {
                is_nullable = false;
            }
            ColumnOption::Unique { is_primary, .. } => {
                if *is_primary {
                    is_primary_key = true;
                    is_unique = true;
                    table.primary_key = Some(column.name.value.clone());
                } else {
                    is_unique = true;
                }
            }
            ColumnOption::ForeignKey {
                foreign_table,
                referred_columns,
                ..
            } => {
                let target_table = ident_to_string(foreign_table);
                let target_col = referred_columns
                    .first()
                    .map(|id| id.value.clone())
                    .unwrap_or_else(|| "id".to_string());
                reference = Some(Reference::new(target_table, target_col));
            }
            _ => {}
        }
    }

    Field {
        name: column.name.value.clone(),
        r#type: parse_type(&column.data_type),
        is_nullable,
        is_unique,
        is_primary_key,
        reference,
        origin: Some(Reference::new(table_name, &column.name.value)),
    }
}

/// Parse a `CREATE TABLE` statement AST into a [`Table`].
fn parse_table(stmt: &CreateTable) -> (String, Table) {
    let table_name = ident_to_string(&stmt.name);
    let mut table = Table::new();

    for col_def in &stmt.columns {
        let field = parse_column(col_def, &table_name, &mut table);
        if field.is_unique {
            table.unique.push(field.name.clone());
        }
        table.fields.insert(field.name.clone(), field);
    }

    for constraint in &stmt.constraints {
        match constraint {
            TableConstraint::PrimaryKey { columns, .. } => {
                if let Some(first_col) = columns.first() {
                    table.primary_key = Some(first_col.value.clone());
                }
                for col in columns {
                    if let Some(f) = table.fields.get_mut(&col.value) {
                        f.is_primary_key = true;
                        f.is_unique = true;
                        if !table.unique.contains(&col.value) {
                            table.unique.push(col.value.clone());
                        }
                    }
                }
            }
            TableConstraint::Unique { columns, .. } => {
                for col in columns {
                    if let Some(f) = table.fields.get_mut(&col.value) {
                        f.is_unique = true;
                        if !table.unique.contains(&col.value) {
                            table.unique.push(col.value.clone());
                        }
                    }
                }
            }
            TableConstraint::ForeignKey {
                columns,
                foreign_table,
                referred_columns,
                ..
            } => {
                let target_table = ident_to_string(foreign_table);
                for (src_col, dst_col) in columns.iter().zip(referred_columns.iter()) {
                    if let Some(f) = table.fields.get_mut(&src_col.value) {
                        f.reference = Some(Reference::new(&target_table, &dst_col.value));
                    }
                }
            }
            _ => {}
        }
    }

    (table_name, table)
}

/// Parse `CREATE TABLE` statements into a [`Schema`]; anything else among them
/// says nothing about one and is passed over.
pub fn parse_schema(sql: &str) -> Result<Schema, String> {
    let statements =
        Parser::parse_sql(&GenericDialect {}, sql).map_err(|error| error.to_string())?;

    let mut schema = Schema::new();

    for statement in statements {
        if let Statement::CreateTable(create_table) = statement {
            let (name, table) = parse_table(&create_table);
            schema.tables.insert(name, table);
        }
    }

    Ok(schema)
}
