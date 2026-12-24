//! Everything a `$` starts.
//!
//! ```text
//! <expansion> := $name | $1 | $@ | $* | $# | $? | $$ | $! | $0
//!              | ${<parameter>} | $((<arithmetic>)) | $(<commands>) | $(< file)
//!              | <(<commands>) | >(<commands>)
//! ```
//!
//! Only what has a value at this point is offered by name, which is the rule
//! the whole language is built around. The exceptions are those that exist to
//! be asked about a variable that may have none, such as `${name:-word}`; even
//! then it has to be one the script gives a value somewhere.
//!
//! Where a number has to come out, nothing is offered but what is known to
//! leave one behind.

use super::arithmetic;
use super::combinators::*;
use super::lists;
use super::tokens::*;
use super::words::{word, Style};
use crate::context::Context;
use crate::graph::{Selector, Thunk};
use crate::model::{Kind, Number, Value};
use crate::state::flow::BACKGROUND;
use crate::state::{Block, Copied, Last, Source};

/// Where an expansion stands.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    style: Style,
    /// What it has to be good for.
    wanted: Value,
    /// Whether it is a part of the word being written, rather than of some
    /// arithmetic whose result is.
    is_part: bool,
}

impl Place {
    pub fn of(style: Style) -> Self {
        let wanted = match style.is_bare() {
            true => Value::TEXT,
            // Only an integer is one word without quotes.
            false => Value::INTEGER,
        };

        Self {
            style,
            wanted,
            is_part: true,
        }
    }

    /// In a word that has to be `wanted` as a whole.
    pub fn wanting(self, wanted: Value) -> Self {
        Self { wanted, ..self }
    }

    /// Among the operands of some arithmetic.
    pub fn arithmetic(wanted: Value) -> Self {
        Self {
            style: Style::Whole,
            wanted,
            is_part: false,
        }
    }

    /// Record that the word goes on with `value`, or that it is an operand.
    /// `source` is whose value it is, where it is nothing else.
    fn add(self, context: &mut Context, value: Value, last: Last, source: Option<Source>) -> bool {
        if !self.is_part {
            return context.count(|sum| sum.operand(value.number, source, false));
        }

        let copied = context.copied(source.as_ref());

        let word = &mut context.command.word;
        let is_first = word.value.is_none();
        let was_solid = word.is_solid;

        word.add(self.fallen_apart(value), last);

        // Without quotes it may be several words, or none.
        if self.style.is_argument() && !value.is_at_least(Value::INTEGER) {
            word.is_single = false;
            word.is_solid = was_solid;
        }

        if is_first {
            word.source = source;
            word.copied = copied;
        }

        true
    }

    /// Record that any number of words go on with `value`.
    fn spread(self, context: &mut Context, value: Value) -> bool {
        context.command.word.add_spread(self.fallen_apart(value));

        true
    }

    /// Whatever falls apart leaves no empty words behind.
    fn fallen_apart(self, value: Value) -> Value {
        match self.style.is_argument() {
            true => value.filled(),
            false => value,
        }
    }

    /// A selector that adds `value`.
    fn adds(self, value: Value, last: Last) -> Selector {
        step(move |context| self.add(context, value, last, None))
    }

    fn takes_text(self) -> bool {
        self.wanted == Value::TEXT
    }

    /// Whether a name may be written without braces around it. In `{$a,b}c`
    /// the one that is read is `$ac`; quotes would keep the two apart.
    fn may_name(self) -> impl Fn(&Context) -> bool {
        let is_kept = !self.is_part || matches!(self.style, Style::Quoted { .. });

        move |context| is_kept || !context.command.word.is_braced
    }
}

/// An expansion after `lead`, which is a pattern of its own.
pub fn expansion(lead: &'static str, place: Place, next: Thunk) -> Thunk {
    let mut forms = vec![
        integers(lead, place, next.clone()),
        guard(
            place.may_name(),
            exp(
                format!(r"({lead})\$"),
                None,
                branch(vec![
                    name(place, next.clone()),
                    argument(place, Last::Name, next.clone()),
                ]),
            ),
        ),
        guard(
            move |context: &Context| has_parameter(context, place),
            exp(
                format!(r"({lead})\$\{{"),
                None,
                parameter(place, next.clone()),
            ),
        ),
    ];

    if Value::INTEGER.is_at_least(place.wanted) && place.style != Style::Setting {
        forms.push(substitution(lead, place, next.clone()));
    }

    if place.takes_text() {
        forms.push(texts(lead, place, next));
    }

    branch(forms)
}

/// Those whose value is an integer whatever they are asked about.
fn integers(lead: &'static str, place: Place, next: Thunk) -> Thunk {
    let mut forms = Vec::new();

    if Value::NATURAL.is_at_least(place.wanted) {
        forms.push(exp(
            format!(r"({lead})\$[#?]"),
            place.adds(Value::NATURAL, Last::Closed),
            next.clone(),
        ));
    }

    forms.push(exp(
        format!(r"({lead})\$\$"),
        place.adds(Value::POSITIVE, Last::Name),
        next.clone(),
    ));

    forms.push(guard(
        |context: &Context| context.flow.is_set(BACKGROUND),
        exp(
            format!(r"({lead})\$!"),
            place.adds(Value::POSITIVE, Last::Closed),
            next.clone(),
        ),
    ));

    let end = exp(
        r"[ \t]*\)\)",
        step(move |context| {
            let (value, grows) = context.end_sum();
            let is_first = context.command.word.value.is_none();

            place.add(context, value, Last::Closed, None);
            context.command.word.grows = place.is_part && is_first && grows;

            true
        }),
        next.clone(),
    );

    let wanted = match place.wanted.number {
        Number::Text => Number::Integer,
        Number::Digits => Number::Natural,
        number => number,
    };

    forms.push(exp(
        format!(r"({lead})\$\(\([ \t]*"),
        None,
        later(move || arithmetic::value(wanted, end.clone())),
    ));

    let length = |filled: Value, value: Value| {
        guard(
            move |context: &Context| has_length(context, filled),
            exp(
                format!(r"({lead})\$\{{#"),
                None,
                length(filled, place.adds(value, Last::Closed), next.clone()),
            ),
        )
    };

    // What has something in it is longer than nothing.
    forms.push(match place.wanted.number {
        Number::Positive => length(Value::FILLED, Value::POSITIVE),
        _ => length(Value::TEXT, Value::NATURAL),
    });

    branch(forms)
}

/// `name}` or `name[@]}`, of a `${#`, where it has to be `wanted`.
fn length(wanted: Value, selector: Selector, next: Thunk) -> Thunk {
    branch(vec![
        named_only(wanted, lat("}", selector.clone(), next.clone())),
        dynamic({
            let used = select(move |context, name| {
                context.rely(name, wanted);

                true
            });
            let brackets = exp(r"\[[@*]\]\}", selector, next);

            move |context: &Context| {
                context
                    .readable()
                    .filter(|(name, kind)| !kind.is_scalar() && context.can_rely(name, wanted))
                    .map(|(name, _)| lat(name, used.clone(), brackets.clone()))
                    .collect()
            }
        }),
    ])
}

fn has_length(context: &Context, wanted: Value) -> bool {
    context
        .readable()
        .any(|(name, _)| context.can_rely(name, wanted))
}

/// `$(...)`, and `$(< file)`, which is what the file holds. Where a number is
/// wanted the command has to be one that prints one.
fn substitution(lead: &'static str, place: Place, next: Thunk) -> Thunk {
    let resume = pass(
        move |context: &mut Context| {
            // Any number of them are only numbers once they are taken apart.
            let value = match context.printed.take() {
                Some(printed) if !printed.is_many => printed.value,
                Some(printed) if place.style.is_argument() => printed.value.unsure(),
                _ => Value::TEXT,
            };

            place.add(context, value, Last::Closed, None)
        },
        next.clone(),
    );

    let is_counted = !place.takes_text();

    guard(
        Context::can_substitute,
        branch(vec![
            guard(
                move |context: &Context| !is_counted || context.world.counts.can_end_anything(),
                exp(
                    format!(r"({lead})\$\([ \t\n]*"),
                    step(move |context| {
                        let block = Block::Substitution {
                            is_confined: !place.is_part || context.is_documenting(),
                            wanted: place.wanted,
                        };

                        context.open(block, resume.clone())
                    }),
                    lists::statement(),
                ),
            ),
            guard(
                move |_: &Context| place.is_part && !is_counted,
                exp(
                    format!(r"({lead})\$\([ \t]*<[ \t]*"),
                    // The word inside is not the one around it.
                    step(|context| {
                        let outer = context.command.clone();
                        context.command.outer = Some(Box::new(outer));

                        true
                    }),
                    later(move || {
                        word(
                            "",
                            Style::Single,
                            exp(
                                r"[ \t]*\)",
                                step(move |context| {
                                    let Some(outer) = context.command.outer.take() else {
                                        return false;
                                    };

                                    context.command = *outer;
                                    place.add(context, Value::TEXT, Last::Closed, None)
                                }),
                                next.clone(),
                            ),
                        )
                    }),
                ),
            ),
        ]),
    )
}

/// Those that are only good for text.
fn texts(lead: &'static str, place: Place, next: Thunk) -> Thunk {
    let mut forms = vec![
        exp(
            format!(r"({lead})\$0"),
            place.adds(Value::FILLED, Last::Name),
            next.clone(),
        ),
        exp(
            format!(r"({lead})\$\*"),
            place.adds(Value::TEXT, Last::Closed),
            next.clone(),
        ),
    ];

    if place.style.spreads() {
        forms.push(exp(
            format!(r"({lead})\$@"),
            step(move |context| place.spread(context, Value::TEXT)),
            next.clone(),
        ));
    }

    // `<(...)` and `>(...)`, which are the name of a file.
    if place.style.is_argument() {
        forms.push(guard(
            |context: &Context| context.command.word.value.is_none(),
            process(
                format!(r"({lead})[<>]"),
                pass(
                    move |context| place.add(context, Value::FILLED, Last::Closed, None),
                    next,
                ),
            ),
        ));
    }

    branch(forms)
}

/// The brackets of a process substitution, after what leads up to them.
pub fn process(lead: String, resume: Thunk) -> Thunk {
    guard(
        Context::can_substitute,
        exp(
            format!(r"{lead}\([ \t\n]*"),
            step(move |context| {
                let block = Block::Substitution {
                    is_confined: context.is_documenting(),
                    wanted: Value::TEXT,
                };

                context.open(block, resume.clone())
            }),
            lists::statement(),
        ),
    )
}

/// The name of a `$name`.
fn name(place: Place, next: Thunk) -> Thunk {
    let used = select(move |context, name| {
        let value = context.rely(name, place.wanted);
        let source = Some(Source::Variable(name.to_string()));

        place.add(context, value, Last::Name, source)
    });

    dynamic(move |context: &Context| {
        context
            .readable()
            .filter(|(name, kind)| kind.is_scalar() && context.can_rely(name, place.wanted))
            .map(|(name, _)| lat(name, used.clone(), next.clone()))
            .collect()
    })
}

/// The digit of an argument that is sure to be there.
fn argument(place: Place, last: Last, next: Thunk) -> Thunk {
    let read = select(move |context, digit| {
        let number = digit.parse().unwrap_or(usize::MAX);
        let value = context.rely_on_argument(number, place.wanted);

        context.need_argument(number)
            && place.add(context, value, last, Some(Source::Argument(number)))
    });

    given_arguments(place.wanted, read, next)
}

/// The arguments that are sure to be there and can be relied on to be `wanted`.
fn given_arguments(wanted: Value, read: Selector, next: Thunk) -> Thunk {
    dynamic(move |context: &Context| {
        (1..=context.arguments())
            .filter(|number| context.can_rely_on_argument(*number, wanted))
            .map(|number| lat(number.to_string(), read.clone(), next.clone()))
            .collect()
    })
}

/// Whether something can follow a `${`, apart from the `#`.
fn has_parameter(context: &Context, place: Place) -> bool {
    let wanted = place.wanted.unsure();

    place.takes_text()
        || context
            .readable()
            .any(|(name, kind)| kind.is_scalar() && context.can_rely(name, wanted))
        || (1..=context.arguments()).any(|number| context.can_rely_on_argument(number, wanted))
}

/// What follows `${`.
fn parameter(place: Place, next: Thunk) -> Thunk {
    let end = step(move |context| {
        let (value, source) = std::mem::take(&mut context.command.subject);

        place.add(context, value, Last::Closed, source)
    });

    let plain = lat("}", end.clone(), next.clone());
    let fallback = fallback(place, next.clone());

    let as_argument = move |wanted: Value| {
        select(move |context, digit| {
            let number = digit.parse().unwrap_or(usize::MAX);
            let value = context.rely_on_argument(number, wanted);

            context.command.subject = (value, Some(Source::Argument(number)));

            true
        })
    };

    // One that may be missing has to have something to fall back on.
    let missing = dynamic({
        let read = as_argument(place.wanted.unsure());
        let fallback = fallback.clone();

        move |context: &Context| {
            (1..=9)
                .filter(|number| context.can_rely_on_argument(*number, place.wanted.unsure()))
                .map(|number| lat(number.to_string(), read.clone(), fallback.clone()))
                .collect()
        }
    });

    if !place.takes_text() {
        let wanted = place.wanted;
        let mut forms = vec![
            readable(wanted, as_subject, plain.clone()),
            readable(wanted.unsure(), as_subject, fallback.clone()),
            doubtful(wanted.unsure(), fallback.clone()),
            argument(place, Last::Closed, lat("}", None, next.clone())),
            missing,
        ];

        // Nothing says that the element is there.
        if Number::Integer.is_at_least(wanted.number) {
            let after = match wanted.is_filled {
                true => fallback,
                false => branch(vec![plain, fallback]),
            };

            forms.push(counting_array(lat("[", None, index(lat("]", None, after)))));
        }

        return branch(forms);
    }

    let whole = branch(vec![
        plain.clone(),
        changed(place, next.clone()),
        fallback.clone(),
    ]);

    // An element may not be there, so it is no surer than any other output.
    let after_element = lat("]", None, branch(vec![plain, fallback.clone()]));

    let is_last = |filled: bool, inside: Thunk| {
        listable(|kind| kind.is_array(), filled, lat("[", None, inside))
    };

    let mut forms = vec![
        readable(Value::TEXT, as_subject, whole.clone()),
        given_arguments(
            Value::TEXT,
            select(|context, digit| {
                let number = digit.parse().unwrap_or(usize::MAX);
                context.command.subject =
                    (context.argument(number), Some(Source::Argument(number)));

                context.need_argument(number)
            }),
            whole,
        ),
        is_last(false, index(after_element.clone())),
        // Counted from the end, which an empty one does not have.
        is_last(true, lat("-1", None, after_element.clone())),
        doubtful(Value::TEXT, fallback),
        missing,
        listable(
            |kind| kind == Kind::Map,
            false,
            lat("[", None, key(after_element)),
        ),
        elements(r"\[\*\]", place, next.clone()),
    ];

    if place.style.spreads() {
        forms.push(elements(r"\[@\]", place, next.clone()));
        forms.push(guard(
            |context: &Context| context.listable().next().is_some(),
            lat("!", None, keys(place, next)),
        ));
    }

    branch(forms)
}

/// Names the script gives a value, just not surely before this point.
fn doubtful(wanted: Value, next: Thunk) -> Thunk {
    let used = select(move |context, name| {
        let value = context.rely(name, wanted);

        as_subject(context, name, value)
    });

    dynamic(move |context: &Context| {
        context
            .flow
            .kinds
            .iter()
            .filter(|(name, kind)| {
                kind.is_scalar() && !context.flow.is_set(name) && context.can_rely(name, wanted)
            })
            .map(|(name, _)| lat(name, used.clone(), next.clone()))
            .collect()
    })
}

/// `:-word}`, `:+word}`, `:?word}`, and the same without the colon.
fn fallback(place: Place, next: Thunk) -> Thunk {
    // What the variable holds, or else the word, if that is an integer too.
    let end = |fallback: Value, needs_colon: bool| {
        step(move |context| {
            let (value, source) = std::mem::take(&mut context.command.subject);
            let copied = context.copied(source.as_ref());

            // With the colon an empty one falls back as well.
            let value = match needs_colon {
                true => Value::new(value.number.or(fallback.number), fallback.is_filled),
                false => value.or(fallback),
            };

            let is_first = context.command.word.value.is_none();
            place.add(context, value, Last::Closed, None);

            if place.is_part && is_first && fallback.number != Number::Text && needs_colon {
                context.command.word.copied = copied.map(|copied| Copied {
                    otherwise: copied.otherwise.or(fallback.number),
                    ..copied
                });
            }

            true
        })
    };

    let written = |operator: &'static str, pattern: &str, value: Value, needs_colon: bool| {
        exp(
            format!(r"{operator}({pattern})\}}"),
            end(value, needs_colon),
            next.clone(),
        )
    };

    let mut numbers = Vec::new();

    for (operator, needs_colon) in [(":-", true), ("-", false)] {
        // An empty one does for nothing that has to be a number.
        if !needs_colon && !place.takes_text() {
            continue;
        }

        numbers.push(written(operator, POSITIVE, Value::POSITIVE, needs_colon));

        if Value::NATURAL.is_at_least(place.wanted) {
            numbers.push(written(operator, "0", Value::NATURAL, needs_colon));
        }

        if Value::INTEGER.is_at_least(place.wanted) {
            numbers.push(written(
                operator,
                &format!("-{POSITIVE}"),
                Value::INTEGER,
                needs_colon,
            ));
        }
    }

    if !place.takes_text() {
        return branch(numbers);
    }

    // Without the variable this one is nothing at all.
    numbers.push(exp(
        format!(r":?\+({INTEGER})\}}"),
        place.adds(Value::COUNT, Last::Closed),
        next.clone(),
    ));

    let inside = |finish: Selector| {
        Thunk::recursive(|inside| {
            let at = |last| move |context: &Context| context.command.after == last;

            let written = |last| {
                step(move |context| {
                    context.command.after = last;

                    true
                })
            };

            let name = dynamic({
                let inside = inside.clone();

                move |context: &Context| {
                    context
                        .readable()
                        .filter(|(_, kind)| kind.is_scalar())
                        .map(|(name, _)| lat(name, written(Last::Name), inside.clone()))
                        .collect()
                }
            });

            branch(vec![
                lat("}", finish, next.clone()),
                guard(
                    at(Last::Nothing),
                    node(
                        common::IndexDraft::expression(FALLBACK),
                        select(|context, text| {
                            context.command.after = Last::Literal;

                            // Those are written above, and known for what they
                            // are.
                            !Number::of(text).is_integer()
                        }),
                        inside.clone(),
                    ),
                ),
                guard(
                    at(Last::Name),
                    exp(FALLBACK_AFTER_NAME, written(Last::Literal), inside),
                ),
                given(Value::TEXT, lat("$", None, name)),
            ])
        })
    };

    let begin = || {
        step(|context| {
            context.command.after = Last::Nothing;

            true
        })
    };

    let mut forms = numbers;

    forms.push(exp(":?[-+]", begin(), inside(end(Value::TEXT, false))));

    // The script ends here if there is nothing in it.
    for (operator, has_colon) in [(r":\?", true), (r"\?", false)] {
        let kept = step(move |context| {
            let (value, source) = std::mem::take(&mut context.command.subject);
            let value = Value::new(value.number, value.is_filled || has_colon);

            place.add(context, value, Last::Closed, source)
        });

        forms.push(exp(operator, begin(), inside(kept)));
    }

    branch(forms)
}

/// The end of anything that leaves text nobody has seen.
fn changes(place: Place) -> Selector {
    place.adds(Value::TEXT, Last::Closed)
}

/// What can be done to the text of a variable.
///
/// ```text
/// :1  :1:2  : -2  :i  #pattern  ##pattern  %pattern  %%pattern
/// /pattern/text  //pattern/text  ^  ^^  ,  ,,
/// ```
fn changed(place: Place, next: Thunk) -> Thunk {
    let prefix_or_suffix = r"(##?|%%?)";

    branch(vec![
        exp(
            format!(r":({NATURAL}| -({POSITIVE}))(:({NATURAL}))?\}}"),
            changes(place),
            next.clone(),
        ),
        lat(
            ":",
            None,
            named_only(
                Value::COUNT,
                exp(format!(r"(:({NATURAL}))?\}}"), changes(place), next.clone()),
            ),
        ),
        exp(
            format!(r"{prefix_or_suffix}{}\}}", trim()),
            changes(place),
            next.clone(),
        ),
        exp(
            format!(r#"{prefix_or_suffix}"\$"#),
            None,
            named_only(Value::TEXT, exp(r#""/?\}"#, changes(place), next.clone())),
        ),
        exp(
            format!(r"//?{}(/{REPLACEMENT})?\}}", search()),
            changes(place),
            next.clone(),
        ),
        exp(r"(\^\^?|,,?)\}", changes(place), next),
    ])
}

/// `name[@]}` and `name[@]:1:2}`
fn elements(all: &'static str, place: Place, next: Thunk) -> Thunk {
    let is_spread = all.contains('@');

    listable(
        |_| true,
        false,
        exp(
            format!(r"{all}(:({NATURAL})(:({NATURAL}))?)?\}}"),
            step(move |context| {
                let (value, _) = context.command.subject;

                match is_spread {
                    // An element that is a number has something in it.
                    true if value.number.is_integer() => place.spread(context, value.filled()),
                    true => place.spread(context, value),
                    false => place.add(context, Value::TEXT, Last::Closed, None),
                }
            }),
            next,
        ),
    )
}

/// `name[@]}`, of a `${!`: the keys of a map, or the indexes of an array.
fn keys(place: Place, next: Thunk) -> Thunk {
    let names = |picks: fn(Kind) -> bool, value: Value| {
        listable(
            picks,
            false,
            exp(
                r"\[@\]\}",
                step(move |context| place.spread(context, value)),
                next.clone(),
            ),
        )
    };

    branch(vec![
        names(Kind::is_array, Value::NATURAL),
        names(|kind| kind == Kind::Map, Value::FILLED),
    ])
}

/// What an element of an array is found by, which must not be negative: that
/// counts from the end, and past it if there are not as many.
pub fn index(next: Thunk) -> Thunk {
    arithmetic::subscript(next)
}

/// What an element of a map is found by. An empty key is an error, so what may
/// be empty cannot be one.
pub fn key(next: Thunk) -> Thunk {
    let variable = |next| named_only(Value::FILLED, next);

    branch(vec![
        exp(KEY, None, next.clone()),
        given(
            Value::FILLED,
            branch(vec![
                lat("$", None, variable(next.clone())),
                lat("\"$", None, variable(lat("\"", None, next))),
            ]),
        ),
    ])
}
