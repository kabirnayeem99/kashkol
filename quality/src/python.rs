// SPDX-License-Identifier: AGPL-3.0-only
//! The names of Python code: what is neither a comment, a string nor a number.
//! What an f-string puts into itself is code.

use std::sync::LazyLock;

use regex::Regex;

use crate::names::Name;
use crate::repo::Result;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[\p{XID_Start}_]\p{XID_Continue}*"));
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?x)\A(?: 0[xX](?:_?[0-9a-fA-F])+ | 0[oO](?:_?[0-7])+ | 0[bB](?:_?[01])+
                  | (?: \d(?:_?\d)*(?:\.(?:\d(?:_?\d)*)?)? | \.\d(?:_?\d)* )
                    (?:[eE][+-]?\d(?:_?\d)*)?[jJ]? )",
    )
});

/// The quotes of a string that may hold lines.
const TRIPLE: usize = 3;

/// A string being read.
#[derive(Clone, Copy)]
struct Quoted<'a> {
    quotes: &'a str,
    raw: bool,
    /// Whether code may be put into it: an f- or t-string.
    format: bool,
}

/// Where code stops.
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    /// The end of the file.
    File,
    /// The "}" of what is put into a string.
    Field,
}

/// What a string's prefix says, if the word is one.
fn prefix(word: &str) -> Option<(bool, bool)> {
    match word.to_ascii_lowercase().as_str() {
        "" | "u" | "b" => Some((false, false)),
        "r" | "br" | "rb" => Some((true, false)),
        "f" | "t" => Some((false, true)),
        "fr" | "rf" | "tr" | "rt" => Some((true, true)),
        _ => None,
    }
}

/// The quotes a string starts with.
fn quotes_of(text: &str) -> Option<&str> {
    let first = text.chars().next().filter(|&c| c == '\'' || c == '"')?;
    let triple = text.chars().take_while(|&c| c == first).count() >= TRIPLE;
    Some(&text[..if triple { TRIPLE } else { 1 }])
}

struct Lexer<'a> {
    source: &'a str,
    pos: usize,
    names: Vec<Name>,
    /// The line of `seen`.
    line: usize,
    seen: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    fn line_of(&mut self, at: usize) -> usize {
        self.line += self.source[self.seen..at].matches('\n').count();
        self.seen = at;
        self.line
    }

    fn fail(&mut self, what: &str) -> String {
        let line = self.line_of(self.pos.min(self.source.len()));
        format!("line {line}: {what}")
    }

    /// Passes the next character.
    fn step(&mut self) -> Option<char> {
        let next = self.rest().chars().next()?;
        self.pos += next.len_utf8();
        Some(next)
    }

    /// Passes a string, from after its opening quotes.
    fn string(&mut self, string: Quoted<'a>) -> Result<()> {
        while self.pos < self.source.len() {
            let rest = self.rest();
            if rest.starts_with(string.quotes) {
                self.pos += string.quotes.len();
                return Ok(());
            }
            if rest.starts_with('\n') && string.quotes.len() == 1 {
                break;
            }
            if string.format && (rest.starts_with("{{") || rest.starts_with("}}")) {
                self.pos += 2;
            } else if string.format && rest.starts_with('{') {
                self.pos += 1;
                self.field(string)?;
            } else if rest.starts_with('\\') {
                self.escape(string);
            } else {
                self.step();
            }
        }
        Err(self.fail("a string has no end"))
    }

    /// Passes a backslash and what it escapes.
    fn escape(&mut self, string: Quoted) {
        self.pos += 1;
        let rest = self.rest();
        // The braces of \N{...} name a character
        if string.format && !string.raw && rest.starts_with("N{") {
            self.pos += rest.find('}').map_or(rest.len(), |at| at + 1);
        } else if !(string.format && (rest.starts_with('{') || rest.starts_with('}'))) {
            self.step();
        }
    }

    /// Reads what is put into a string, from after its "{" to after its "}".
    fn field(&mut self, string: Quoted<'a>) -> Result<()> {
        self.code(Stop::Field)?;
        match self.step() {
            Some('}') => Ok(()),
            Some(':') => self.format_spec(string),
            _ => Err(self.fail("a string has no end")),
        }
    }

    /// Passes the text that says how a value is written.
    fn format_spec(&mut self, string: Quoted<'a>) -> Result<()> {
        while self.pos < self.source.len() {
            let rest = self.rest();
            if rest.starts_with(string.quotes) {
                break;
            }
            match self.step() {
                Some('}') => return Ok(()),
                Some('{') => self.field(string)?,
                _ => {}
            }
        }
        Err(self.fail("a string has no end"))
    }

    /// Reads a word: a name, or the prefix of a string.
    fn word(&mut self, word: &str) -> Result<()> {
        let start = self.pos;
        self.pos += word.len();
        if let (Some((raw, format)), Some(quotes)) = (prefix(word), quotes_of(self.rest())) {
            self.pos += quotes.len();
            return self.string(Quoted {
                quotes,
                raw,
                format,
            });
        }
        let line = self.line_of(start);
        self.names.push(Name {
            line,
            text: word.into(),
        });
        Ok(())
    }

    /// Reads code to where it stops.
    fn code(&mut self, stop: Stop) -> Result<()> {
        let mut depth = 0_usize;
        while self.pos < self.source.len() {
            let rest = self.rest();
            if let Some(word) = NAME.find(rest) {
                self.word(word.as_str())?;
            } else if let Some(number) = NUMBER.find(rest) {
                self.pos += number.end();
            } else if rest.starts_with('#') {
                self.pos += rest.find('\n').unwrap_or(rest.len());
            } else if let Some(quotes) = quotes_of(rest) {
                self.pos += quotes.len();
                self.string(Quoted {
                    quotes,
                    raw: false,
                    format: false,
                })?;
            } else if stop == Stop::Field && depth == 0 && at_field_end(rest) {
                return Ok(());
            } else {
                match self.step() {
                    Some('(' | '[' | '{') => depth += 1,
                    Some(')' | ']' | '}') => {
                        depth = depth
                            .checked_sub(1)
                            .ok_or_else(|| self.fail("a bracket was not opened"))?;
                    }
                    _ => {}
                }
            }
        }
        if depth > 0 {
            return Err(self.fail("a bracket has no end"));
        }
        Ok(())
    }
}

/// Whether what is put into a string ends here: at "}", or where its format starts.
fn at_field_end(rest: &str) -> bool {
    rest.starts_with('}') || rest.starts_with(':')
}

/// The names of Python code.
pub fn python_names(source: &str) -> Result<Vec<Name>> {
    let mut lexer = Lexer {
        source,
        pos: 0,
        names: Vec::new(),
        line: 1,
        seen: 0,
    };
    lexer.code(Stop::File)?;
    Ok(lexer.names)
}

#[cfg(test)]
#[path = "python_tests.rs"]
mod tests;
