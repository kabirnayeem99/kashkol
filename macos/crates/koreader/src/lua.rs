//! Reads the Lua tables KOReader saves its settings in. This is a parser for
//! plain data only: it never runs Lua, as the files come from another device.

use crate::{Error, Result};

const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Lua {
    Nil,
    Bool(bool),
    Number(f64),
    String(String),
    Table(Vec<(Lua, Lua)>),
}

impl Lua {
    pub fn get(&self, key: &str) -> Option<&Lua> {
        match self {
            Lua::Table(items) => items
                .iter()
                .find(|(k, _)| matches!(k, Lua::String(s) if s == key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Lua::String(s)) => Some(s),
            _ => None,
        }
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        match self.get(key) {
            Some(Lua::Number(n)) => Some(*n),
            _ => None,
        }
    }

    pub fn list(&self) -> Vec<&Lua> {
        self.numbered().into_iter().map(|(_, v)| v).collect()
    }

    pub fn numbered(&self) -> Vec<(f64, &Lua)> {
        let Lua::Table(items) = self else {
            return Vec::new();
        };
        let mut ans: Vec<_> = items
            .iter()
            .filter_map(|(k, v)| match k {
                Lua::Number(n) => Some((*n, v)),
                _ => None,
            })
            .collect();
        ans.sort_by(|a, b| a.0.total_cmp(&b.0));
        ans
    }
}

pub fn parse(source: &str) -> Result<Lua> {
    let mut p = Parser {
        bytes: source.as_bytes(),
        pos: 0,
    };
    p.skip_space();
    if !p.eat_word("return") {
        return p.fail("no return statement");
    }
    let ans = p.value(0)?;
    p.skip_space();
    if p.pos < p.bytes.len() {
        return p.fail("text after the end of the table");
    }
    Ok(ans)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn fail<T>(&self, message: &str) -> Result<T> {
        Err(Error::Sidecar(format!("{message} at byte {}", self.pos)))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        loop {
            while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.pos += 1;
            }
            if !self.bytes[self.pos..].starts_with(b"--") {
                return;
            }
            while self.peek().is_some_and(|c| c != b'\n') {
                self.pos += 1;
            }
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip_space();
        let found = self.peek() == Some(c);
        self.pos += usize::from(found);
        found
    }

    fn word(&mut self) -> String {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned()
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let start = self.pos;
        let found = self.word() == word;
        if !found {
            self.pos = start;
        }
        found
    }

    fn value(&mut self, depth: usize) -> Result<Lua> {
        self.skip_space();
        match self.peek() {
            Some(b'{') => self.table(depth),
            Some(b'"' | b'\'') => self.string().map(Lua::String),
            Some(c) if c.is_ascii_digit() || matches!(c, b'-' | b'.') => self.number(),
            Some(_) => match self.word().as_str() {
                "true" => Ok(Lua::Bool(true)),
                "false" => Ok(Lua::Bool(false)),
                "nil" => Ok(Lua::Nil),
                _ => self.fail("not a plain value"),
            },
            None => self.fail("unexpected end"),
        }
    }

    fn table(&mut self, depth: usize) -> Result<Lua> {
        if depth >= MAX_DEPTH {
            return self.fail("tables nested too deeply");
        }
        self.pos += 1;
        let mut items = Vec::new();
        let mut next_index = 1.0;
        loop {
            if self.eat(b'}') {
                return Ok(Lua::Table(items));
            }
            let start = self.pos;
            let key = if self.eat(b'[') {
                let key = self.value(depth + 1)?;
                if !self.eat(b']') {
                    return self.fail("expected ]");
                }
                Some(key)
            } else if self
                .peek()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            {
                Some(Lua::String(self.word()))
            } else {
                None
            };
            match key {
                Some(key) if self.eat(b'=') => {
                    let value = self.value(depth + 1)?;
                    items.push((key, value));
                }
                _ => {
                    self.pos = start;
                    let value = self.value(depth + 1)?;
                    items.push((Lua::Number(next_index), value));
                    next_index += 1.0;
                }
            }
            if !(self.eat(b',') || self.eat(b';'))
                && !{
                    self.skip_space();
                    self.peek() == Some(b'}')
                }
            {
                return self.fail("expected , or }");
            }
        }
    }

    fn number(&mut self) -> Result<Lua> {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'+' | b'.'))
        {
            self.pos += 1;
        }
        let text = String::from_utf8_lossy(&self.bytes[start..self.pos]);
        match text.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(Lua::Number(n)),
            _ => self.fail("bad number"),
        }
    }

    fn string(&mut self) -> Result<String> {
        let quote = self.bytes[self.pos];
        self.pos += 1;
        let mut ans = Vec::new();
        loop {
            let Some(c) = self.peek() else {
                return self.fail("string without an end");
            };
            self.pos += 1;
            if c == quote {
                return Ok(String::from_utf8_lossy(&ans).into_owned());
            }
            if c != b'\\' {
                ans.push(c);
                continue;
            }
            let Some(escape) = self.peek() else {
                return self.fail("string without an end");
            };
            self.pos += 1;
            match escape {
                b'n' => ans.push(b'\n'),
                b'r' => ans.push(b'\r'),
                b't' => ans.push(b'\t'),
                b'a' => ans.push(7),
                b'b' => ans.push(8),
                b'f' => ans.push(12),
                b'v' => ans.push(11),
                b'\\' | b'"' | b'\'' | b'\n' => ans.push(escape),
                b'0'..=b'9' => {
                    let mut code = u16::from(escape - b'0');
                    for _ in 0..2 {
                        let Some(d) = self.peek().filter(u8::is_ascii_digit) else {
                            break;
                        };
                        code = code * 10 + u16::from(d - b'0');
                        self.pos += 1;
                    }
                    match u8::try_from(code) {
                        Ok(byte) => ans.push(byte),
                        Err(_) => return self.fail("bad escape"),
                    }
                }
                _ => return self.fail("bad escape"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_koreader_writes() {
        let t = parse(
            "-- /mnt/us/x.sdr/metadata.epub.lua\nreturn {\n [\"a\"] = \"l1\\\nl2 \\\"q\\\" \\216\\167\",\n [2] = false, [1] = { 1, 'x', },\n b = -1.5e-3,\n}\n",
        )
        .unwrap();
        assert_eq!(t.str("a"), Some("l1\nl2 \"q\" ا"));
        assert_eq!(t.number("b"), Some(-0.0015));
        assert_eq!(t.list()[1], &Lua::Bool(false));
        assert_eq!(
            t.list()[0].list(),
            [&Lua::Number(1.0), &Lua::String("x".into())]
        );
    }

    #[test]
    fn never_accepts_code() {
        for bad in [
            "",
            "return os.execute('x')",
            "return { a = f() }",
            "return { 1 } + 1",
            "return { \"a",
            "return { [1 = 2 }",
            "return {1 2}",
            "x = {}",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse(&format!("return {}", "{".repeat(100_000))).is_err());
    }
}
