//! The patterns the grammar spells its separators and identifiers with.

/// Standard SQL identifier pattern.
pub const IDENTIFIER: &str = r"[a-zA-Z_][a-zA-Z0-9_]*";
/// Whitespace separator pattern.
pub const WHITESPACE: &str = r"[ \n\t]+";
/// Comma separator with optional surrounding whitespace.
pub const COMMA: &str = r"[ \n\t]*,[ \n\t]*";

// The brackets carry their own inner whitespace, so `(a = b)` and `( a = b )`
// are both reachable without an index that accepts the empty word.
pub const LPAREN: &str = r"\([ \n\t]*";
pub const RPAREN: &str = r"[ \n\t]*\)";

// The terminator carries the whitespace in front of it for the same reason.
// Whitespace between tokens is free, and the `;` is a token like any other, so
// `users;` and `users ;` are both the end of the statement. As a lattice it
// would be neither - a head that had taken a space would have nothing but
// `WHERE` and the join types left, and a statement that had stepped away from
// its last table could never come back to close.
pub const TERMINATOR: &str = r"[ \n\t]*;";

// A bracket that may be stepped up to from a keyword with or without a space:
// `OVER (` and `OVER(` both open a window.
pub const SPACED_LPAREN: &str = r"[ \n\t]*\([ \n\t]*";

// The empty argument list of a ranking function, `ROW_NUMBER()`.
pub const EMPTY_ARGUMENTS: &str = r"\([ \n\t]*\)";

// The arithmetic operators, each spelled with whitespace on both sides. The
// whitespace is not style: `id--1` would open a comment, and `id/*` too.
pub const ARITHMETIC: [(&str, &str); 4] = [
    ("+", r"[ \n\t]+[+][ \n\t]+"),
    ("-", r"[ \n\t]+[-][ \n\t]+"),
    ("*", r"[ \n\t]+[*][ \n\t]+"),
    ("/", r"[ \n\t]+[/][ \n\t]+"),
];

// What LIMIT and OFFSET count with.
pub const COUNT: &str = r"[0-9]+";

// How deep the parentheses of a condition clause may nest. The graph is
// generative, so without a cap nothing would ever stop offering another `(`.
pub const NESTING_LIMIT: usize = 3;

// How deep calls and CASEs may nest inside one another: `LOWER(TRIM(email))`
// is two levels, and a third is not offered.
pub const EXPRESSION_DEPTH: usize = 2;

/// A pattern spelling `word` in any case, which is how SQL compares identifiers.
pub fn insensitive(word: &str) -> String {
    let mut out = String::new();
    for ch in word.chars() {
        if ch.is_alphabetic() && ch.to_lowercase().to_string() != ch.to_uppercase().to_string() {
            out.push('[');
            for l in ch.to_lowercase() {
                out.push(l);
            }
            for u in ch.to_uppercase() {
                out.push(u);
            }
            out.push(']');
        } else if ch.is_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('\\');
            out.push(ch);
        }
    }
    out
}
