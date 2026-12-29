//! Reads and writes the tables KOReader saves with `dump.lua`
//! (`return { ... }`).
//!
//! Nothing is ever executed: only literals are accepted, so a hand-written file
//! that computes its values is rejected. Input size, nesting and the number of
//! values are all bounded.
//!
//! - [`parse_selected`]: a few wanted top-level keys, the rest checked but not
//!   stored
//! - [`edit`]: the whole table, to change and write back byte for byte

pub mod edit;
mod parse;

use parse::{Build, Parser};
use std::fmt;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_depth: u32,
    pub max_values: u32,
}

impl Default for Limits {
    fn default() -> Self {
        const MAX_BYTES: usize = 4 << 20;
        const MAX_DEPTH: u32 = 32;
        const MAX_VALUES: u32 = 200_000;
        Limits {
            max_bytes: MAX_BYTES,
            max_depth: MAX_DEPTH,
            max_values: MAX_VALUES,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Number(f64),
    String(Box<[u8]>),
    Table(Table),
}

impl Value {
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Bool(bool),
    Number(f64),
    String(Box<[u8]>),
}

/// Entries in file order. A repeated key takes its last value, as in Lua.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    entries: Vec<(Key, Option<Value>)>,
}

impl Table {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.entries
            .iter()
            .rev()
            .find(|(key, _)| matches!(key, Key::String(k) if **k == *name.as_bytes()))
            .and_then(|(_, value)| value.as_ref())
    }

    /// Entries whose value is not `nil`.
    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.entries
            .iter()
            .filter_map(|(key, value)| Some((key, value.as_ref()?)))
    }
}

#[derive(Debug)]
pub struct Document {
    pub table: Table,
    /// Whether the file's table had any entry, stored or not.
    pub has_entries: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub reason: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.reason, self.offset)
    }
}

impl std::error::Error for Error {}

pub fn parse(source: &[u8]) -> Result<Document, Error> {
    parse_selected(source, Limits::default(), |_| true)
}

/// Parses a whole file, storing only the top-level string keys `keep` accepts.
pub fn parse_selected(
    source: &[u8],
    limits: Limits,
    keep: impl Fn(&[u8]) -> bool,
) -> Result<Document, Error> {
    let mut parser = Parser {
        source,
        at: 0,
        limits,
        values: 0,
    };
    if source.len() > limits.max_bytes {
        return parser.fail("file too large");
    }
    parser.skip_blank()?;
    if parser.word() != b"return" {
        return parser.fail("expected `return`");
    }
    parser.skip_blank()?;
    parser.expect(b'{')?;
    let mut has_entries = false;
    let table = parser.table::<Read>(1, true, &mut |key, is_nil| {
        has_entries |= !is_nil;
        matches!(key, Key::String(name) if keep(name))
    })?;
    parser.skip_blank()?;
    if parser.at < source.len() {
        return parser.fail("text after the table");
    }
    Ok(Document { table, has_entries })
}

/// Builds the read view
struct Read;

impl Build for Read {
    type Key = Key;
    type Value = Value;
    type Table = Table;
    const WHOLE_TOKEN_NUMBERS: bool = false;

    fn boolean(value: bool) -> Value {
        Value::Bool(value)
    }

    fn number(value: f64) -> Value {
        Value::Number(value)
    }

    fn string(value: Vec<u8>) -> Value {
        Value::String(value.into_boxed_slice())
    }

    fn table(value: Table) -> Value {
        Value::Table(value)
    }

    fn key(value: Value) -> Option<Key> {
        match value {
            Value::Bool(b) => Some(Key::Bool(b)),
            Value::Number(n) if !n.is_nan() => Some(Key::Number(n)),
            Value::String(s) => Some(Key::String(s)),
            _ => None,
        }
    }

    fn insert(table: &mut Table, key: Key, value: Option<Value>) {
        table.entries.push((key, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: Option<&Value>) -> &[u8] {
        value.and_then(Value::as_bytes).unwrap()
    }

    #[test]
    fn reads_what_dump_writes() {
        let source = b"-- /a/b.sdr/metadata.epub.lua\nreturn {\n    [\"percent_finished\"] = 0.25,\n    [\"summary\"] = {\n        [\"status\"] = \"complete\",\n    },\n    [\"note\"] = \"a \\\"b\\\"\\\nc\\9d\\0001\",\n    [1] = -1e-05,\n    [\"loop\"] = nil --[[ LOOP:\n^------- ]],\n    [\"yes\"] = true,\n}\n";
        let table = parse(source).unwrap().table;
        assert_eq!(
            table.get("percent_finished").unwrap().as_number(),
            Some(0.25)
        );
        let summary = table.get("summary").and_then(Value::as_table).unwrap();
        assert_eq!(text(summary.get("status")), b"complete");
        assert_eq!(text(table.get("note")), b"a \"b\"\nc\td\x001");
        assert_eq!(table.get("loop"), None);
        assert_eq!(table.get("yes"), Some(&Value::Bool(true)));
    }

    #[test]
    fn skips_unwanted_keys_but_still_checks_them() {
        let source = b"return {[\"big\"] = {[1] = \"x\"}, [\"keep\"] = 1}";
        let document = parse_selected(source, Limits::default(), |k| k == b"keep").unwrap();
        assert_eq!(document.table.iter().count(), 1);
        assert!(document.has_entries);
        let broken = b"return {[\"big\"] = {[1] = os.exit()}, [\"keep\"] = 1}";
        assert!(parse_selected(broken, Limits::default(), |k| k == b"keep").is_err());
    }

    #[test]
    fn rejects_damaged_and_hostile_files() {
        for source in [
            &b""[..],
            b"\0\0\0\0",
            b"return {",
            b"return {[\"a\"] = \"unterm",
            b"return {[\"a\"] = 1} os.exit()",
            b"return os.exit()",
            b"return {a = 1}",
            b"return {[\"a\"] = -inf}",
            b"return {[\"a\"] = \"\\300\"}",
            b"return {[\"a\"] = function: 0x1}",
            b"--[[",
        ] {
            assert!(parse(source).is_err(), "{source:?}");
        }
    }

    #[test]
    fn every_truncation_is_an_error_or_harmless() {
        let source =
            b"-- x\nreturn {\n [\"a\"] = {\n  [1] = \"b\\\"\",\n },\n [\"c\"] = -2.5e+3,\n}";
        for end in 0..source.len() {
            assert!(parse(&source[..end]).is_err(), "{end}");
        }
        assert!(parse(source).is_ok());
    }

    #[test]
    fn enforces_limits() {
        let deep = format!("return {}{}", "{[1]=".repeat(100_000), "}".repeat(100_000));
        assert!(parse(deep.as_bytes()).is_err());
        let limits = Limits {
            max_values: 3,
            ..Limits::default()
        };
        assert!(parse_selected(b"return {[1]=1,[2]=2}", limits, |_| true).is_err());
        let limits = Limits {
            max_bytes: 4,
            ..Limits::default()
        };
        assert!(parse_selected(b"return {}", limits, |_| true).is_err());
        assert!(!parse(b"return {}").unwrap().has_entries);
    }
}
