//! What a written word asks of the books: the test its field and value stand for.

use super::date::{date, Date, Day};
use super::field::{field, Columns, Field};
use super::language::language_codes;
use super::number::{comparison, number, Number, Op};
use super::words::{half_typed, is_quote, plain};
use crate::fold::for_search;
use crate::model::ReadingStatus;
use crate::values::HalfStars;

#[derive(Debug, PartialEq)]
pub(super) struct Term {
    pub(super) column: Option<&'static str>,
    pub(super) text: String,
}

#[derive(Debug, PartialEq)]
pub(super) struct Text {
    /// Folded
    pub(super) text: String,
    pub(super) exact: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Test {
    Word(Term),
    Has(Field, bool),
    Text(Field, Text),
    Identifier(String, Option<Text>),
    Language(Vec<String>),
    Status(ReadingStatus),
    Number(Number, Op, f64, usize),
    Date(Date, Op, Day),
    CustomNumber(i64, Op, f64),
    /// `None` for all that are not true, with or without a value
    CustomBool(i64, Option<bool>),
    CustomDate(i64, Op, Day),
}

/// `None` for what says nothing yet
fn word(column: Option<&'static str>, value: &str) -> Option<Test> {
    let value = value.trim_matches(is_quote);
    let (exact, value) = match value.strip_prefix('=') {
        Some(rest) if column.is_some() => (true, rest),
        _ => (false, value),
    };
    let folded = for_search(value);
    if folded.is_empty() {
        return None;
    }
    let text = if exact {
        format!("\n{folded}\n")
    } else {
        folded
    };
    Some(Test::Word(Term { column, text }))
}

fn text(value: &str) -> Option<Text> {
    let value = value.trim_matches(is_quote);
    let (exact, value) = match value.strip_prefix('=') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let text = for_search(value);
    (!text.is_empty()).then_some(Text { text, exact })
}

/// What a value means to a field
pub(super) enum Meaning {
    Test(Test),
    Unfinished,
    Nonsense,
}

pub(super) fn test(written: &str, custom: &Columns) -> Option<Test> {
    let Some((field, value)) = written
        .split_once(':')
        .and_then(|(prefix, value)| Some((field(prefix, custom)?, value)))
    else {
        return word(None, written);
    };
    match meaning(field, value) {
        Meaning::Test(test) => Some(test),
        Meaning::Unfinished => None,
        Meaning::Nonsense => word(None, written),
    }
}

fn meaning(field: Field, value: &str) -> Meaning {
    use Meaning::{Nonsense, Unfinished};
    let quoted = value.starts_with(is_quote);
    let simple = plain(value);
    if simple.is_empty() || simple == "=" {
        return Unfinished;
    }
    let truth = match simple.as_str() {
        "true" if !quoted => Some(true),
        "false" if !quoted => Some(false),
        _ => None,
    };
    if let Some(truth) = truth {
        return Meaning::Test(match field {
            Field::Custom(id, datatype) if datatype == "bool" => {
                Test::CustomBool(id, truth.then_some(true))
            }
            field => Test::Has(field, truth),
        });
    }
    let found = |test: Option<Test>| test.map_or(Unfinished, Meaning::Test);
    match field {
        Field::Column(column) => found(word(Some(column), value)),
        Field::Publisher | Field::Format | Field::Description => {
            found(text(value).map(|t| Test::Text(field, t)))
        }
        Field::Isbn => found(text(value).map(|t| Test::Identifier("isbn".into(), Some(t)))),
        Field::Identifier => {
            let value = value.trim_matches(is_quote);
            let (kind, rest) = value.split_once(':').unwrap_or((value, ""));
            let kind = kind.trim_start_matches('=').to_lowercase();
            if kind.is_empty() {
                Unfinished
            } else {
                Meaning::Test(Test::Identifier(kind, text(rest)))
            }
        }
        Field::Language => match text(value) {
            None => Unfinished,
            Some(t) => {
                language_codes(&t.text).map_or(Nonsense, |c| Meaning::Test(Test::Language(c)))
            }
        },
        Field::Status => {
            let name: String = simple
                .chars()
                .filter(|c| !matches!(c, ' ' | '_' | '-' | '='))
                .collect();
            match name.as_str() {
                "unread" => Meaning::Test(Test::Status(ReadingStatus::Unread)),
                "reading" => Meaning::Test(Test::Status(ReadingStatus::Reading)),
                "finished" => Meaning::Test(Test::Status(ReadingStatus::Finished)),
                "onhold" => Meaning::Test(Test::Status(ReadingStatus::SetAside)),
                _ if half_typed(&name, &["unread", "reading", "finished", "onhold"]) => Unfinished,
                _ => Nonsense,
            }
        }
        Field::Cover if half_typed(&simple, &["true", "false"]) => Unfinished,
        Field::Cover => Nonsense,
        Field::Number(kind) => {
            let (op, rest) = comparison(&simple);
            match (number(rest), kind) {
                _ if rest.is_empty() => Unfinished,
                (Some((n, decimals)), _) => Meaning::Test(Test::Number(kind, op, n, decimals)),
                _ if half_typed(&simple, &["true", "false"]) => Unfinished,
                (None, Number::Highlights) => {
                    found(text(value).map(|t| Test::Text(Field::Number(kind), t)))
                }
                (None, _) => Nonsense,
            }
        }
        Field::Date(kind) => date(&simple, |op, day| Test::Date(kind, op, day)),
        Field::Custom(id, datatype) => match datatype.as_str() {
            "int" | "float" | "rating" => {
                let (op, rest) = comparison(&simple);
                match number(rest) {
                    _ if rest.is_empty() => Unfinished,
                    Some((n, _)) => {
                        let n = HalfStars::count_if(datatype == "rating", n);
                        Meaning::Test(Test::CustomNumber(id, op, n))
                    }
                    None if half_typed(&simple, &["true", "false"]) => Unfinished,
                    None => Nonsense,
                }
            }
            "bool" => match simple.as_str() {
                "yes" => Meaning::Test(Test::CustomBool(id, Some(true))),
                "no" => Meaning::Test(Test::CustomBool(id, Some(false))),
                _ if half_typed(&simple, &["true", "false", "yes", "no"]) => Unfinished,
                _ => Nonsense,
            },
            "datetime" => date(&simple, |op, day| Test::CustomDate(id, op, day)),
            _ => found(text(value).map(|t| Test::Text(Field::Custom(id, datatype), t))),
        },
    }
}
