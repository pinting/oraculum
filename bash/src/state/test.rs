//! What a test says about the variables in it.
//!
//! ```text
//! [[ $n =~ ^[0-9]+$ ]] || exit 1        n is digits from here on
//! if [ "$n" -gt 0 ]; then ...; fi       n is positive in between
//! ```

use super::sum::opposite;
use super::word::Source;
use crate::model::{Number, Value};

/// What is known about something once it has been tested.
pub type Lesson = (Source, Value);

/// What the parts of a test are held together by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Joint {
    #[default]
    None,
    And,
    Or,
    /// Both, or brackets. What that says is not looked into.
    Mixed,
}

#[derive(Clone, Debug, Default)]
pub struct Test {
    /// What is known where every part is true, and where every part is false.
    held: Vec<Lesson>,
    failed: Vec<Lesson>,
    joint: Joint,
    is_negated: bool,
    /// What stands on the left of the comparison being written.
    left: Option<(Source, Value)>,
    operator: String,
}

impl Test {
    pub fn negate(&mut self) {
        self.is_negated = true;
    }

    /// `&&` or `||`
    pub fn connect(&mut self, operator: &str) {
        let joint = match operator.trim() {
            "&&" => Joint::And,
            _ => Joint::Or,
        };

        self.joint = match self.joint {
            Joint::None => joint,
            before if before == joint => joint,
            _ => Joint::Mixed,
        };
    }

    pub fn open_bracket(&mut self) {
        self.joint = Joint::Mixed;
    }

    /// What is being tested, and how.
    pub fn compare(&mut self, left: Option<(Source, Value)>, operator: &str) {
        self.left = left;
        self.operator = operator.trim().to_string();
    }

    /// The end of a `-x word`.
    pub fn word(&mut self, source: Option<Source>) {
        let Some(source) = source else { return };

        // Only an empty name leads nowhere for sure.
        match self.operator.as_str() {
            "-z" => self.learn(Vec::new(), vec![(source, Value::FILLED)]),
            _ => self.learn(vec![(source, Value::FILLED)], Vec::new()),
        }
    }

    /// The end of a `word =~ regex`.
    pub fn regex(&mut self, regex: &str) {
        if let (Some((source, _)), Some(value)) = (self.left.take(), matched(regex)) {
            self.learn(vec![(source, value)], Vec::new());
        }
    }

    /// The end of a `number -lt number`.
    pub fn number(&mut self, constant: Option<i64>) {
        let operator = match self.operator.as_str() {
            "-eq" => "==",
            "-ne" => "!=",
            "-lt" => "<",
            "-le" => "<=",
            "-gt" => ">",
            "-ge" => ">=",
            _ => return,
        };

        let (Some((source, value)), Some(constant), Some(opposite)) =
            (self.left.take(), constant, opposite(operator))
        else {
            return;
        };

        let learned = |operator| {
            let number = value.number.compared(operator, constant);

            vec![(source.clone(), Value::new(number, value.is_filled))]
        };

        self.learn(learned(operator), learned(opposite));
    }

    fn learn(&mut self, mut held: Vec<Lesson>, mut failed: Vec<Lesson>) {
        if self.is_negated {
            std::mem::swap(&mut held, &mut failed);
        }

        self.held.append(&mut held);
        self.failed.append(&mut failed);
    }

    /// The end of one part.
    pub fn end_part(&mut self) {
        self.is_negated = false;
        self.left = None;
    }

    /// What is known where the test succeeds, and where it fails.
    pub fn lessons(self) -> (Vec<Lesson>, Vec<Lesson>) {
        match self.joint {
            Joint::None => (self.held, self.failed),
            Joint::And => (self.held, Vec::new()),
            Joint::Or => (Vec::new(), self.failed),
            Joint::Mixed => (Vec::new(), Vec::new()),
        }
    }
}

/// What a text is that `regex` matches, if it says so.
///
/// ```text
/// ^[0-9]+$   ^[[:digit:]]{1,3}$   ^-?(0|[1-9][0-9]{0,5})$   ^[1-9][0-9]?$
/// ```
fn matched(regex: &str) -> Option<Value> {
    let inside = regex.strip_prefix('^')?.strip_suffix('$')?;

    let (is_signed, inside) = match inside.strip_prefix("-?") {
        Some(rest) => (true, rest),
        None => (false, inside),
    };

    // Without brackets the bar would separate the anchors as well.
    let (has_zero, inside) = match inside
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(rest) => match rest.strip_prefix("0|") {
            Some(rest) => (true, rest),
            None => (false, rest),
        },
        None => (false, inside),
    };

    let number = match inside.strip_prefix("[1-9]") {
        // Of any length it may be too long to be one.
        Some(rest) => match counted_digits(rest)? {
            (_, Some(0..=17)) if has_zero => Number::Natural,
            (_, Some(0..=17)) => Number::Positive,
            _ => Number::Digits,
        },
        None => match counted_digits(inside)? {
            (0, _) => return None,
            (1, Some(1)) => Number::Natural,
            _ => Number::Digits,
        },
    };

    match (is_signed, number) {
        (false, number) => Some(Value::new(number, true)),
        (true, Number::Digits) => None,
        (true, _) => Some(Value::INTEGER),
    }
}

/// The least and the most digits a regular expression of nothing else matches.
fn counted_digits(regex: &str) -> Option<(usize, Option<usize>)> {
    if regex.is_empty() {
        return Some((0, Some(0)));
    }

    let count = regex
        .strip_prefix("[0-9]")
        .or_else(|| regex.strip_prefix("[[:digit:]]"))?;

    Some(match count {
        "" => (1, Some(1)),
        "?" => (0, Some(1)),
        "*" => (0, None),
        "+" => (1, None),
        _ => {
            let count = count.strip_prefix('{')?.strip_suffix('}')?;

            match count.split_once(',') {
                None => (count.parse().ok()?, Some(count.parse().ok()?)),
                Some((least, "")) => (least.parse().ok()?, None),
                Some((least, most)) => (least.parse().ok()?, Some(most.parse().ok()?)),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regular_expression_says_what_it_matches() {
        for (regex, value) in [
            ("^[0-9]+$", Some(Value::DIGITS)),
            ("^[[:digit:]]+$", Some(Value::DIGITS)),
            ("^[0-9]{1,3}$", Some(Value::DIGITS)),
            ("^([0-9]+)$", Some(Value::DIGITS)),
            ("^[0-9]$", Some(Value::NATURAL)),
            ("^(0|[1-9][0-9]{0,17})$", Some(Value::NATURAL)),
            ("^[1-9][0-9]{0,8}$", Some(Value::POSITIVE)),
            ("^[1-9]$", Some(Value::POSITIVE)),
            ("^-?(0|[1-9][0-9]{0,8})$", Some(Value::INTEGER)),
            // These may be too long, empty, octal, or something else.
            ("^[1-9][0-9]*$", Some(Value::DIGITS)),
            ("^[1-9][0-9]{0,18}$", Some(Value::DIGITS)),
            ("^-?[0-9]+$", None),
            ("^[0-9]*$", None),
            ("^[0-9]?$", None),
            ("^[0-9]{0,3}$", None),
            ("[0-9]+$", None),
            ("^[0-9]+", None),
            ("^[0-9a]+$", None),
            ("^[0-9]+|a$", None),
            ("^0|[1-9]$", None),
            ("^(0|[0-9]+|a)$", None),
        ] {
            assert_eq!(matched(regex), value, "{regex}");
        }
    }
}
