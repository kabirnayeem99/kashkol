//! The tables KOReader saves with `dump.lua`, kept byte for byte so that
//! fields Kashkol does not know survive a rewrite. Nothing is ever run: only
//! literal values are accepted, and size and nesting are bounded.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::Write;

pub const MAX_BYTES: usize = 8 << 20;
const MAX_DEPTH: u32 = 32;
const MAX_VALUES: u32 = 300_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Number(f64),
    String(Vec<u8>),
    Table(Table),
}

#[derive(Clone, Debug)]
pub enum Key {
    Number(f64),
    String(Vec<u8>),
    Bool(bool),
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::String(a), Key::String(b)) => a.cmp(b),
            (Key::Bool(a), Key::Bool(b)) => a.cmp(b),
            (Key::Number(_), _) | (Key::String(_), Key::Bool(_)) => Ordering::Less,
            _ => Ordering::Greater,
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Key {}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(s.as_bytes().to_vec())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(s.into_bytes())
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Self {
        Value::Number(n)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<Table> for Value {
    fn from(t: Table) -> Self {
        Value::Table(t)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table(pub BTreeMap<Key, Value>);

impl Table {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(&Key::String(name.as_bytes().to_vec()))
    }

    /// `None` removes the entry, as `nil` does in Lua
    pub fn set(&mut self, name: &str, value: Option<Value>) {
        let key = Key::String(name.as_bytes().to_vec());
        match value {
            Some(value) => self.0.insert(key, value),
            None => self.0.remove(&key),
        };
    }

    pub fn str(&self, name: &str) -> Option<Cow<'_, str>> {
        match self.get(name) {
            Some(Value::String(s)) => Some(String::from_utf8_lossy(s)),
            _ => None,
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match self.get(name) {
            Some(Value::Number(n)) => Some(*n),
            _ => None,
        }
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name) {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        }
    }

    pub fn table(&self, name: &str) -> Option<&Table> {
        match self.get(name) {
            Some(Value::Table(t)) => Some(t),
            _ => None,
        }
    }

    /// The values with number keys, in their order
    pub fn list(&self) -> impl Iterator<Item = &Value> {
        self.0
            .iter()
            .filter(|(k, _)| matches!(k, Key::Number(_)))
            .map(|(_, v)| v)
    }

    pub fn from_list(values: impl IntoIterator<Item = Value>) -> Self {
        Self(
            values
                .into_iter()
                .zip(1u32..)
                .map(|(v, i)| (Key::Number(f64::from(i)), v))
                .collect(),
        )
    }
}

/// A whole file, `return { ... }` after any comments
pub fn parse(source: &[u8]) -> Option<Table> {
    if source.len() > MAX_BYTES {
        return None;
    }
    let mut p = Parser {
        source,
        at: 0,
        values: 0,
    };
    p.blank()?;
    if p.word() != b"return" {
        return None;
    }
    p.blank()?;
    let table = match p.value(0)? {
        Some(Value::Table(t)) => t,
        _ => return None,
    };
    p.blank()?;
    (p.at == source.len()).then_some(table)
}

struct Parser<'a> {
    source: &'a [u8],
    at: usize,
    values: u32,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn blank(&mut self) -> Option<()> {
        loop {
            let rest = &self.source[self.at..];
            if self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.at += 1;
            } else if rest.starts_with(b"--[[") {
                self.at += rest.windows(2).position(|w| w == b"]]")? + 2;
            } else if rest.starts_with(b"--") {
                self.at += rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            } else {
                return Some(());
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let rest = &self.source[self.at..];
        let len = rest
            .iter()
            .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
            .unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    /// `Some(None)` is `nil`
    fn value(&mut self, depth: u32) -> Option<Option<Value>> {
        self.values += 1;
        if self.values > MAX_VALUES {
            return None;
        }
        match self.peek()? {
            b'{' => self.table(depth + 1).map(|t| Some(Value::Table(t))),
            b'"' => self.string().map(|s| Some(Value::String(s))),
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                self.at += 1;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-'))
                {
                    // A comment may follow a number directly
                    if self.source[self.at..].starts_with(b"--") {
                        break;
                    }
                    self.at += 1;
                }
                let text = std::str::from_utf8(&self.source[start..self.at]).ok()?;
                let n: f64 = text.parse().ok()?;
                n.is_finite().then_some(Some(Value::Number(n)))
            }
            _ => match self.word() {
                b"true" => Some(Some(Value::Bool(true))),
                b"false" => Some(Some(Value::Bool(false))),
                // `dump` writes these names, which Lua reads as unset globals
                b"nil" | b"inf" | b"nan" => Some(None),
                _ => None,
            },
        }
    }

    fn table(&mut self, depth: u32) -> Option<Table> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.at += 1;
        let mut table = Table::default();
        loop {
            self.blank()?;
            if self.eat(b'}') {
                return Some(table);
            }
            if !self.eat(b'[') {
                return None;
            }
            self.blank()?;
            let key = match self.value(depth)?? {
                Value::Bool(b) => Key::Bool(b),
                // -0 and 0 are one key in Lua
                Value::Number(n) => Key::Number(n + 0.0),
                Value::String(s) => Key::String(s),
                Value::Table(_) => return None,
            };
            self.blank()?;
            if !self.eat(b']') {
                return None;
            }
            self.blank()?;
            if !self.eat(b'=') {
                return None;
            }
            self.blank()?;
            match self.value(depth)? {
                Some(value) => table.0.insert(key, value),
                None => table.0.remove(&key),
            };
            self.blank()?;
            if !self.eat(b',') && self.peek() != Some(b'}') {
                return None;
            }
        }
    }

    fn string(&mut self) -> Option<Vec<u8>> {
        self.at += 1;
        let mut text = Vec::new();
        loop {
            let mut byte = self.peek()?;
            self.at += 1;
            match byte {
                b'"' => return Some(text),
                b'\n' | b'\r' | 0 => return None,
                b'\\' => {
                    let escape = self.peek()?;
                    self.at += 1;
                    byte = match escape {
                        b'\\' | b'"' | b'\'' | b'\n' => escape,
                        b'a' => 7,
                        b'b' => 8,
                        b'f' => 12,
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        b'v' => 11,
                        b'0'..=b'9' => {
                            let mut code = u32::from(escape - b'0');
                            for _ in 0..2 {
                                let Some(d @ b'0'..=b'9') = self.peek() else {
                                    break;
                                };
                                code = code * 10 + u32::from(d - b'0');
                                self.at += 1;
                            }
                            u8::try_from(code).ok()?
                        }
                        _ => return None,
                    };
                }
                _ => {}
            }
            text.push(byte);
        }
    }
}

/// The table as `dump(data, nil, true)` writes it
pub fn dump(table: &Table) -> Vec<u8> {
    let mut out = Vec::new();
    write_table(&mut out, table, 0);
    out
}

/// A whole file, as `util.writeToFile` makes it
pub fn file(path: &str, table: &Table) -> Vec<u8> {
    let mut out = format!("-- {}\nreturn ", path.replace(['\n', '\r'], " ")).into_bytes();
    write_table(&mut out, table, 0);
    out.push(b'\n');
    out
}

fn indent(out: &mut Vec<u8>, level: usize) {
    out.resize(out.len() + 4 * level, b' ');
}

fn write_table(out: &mut Vec<u8>, table: &Table, level: usize) {
    out.push(b'{');
    for (key, value) in &table.0 {
        out.push(b'\n');
        indent(out, level + 1);
        out.push(b'[');
        match key {
            Key::Number(n) => write_number(out, *n),
            Key::String(s) => write_string(out, s),
            Key::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        }
        out.extend_from_slice(b"] = ");
        match value {
            Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
            Value::Number(n) => write_number(out, *n),
            Value::String(s) => write_string(out, s),
            Value::Table(t) => write_table(out, t, level + 1),
        }
        out.push(b',');
    }
    if !table.is_empty() {
        out.push(b'\n');
        indent(out, level);
    }
    out.push(b'}');
}

/// As LuaJIT's `%q`
fn write_string(out: &mut Vec<u8>, s: &[u8]) {
    out.push(b'"');
    for (i, &c) in s.iter().enumerate() {
        match c {
            b'"' | b'\\' | b'\n' => out.extend_from_slice(&[b'\\', c]),
            0..=31 | 127 => {
                // Three digits if a digit follows
                let width = if s.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    3
                } else {
                    1
                };
                let _ = write!(out, "\\{c:0width$}");
            }
            _ => out.push(c),
        }
    }
    out.push(b'"');
}

fn write_number(out: &mut Vec<u8>, n: f64) {
    if !n.is_finite() {
        out.extend_from_slice(b"nil");
        return;
    }
    let short = g14(n);
    // More digits than Lua prints, only where they are needed to keep the value
    let text = if short.parse() == Ok(n) {
        short
    } else {
        format!("{n:?}")
    };
    out.extend_from_slice(text.as_bytes());
}

/// C's `%.14g`, which Lua's `tostring` uses
fn g14(n: f64) -> String {
    let e = format!("{n:.13e}");
    let (mantissa, exponent) = e.split_once('e').unwrap_or((&e, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if (-4..14).contains(&exponent) {
        let decimals = usize::try_from(13 - exponent).unwrap_or(0);
        trim(&format!("{n:.decimals$}"))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa), exponent.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_luajit_writes() {
        for (n, want) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (100.0, "100"),
            (1.0 / 4.0, "0.25"),
            (1e100, "1e+100"),
            (1.5e-7, "1.5e-07"),
            (1e15, "1e+15"),
            (0.1 + 0.2, "0.30000000000000004"),
        ] {
            let mut out = Vec::new();
            write_number(&mut out, n);
            assert_eq!(out, want.as_bytes());
        }
        let mut out = Vec::new();
        write_string(&mut out, b"a\x000\x001\r\n\t\"\\\x7f\x001");
        assert_eq!(out, b"\"a\\0000\\0001\\13\\\n\\9\\\"\\\\\\127\\0001\"");
    }

    #[test]
    fn keeps_every_byte() {
        let mut t = Table::default();
        let all: Vec<u8> = (0..=255).collect();
        t.set("all", Some(Value::String(all)));
        t.set("নাম", Some("بہت می\u{200C}خواہم".into()));
        t.set("sparse", Some(Table::from_list([true.into()]).into()));
        t.0.insert(Key::Number(-3.5), Value::Number(2f64.powi(60)));
        assert_eq!(parse(&file("/a\nb", &t)).as_ref(), Some(&t));
    }

    #[test]
    fn rejects_damaged_and_hostile_files() {
        for bad in [
            &b""[..],
            b"\0\0\0\0",
            b"return {",
            b"return {[\"a\"] = \"x",
            b"return {} os.exit()",
            b"return os.exit()",
            b"return {a = 1}",
            b"return 1",
            b"return {[{}] = 1}",
            b"--[[",
        ] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
        let deep = format!("return {}{}", "{[1]=".repeat(100_000), "}".repeat(100_000));
        assert!(parse(deep.as_bytes()).is_none());
        assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_none());
        let whole = file("x", &Table::from_list(["a\"b".into(), 2.5.into()]));
        for end in 0..whole.len() - 1 {
            assert!(parse(&whole[..end]).is_none(), "{end}");
        }
    }
}
