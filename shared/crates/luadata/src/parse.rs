//! The grammar of what `dump` writes, once. What is made of the values is up to
//! the [`Build`] that asks.

use crate::{Error, Limits};

pub(crate) trait Build {
    type Key;
    type Value;
    type Table: Default;
    /// How numbers are read, see `Parser::number_token`
    const WHOLE_TOKEN_NUMBERS: bool;
    fn boolean(value: bool) -> Self::Value;
    fn number(value: f64) -> Self::Value;
    fn string(value: Vec<u8>) -> Self::Value;
    fn table(value: Self::Table) -> Self::Value;
    /// `None` if the value cannot be a key
    fn key(value: Self::Value) -> Option<Self::Key>;
    /// `None` is `nil`
    fn insert(table: &mut Self::Table, key: Self::Key, value: Option<Self::Value>);
}

pub(crate) struct Parser<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) at: usize,
    pub(crate) limits: Limits,
    pub(crate) values: u32,
}

impl<'a> Parser<'a> {
    pub(crate) fn fail<T>(&self, reason: &'static str) -> Result<T, Error> {
        Err(Error {
            offset: self.at,
            reason,
        })
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.source.get(self.at).copied()
    }

    fn rest(&self) -> &'a [u8] {
        &self.source[self.at..]
    }

    pub(crate) fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() != Some(byte) {
            return self.fail("unexpected character");
        }
        self.at += 1;
        Ok(())
    }

    pub(crate) fn skip_blank(&mut self) -> Result<(), Error> {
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

    pub(crate) fn word(&mut self) -> &'a [u8] {
        let rest = self.rest();
        let len = rest
            .iter()
            .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
            .unwrap_or(rest.len());
        self.at += len;
        &rest[..len]
    }

    /// The body of a table after its `{`. `wanted` decides which entries are stored.
    pub(crate) fn table<B: Build>(
        &mut self,
        depth: u32,
        build: bool,
        wanted: &mut dyn FnMut(&B::Key, bool) -> bool,
    ) -> Result<B::Table, Error> {
        if depth > self.limits.max_depth {
            return self.fail("tables nested too deeply");
        }
        let mut table = B::Table::default();
        loop {
            self.skip_blank()?;
            if self.peek() == Some(b'}') {
                self.at += 1;
                return Ok(table);
            }
            self.expect(b'[')?;
            self.skip_blank()?;
            let Some(key) = self.value::<B>(depth, true)?.and_then(B::key) else {
                return self.fail("unsupported key");
            };
            self.skip_blank()?;
            self.expect(b']')?;
            self.skip_blank()?;
            self.expect(b'=')?;
            self.skip_blank()?;
            let is_nil = self.rest().starts_with(b"nil");
            let store = build && wanted(&key, is_nil);
            let value = self.value::<B>(depth, store)?;
            if store {
                B::insert(&mut table, key, value);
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
    pub(crate) fn value<B: Build>(
        &mut self,
        depth: u32,
        build: bool,
    ) -> Result<Option<B::Value>, Error> {
        self.values += 1;
        if self.values > self.limits.max_values {
            return self.fail("too many values");
        }
        match self.peek() {
            Some(b'{') => {
                self.at += 1;
                let table = self.table::<B>(depth + 1, build, &mut |_, _| true)?;
                Ok(build.then(|| B::table(table)))
            }
            Some(b'"') => {
                let text = self.string(build)?;
                Ok(build.then(|| B::string(text)))
            }
            Some(b'-' | b'0'..=b'9') => {
                let number = if B::WHOLE_TOKEN_NUMBERS {
                    Some(self.number_token()?)
                } else {
                    self.number()?
                };
                Ok(number.filter(|_| build).map(B::number))
            }
            _ => match self.word() {
                b"true" => Ok(build.then(|| B::boolean(true))),
                b"false" => Ok(build.then(|| B::boolean(false))),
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

    /// Everything that can belong to a number, read as one: stricter about an
    /// endless number, freer about how one is written
    fn number_token(&mut self) -> Result<f64, Error> {
        let start = self.at;
        self.at += 1;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-'))
        {
            // A comment may follow a number directly
            if self.rest().starts_with(b"--") {
                break;
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.source[start..self.at])
            .ok()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|n| n.is_finite())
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
