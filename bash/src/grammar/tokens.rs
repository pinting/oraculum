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
/// division is not one: its right side must not be written as a zero.
pub const OPERATOR: &str = r"[ \t]*(\+|\*|<<|>>|<=|>=|==|!=|<|>|&&|\|\||&|\||\^)[ \t]*";
pub const MINUS: &str = r"[ \t]*-[ \t]*";
pub const DIVISION: &str = r"[ \t]*[/%][ \t]*";
pub const POWER: &str = r"[ \t]*\*\*[ \t]*";
pub const UNARY: &str = r"[-!~][ \t]*";

/// Integers as arithmetic reads them: a leading zero would make one octal, and
/// more digits would not fit.
pub const NATURAL: &str = "0|[1-9][0-9]{0,17}";
pub const POSITIVE: &str = "[1-9][0-9]{0,17}";
pub const INTEGER: &str = "0|-?[1-9][0-9]{0,17}";
pub const EXPONENT: &str = "[0-9]|[1-5][0-9]";

/// Characters that stand for themselves in a test, and any other with a
/// backslash before it.
const TESTED: &str = r"[A-Za-z0-9_./:,@%+=\-]|[^\x00-\x7f]|\\[ -/:-@\[-`\{-~]";
const TESTED_AFTER_NAME: &str = r"[./:,@%+=\-]|\\[ -/:-@\[-`\{-~]";

/// Everything that means nothing to Bash in the middle of a word. A `#` at the
/// start of one would be a comment.
const BARE: &str = r"[A-Za-z0-9_./:,@%+=~^!\]#\-]|[^\x00-\x7f]";
const BARE_AT_START: &str = r"[A-Za-z0-9_./:,@%+=~^!\]\-]|[^\x00-\x7f]";

/// The same without those that would carry on a name written before them.
const BARE_AFTER_NAME: &str = r"[./:,@%+=~^!\]#\-]";

/// What a backslash makes mean nothing.
const ESCAPED: &str = r"\\[ -~]";

/// What else may stand among the arguments of a command, where file names are
/// matched and braces are written out. Either is left as it is where there is
/// nothing to match or to write out: `{}`, `HEAD@{1}`.
const SPECIAL: &str = r"[*?\[{}]";

/// Text of a word outside of quotes.
pub fn literal() -> String {
    format!(r"({BARE_AT_START}|{ESCAPED})({BARE}|{ESCAPED})*")
}

pub fn literal_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!("({BARE_AFTER_NAME}|{ESCAPED})({BARE}|{ESCAPED})*"),
        false => format!("({BARE}|{ESCAPED})+"),
    }
}

/// The same among the arguments of a command.
pub fn argument() -> String {
    format!("({BARE_AT_START}|{ESCAPED}|{SPECIAL})({BARE}|{ESCAPED}|{SPECIAL})*")
}

/// Right after a name braces would become part of it: `$a{b,c}` is `$ab $ac`.
pub fn argument_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!(r"({BARE_AFTER_NAME}|{ESCAPED}|[*?\[])({BARE}|{ESCAPED}|{SPECIAL})*"),
        false => format!("({BARE}|{ESCAPED}|{SPECIAL})+"),
    }
}

/// The same as an element of an array.
pub fn element() -> String {
    format!("({BARE_AT_START}|[*?{{}}])({BARE}|{SPECIAL})*")
}

pub fn element_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!(r"({BARE_AFTER_NAME}|[*?\[])({BARE}|{SPECIAL})*"),
        false => format!("({BARE}|{SPECIAL})+"),
    }
}

/// What an entry of a map holds.
pub fn entry() -> String {
    format!("({BARE_AT_START})({BARE})*")
}

pub fn entry_goes_on(after_name: bool) -> String {
    match after_name {
        true => format!("({BARE_AFTER_NAME})({BARE})*"),
        false => format!("({BARE})+"),
    }
}

/// Text of a word that must not be written like an option.
pub fn operand() -> String {
    format!(r"([A-Za-z0-9_./:,@%+=~^!\]]|[^\x00-\x7f]|\\[ -,.-~])({BARE}|{ESCAPED})*")
}

/// A word in a test, which must not look like an operator.
pub fn tested() -> String {
    format!(r"[A-Za-z0-9_./]({TESTED})*")
}

pub fn tested_goes_on(after_name: bool) -> String {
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

/// Text between double quotes. A backslash at the end of a line is taken out
/// along with the line break, so where it matters what comes next there is none.
pub const QUOTED: &str = r#"([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])+"#;

/// The same three, where the text must not start like an option.
pub const OPERAND_SINGLE_QUOTED: &str =
    r"'([^'\x00-\x08\x0b-\x1f\x7f-][^'\x00-\x08\x0b-\x1f\x7f]*)?'";
pub const OPERAND_ANSI_QUOTED: &str = r#"\$'([^'\\\x00-\x1f\x7f-]|\\[abeEfnrtv\\'"?])([^'\\\x00-\x1f\x7f]|\\([abeEfnrtv\\'"?]|x[0-9A-Fa-f]{1,2}|[0-7]{1,3}|u[0-9A-Fa-f]{1,4}))*'"#;
pub const OPERAND_QUOTED: &str = r#"([^"$`\\\x00-\x08\x0b-\x1f\x7f-]|\\[\t -,.-~])([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])*"#;

/// A dollar between double quotes that starts nothing, and the text after it.
pub const DOLLAR: &str =
    r#"\$([\t\n %&')+,./:;<=>\]^|}~]|\\[\t -~])([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])*"#;

/// The same after a name, which it must not carry on. An opening bracket is
/// left out as well: Bash takes the end of `$$(` for the start of a `$(`.
pub const QUOTED_AFTER_NAME: &str = concat!(
    r#"([^"$`\\({\x00-\x08\x0b-\x1f\x7fA-Za-z0-9_]|\\[\t -~])"#,
    r#"([^"$`\\\x00-\x08\x0b-\x1f\x7f]|\\[\t\n -~])*"#
);

/// Text a variable falls back on, inside `${name:-...}`.
pub const FALLBACK: &str = "[A-Za-z0-9_./:,@%+=~!?*# -]+";
pub const FALLBACK_AFTER_NAME: &str = "[./:,@%+=~!?*# -][A-Za-z0-9_./:,@%+=~!?*# -]*";

/// Text in a line of a here-document. Nothing is put into one between quotes, so
/// nothing has to be escaped there.
pub const DOCUMENT: &str = r"([^$`\\\x00-\x08\x0a-\x1f\x7f]|\\[ -~])+";
pub const DOCUMENT_AFTER_NAME: &str = concat!(
    r"([^$`\\({\x00-\x08\x0a-\x1f\x7fA-Za-z0-9_]|\\[ -~])",
    r"([^$`\\\x00-\x08\x0a-\x1f\x7f]|\\[ -~])*"
);
pub const DOCUMENT_DOLLAR: &str = r#"\$[ \t"%&')+,./:;<=>\]^|}~]"#;

/// How a line of a here-document begins, up to its end or to where something is
/// put in. None but the last starts with the delimiter: in a command
/// substitution Bash takes some of those for the last as well.
pub fn document_start(delimiter: &str, is_quoted: bool) -> String {
    let (special, escaped) = match is_quoted {
        true => ("", ""),
        false => (r"$`\\", r"|\\[ -~]"),
    };

    let other_than = |not: &str| format!(r"([^{not}{special}\x00-\x08\x0a-\x1f\x7f]{escaped})");
    let any = other_than("");

    // Letter by letter from the back: either it is another one, or it is the
    // same one and what follows is not the rest of the delimiter.
    delimiter
        .chars()
        .rev()
        .fold(None, |rest: Option<String>, letter| {
            let other = format!("{}{any}*", other_than(&letter.to_string()));

            Some(match rest {
                Some(rest) => format!("({letter}({rest})?|{other})"),
                None => other,
            })
        })
        .unwrap_or_default()
}

/// What may be told a command for as long as it runs: how it sorts, prints and
/// tells the time.
pub const LOCALE: &str = "LC_[A-Z]+|LANG|TZ";

/// A regular expression in a `[[ ]]`: characters, classes and groups, each
/// with a count of its own.
pub fn regex() -> String {
    // A dash stands for itself at either end. Between two characters it makes a
    // range, which has to go up.
    const CLASS: &str = concat!(
        r"\[\^?-?([A-Za-z0-9_.,:/@%+=]|0-9|1-9|0-7|a-f|A-F|a-z|A-Z",
        r"|\[:(alnum|alpha|digit|lower|punct|space|upper):\])+-?\]"
    );
    // Nor may the second of two counts be less than the first.
    const COUNT: &str = concat!(
        r"([*+?]|\{([0-9]{1,2},?|[0-9],[1-9][0-9]|0,[0-9]|1,[1-9]|2,[2-9]|3,[3-9]",
        r"|4,[4-9]|5,[5-9]|6,[6-9]|7,[7-9]|8,[89]|9,9)\})?"
    );

    let atom = format!(r"([A-Za-z0-9_./:,@%=-]|\\[ .*+?()\[\]{{}}|^$/-]|{CLASS})");
    let plain = format!("({atom}{COUNT})+");
    let group = format!(r"\({plain}(\|{plain})*\){COUNT}");

    format!(r"(\^|\^?({atom}{COUNT}|{group})+(\|({atom}{COUNT}|{group})+)*)\$?")
}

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
