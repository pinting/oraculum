//! How things are named: the keywords, and the spelling of a FROM node.
//!
//! A FROM node is a table as the clause places it: `"users"` bare, or `"users u"`
//! once an alias renames it. That one string is how the scopes, the join graph and
//! the virtual table all refer to a source, and the functions here turn it into
//! each of the spellings SQL needs.

use rustc_hash::FxHashSet as HashSet;
use std::sync::LazyLock;

/// What a derived table, `(SELECT ...) AS d`, is called in its node: it has no
/// name of its own, and this one spells no identifier, so it never collides.
pub const DERIVED: &str = "(...)";

/// Words an identifier must not spell to be usable as an alias (SQLite set).
///
/// Only the keywords the generated language can actually emit have to be here
/// for the grammar to stay unambiguous; the rest are here because a statement
/// has to run where it is sent, and a dialect refuses an unquoted alias that
/// spells one of its keywords - SQLite `NOTHING`, PostgreSQL `USER`.
pub static SQLITE_KEYWORDS: &[&str] = &[
    "ABORT",
    "ACTION",
    "ADD",
    "AFTER",
    "ALL",
    "ALTER",
    "ALWAYS",
    "ANALYZE",
    "AND",
    "AS",
    "ASC",
    "ATTACH",
    "AUTOINCREMENT",
    "BEFORE",
    "BEGIN",
    "BETWEEN",
    "BY",
    "CASCADE",
    "CASE",
    "CAST",
    "CHECK",
    "COLLATE",
    "COLUMN",
    "COMMIT",
    "CONFLICT",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "CURRENT",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "DATABASE",
    "DEFAULT",
    "DEFERRABLE",
    "DEFERRED",
    "DELETE",
    "DESC",
    "DETACH",
    "DISTINCT",
    "DO",
    "DROP",
    "EACH",
    "ELSE",
    "END",
    "ESCAPE",
    "EXCEPT",
    "EXCLUDE",
    "EXCLUSIVE",
    "EXISTS",
    "EXPLAIN",
    "FAIL",
    "FILTER",
    "FIRST",
    "FOLLOWING",
    "FOR",
    "FOREIGN",
    "FROM",
    "FULL",
    "GENERATED",
    "GLOB",
    "GROUP",
    "GROUPS",
    "HAVING",
    "IF",
    "IGNORE",
    "IMMEDIATE",
    "IN",
    "INDEX",
    "INDEXED",
    "INITIALLY",
    "INNER",
    "INSERT",
    "INSTEAD",
    "INTERSECT",
    "INTO",
    "IS",
    "ISNULL",
    "JOIN",
    "KEY",
    "LAST",
    "LEFT",
    "LIKE",
    "LIMIT",
    "MATCH",
    "MATERIALIZED",
    "NATURAL",
    "NO",
    "NOT",
    "NOTHING",
    "NOTNULL",
    "NULL",
    "NULLS",
    "OF",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OTHERS",
    "OUTER",
    "OVER",
    "PARTITION",
    "PLAN",
    "PRAGMA",
    "PRECEDING",
    "PRIMARY",
    "QUERY",
    "RAISE",
    "RANGE",
    "RECURSIVE",
    "REFERENCES",
    "REGEXP",
    "REINDEX",
    "RELEASE",
    "RENAME",
    "REPLACE",
    "RESTRICT",
    "RETURNING",
    "RIGHT",
    "ROLLBACK",
    "ROW",
    "ROWS",
    "SAVEPOINT",
    "SELECT",
    "SET",
    "TABLE",
    "TEMP",
    "TEMPORARY",
    "THEN",
    "TIES",
    "TO",
    "TRANSACTION",
    "TRIGGER",
    "UNBOUNDED",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USING",
    "VACUUM",
    "VALUES",
    "VIEW",
    "VIRTUAL",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
    "WITHOUT",
];

/// Words an identifier must not spell to be usable as an alias (PostgreSQL reserved set).
pub static POSTGRES_RESERVED: &[&str] = &[
    "ALL",
    "ANALYSE",
    "ANALYZE",
    "AND",
    "ANY",
    "ARRAY",
    "AS",
    "ASC",
    "ASYMMETRIC",
    "AUTHORIZATION",
    "BINARY",
    "BOTH",
    "CASE",
    "CAST",
    "CHECK",
    "COLLATE",
    "COLLATION",
    "COLUMN",
    "CONCURRENTLY",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "CURRENT_CATALOG",
    "CURRENT_DATE",
    "CURRENT_ROLE",
    "CURRENT_SCHEMA",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "CURRENT_USER",
    "DEFAULT",
    "DEFERRABLE",
    "DESC",
    "DISTINCT",
    "DO",
    "ELSE",
    "END",
    "EXCEPT",
    "FALSE",
    "FETCH",
    "FOR",
    "FOREIGN",
    "FREEZE",
    "FROM",
    "FULL",
    "GRANT",
    "GROUP",
    "HAVING",
    "ILIKE",
    "IN",
    "INITIALLY",
    "INNER",
    "INTERSECT",
    "INTO",
    "IS",
    "ISNULL",
    "JOIN",
    "LATERAL",
    "LEADING",
    "LEFT",
    "LIKE",
    "LIMIT",
    "LOCALTIME",
    "LOCALTIMESTAMP",
    "NATURAL",
    "NOT",
    "NOTNULL",
    "NULL",
    "OFFSET",
    "ON",
    "ONLY",
    "OR",
    "ORDER",
    "OUTER",
    "OVERLAPS",
    "PLACING",
    "PRIMARY",
    "REFERENCES",
    "RETURNING",
    "RIGHT",
    "SELECT",
    "SESSION_USER",
    "SIMILAR",
    "SOME",
    "SYMMETRIC",
    "SYSTEM_USER",
    "TABLE",
    "TABLESAMPLE",
    "THEN",
    "TO",
    "TRAILING",
    "TRUE",
    "UNION",
    "UNIQUE",
    "USER",
    "USING",
    "VARIADIC",
    "VERBOSE",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
];

/// Union of SQLite keywords and PostgreSQL reserved keywords.
///
/// Keywords are case insensitive, so every spelling of one is excluded at the
/// point of use - see `query.names`.
pub static KEYWORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut set = HashSet::default();
    for kw in SQLITE_KEYWORDS {
        set.insert(kw.to_string());
    }
    for kw in POSTGRES_RESERVED {
        set.insert(kw.to_string());
    }
    set
});

/// `"users u"` for an aliased table, `"users"` for a bare one.
pub fn qualify(table: &str, alias: &str) -> String {
    if alias.is_empty() {
        table.to_string()
    } else {
        format!("{table} {alias}")
    }
}

/// Split a node name back into `(table, alias)`; alias is `""` if bare.
pub fn unqualify(node: &str) -> (String, String) {
    let parts: Vec<&str> = node.split_whitespace().collect();
    if parts.len() <= 1 {
        (node.to_string(), String::new())
    } else {
        (parts[0].to_string(), parts[1].to_string())
    }
}

/// How a node is written in a FROM or JOIN clause: `"comments AS cm"`.
pub fn sql_name(node: &str) -> String {
    let (table, alias) = unqualify(node);
    if alias.is_empty() {
        table
    } else {
        format!("{table} AS {alias}")
    }
}

/// How a node is referred to once it is in the clause: `"c"`, `"users"`.
///
/// These tokens are emitted verbatim, so they have to be valid SQL: an aliased
/// node is referenced by its alias and a bare one by its table name. It is the
/// qualifier of every column reference the node supplies, which is what an
/// `ON` clause and a `WHERE` operand are both written from.
pub fn reference_name(node: &str) -> String {
    let (table, alias) = unqualify(node);
    if alias.is_empty() {
        table
    } else {
        alias
    }
}

/// `"u.email"` qualified, `"email"` bare.
pub fn column_name(qualifier: &str, column: &str) -> String {
    if qualifier.is_empty() {
        column.to_string()
    } else {
        format!("{qualifier}.{column}")
    }
}
