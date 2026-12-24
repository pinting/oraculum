//! The patterns the pieces of a script are spelled with.

/// Blanks between two words, over a continued line if need be.
pub const BLANK: &str = r"(\\\n|[ \t])*[ \t](\\\n|[ \t])*";

/// Any number of empty or commented lines, and the indentation after them.
pub const LINES: &str = r"([ \t]*(#[^\x00-\x1f\x7f]*)?\n)*[ \t]*";

/// What sets a keyword apart from the command after it.
pub const AFTER_KEYWORD: &str =
    r"([ \t]+|([ \t]+#[^\x00-\x1f\x7f]*|[ \t]*)\n([ \t]*(#[^\x00-\x1f\x7f]*)?\n)*[ \t]*)";

/// A `;` between two commands on one line.
pub const SEMICOLON: &str = r"[ \t]*;[ \t]*";

/// The end of a line, whatever is left on it.
pub const LINE: &str = concat!(
    r"([ \t]*;[ \t]*(#[^\x00-\x1f\x7f]*)?|[ \t]+#[^\x00-\x1f\x7f]*|[ \t]*)\n",
    r"([ \t]*(#[^\x00-\x1f\x7f]*)?\n)*[ \t]*"
);

/// A comment the script ends with, on the line of the last command or below it.
pub const LAST_COMMENT: &str = concat!(
    r"([ \t]*;[ \t]*|[ \t]+|",
    r"([ \t]*;[ \t]*(#[^\x00-\x1f\x7f]*)?|[ \t]+#[^\x00-\x1f\x7f]*|[ \t]*)\n",
    r"([ \t]*(#[^\x00-\x1f\x7f]*)?\n)*[ \t]*)#[^\x00-\x1f\x7f]*"
);

/// The lines before the first command: a shebang, comments, nothing at all.
pub const LEADING: &str = r"([ \t]*(#[^\x00-\x1f\x7f]*)?\n)+[ \t]*|[ \t]+";

/// The binary operators of arithmetic that take anything on their right. A
/// division is not one: its right side must not be zero.
pub const OPERATOR: &str = r"[ \t]*(\+|-|\*|<<|>>|<=|>=|==|!=|<|>|&&|\|\||&|\||\^)[ \t]*";
pub const DIVISION: &str = r"[ \t]*[/%][ \t]*";
pub const POWER: &str = r"[ \t]*\*\*[ \t]*";
pub const UNARY: &str = r"[-!~][ \t]*";

/// Integers as arithmetic reads them: a leading zero would make one octal, and
/// more digits would not fit.
pub const NATURAL: &str = "0|[1-9][0-9]{0,17}";
pub const POSITIVE: &str = "[1-9][0-9]{0,17}";
pub const INTEGER: &str = "0|-?[1-9][0-9]{0,17}";
pub const EXPONENT: &str = "[0-9]|[1-5][0-9]";

/// Characters that stand for themselves in an operand of a test, and any other
/// with a backslash before it.
const TESTED: &str = r"[A-Za-z0-9_./:,@%+=\-]|[^\x00-\x7f]|\\[ -/:-@\[-`\{-~]";
const TESTED_AFTER_NAME: &str = r"[./:,@%+=\-]|\\[ -/:-@\[-`\{-~]";

/// Everything that means nothing to Bash in the middle of a word. A `#` at the
/// start of one would be a comment.
const PLAIN: &str = r"[A-Za-z0-9_./:,@%+=~^!\]#\-]|[^\x00-\x7f]|\\[ -~]";
const PLAIN_AT_START: &str = r"[A-Za-z0-9_./:,@%+=~^!\]\-]|[^\x00-\x7f]|\\[ -~]";

/// The same without those that would carry on a name written before them.
const PLAIN_AFTER_NAME: &str = r"[./:,@%+=~^!\]#\-]|\\[ -~]";

/// What else may stand among the arguments of a command, where file names are
/// matched and braces are written out. Either is left as it is where there is
/// nothing to match or to write out: `{}`, `HEAD@{1}`.
const SPECIAL: &str = r"[*?\[{}]";

/// Text of a word outside of quotes.
pub fn literal() -> String {
    format!(r"({PLAIN_AT_START})({PLAIN})*")
}

pub fn literal_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!("({PLAIN_AFTER_NAME})({PLAIN})*"),
        false => format!("({PLAIN})+"),
    }
}

/// The same among the arguments of a command.
pub fn argument() -> String {
    format!(r"({PLAIN_AT_START}|{SPECIAL})({PLAIN}|{SPECIAL})*")
}

/// Right after a name braces would become part of it: `$a{b,c}` is `$ab $ac`.
pub fn argument_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!(r"({PLAIN_AFTER_NAME}|[*?\[])({PLAIN}|{SPECIAL})*"),
        false => format!("({PLAIN}|{SPECIAL})+"),
    }
}

/// An operand of a test, which must not look like an operator.
pub fn operand() -> String {
    format!(r"[A-Za-z0-9_./]({TESTED})*")
}

pub fn operand_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!("({TESTED_AFTER_NAME})({TESTED})*"),
        false => format!("({TESTED})+"),
    }
}

/// `{1..5}` and `{1..9..2}`.
pub const RANGE: &str = r"\{(0|-?[1-9][0-9]{0,3})\.\.(0|-?[1-9][0-9]{0,3})(\.\.[1-9][0-9]{0,2})?\}";

/// `{a,b,c}`.
pub const ALTERNATIVES: &str = r"\{[A-Za-z0-9_./\-]+(,[A-Za-z0-9_./\-]+)+\}";

/// Quotes nothing is read inside of.
pub const SINGLE_QUOTED: &str = r"'[^'\x00-\x08\x0b-\x1f\x7f]*'";
pub const ANSI_QUOTED: &str = r#"\$'([^'\\\x00-\x1f\x7f]|\\([abeEfnrtv\\'"?]|x[0-9A-Fa-f]{1,2}|[0-7]{1,3}|u[0-9A-Fa-f]{1,4}))*'"#;

/// Text between double quotes.
pub const QUOTED: &str = r#"([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])+"#;

/// A dollar between double quotes that starts nothing, and the text after it.
pub const DOLLAR: &str =
    r#"\$([\t\n %&')+,./:;<=>\]^|}~]|\\[\t\n -~])([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])*"#;

/// The same after a name, which it must not carry on. An opening bracket is
/// left out as well: Bash takes the end of `$$(` for the start of a `$(`.
pub const QUOTED_AFTER_NAME: &str = concat!(
    r#"([^"$`\\({\x00-\x08\x0b-\x1f\x7fA-Za-z0-9_]|\\[\t\n -~])"#,
    r#"([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])*"#
);

/// Text a variable falls back on, inside `${name:-...}`.
pub const FALLBACK: &str = "[A-Za-z0-9_./:,@%+= -]+";
pub const FALLBACK_AFTER_NAME: &str = "[./:,@%+= -][A-Za-z0-9_./:,@%+= -]*";

const CLASS: &str = r"\[!?([A-Za-z0-9_., -]|\[:(alnum|alpha|digit|lower|punct|space|upper):\])+\]";

/// The same where a blank would end the word.
const TIGHT_CLASS: &str =
    r"\[!?([A-Za-z0-9_.,-]|\[:(alnum|alpha|digit|lower|punct|space|upper):\])+\]";

/// A pattern inside `${name%...}`. What the expansion itself is written with
/// stays out of it.
pub fn trim() -> String {
    format!(r"([A-Za-z0-9_.:,@+= *?\-]|/|{CLASS}|\\[ -/:-@\[-`\{{-~])+")
}

/// A pattern inside `${name/.../...}`, where a slash has to be escaped.
pub fn search() -> String {
    format!(r"([A-Za-z0-9_.:,@+= *?\-]|{CLASS}|\\[ -/:-@\[-`\{{-~])+")
}

/// What it is replaced with.
pub const REPLACEMENT: &str = r"[A-Za-z0-9_.:,@+= \-/]*";

/// A pattern with nothing around it.
pub fn pattern() -> String {
    format!(r"([A-Za-z0-9_./:,@%+=*?\-]|{TIGHT_CLASS}|\\[ -/:-@\[-`\{{-~])+")
}

pub fn pattern_after_name() -> String {
    format!(
        r"([./:,@%+=*?\-]|{TIGHT_CLASS}|\\[ -/:-@\[-`\{{-~])({})?",
        pattern()
    )
}

/// The patterns of one branch of a `case`.
pub fn cases() -> String {
    let one = format!(
        r#"({}|"[^"$`\\\x00-\x1f\x7f]*"|'[^'\x00-\x1f\x7f]*')+"#,
        pattern()
    );

    format!(r"{one}([ \t]*\|[ \t]*{one})*")
}

/// The key of a map, written out.
pub const KEY: &str = r#"[A-Za-z0-9_.\-]+|"[A-Za-z0-9_. /:,\-]+"|'[A-Za-z0-9_. /:,\-]+'"#;
