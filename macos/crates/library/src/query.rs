//! The words of the search box, as far as they go like calibre's, turned into an
//! SQL condition on `books`. Never fails on what is typed: what is unfinished is
//! left out, what makes no sense is searched for as it stands.

use crate::error::Result;
use crate::fold::for_search;
use crate::model::{CustomValue, ReadingStatus};
use crate::{store, values::HalfStars};
use kashkol_epub::three_letter_code;
use rusqlite::{types::Value, Connection};
use std::collections::HashMap;
use std::rc::Rc;

const ALL_COLUMNS: [&str; 4] = ["find_title", "find_authors", "find_tags", "find_series"];
/// Deeper brackets are ignored, as SQLite limits how deep a condition may be
const MAX_DEPTH: usize = 32;
/// SQLite takes 32766 parameters
const MAX_WORDS: usize = 10_000;

#[derive(Debug, PartialEq)]
struct Term {
    column: Option<&'static str>,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    Rating,
    Progress,
    Pages,
    Words,
    SeriesIndex,
    Highlights,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Date {
    Published,
    Added,
    Modified,
    LastRead,
}

#[derive(Debug, Clone, PartialEq)]
enum Field {
    /// title, authors, tags or series, in their folded columns
    Column(&'static str),
    Publisher,
    Language,
    Format,
    Identifier,
    Isbn,
    Description,
    Status,
    Cover,
    Number(Number),
    Date(Date),
    Custom(i64, String),
}

#[derive(Debug, PartialEq)]
enum Day {
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`
    At(String),
    DaysAgo(u32),
}

#[derive(Debug, PartialEq)]
struct Text {
    /// Folded
    text: String,
    exact: bool,
}

#[derive(Debug, PartialEq)]
enum Test {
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

#[derive(Debug, PartialEq)]
enum Node {
    Test(Test),
    Not(Box<Node>),
    And(Vec<Node>),
    Or(Vec<Node>),
}

#[derive(Debug)]
enum Token {
    Open,
    Close,
    Word(String),
}

/// id, label and datatype
type Columns = [(i64, String, String)];

fn field(prefix: &str, custom: &Columns) -> Option<Field> {
    let prefix = prefix.to_lowercase();
    if let Some(label) = prefix.strip_prefix('#') {
        return custom
            .iter()
            .find(|(_, l, _)| l.to_lowercase() == label)
            .map(|(id, _, datatype)| Field::Custom(*id, datatype.clone()));
    }
    Some(match prefix.as_str() {
        "title" => Field::Column("find_title"),
        "author" | "authors" => Field::Column("find_authors"),
        "tag" | "tags" => Field::Column("find_tags"),
        "series" => Field::Column("find_series"),
        "publisher" => Field::Publisher,
        "language" | "languages" => Field::Language,
        "format" | "formats" => Field::Format,
        "identifier" | "identifiers" => Field::Identifier,
        "isbn" => Field::Isbn,
        "description" | "comments" => Field::Description,
        "status" => Field::Status,
        "cover" => Field::Cover,
        "highlights" => Field::Number(Number::Highlights),
        "rating" => Field::Number(Number::Rating),
        "progress" | "percent" => Field::Number(Number::Progress),
        "pages" => Field::Number(Number::Pages),
        "words" => Field::Number(Number::Words),
        "series_index" => Field::Number(Number::SeriesIndex),
        "pubdate" => Field::Date(Date::Published),
        "added" | "date" => Field::Date(Date::Added),
        "modified" => Field::Date(Date::Modified),
        "last_read" => Field::Date(Date::LastRead),
        _ => return None,
    })
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '“' | '”')
}

/// Splits at spaces outside quotes, and takes brackets off the ends of words. A
/// missing end quote ends with the text.
fn tokens(query: &str) -> Vec<Token> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in query.chars() {
        if is_quote(c) {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            words.push(String::new());
            continue;
        }
        if let Some(word) = words.last_mut() {
            word.push(c);
        }
    }
    let mut tokens = Vec::new();
    for word in words.iter().filter(|w| !w.is_empty()) {
        let body = word.trim_start_matches('(');
        tokens.extend((body.len()..word.len()).map(|_| Token::Open));
        // Brackets that pair up within the word, as in f(x), belong to it
        let (mut open, mut unpaired, mut inside) = (0usize, 0usize, false);
        for c in body.chars() {
            match c {
                c if is_quote(c) => inside = !inside,
                '(' if !inside => open += 1,
                ')' if !inside && open > 0 => open -= 1,
                ')' if !inside => unpaired += 1,
                _ => {}
            }
        }
        let closing = (body.len() - body.trim_end_matches(')').len()).min(unpaired);
        let body = &body[..body.len() - closing];
        if !body.is_empty() {
            tokens.push(Token::Word(body.to_owned()));
        }
        tokens.extend((0..closing).map(|_| Token::Close));
        if tokens.len() > MAX_WORDS {
            break;
        }
    }
    tokens.truncate(MAX_WORDS);
    tokens
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    /// Whether lower-case and, or and not are operators
    has_field: bool,
    custom: &'a Columns,
}

#[derive(PartialEq)]
enum Operator {
    And,
    Or,
    Not,
}

impl Parser<'_> {
    fn operator(&self, word: &str) -> Option<Operator> {
        let operator = match word.to_ascii_lowercase().as_str() {
            "and" => Operator::And,
            "or" => Operator::Or,
            "not" => Operator::Not,
            _ => return None,
        };
        (self.has_field || word.bytes().all(|b| b.is_ascii_uppercase())).then_some(operator)
    }

    fn any(&mut self, depth: usize) -> Option<Node> {
        let mut parts = Vec::new();
        loop {
            parts.extend(self.all(depth));
            match self.tokens.get(self.at) {
                Some(Token::Word(w)) if self.operator(w) == Some(Operator::Or) => self.at += 1,
                _ => break,
            }
        }
        join(parts, Node::Or)
    }

    /// Up to the next `or`, or the bracket that ends this group
    fn all(&mut self, depth: usize) -> Option<Node> {
        let mut parts = Vec::new();
        let mut negate = false;
        while let Some(token) = self.tokens.get(self.at) {
            let node = match token {
                Token::Close if depth > 0 => break,
                Token::Close => None,
                Token::Open => {
                    self.at += 1;
                    if depth >= MAX_DEPTH {
                        continue;
                    }
                    let node = self.any(depth + 1);
                    if matches!(self.tokens.get(self.at), Some(Token::Close)) {
                        self.at += 1;
                    }
                    parts.extend(negated(node, std::mem::take(&mut negate)));
                    continue;
                }
                Token::Word(w) => match self.operator(w) {
                    Some(Operator::Or) => break,
                    Some(operator) => {
                        negate ^= operator == Operator::Not;
                        self.at += 1;
                        continue;
                    }
                    None => test(w, self.custom).map(Node::Test),
                },
            };
            self.at += 1;
            if matches!(self.tokens.get(self.at - 1), Some(Token::Word(_))) {
                parts.extend(negated(node, std::mem::take(&mut negate)));
            }
        }
        join(parts, Node::And)
    }
}

fn negated(node: Option<Node>, negate: bool) -> Option<Node> {
    node.map(|n| if negate { Node::Not(Box::new(n)) } else { n })
}

fn join(mut parts: Vec<Node>, of: fn(Vec<Node>) -> Node) -> Option<Node> {
    match parts.len() {
        0 | 1 => parts.pop(),
        _ => Some(of(parts)),
    }
}

fn parse(query: &str, custom: &Columns) -> Option<Node> {
    let tokens = tokens(query);
    let has_field = tokens.iter().any(|t| match t {
        Token::Word(w) => w
            .split_once(':')
            .is_some_and(|(prefix, _)| field(prefix, custom).is_some()),
        _ => false,
    });
    Parser {
        tokens,
        at: 0,
        has_field,
        custom,
    }
    .any(0)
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
enum Meaning {
    Test(Test),
    Unfinished,
    Nonsense,
}

fn test(written: &str, custom: &Columns) -> Option<Test> {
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

/// ASCII digits for Arabic, Persian, Urdu and Bengali ones, without the marks
/// that set the writing direction
fn plain(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| {
            let digit = |zero: char| char::from_digit(c as u32 - zero as u32, 10);
            match c {
                '٠'..='٩' => digit('٠'),
                '۰'..='۹' => digit('۰'),
                '০'..='৯' => digit('০'),
                '٫' => Some('.'),
                '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' => None,
                '\u{2066}'..='\u{2069}' => None,
                c if is_quote(c) => None,
                c => Some(c.to_ascii_lowercase()),
            }
        })
        .collect()
}

fn half_typed(value: &str, words: &[&str]) -> bool {
    words.iter().any(|w| w.starts_with(value) && *w != value)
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

fn comparison(value: &str) -> (Op, &str) {
    for (sign, op) in [
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("!=", Op::Ne),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("=", Op::Eq),
        ("!", Op::Ne),
    ] {
        if let Some(rest) = value.strip_prefix(sign) {
            return (op, rest.trim());
        }
    }
    (Op::Eq, value.trim())
}

/// The number and how many decimals were typed
fn number(text: &str) -> Option<(f64, usize)> {
    let n: f64 = text.parse().ok().filter(|n: &f64| n.is_finite())?;
    let decimals = text.split_once('.').map_or(0, |(_, d)| d.len().min(6));
    Some((n, decimals))
}

fn date(value: &str, test: impl Fn(Op, Day) -> Test) -> Meaning {
    let (op, rest) = comparison(value);
    if rest.is_empty() {
        return Meaning::Unfinished;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let ago = |days: u32| Meaning::Test(test(op, Day::DaysAgo(days)));
    match rest {
        "today" => return ago(0),
        "yesterday" => return ago(1),
        _ => {}
    }
    if let Some(days) = rest.strip_suffix("daysago").filter(|d| digits(d)) {
        return days.parse().map_or(Meaning::Nonsense, ago);
    }
    let number = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let unfinished = half_typed(rest, &["today", "yesterday", "true", "false"])
        || (number > 0 && "daysago".starts_with(&rest[number..]) && number < 4);
    let parts: Vec<&str> = rest.split('-').collect();
    let part = |s: &str, max: u32| {
        (s.len() <= 2 && digits(s))
            .then(|| s.parse::<u32>().ok())
            .flatten()
            .filter(|n| (1..=max).contains(n))
    };
    let year = parts[0].len() == 4 && digits(parts[0]);
    let day = match parts[1..] {
        [] if year => Some(parts[0].to_owned()),
        [m] if year => part(m, 12).map(|m| format!("{}-{m:02}", parts[0])),
        [m, d] if year => part(m, 12)
            .zip(part(d, 31))
            .map(|(m, d)| format!("{}-{m:02}-{d:02}", parts[0])),
        _ => None,
    };
    match day {
        Some(day) => Meaning::Test(test(op, Day::At(day))),
        None if unfinished || rest.bytes().all(|b| b.is_ascii_digit() || b == b'-') => {
            Meaning::Unfinished
        }
        None => Meaning::Nonsense,
    }
}

const LANGUAGES: &str = "arabic ar azerbaijani az belarusian be bulgarian bg bengali bn bangla bn \
    বাংলা bn bosnian bs catalan ca czech cs welsh cy danish da german de greek el english en \
    esperanto eo spanish es estonian et basque eu persian fa farsi fa فارسی fa finnish fi french fr \
    irish ga galician gl gujarati gu hebrew he hindi hi croatian hr hungarian hu armenian hy \
    indonesian id icelandic is italian it japanese ja georgian ka kazakh kk kannada kn korean ko \
    kashmiri ks kurdish ku latin la lithuanian lt latvian lv macedonian mk malayalam ml \
    mongolian mn marathi mr malay ms nepali ne dutch nl norwegian no odia or oriya or punjabi pa \
    panjabi pa polish pl pashto ps pushto ps portuguese pt romanian ro russian ru sanskrit sa \
    sindhi sd sinhala si slovak sk slovenian sl albanian sq serbian sr swedish sv swahili sw \
    tamil ta telugu te tajik tg thai th turkish tr tatar tt uighur ug uyghur ug ukrainian uk \
    urdu ur اردو ur uzbek uz vietnamese vi yiddish yi chinese zh عربی ar";

/// The codes a language may be stored as, from its code or name
fn language_codes(typed: &str) -> Option<Vec<String>> {
    let mut names = LANGUAGES.split_whitespace();
    while let (Some(name), Some(two)) = (names.next(), names.next()) {
        let three = three_letter_code(two);
        if typed == for_search(name) || typed == two || typed == three {
            return Some(vec![three, two.to_owned()]);
        }
    }
    let code = (2..=3).contains(&typed.len()) && typed.bytes().all(|b| b.is_ascii_lowercase());
    code.then(|| vec![typed.to_owned()])
}

fn without_markup(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 1..];
        let is_tag = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match tag.find('>').filter(|_| is_tag) {
            Some(end) => {
                out.push(' ');
                rest = &tag[end + 1..];
            }
            None => {
                out.push('<');
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    out.replace("&nbsp;", " ")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// Letters and digits only, so that the hyphens of an ISBN do not matter
fn squeezed(folded: &str) -> String {
    folded.split_whitespace().collect()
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
            |json| {
                let texts = match serde_json::from_str(&json) {
                    Ok(CustomValue::Text(t)) => vec![without_markup(&t)],
                    Ok(CustomValue::List(list)) => list,
                    Ok(CustomValue::Series { name, .. }) => vec![name],
                    _ => Vec::new(),
                };
                texts.iter().map(|t| for_search(t)).collect()
            },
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
                let matches = |v: &str| {
                    if wanted.exact {
                        v == wanted.text
                    } else {
                        v.contains(&wanted.text)
                    }
                };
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
                among(&rows, matches)
            }
            Test::Identifier(kind, wanted) => {
                let Some(wanted) = wanted else {
                    let kind_at = self.bind(Value::Text(kind.clone()));
                    return Ok(format!(
                        "books.id IN (SELECT book_id FROM identifiers WHERE type = {kind_at})"
                    ));
                };
                let text = squeezed(&wanted.text);
                let rows: Vec<(i64, String)> = self
                    .conn
                    .prepare_cached("SELECT book_id, value FROM identifiers WHERE type = ?1")?
                    .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                among(&rows, |v| {
                    let v = squeezed(&for_search(v));
                    if wanted.exact {
                        v == text
                    } else {
                        v.contains(&text)
                    }
                })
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
                let found = among(&rows, |json| {
                    let value = match serde_json::from_str(json) {
                        Ok(CustomValue::Integer(i)) => i as f64,
                        Ok(CustomValue::Float(f)) => f,
                        _ => return false,
                    };
                    match op {
                        Op::Eq | Op::Ne => value == *n,
                        Op::Lt => value < *n,
                        Op::Le => value <= *n,
                        Op::Gt => value > *n,
                        Op::Ge => value >= *n,
                    }
                });
                if *op == Op::Ne {
                    format!("(NOT {found})")
                } else {
                    found
                }
            }
            Test::CustomBool(id, wanted) => {
                let rows = self.custom(*id)?;
                let found = among(&rows, |json| {
                    matches!(serde_json::from_str(json), Ok(CustomValue::Bool(b))
                        if b == wanted.unwrap_or(true))
                });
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
                let found = among(&dates, |date| {
                    let precise = date.get(..day.len());
                    if matches!(op, Op::Eq | Op::Ne) {
                        return precise == Some(day.as_str());
                    }
                    let length = day.len().min(date.len());
                    let (Some(a), Some(b)) = (date.get(..length), day.get(..length)) else {
                        return false;
                    };
                    match op {
                        Op::Lt => a < b,
                        Op::Le => a <= b,
                        Op::Gt => a > b,
                        _ => a >= b,
                    }
                });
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
                among(
                    &rows,
                    |json| !matches!(serde_json::from_str(json), Ok(CustomValue::List(l)) if l.is_empty()),
                )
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

#[cfg(test)]
mod tests {
    use super::*;

    fn t(column: Option<&'static str>, text: &str) -> Term {
        Term {
            column,
            text: text.to_owned(),
        }
    }

    /// The words of a search that only has words
    fn terms(query: &str) -> Vec<Term> {
        fn add(node: Node, to: &mut Vec<Term>) {
            match node {
                Node::Test(Test::Word(term)) => to.push(term),
                Node::And(nodes) => nodes.into_iter().for_each(|n| add(n, to)),
                other => panic!("not only words: {other:?}"),
            }
        }
        let mut all = Vec::new();
        if let Some(node) = parse(query, &[]) {
            add(node, &mut all);
        }
        all
    }

    #[test]
    fn queries() {
        assert_eq!(
            terms(r#"dune author:"Frank Herbert" tag:Sci-Fi"#),
            [
                t(None, "dune"),
                t(Some("find_authors"), "frank herbert"),
                t(Some("find_tags"), "sci fi")
            ]
        );
        assert_eq!(terms(r#"tag:"=Art""#), [t(Some("find_tags"), "\nart\n")]);
        assert_eq!(
            terms(r#"“two words” title:"open end"#),
            [t(None, "two words"), t(Some("find_title"), "open end")]
        );
        assert_eq!(terms("foo:bar ?? author:"), [t(None, "foo bar")]);
        assert_eq!(terms("author:كتاب"), [t(Some("find_authors"), "کتاب")]);
    }

    #[test]
    fn operators_only_where_meant() {
        let all = |words: &[&str]| words.iter().map(|w| t(None, w)).collect::<Vec<_>>();
        assert_eq!(terms("war and peace"), all(&["war", "and", "peace"]));
        assert_eq!(terms("why not me"), all(&["why", "not", "me"]));
        assert_eq!(terms("Dead Or Alive"), all(&["dead", "or", "alive"]));
        assert_eq!(
            terms(r#"tag:x "and" y"#),
            [t(Some("find_tags"), "x"), t(None, "and"), t(None, "y")]
        );
        assert_eq!(terms("war AND peace"), all(&["war", "peace"]));
        assert_eq!(terms("dune (1965)"), all(&["dune", "1965"]));
        assert_eq!(terms("f(x) (a)"), all(&["f x", "a"]));
    }

    #[test]
    fn not_before_and_before_or() {
        let w = |s: &str| Node::Test(Test::Word(t(None, s)));
        assert_eq!(
            parse("a OR b NOT c", &[]),
            Some(Node::Or(vec![
                w("a"),
                Node::And(vec![w("b"), Node::Not(Box::new(w("c")))])
            ]))
        );
        assert_eq!(
            parse("(a OR b) NOT NOT c", &[]),
            Some(Node::And(vec![Node::Or(vec![w("a"), w("b")]), w("c")]))
        );
    }
}
