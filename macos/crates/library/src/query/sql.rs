//! The SQL condition on `books` that a search asks the database with.

use super::date::{Date, Day};
use super::field::Field;
use super::grammar::{parse, Node};
use super::matching::{
    custom_bool, custom_date, custom_number, custom_texts, has_custom, identifier, without_markup,
};
use super::meaning::Test;
use super::number::{Number, Op};
use crate::error::Result;
use crate::fold::for_search;
use crate::model::CustomValue;
use crate::store;
use crate::values::HalfStars;
use rusqlite::{types::Value, Connection};
use std::collections::HashMap;
use std::rc::Rc;

const ALL_COLUMNS: [&str; 4] = ["find_title", "find_authors", "find_tags", "find_series"];

impl Op {
    fn sql(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
        }
    }
}

type Rows = Rc<Vec<(i64, String)>>;

struct Sql<'a> {
    conn: &'a Connection,
    values: Vec<Value>,
    words: HashMap<String, usize>,
    /// What was fetched and folded already, by statement
    fetched: HashMap<String, Rows>,
}

impl Sql<'_> {
    fn bind(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("?{}", self.values.len())
    }

    fn node(&mut self, node: &Node) -> Result<String> {
        Ok(match node {
            Node::Test(test) => self.test(test)?,
            Node::Not(node) => format!("(NOT {})", self.node(node)?),
            Node::And(nodes) => self.nodes(nodes, "AND")?,
            Node::Or(nodes) => self.nodes(nodes, "OR")?,
        })
    }

    /// Halved again and again, as a long chain would be too deep for SQLite
    fn nodes(&mut self, nodes: &[Node], operator: &str) -> Result<String> {
        if let [node] = nodes {
            return self.node(node);
        }
        let (first, second) = nodes.split_at(nodes.len() / 2);
        let first = self.nodes(first, operator)?;
        let second = self.nodes(second, operator)?;
        Ok(format!("({first} {operator} {second})"))
    }

    fn rows(&mut self, sql: String, fold: impl Fn(String) -> Vec<String>) -> Result<Rows> {
        if let Some(rows) = self.fetched.get(&sql) {
            return Ok(rows.clone());
        }
        let raw: Vec<(i64, String)> = self
            .conn
            .prepare(&sql)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let rows: Rows = Rc::new(
            raw.into_iter()
                .flat_map(|(id, value)| fold(value).into_iter().map(move |v| (id, v)))
                .collect(),
        );
        self.fetched.insert(sql, rows.clone());
        Ok(rows)
    }

    fn custom(&mut self, id: i64) -> Result<Rows> {
        self.rows(
            format!("SELECT book_id, value FROM custom_values WHERE column_id = {id}"),
            |json| vec![json],
        )
    }

    fn custom_text(&mut self, id: i64) -> Result<Rows> {
        self.rows(
            format!("SELECT book_id, value FROM custom_values WHERE column_id = {id} -- as text"),
            |json| custom_texts(&json),
        )
    }

    fn test(&mut self, test: &Test) -> Result<String> {
        Ok(match test {
            Test::Word(term) => {
                let next = self.values.len() + 1;
                let at = *self.words.entry(term.text.clone()).or_insert(next);
                if at == next {
                    self.values.push(Value::Text(term.text.clone()));
                }
                let columns = match &term.column {
                    Some(column) => std::slice::from_ref(column),
                    None => &ALL_COLUMNS[..],
                };
                let tests: Vec<String> = columns
                    .iter()
                    .map(|c| format!("instr({c}, ?{at}) > 0"))
                    .collect();
                format!("({})", tests.join(" OR "))
            }
            Test::Has(field, truth) => {
                let has = self.has(field)?;
                if *truth {
                    has
                } else {
                    format!("(NOT {has})")
                }
            }
            Test::Text(field, wanted) => {
                let folded = |v: String| vec![for_search(&v)];
                let rows = match field {
                    Field::Publisher => self.rows(
                        "SELECT id, publisher FROM books WHERE publisher IS NOT NULL".into(),
                        folded,
                    )?,
                    Field::Description => self.rows(
                        "SELECT id, description FROM books WHERE description IS NOT NULL".into(),
                        |v| vec![for_search(&without_markup(&v))],
                    )?,
                    Field::Format => {
                        let rows = self.rows(
                            "SELECT book_id, format FROM files WHERE missing = 0".into(),
                            folded,
                        )?;
                        // Exactly, or azw would find azw3 too
                        return Ok(among(&rows, |v| v == wanted.text));
                    }
                    Field::Custom(id, _) => self.custom_text(*id)?,
                    _ => self.rows(
                        "SELECT book_id, text || ' ' || ifnull(note, '') FROM highlights".into(),
                        folded,
                    )?,
                };
                among(&rows, |v| wanted.matches(v))
            }
            Test::Identifier(kind, wanted) => {
                let Some(wanted) = wanted else {
                    let kind_at = self.bind(Value::Text(kind.clone()));
                    return Ok(format!(
                        "books.id IN (SELECT book_id FROM identifiers WHERE type = {kind_at})"
                    ));
                };
                let rows: Vec<(i64, String)> = self
                    .conn
                    .prepare_cached("SELECT book_id, value FROM identifiers WHERE type = ?1")?
                    .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                among(&rows, identifier(wanted))
            }
            Test::Language(codes) => {
                let codes: Vec<String> = codes
                    .iter()
                    .map(|c| self.bind(Value::Text(c.clone())))
                    .collect();
                format!(
                    "books.id IN (SELECT book_id FROM languages WHERE value IN ({}))",
                    codes.join(", ")
                )
            }
            Test::Status(status) => {
                let status = self.bind(Value::Text(status.name().into()));
                format!(
                    "ifnull((SELECT status FROM reading WHERE book_id = books.id), 'unread') = {status}"
                )
            }
            Test::Number(kind, op, n, decimals) => {
                let mut value = column(*kind).to_owned();
                let n = HalfStars::count_if(*kind == Number::Rating, *n);
                if *kind == Number::Progress && matches!(op, Op::Eq | Op::Ne) {
                    value = format!("round({value}, {decimals})");
                }
                let n = self.bind(Value::Real(n));
                match op {
                    Op::Ne => format!("(NOT ifnull({value} = {n}, 0))"),
                    op => format!("ifnull({value} {} {n}, 0)", op.sql()),
                }
            }
            Test::Date(kind, op, day) => {
                let value = match kind {
                    Date::Published => "books.pubdate",
                    Date::Added => "date(books.added_at, 'unixepoch', 'localtime')",
                    Date::Modified => "date(books.modified_at, 'unixepoch', 'localtime')",
                    Date::LastRead => "(SELECT last_read FROM reading WHERE book_id = books.id)",
                };
                let day = self.day(day)?;
                let day = self.bind(Value::Text(day));
                // At the precision typed, or that of the book's date if coarser
                let length = format!("min(length({value}), length({day}), 10)");
                let compare = |op: Op| {
                    format!(
                        "substr({value}, 1, {length}) {} substr({day}, 1, {length})",
                        op.sql()
                    )
                };
                let equal = format!("ifnull(substr({value}, 1, length({day})) = {day}, 0)");
                match op {
                    Op::Eq => equal,
                    Op::Ne => format!("(NOT {equal})"),
                    op => format!("ifnull({}, 0)", compare(*op)),
                }
            }
            Test::CustomNumber(id, op, n) => {
                let rows = self.custom(*id)?;
                let found = among(&rows, |json| custom_number(json, *op, *n));
                if *op == Op::Ne {
                    format!("(NOT {found})")
                } else {
                    found
                }
            }
            Test::CustomBool(id, wanted) => {
                let rows = self.custom(*id)?;
                let found = among(&rows, |json| custom_bool(json, wanted.unwrap_or(true)));
                match wanted {
                    Some(_) => found,
                    None => format!("(NOT {found})"),
                }
            }
            Test::CustomDate(id, op, day) => {
                let day = self.day(day)?;
                let rows = self.custom(*id)?;
                let mut dates = Vec::new();
                for (book, json) in rows.iter() {
                    let Ok(CustomValue::Date(date)) = serde_json::from_str(json) else {
                        continue;
                    };
                    // calibre keeps times in UTC
                    let local: Option<String> = if date.contains('+') || date.ends_with('Z') {
                        self.conn
                            .prepare_cached("SELECT date(?1, 'localtime')")?
                            .query_row([&date], |r| r.get(0))?
                    } else {
                        None
                    };
                    dates.push((*book, local.unwrap_or(date)));
                }
                let found = among(&dates, |date| custom_date(date, *op, &day));
                if *op == Op::Ne {
                    format!("(NOT {found})")
                } else {
                    found
                }
            }
        })
    }

    fn day(&self, day: &Day) -> Result<String> {
        Ok(match day {
            Day::At(day) => day.clone(),
            Day::DaysAgo(days) => {
                let found: Option<String> = self
                    .conn
                    .prepare_cached("SELECT date('now', 'localtime', ?1)")?
                    .query_row([format!("-{days} days")], |r| r.get(0))?;
                // Longer ago than SQLite's calendar goes
                found.unwrap_or_else(|| "0000-01-01".into())
            }
        })
    }

    fn has(&mut self, field: &Field) -> Result<String> {
        let in_table = |table: &str| format!("books.id IN (SELECT book_id FROM {table})");
        Ok(match field {
            Field::Column("find_title") => "books.title != ''".into(),
            Field::Column("find_authors") => in_table("authors"),
            Field::Column("find_tags") => in_table("tags"),
            Field::Column(_) => "(books.series IS NOT NULL)".into(),
            Field::Publisher => "(ifnull(books.publisher, '') != '')".into(),
            Field::Language => in_table("languages"),
            Field::Format => in_table("files WHERE missing = 0"),
            Field::Identifier => in_table("identifiers"),
            Field::Isbn => in_table("identifiers WHERE type = 'isbn'"),
            Field::Description => "(ifnull(books.description, '') != '')".into(),
            Field::Status => in_table("reading WHERE status != 'unread'"),
            Field::Cover => "(books.cover IS NOT NULL)".into(),
            Field::Number(Number::Highlights) => in_table("highlights"),
            Field::Number(kind) => format!("({} IS NOT NULL)", column(*kind)),
            Field::Date(Date::Published) => "(books.pubdate IS NOT NULL)".into(),
            // Every book was added and changed some time
            Field::Date(Date::Added | Date::Modified) => "1".into(),
            Field::Date(Date::LastRead) => in_table("reading WHERE last_read IS NOT NULL"),
            Field::Custom(id, _) => {
                let rows = self.custom(*id)?;
                among(&rows, has_custom)
            }
        })
    }
}

fn column(number: Number) -> &'static str {
    match number {
        Number::Rating => "books.rating",
        Number::Progress => "(SELECT percent FROM reading WHERE book_id = books.id)",
        Number::Pages => "books.pages",
        Number::Words => "books.words",
        Number::SeriesIndex => "books.series_index",
        Number::Highlights => "(SELECT count(*) FROM highlights WHERE book_id = books.id)",
    }
}

fn among(rows: &[(i64, String)], wanted: impl Fn(&str) -> bool) -> String {
    let ids: Vec<String> = rows
        .iter()
        .filter(|(_, value)| wanted(value))
        .map(|(id, _)| id.to_string())
        .collect();
    format!("books.id IN ({})", ids.join(","))
}

/// The condition and its parameters, numbered from 1
pub(crate) fn search_condition(conn: &Connection, query: &str) -> Result<(String, Vec<Value>)> {
    let custom: Vec<(i64, String, String)> = if query.contains('#') {
        store::custom_columns(conn)?
            .into_iter()
            .map(|(id, c)| (id, c.label, c.datatype))
            .collect()
    } else {
        Vec::new()
    };
    let Some(node) = parse(query, &custom) else {
        return Ok(("1".into(), Vec::new()));
    };
    let mut sql = Sql {
        conn,
        values: Vec::new(),
        words: HashMap::new(),
        fetched: HashMap::new(),
    };
    let condition = sql.node(&node)?;
    Ok((condition, sql.values))
}
