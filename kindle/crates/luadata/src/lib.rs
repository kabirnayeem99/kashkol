//! Reads the tables KOReader writes with `dump.lua` (`return { ... }`).
//!
//! Nothing is ever executed: only literals are accepted, so a hand-written file
//! that computes its values is rejected. Input size, nesting and the number of
//! values are all bounded, and unwanted top-level keys are checked but not stored.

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
    let table = parser.table(1, true, &mut |key, is_nil| {
        has_entries |= !is_nil;
        matches!(key, Key::String(name) if keep(name))
    })?;
    parser.skip_blank()?;
    if parser.at < source.len() {
        return parser.fail("text after the table");
    }
    Ok(Document { table, has_entries })
}

struct Parser<'a> {
    source: &'a [u8],
    at: usize,
    limits: Limits,
    values: u32,
}

impl<'a> Parser<'a> {
    fn fail<T>(&self, reason: &'static str) -> Result<T, Error> {
        Err(Error {
            offset: self.at,
            reason,
        })
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    fn rest(&self) -> &'a [u8] {
        &self.source[self.at..]
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() != Some(byte) {
            return self.fail("unexpected character");
        }
        self.at += 1;
        Ok(())
    }

    fn skip_blank(&mut self) -> Result<(), Error> {
        loop {
            if self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.at += 1;
            } else if self.rest().starts_with(b"--[[") {
                let Some(end) = self.rest().windows(2).position(|w| w == b"]]") else {
                    return self.fail("unterminated comment");
                };
                self.at += end + 2;
            } else if self.rest().starts_with(b"--") {
                while self.peek().is_some_and(|c| c != b'\n') {
                    self.at += 1;
                }
            } else {
                return Ok(());
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let rest = self.rest();
        let len = rest
            .iter()
            .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
            .unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    /// The body of a table after its `{`. `wanted` decides which entries are stored.
    fn table(
        &mut self,
        depth: u32,
        build: bool,
        wanted: &mut dyn FnMut(&Key, bool) -> bool,
    ) -> Result<Table, Error> {
        if depth > self.limits.max_depth {
            return self.fail("tables nested too deeply");
        }
        let mut table = Table::default();
        loop {
            self.skip_blank()?;
            if self.peek() == Some(b'}') {
                self.at += 1;
                return Ok(table);
            }
            self.expect(b'[')?;
            self.skip_blank()?;
            let key = match self.value(depth, true)? {
                Some(Value::Bool(b)) => Key::Bool(b),
                Some(Value::Number(n)) if !n.is_nan() => Key::Number(n),
                Some(Value::String(s)) => Key::String(s),
                _ => return self.fail("unsupported key"),
            };
            self.skip_blank()?;
            self.expect(b']')?;
            self.skip_blank()?;
            self.expect(b'=')?;
            self.skip_blank()?;
            let is_nil = self.rest().starts_with(b"nil");
            let store = build && wanted(&key, is_nil);
            let value = self.value(depth, store)?;
            if store {
                table.entries.push((key, value));
            }
            self.skip_blank()?;
            if self.peek() == Some(b',') {
                self.at += 1;
            } else if self.peek() != Some(b'}') {
                return self.fail("expected `,` or `}`");
            }
        }
    }

    /// `None` is Lua's `nil`, or a value that was checked but not built.
    fn value(&mut self, depth: u32, build: bool) -> Result<Option<Value>, Error> {
        self.values += 1;
        if self.values > self.limits.max_values {
            return self.fail("too many values");
        }
        match self.peek() {
            Some(b'{') => {
                self.at += 1;
                let table = self.table(depth + 1, build, &mut |_, _| true)?;
                Ok(build.then_some(Value::Table(table)))
            }
            Some(b'"') => {
                let text = self.string(build)?;
                Ok(build.then(|| Value::String(text.into_boxed_slice())))
            }
            Some(b'-' | b'0'..=b'9') => {
                let number = self.number()?;
                Ok(number.filter(|_| build).map(Value::Number))
            }
            _ => match self.word() {
                b"true" => Ok(build.then_some(Value::Bool(true))),
                b"false" => Ok(build.then_some(Value::Bool(false))),
                // `dump` writes infinity and NaN as bare names, which Lua reads as unset globals.
                b"nil" | b"inf" | b"nan" => Ok(None),
                _ => self.fail("unsupported value"),
            },
        }
    }

    fn number(&mut self) -> Result<Option<f64>, Error> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        let digits = |p: &mut Self| {
            let from = p.at;
            while p.peek().is_some_and(|c| c.is_ascii_digit()) {
                p.at += 1;
            }
            p.at > from
        };
        if !digits(self) {
            return self.fail("unsupported number");
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            digits(self);
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !digits(self) {
                return self.fail("unsupported number");
            }
        }
        std::str::from_utf8(&self.source[start..self.at])
            .ok()
            .and_then(|text| text.parse().ok())
            .map(Some)
            .map_or_else(|| self.fail("unsupported number"), Ok)
    }

    /// A string as `%q` writes it.
    fn string(&mut self, build: bool) -> Result<Vec<u8>, Error> {
        self.expect(b'"')?;
        let mut text = Vec::new();
        loop {
            let Some(mut byte) = self.peek() else {
                return self.fail("unterminated string");
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(text),
                b'\n' | b'\r' | 0 => return self.fail("raw control character in string"),
                b'\\' => byte = self.escape()?,
                _ => {}
            }
            if build {
                text.push(byte);
            }
        }
    }

    fn escape(&mut self) -> Result<u8, Error> {
        // ASCII control characters, and the base of a numbered escape.
        const BEL: u8 = 7;
        const BS: u8 = 8;
        const FF: u8 = 12;
        const VT: u8 = 11;
        const DECIMAL: u32 = 10;
        let Some(byte) = self.peek() else {
            return self.fail("unterminated string");
        };
        self.at += 1;
        Ok(match byte {
            b'\\' | b'"' | b'\'' | b'\n' => byte,
            b'a' => BEL,
            b'b' => BS,
            b'f' => FF,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'v' => VT,
            b'0'..=b'9' => {
                let mut code = u32::from(byte - b'0');
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'9') = self.peek() else {
                        break;
                    };
                    code = code * DECIMAL + u32::from(digit - b'0');
                    self.at += 1;
                }
                u8::try_from(code).or_else(|_| self.fail("escape out of range"))?
            }
            _ => return self.fail("unsupported escape"),
        })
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
