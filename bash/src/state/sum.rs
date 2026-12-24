//! The arithmetic being written.
//!
//! The grammar offers whatever is legal, and this adds up what comes out of it:
//! whether the result can be negative or zero, and what a comparison says about
//! the variable in it.

use super::word::Source;
use crate::model::Number;

#[derive(Clone, Debug)]
pub struct Sum {
    /// The least of all operands, or an integer once there is an operator that
    /// may leave anything.
    least: Number,
    /// The same if the variable being assigned is not negative.
    hoped: Number,
    /// Whether one of the operands is positive.
    has_positive: bool,
    /// Whether nothing but `+` has been written.
    is_added: bool,
    /// The first operand and what it is worth, the operator after it, and the
    /// constant after that.
    first: Option<(Source, Number)>,
    operator: Option<String>,
    constant: Option<i64>,
    operands: usize,
    /// Whether a `-` has been written that takes something from a positive
    /// number, which is still not negative if that is a 1.
    is_lessened: bool,
    /// Whether it is an `x -= ...`, where all of the right side is taken away.
    is_changed: bool,
    /// Whether it is more than `<operand> [<operator> <operand>]`.
    is_long: bool,
}

impl Default for Sum {
    fn default() -> Self {
        Self {
            least: Number::Positive,
            hoped: Number::Positive,
            has_positive: false,
            is_added: true,
            first: None,
            operator: None,
            constant: None,
            operands: 0,
            is_lessened: false,
            is_changed: false,
            is_long: false,
        }
    }
}

impl Sum {
    pub fn literal(&mut self, text: &str) {
        if self.is_lessened && text == "1" {
            self.is_lessened = false;
            self.lessen();
        } else {
            self.add(Number::of(text), false);
        }

        if self.operands == 2 {
            self.constant = text.parse().ok();
        }
    }

    /// A variable. `is_target` says that it is the one being assigned.
    pub fn operand(&mut self, number: Number, source: Option<Source>, is_target: bool) {
        self.add(number, is_target);

        if self.operands == 1 {
            self.first = source.map(|source| (source, number));
        }
    }

    fn add(&mut self, number: Number, is_target: bool) {
        let hoped = match is_target {
            true => number.and(Number::Natural),
            false => number,
        };

        if std::mem::take(&mut self.is_lessened) {
            self.spoil();
        }

        self.least = self.least.or(number);
        self.hoped = self.hoped.or(hoped);
        self.has_positive |= number == Number::Positive;
        self.operands += 1;
    }

    pub fn operator(&mut self, text: &str) {
        let operator = text.trim();

        let is_first = self.operands == 1 && self.operator.is_none();
        let was_lessened = self.operator.as_deref() == Some("-");

        if was_lessened && self.is_changed {
            self.spoil();
        }

        self.is_added &= operator == "+";
        self.is_long |= self.operands != 1 || self.operator.is_some();
        self.operator = Some(operator.to_string());

        match operator {
            "-" if is_first && self.least == Number::Positive => self.is_lessened = true,
            "-" | "<<" | "**" => self.spoil(),
            // What binds closer takes the 1 for itself.
            "*" | "/" | "%" if was_lessened => self.spoil(),
            _ => {}
        }
    }

    /// `x += `, of which the right side comes next.
    pub fn change(&mut self, operator: &str) {
        self.operator(operator);
        self.is_changed = true;
    }

    /// `- 1`, after something positive.
    pub fn lessen(&mut self) {
        self.least = self.least.or(Number::Natural);
        self.hoped = self.hoped.or(Number::Natural);
        self.is_added = false;
        self.operands += 1;
    }

    /// Something that may leave any integer.
    pub fn spoil(&mut self) {
        self.least = Number::Integer;
        self.hoped = Number::Integer;
        self.is_long = true;
    }

    /// A bracket, a condition, or anything else that makes a test of it that is
    /// not looked into.
    pub fn lengthen(&mut self) {
        self.is_added = false;
        self.is_long = true;
    }

    pub fn result(&self) -> Number {
        match self.least {
            least if !least.is_at_least(Number::Natural) => Number::Integer,
            _ if self.is_added && self.has_positive => Number::Positive,
            _ => Number::Natural,
        }
    }

    /// Whether it is no more negative than the variable it is assigned to was.
    pub fn grows(&self) -> bool {
        self.hoped.is_at_least(Number::Natural)
    }

    /// What is learned where this is true, and where it is not.
    pub fn learned(&self) -> Option<(Source, Number, Number)> {
        let (source, number) = self.first.clone()?;

        if self.is_long {
            return None;
        }

        let (operator, constant) = match &self.operator {
            // `((n))` asks whether it is zero.
            None => ("!=", 0),
            Some(operator) => (operator.as_str(), self.constant?),
        };

        Some((
            source,
            number.compared(operator, constant),
            number.compared(opposite(operator)?, constant),
        ))
    }
}

/// The comparison that is true where `operator` is not.
pub fn opposite(operator: &str) -> Option<&'static str> {
    Some(match operator {
        "==" => "!=",
        "!=" => "==",
        "<" => ">=",
        ">=" => "<",
        ">" => "<=",
        "<=" => ">",
        _ => return None,
    })
}
