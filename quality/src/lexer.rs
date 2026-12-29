// SPDX-License-Identifier: AGPL-3.0-only
//! Cuts Rust, Swift or TypeScript code into words, numbers and signs.

use std::sync::LazyLock;

use regex::Regex;

use crate::repo::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Word,
    /// A literal that is no number.
    Other,
    Sign,
}

/// A word, number or sign of the code. Strings and comments are left out.
#[derive(Debug)]
pub struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub line: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Swift,
    TypeScript,
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is fixed")
}

// A character of a word is a letter, a digit or "_"
static SKIP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A(?:[\s\x1c-\x1f]+|//[^\n]*)"));
static RAW: LazyLock<Regex> = LazyLock::new(|| pattern(r#"\A[bc]?r(#*)""#));
static RUST_OTHER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?xs)\A(?: [bc]?"[^"\\]*(?:\\.[^"\\]*)*"
                    | b?'(?:\\(?:u\{[^}]*\}|.)[^'\n]*|[^\\'\n])'
                    | '[\p{L}\p{N}_]+ )"#,
    )
});
static RUST_BASED: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A0[xob][\p{L}\p{N}_]+"));
static RUST_WHOLE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A\d[\d_]*(\.\d[\d_]*)?"));
static RUST_TAIL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\A(?:[eE][+-]?\d[\d_]*)?[\p{L}\p{N}_]*"));
static RUST_WORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\A(?:r#)?[\p{L}\p{Nl}\p{No}_][\p{L}\p{N}_]*"));
static RUST_SIGN: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?s)\A(?:\.\.=|\.\.\.|\.\.|::|->|=>|==|!=|<=|>=|&&|\|\||.)"));
static STRING: LazyLock<Regex> = LazyLock::new(|| pattern(r#"\A(#*)("""|")"#));
static SWIFT_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?x)\A(?: 0x[0-9a-fA-F_]+(?:\.[0-9a-fA-F_]+)?(?:[pP][+-]?\d+)?
                  | 0[ob][0-7_]+
                  | \d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)? )",
    )
});
static SWIFT_WORD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\A(?:\$[\p{L}\p{N}_]+|`[\p{L}\p{N}_]+`|[\p{L}\p{Nl}\p{No}_][\p{L}\p{N}_]*)")
});
static SWIFT_SIGN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?s)\A(?:\.\.<|\.\.\.|===|!==|==|!=|<=|>=|&&|\|\||->|\?\?|\+=|-=|\*=|/=|.)")
});
// A Swift regex written /so/; what may not follow the first "/" is tested apart
static BARE_REGEX: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A/(?:\\.|[^/\\\n])+/"));
static COMMENT_EDGE: LazyLock<Regex> = LazyLock::new(|| pattern(r"/\*|\*/"));
static TS_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?x)\A(?: 0[xXbBoO][0-9a-fA-F_]+n?
                  | (?:\d[\d_]*(?:\.[\d_]*)?|\.\d[\d_]*)(?:[eE][+-]?\d[\d_]*)?n? )",
    )
});
static TS_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A#?[\p{L}\p{Nl}_$][\p{L}\p{N}_$]*"));
static TS_SIGN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?s)\A(?:\.\.\.|===|!==|=>|==|!=|<=|>=|&&|\|\||\?\?|\?\.|\+\+|--|\+=|-=|\*=|/=|.)")
});
static TS_STRING: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\A(?:"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')"#));
// Its "/" may stand in [ ] as it is
static TS_REGEX: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\A/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\[\n])+/[a-z]*"));
/// Words after which "/" opens a regex, though a word stands before it.
const TS_BEFORE_REGEX: [&str; 6] = ["return", "typeof", "case", "of", "in", "yield"];
static DIGITS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A\d+"));

/// Where an expression starts, so that "/" opens a regex.
const REGEX_AFTER: [&str; 6] = ["", "(", "=", ":", ",", "{"];

fn length(regex: &Regex, text: &str) -> Option<usize> {
    regex.find(text).map(|found| found.end())
}

/// The length of a number of Rust at the start of `text`.
fn rust_number(text: &str) -> Option<usize> {
    if let Some(end) = length(&RUST_BASED, text) {
        return Some(end);
    }
    let whole = RUST_WHOLE.captures(text)?;
    let mut end = whole[0].len();
    // "3." is a number, but not the dot of "3..4" or "3.max"
    if whole.get(1).is_none() && text[end..].starts_with('.') {
        let next = text[end + 1..].chars().next();
        if !next.is_some_and(|c| c == '.' || c == '_' || c.is_alphanumeric()) {
            end += 1;
        }
    }
    Some(end + length(&RUST_TAIL, &text[end..]).unwrap_or(0))
}

/// The length of a Swift regex written #/so/# at the start of `text`.
fn pound_regex(text: &str) -> Option<usize> {
    let pounds = text.len() - text.trim_start_matches('#').len();
    if pounds == 0 || !text[pounds..].starts_with('/') {
        return None;
    }
    let end = format!("/{}", &text[..pounds]);
    let body = pounds + 1;
    text[body..].find(&end).map(|at| body + at + end.len())
}

struct Lexer<'a> {
    source: &'a str,
    language: Language,
    tokens: Vec<Token<'a>>,
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    /// Goes on to `end`, counting the lines passed.
    fn advance(&mut self, end: usize) {
        self.line += self.source[self.pos..end].matches('\n').count();
        self.pos = end;
    }

    /// A token of the next `length` bytes.
    fn add(&mut self, kind: Kind, length: usize) {
        let text = &self.source[self.pos..self.pos + length];
        self.tokens.push(Token {
            kind,
            text,
            line: self.line,
        });
        self.advance(self.pos + length);
    }

    fn last(&self) -> &str {
        self.tokens.last().map_or("", |token| token.text)
    }

    /// Passes a block comment, which may hold others.
    fn comment(&mut self) -> Result<()> {
        let mut depth = 0;
        for edge in COMMENT_EDGE.find_iter(self.rest()) {
            depth += if edge.as_str() == "/*" { 1 } else { -1 };
            if depth == 0 {
                self.advance(self.pos + edge.end());
                return Ok(());
            }
        }
        Err(format!("line {}: a comment has no end", self.line))
    }

    /// Passes a string; what it puts into itself is code.
    fn swift_string(&mut self, hashes: &'a str, quotes: &'a str) -> Result<()> {
        self.tokens.push(Token {
            kind: Kind::Other,
            text: quotes,
            line: self.line,
        });
        self.advance(self.pos + hashes.len() + quotes.len());
        let end = format!("{quotes}{hashes}");
        let escape = format!("\\{hashes}");
        let mut at = self.pos;
        while at < self.source.len() {
            let text = &self.source[at..];
            if text.starts_with(&end) {
                self.advance(at + end.len());
                return Ok(());
            }
            let escaped = text.strip_prefix(&escape).and_then(|t| t.chars().next());
            let Some(next) = escaped else {
                at += text.chars().next().map_or(1, char::len_utf8);
                continue;
            };
            at += escape.len() + next.len_utf8();
            if next == '(' {
                self.advance(at);
                self.code(Some(("(", ")")))?;
                at = self.pos;
            }
        }
        Err(format!("line {}: a string has no end", self.line))
    }

    /// Passes a template string of TypeScript; what it puts into itself is code.
    fn template(&mut self) -> Result<()> {
        self.add(Kind::Other, 1);
        while let Some(next) = self.rest().chars().next() {
            if next == '`' {
                self.advance(self.pos + 1);
                return Ok(());
            }
            if self.rest().starts_with("${") {
                self.advance(self.pos + "${".len());
                self.code(Some(("{", "}")))?;
                continue;
            }
            // An escape takes the character after it too
            let taken = if next == '\\' { 2 } else { 1 };
            let passed: usize = self.rest().chars().take(taken).map(char::len_utf8).sum();
            self.advance(self.pos + passed);
        }
        Err(format!("line {}: a string has no end", self.line))
    }

    /// A TypeScript regex, where one may start.
    fn typescript_regex(&self) -> Option<usize> {
        let divides = self.tokens.last().is_some_and(|last| match last.kind {
            Kind::Number | Kind::Other => true,
            Kind::Word => !TS_BEFORE_REGEX.contains(&last.text),
            Kind::Sign => matches!(last.text, ")" | "]"),
        });
        let rest = self.rest();
        if divides || rest.starts_with("//") || rest.starts_with("/*") {
            return None;
        }
        length(&TS_REGEX, rest)
    }

    /// Reads the next token, comment or string of TypeScript.
    fn typescript_step(&mut self) -> Result<()> {
        let rest = self.rest();
        if rest.starts_with("/*") {
            self.comment()?;
        } else if rest.starts_with('`') {
            self.template()?;
        } else if let Some(end) = length(&TS_STRING, rest) {
            self.add(Kind::Other, end);
        } else if rest.starts_with(['"', '\'']) {
            return Err(format!("line {}: a string has no end", self.line));
        } else if let Some(end) = self.typescript_regex() {
            self.add(Kind::Other, end);
        } else if let Some(end) = length(&TS_NUMBER, rest) {
            self.add(Kind::Number, end);
        } else if let Some(end) = length(&TS_WORD, rest) {
            self.add(Kind::Word, end);
        } else {
            self.add(Kind::Sign, length(&TS_SIGN, rest).unwrap_or(rest.len()));
        }
        Ok(())
    }

    /// A Swift regex written /so/, where one may start.
    fn bare_regex(&self) -> Option<usize> {
        let rest = self.rest();
        if self.language != Language::Swift || !REGEX_AFTER.contains(&self.last()) {
            return None;
        }
        let first = rest.strip_prefix('/')?.chars().next()?;
        if first == '/' || first == '*' || first.is_whitespace() {
            return None;
        }
        length(&BARE_REGEX, rest)
    }

    /// Reads the next token, comment or string of Rust.
    fn rust_step(&mut self) -> Result<()> {
        let rest = self.rest();
        if rest.starts_with("/*") {
            self.comment()?;
        } else if let Some(raw) = RAW.captures(rest) {
            let end = format!("\"{}", &raw[1]);
            let body = raw[0].len();
            let Some(at) = rest[body..].find(&end) else {
                return Err(format!("line {}: a string has no end", self.line));
            };
            self.add(Kind::Other, body + at + end.len());
        } else if let Some(end) = length(&RUST_OTHER, rest) {
            self.add(Kind::Other, end);
        } else if let Some(end) = rust_number(rest) {
            self.add(Kind::Number, end);
        } else if let Some(end) = length(&RUST_WORD, rest) {
            self.add(Kind::Word, end);
        } else {
            self.add(Kind::Sign, length(&RUST_SIGN, rest).unwrap_or(rest.len()));
        }
        Ok(())
    }

    /// Reads the next token, comment or string of Swift.
    fn swift_step(&mut self) -> Result<()> {
        let rest = self.rest();
        if rest.starts_with("/*") {
            self.comment()?;
        } else if let Some(string) = STRING.captures(rest) {
            let (hashes, quotes) = (string.get(1), string.get(2));
            let hashes = hashes.map_or("", |found| found.as_str());
            self.swift_string(hashes, quotes.map_or("", |found| found.as_str()))?;
        } else if let Some(end) = pound_regex(rest) {
            self.add(Kind::Other, end);
        } else if let Some(end) = length(&SWIFT_NUMBER, rest) {
            self.add(Kind::Number, end);
        } else if let Some(end) = length(&SWIFT_WORD, rest) {
            self.add(Kind::Word, end);
        } else {
            self.add(Kind::Sign, length(&SWIFT_SIGN, rest).unwrap_or(rest.len()));
        }
        Ok(())
    }

    /// Reads to the end, or to the bracket that goes back into a string.
    fn code(&mut self, in_string: Option<(&str, &str)>) -> Result<()> {
        let mut depth = 0;
        while self.pos < self.source.len() {
            if let Some(end) = self.bare_regex() {
                self.add(Kind::Other, end);
                continue;
            }
            // The field of a tuple: x.0.1 is not x and 0.1
            if self.last() == "."
                && let Some(end) = length(&DIGITS, self.rest())
            {
                self.add(Kind::Number, end);
                continue;
            }
            if let Some(end) = length(&SKIP, self.rest()) {
                self.advance(self.pos + end);
                continue;
            }
            let count = self.tokens.len();
            match self.language {
                Language::Rust => self.rust_step()?,
                Language::Swift => self.swift_step()?,
                Language::TypeScript => self.typescript_step()?,
            }
            let added = self.tokens.get(count).filter(|t| t.kind == Kind::Sign);
            if let (Some((open, close)), Some(sign)) = (in_string, added) {
                if sign.text == close && depth == 0 {
                    self.tokens.pop();
                    return Ok(());
                }
                if sign.text == open {
                    depth += 1;
                } else if sign.text == close {
                    depth -= 1;
                }
            }
        }
        Ok(())
    }
}

/// The tokens of Rust, Swift or TypeScript code.
pub fn tokens_of(source: &str, language: Language) -> Result<Vec<Token<'_>>> {
    let mut lexer = Lexer {
        source,
        language,
        tokens: Vec::new(),
        pos: 0,
        line: 1,
    };
    lexer.code(None)?;
    Ok(lexer.tokens)
}
