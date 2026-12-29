// SPDX-License-Identifier: AGPL-3.0-only
//! The unnamed numbers in Rust, Swift and TypeScript code.
//!
//! A number is named where it stands in a const or static of Rust, or in a
//! static let, or a let at the top of a file or of a type, of Swift, or a const at
//! the top of a file or a static readonly of TypeScript, up to where a function
//! starts. Not counted
//! either: 0, 1 and 2, the index in `a[3]` and `a.3`, enum discriminants,
//! attributes, strings, characters, comments, Rust's test items, `extern`
//! blocks and `#[repr(C)]` items.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::lexer::{Kind, Language, Token, tokens_of};
use crate::repo::Result;

/// 0, 1 and 2 say what they are.
const PLAIN: [f64; 3] = [0.0, 1.0, 2.0];
/// How far before a number the "#" of `#[x(..)[3]]` would stand.
const ATTRIBUTE_SIGN: usize = 3;
const HEX: u32 = 16;
const OCTAL: u32 = 8;
const BINARY: u32 = 2;

/// A number with no name, as it is written.
#[derive(Debug, PartialEq)]
pub struct Number {
    pub line: usize,
    pub text: String,
}

static DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A\d+(?:\.\d*)?(?:e[+-]?\d+)?").expect("the pattern is fixed"));

/// The digits of `base` at the start of `text`, as a value.
fn digits_value(text: &str, base: u32) -> f64 {
    text.chars()
        .map_while(|c| c.to_digit(base))
        .fold(0.0, |sum, digit| sum * f64::from(base) + f64::from(digit))
}

/// Swift's hexadecimal fraction, such as 1.8p1, without its "0x".
fn hex_float(text: &str) -> f64 {
    let (mantissa, exponent) = text.split_once('p').unwrap_or((text, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let part = fraction
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(HEX))
        .fold(0.0, |sum, d| (sum + f64::from(d)) / f64::from(HEX));
    let power = exponent.parse::<i32>().unwrap_or(0);
    (digits_value(whole, HEX) + part) * f64::from(BINARY).powi(power)
}

/// What a number's text means; Rust's suffix is left aside.
fn value(literal: &str, language: Language) -> Result<f64> {
    let text = literal.replace('_', "").to_lowercase();
    let based = [("0x", HEX), ("0o", OCTAL), ("0b", BINARY)]
        .into_iter()
        .find_map(|(prefix, base)| text.strip_prefix(prefix).map(|rest| (rest, base)));
    let Some((rest, base)) = based else {
        // TypeScript's ".5" has no digit before its point
        let text = match text.strip_prefix('.') {
            Some(rest) => format!("0.{rest}"),
            None => text,
        };
        let decimal = DECIMAL.find(&text).map(|found| found.as_str());
        return Ok(decimal.and_then(|d| d.parse().ok()).unwrap_or(0.0));
    };
    if language == Language::Swift && text.contains(['p', '.']) {
        return Ok(hex_float(rest));
    }
    // Only a suffix may follow the digits
    let largest = if base == HEX { HEX } else { OCTAL };
    let end = rest
        .find(|c: char| !c.is_digit(largest))
        .unwrap_or(rest.len());
    let digits = &rest[..end];
    if digits.chars().any(|c| !c.is_digit(base)) {
        return Err(format!(
            "invalid literal for int() with base {base}: '{digits}'"
        ));
    }
    Ok(digits_value(digits, base))
}

/// The bracket that closes `open`.
fn closer(open: &str) -> Option<&'static str> {
    match open {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        _ => None,
    }
}

fn is_closer(text: &str) -> bool {
    matches!(text, ")" | "]" | "}")
}

/// Tokens with their brackets paired.
struct Code<'a> {
    tokens: Vec<Token<'a>>,
    close: HashMap<usize, usize>,
    named: Vec<bool>,
}

impl<'a> Code<'a> {
    fn new(tokens: Vec<Token<'a>>) -> Self {
        let mut close = HashMap::new();
        let mut opened = Vec::new();
        for (i, token) in tokens.iter().enumerate() {
            if token.kind == Kind::Other {
                continue;
            }
            if closer(token.text).is_some() {
                opened.push(i);
            } else if is_closer(token.text)
                && let Some(open) = opened.pop()
            {
                close.insert(open, i);
            }
        }
        let named = vec![false; tokens.len()];
        Self {
            tokens,
            close,
            named,
        }
    }

    /// The text of the token at `i`; "" outside the code.
    fn text(&self, i: usize) -> &'a str {
        match self.tokens.get(i) {
            Some(token) if token.kind == Kind::Other => "\"\"",
            Some(token) => token.text,
            None => "",
        }
    }

    /// The text of the token `back` tokens before `i`.
    fn before(&self, i: usize, back: usize) -> &'a str {
        i.checked_sub(back).map_or("", |at| self.text(at))
    }

    fn len(&self) -> usize {
        self.tokens.len()
    }

    /// The bracket that closes the one at `i`.
    fn end_of(&self, i: usize) -> usize {
        let last = self.len().saturating_sub(1);
        self.close.get(&i).copied().unwrap_or(last)
    }

    /// Counts nothing from `first` to `last`.
    fn leave_out(&mut self, first: usize, last: usize) {
        let end = (last + 1).min(self.len());
        if first < end {
            self.named[first..end].fill(true);
        }
    }

    /// The first of `stops` from `i` on outside brackets, or the closer around.
    fn seek(&self, mut i: usize, stops: &[&str]) -> usize {
        while i < self.len() {
            let text = self.text(i);
            if stops.contains(&text) || is_closer(text) {
                return i;
            }
            i = match closer(text) {
                Some(_) => self.end_of(i) + 1,
                None => i + 1,
            };
        }
        i
    }

    /// Whether the number at `i` is alone in the brackets of an index.
    fn index(&self, i: usize) -> bool {
        if i < 2 || self.text(i - 1) != "[" || self.text(i + 1) != "]" {
            return false;
        }
        let before = &self.tokens[i - 2];
        if before.kind == Kind::Word {
            let keywords = [
                "in", "of", "return", "else", "mut", "match", "case", "break",
            ];
            return !keywords.contains(&before.text);
        }
        matches!(self.text(i - 2), ")" | "]" | "?" | "?.") && self.before(i, ATTRIBUTE_SIGN) != "#"
    }

    /// The numbers that have no name.
    fn numbers(&self, language: Language) -> Result<Vec<Number>> {
        let mut found = Vec::new();
        for (i, token) in self.tokens.iter().enumerate() {
            if token.kind != Kind::Number
                || self.named[i]
                || PLAIN.contains(&value(token.text, language)?)
                || self.before(i, 1) == "."
                || self.index(i)
            {
                continue;
            }
            found.push(Number {
                line: token.line,
                text: token.text.to_string(),
            });
        }
        Ok(found)
    }
}

const ITEMS: [&str; 13] = [
    "mod",
    "fn",
    "impl",
    "struct",
    "enum",
    "union",
    "use",
    "const",
    "static",
    "trait",
    "type",
    "extern",
    "macro_rules",
];

/// What may stand before the word const or static of an item.
const BEFORE_CONST: [&str; 7] = ["", ";", "{", "}", "]", ")", "pub"];

/// Whether the words in #[ ] put what follows into tests only.
fn is_test(attribute: &str) -> bool {
    attribute == "test"
        || attribute.starts_with("cfg(test")
        || attribute.starts_with("cfg(all(test")
}

/// The last token of what an attribute at `i` - 1 belongs to.
fn item_end(code: &Code, mut i: usize) -> usize {
    while code.text(i) == "#" && code.text(i + 1) == "[" {
        i = code.end_of(i + 1) + 1;
    }
    let mut word = i;
    while matches!(code.text(word), "pub" | "unsafe" | "async" | "(") {
        word = match code.text(word) {
            "(" => code.end_of(word) + 1,
            _ => word + 1,
        };
    }
    // A field, a match arm or a statement may end with a comma
    let item = ITEMS.contains(&code.text(word));
    let stops: &[&str] = if item { &[";", "{"] } else { &[";", "{", ","] };
    let end = code.seek(i, stops);
    if code.text(end) == "{" {
        return code.end_of(end);
    }
    if is_closer(code.text(end)) {
        end.saturating_sub(1)
    } else {
        end
    }
}

/// Leaves out an attribute at `i`, and a test or C item under it.
fn rust_attribute(code: &mut Code, i: usize) {
    let inner = code.text(i + 1) == "!";
    let start = if inner { i + 2 } else { i + 1 };
    if code.text(start) != "[" {
        return;
    }
    let end = code.end_of(start);
    code.leave_out(i, end);
    let words: String = (start + 1..end).map(|at| code.text(at)).collect();
    if is_test(&words) {
        let last = if inner {
            code.len()
        } else {
            item_end(code, end + 1)
        };
        code.leave_out(end + 1, last);
    } else if words == "repr(C)" {
        code.leave_out(end + 1, item_end(code, end + 1));
    }
}

/// Leaves out the const or static item at `i`, if it is one.
fn rust_const(code: &mut Code, i: usize) {
    let name = if code.text(i + 1) == "mut" {
        i + 2
    } else {
        i + 1
    };
    // Not `*const u8`, `const fn`, `const {` or the `const N: usize` of generics
    if code.text(name + 1) == ":" && BEFORE_CONST.contains(&code.before(i, 1)) {
        code.leave_out(i, code.seek(name + 2, &[";"]));
    }
}

/// Leaves out the discriminants of the enum at `i`.
fn rust_enum(code: &mut Code, i: usize) {
    let brace = code.seek(i + 1, &["{", ";"]);
    if code.text(brace) != "{" {
        return;
    }
    let end = code.end_of(brace);
    let mut at = code.seek(brace + 1, &["="]);
    while at < end {
        let after = code.seek(at + 1, &[","]);
        code.leave_out(at, after - 1);
        at = code.seek(after, &["="]);
    }
}

/// Leaves out the block of C declarations of the `extern` at `i`.
fn rust_extern(code: &mut Code, i: usize) {
    let abi = code
        .tokens
        .get(i + 1)
        .is_some_and(|t| t.kind == Kind::Other);
    let brace = if abi { i + 2 } else { i + 1 };
    if code.text(brace) == "{" {
        code.leave_out(brace, code.end_of(brace));
    }
}

/// The unnamed numbers of a Rust file.
pub fn rust_numbers(source: &str) -> Result<Vec<Number>> {
    let mut code = Code::new(tokens_of(source, Language::Rust)?);
    for i in 0..code.len() {
        if code.named[i] {
            continue;
        }
        match code.text(i) {
            "#" => rust_attribute(&mut code, i),
            "const" | "static" => rust_const(&mut code, i),
            "enum" => rust_enum(&mut code, i),
            "extern" => rust_extern(&mut code, i),
            _ => {}
        }
    }
    code.numbers(Language::Rust)
}

const TYPES: [&str; 6] = ["class", "struct", "enum", "extension", "actor", "protocol"];

/// A line that ends with one of these goes on.
const GOES_ON: [&str; 29] = [
    "=", "+", "-", "*", "/", "%", ",", ":", "?", "??", "&&", "||", "==", "!=", "<", ">", "<=",
    ">=", ".", "..", "..<", "...", "->", "+=", "-=", "*=", "/=", "&", "|",
];

fn goes_on(text: &str) -> bool {
    GOES_ON.contains(&text)
}

/// Whether a line that starts with this goes on from the one before.
fn starts_on(text: &str) -> bool {
    goes_on(text) && !matches!(text, "-" | ".." | "..<" | "...")
}

/// The last token of the statement that goes on at `i`.
fn swift_statement_end(code: &Code, mut i: usize) -> usize {
    let mut last = i;
    while i < code.len() {
        let text = code.text(i);
        if text == ";" || is_closer(text) {
            break;
        }
        let new_line = code.tokens[i].line > code.tokens.get(last).map_or(0, |t| t.line);
        if new_line && !goes_on(code.text(last)) && !starts_on(text) {
            break;
        }
        last = match closer(text) {
            Some(_) => code.end_of(i),
            None => i,
        };
        i = last + 1;
    }
    last
}

/// Whether these start @available(macOS 14, *), #available or another attribute.
fn is_version(sign: &str, word: &str) -> bool {
    sign == "@" || (sign == "#" && matches!(word, "available" | "unavailable"))
}

/// The unnamed numbers of a Swift file.
pub fn swift_numbers(source: &str) -> Result<Vec<Number>> {
    let mut code = Code::new(tokens_of(source, Language::Swift)?);
    // The kind of each open brace, after that of the file: "" is a body of code
    let mut scopes = vec!["file"];
    let mut opening = "";
    for i in 0..code.len() {
        let text = code.text(i);
        if TYPES.contains(&text)
            && code.before(i, 1) != "."
            && !matches!(code.text(i + 1), "func" | "var" | "let")
        {
            opening = text;
        } else if text == "{" {
            scopes.push(opening);
            opening = "";
        } else if text == "}" && scopes.len() > 1 {
            scopes.pop();
        } else if code.named[i] {
            continue;
        } else if is_named_here(&code, i, scopes.last().copied().unwrap_or("")) {
            code.leave_out(i, swift_statement_end(&code, i + 1));
        } else if code.text(i + 2) == "(" && is_version(text, code.text(i + 1)) {
            code.leave_out(i, code.end_of(i + 2));
        }
    }
    code.numbers(Language::Swift)
}

/// The unnamed numbers of a TypeScript file.
pub fn typescript_numbers(source: &str) -> Result<Vec<Number>> {
    let mut code = Code::new(tokens_of(source, Language::TypeScript)?);
    let mut depth = 0_usize;
    for i in 0..code.len() {
        match code.text(i) {
            // Not the const of `for (const x of …)` either
            "{" | "(" | "[" => depth += 1,
            "}" | ")" | "]" => depth = depth.saturating_sub(1),
            "const" if depth == 0 => typescript_const(&mut code, i),
            "readonly" if code.before(i, 1) == "static" => typescript_const(&mut code, i),
            _ => {}
        }
    }
    code.numbers(Language::TypeScript)
}

/// Leaves out the named value that starts at `i`. A function in it names nothing.
fn typescript_const(code: &mut Code, i: usize) {
    let last = swift_statement_end(code, i + 1);
    let function = (i..=last).find(|&at| matches!(code.text(at), "=>" | "function"));
    code.leave_out(i, function.unwrap_or(last));
}

/// Whether the statement at `i`, in a scope of this kind, names its numbers.
fn is_named_here(code: &Code, i: usize, scope: &str) -> bool {
    match code.text(i) {
        "let" => !scope.is_empty() || code.before(i, 1) == "static",
        "case" => scope == "enum",
        _ => false,
    }
}

#[cfg(test)]
#[path = "numbers_tests.rs"]
mod tests;
