//! A forgiving XML and HTML tokenizer that behaves like crengine's `LVXMLParser`, including
//! its quirks, because the values KOReader shows come out of them.

use crate::NotSure;
use crate::entities::ENTITIES;

pub(crate) const MAX_DEPTH: usize = 64;
/// crengine decodes long text in pieces of this many characters.
const TEXT_PIECE: usize = 8192;

/// What the tokenizer reports, in document order. Names have their namespace prefix removed.
pub(crate) trait Handler {
    fn open(&mut self, name: &str) -> Result<(), NotSure>;
    fn attribute(&mut self, name: &str, value: String) -> Result<(), NotSure>;
    fn close(&mut self, name: &str) -> Result<(), NotSure>;
    fn text(&mut self, text: String) -> Result<(), NotSure>;
}

/// Turns the bytes of a document into text, or says that crengine would have to guess.
pub(crate) fn decode(data: &[u8]) -> Result<String, NotSure> {
    // The two bytes of the byte order mark, U+FEFF, which come in either order.
    const BOM_LOW: u8 = 0xff;
    const BOM_HIGH: u8 = 0xfe;
    let utf16 = match data {
        [BOM_LOW, BOM_HIGH, rest @ ..] => Some((rest, u16::from_le_bytes as fn([u8; 2]) -> u16)),
        [BOM_HIGH, BOM_LOW, rest @ ..] => Some((rest, u16::from_be_bytes as fn([u8; 2]) -> u16)),
        _ => None,
    };
    let text = match utf16 {
        Some((rest, unit)) => {
            let (pairs, _) = rest.as_chunks::<2>();
            let text = char::decode_utf16(pairs.iter().map(|&pair| unit(pair)))
                .collect::<Result<String, _>>()
                .map_err(|_| NotSure::Encoding)?;
            // crengine loses a UTF-16 document that also names its encoding.
            if declared_encoding(&text).is_some() {
                return Err(NotSure::Encoding);
            }
            text
        }
        None => {
            let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
            std::str::from_utf8(data)
                .map_err(|_| NotSure::Encoding)?
                .to_owned()
        }
    };
    if text.contains('\0') {
        return Err(NotSure::Damaged("zero bytes in XML"));
    }
    // A declared 8-bit encoding takes over after the first 4096 characters.
    const CHARS_BEFORE_SWITCH: usize = 4096;
    let switches = declared_encoding(&text)
        .is_some_and(|name| !name.to_ascii_lowercase().starts_with("utf"))
        && text
            .chars()
            .skip(CHARS_BEFORE_SWITCH)
            .any(|c| !c.is_ascii());
    if switches {
        return Err(NotSure::Encoding);
    }
    Ok(text)
}

fn declared_encoding(text: &str) -> Option<&str> {
    let declaration = text.trim_start().strip_prefix("<?xml")?;
    let declaration = &declaration[..declaration.find("?>")?];
    let after = declaration.split_once("encoding")?.1;
    let after = after
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .strip_prefix(['"', '\''])?;
    after.split(['"', '\'']).next()
}

/// crengine's test for "is this XML at all", applied to the start of the document.
pub(crate) fn looks_like_xml(text: &str) -> bool {
    /// How much of the start is looked at.
    const HEAD_CHARS: usize = 4095;
    /// A document of this many characters or fewer is too short to be XML.
    const TOO_SHORT_CHARS: usize = 30;
    /// `version=` counts only from this byte on.
    const FIRST_VERSION_AT: usize = 6;
    let end = text
        .char_indices()
        .nth(HEAD_CHARS)
        .map_or(text.len(), |(at, _)| at);
    let head = &text[..end];
    if head.chars().nth(TOO_SHORT_CHARS).is_none() {
        return false;
    }
    if head.contains("<?xml")
        && head
            .find("version=")
            .is_some_and(|at| at >= FIRST_VERSION_AT)
    {
        return true;
    }
    if head.contains("<html xmlns=\"http://www.w3.org/1999/xhtml\"") {
        return true;
    }
    head.find('<').is_some_and(|at| {
        head.find("xmlns").is_some_and(|ns| ns > at)
            && head[..at].chars().all(|c| is_space(c) || c == '\u{feff}')
    })
}

pub(crate) fn parse(text: &str, html: bool, handler: &mut impl Handler) -> Result<(), NotSure> {
    let mut parser = Parser {
        rest: text,
        html,
        handler,
    };
    // Everything before the first tag is ignored.
    if !parser.skip_past('<') {
        return Ok(());
    }
    while parser.tag()? {}
    Ok(())
}

struct Parser<'a, H> {
    rest: &'a str,
    html: bool,
    handler: &'a mut H,
}

impl<H: Handler> Parser<'_, H> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn take(&mut self) -> Option<char> {
        let mut chars = self.rest.chars();
        let next = chars.next();
        self.rest = chars.as_str();
        next
    }

    fn eat(&mut self, prefix: &str) -> bool {
        self.rest
            .strip_prefix(prefix)
            .map(|rest| self.rest = rest)
            .is_some()
    }

    fn skip_spaces(&mut self) {
        self.rest = self.rest.trim_start_matches(is_space);
    }

    fn skip_past(&mut self, wanted: char) -> bool {
        let found = self.rest.split_once(wanted);
        self.rest = found.map_or("", |(_, after)| after);
        found.is_some()
    }

    /// Handles what follows a `<`, then the text up to and including the next `<`.
    /// Returns false at the end of the document.
    fn tag(&mut self) -> Result<bool, NotSure> {
        self.skip_spaces();
        let closing = self.eat("/");
        let question = !closing && self.eat("?");
        if !closing && !question {
            if self.eat("!--") {
                self.rest = self.rest.split_once("-->").map_or("", |(_, after)| after);
                return self.text(false);
            }
            if self.eat("![CDATA[") {
                let (data, after) = self.rest.split_once("]]>").unwrap_or((self.rest, ""));
                self.rest = after;
                self.emit_text(data, true)?;
                return self.text(false);
            }
        }
        let name = self.identifier().filter(|_| self.peek() != Some('='));
        let Some(mut name) = name else {
            return Ok(self.skip_past('>') && self.text(false)?);
        };
        if closing {
            self.handler.close(&name)?;
            return Ok(self.skip_past('>') && self.text(false)?);
        }
        if question {
            name.insert(0, '?');
        }
        self.handler.open(&name)?;
        loop {
            self.skip_spaces();
            if self.rest.is_empty() {
                return Ok(false);
            }
            if self.eat(">") {
                break;
            }
            if self.eat("/>") || self.eat("?>") {
                self.handler.close(&name)?;
                return self.text(false);
            }
            let Some(attribute) = self.identifier() else {
                // A broken tag: give up on it and carry on at the next one.
                return Ok(self.skip_past('<'));
            };
            self.skip_spaces();
            let value = if self.eat("=") {
                self.value()
            } else {
                String::new()
            };
            self.handler.attribute(&attribute, value)?;
        }
        if self.html && (name == "script" || name == "style") {
            let end = find_closing_tag(self.rest, &name);
            let (data, after) = self.rest.split_at(end);
            self.rest = after.strip_prefix('<').unwrap_or(after);
            self.emit_text(data, false)?;
            return Ok(!after.is_empty());
        }
        self.text(false)
    }

    /// Reports the text up to the next `<` and steps over it.
    fn text(&mut self, cdata: bool) -> Result<bool, NotSure> {
        let (data, after) = match self.rest.split_once('<') {
            Some((data, after)) => (data, Some(after)),
            None => (self.rest, None),
        };
        self.rest = after.unwrap_or("");
        // Trailing blank space at the very end of a document is dropped.
        if after.is_some() || !data.chars().all(is_space) {
            self.emit_text(data, cdata)?;
        }
        Ok(after.is_some())
    }

    fn emit_text(&mut self, mut data: &str, cdata: bool) -> Result<(), NotSure> {
        if data.is_empty() {
            return Ok(());
        }
        let mut decoded = String::with_capacity(data.len());
        while !data.is_empty() {
            let mut end = data.len();
            if let Some((limit, _)) = data.char_indices().nth(TEXT_PIECE) {
                end = data[..limit]
                    .rfind([' ', '\r', '\n'])
                    .map_or(limit, |at| at + 1);
            }
            let (piece, after) = data.split_at(end);
            let mode = if cdata { Mode::Cdata } else { Mode::Text };
            unescape_into(&mut decoded, piece, mode);
            data = after;
        }
        self.handler.text(decoded)
    }

    /// Reads `name` or `prefix:name` and returns the part without the prefix.
    fn identifier(&mut self) -> Option<String> {
        if !self.peek()?.is_ascii_alphabetic() {
            return None;
        }
        let allowed = |c: char| c.is_ascii_alphanumeric() || "-_.:".contains(c);
        let end = self.rest.find(|c| !allowed(c)).unwrap_or(self.rest.len());
        let (found, after) = self.rest.split_at(end);
        self.rest = after;
        let name = match found.split_once(':') {
            Some((_, name)) if name.contains(':') || name.is_empty() => return None,
            Some((_, name)) => name,
            None => found,
        };
        if !matches!(
            self.peek(),
            None | Some(' ' | '/' | '>' | '?' | '=' | '\r' | '\n')
        ) {
            return None;
        }
        Some(if self.html {
            name.to_ascii_lowercase()
        } else {
            name.to_owned()
        })
    }

    fn value(&mut self) -> String {
        self.skip_spaces();
        let quote = self.peek().filter(|&c| c == '"' || c == '\'');
        if quote.is_some() {
            self.take();
        }
        let end = self
            .rest
            .find(|c| c == '>' || quote.map_or(is_space(c), |q| c == q))
            .unwrap_or(self.rest.len());
        let (raw, after) = self.rest.split_at(end);
        self.rest = after;
        if quote.is_some_and(|q| after.starts_with(q)) {
            self.take();
        }
        let mut value = String::with_capacity(raw.len());
        unescape_into(&mut value, raw, Mode::Attribute);
        trim(&value).to_owned()
    }
}

fn find_closing_tag(text: &str, name: &str) -> usize {
    let mut from = 0;
    while let Some(found) = text[from..].find("</") {
        let at = from + found;
        let after = &text.as_bytes()[at + 2..];
        if after
            .get(..name.len())
            .is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes()))
        {
            return at;
        }
        from = at + 2;
    }
    text.len()
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// crengine's `trim()`: only spaces and tabs.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    /// Line breaks and tabs become spaces, runs of spaces become one, references are decoded.
    Text,
    /// As `Text`, but `&` is an ordinary character.
    Cdata,
    /// Spacing is kept as it is.
    Attribute,
}

/// A port of crengine's `PreProcessXmlString`.
pub(crate) fn unescape_into(out: &mut String, text: &str, mode: Mode) {
    enum State {
        Plain,
        Ampersand,
        Hash,
        Decimal(u32),
        Hex(u32),
    }
    let mut state = State::Plain;
    let mut after_space = false;
    let mut chars = text.char_indices();
    while let Some((at, mut c)) = chars.next() {
        if mode != Mode::Attribute && matches!(c, '\r' | '\n' | '\t') {
            c = ' ';
        }
        if c == '&' && mode != Mode::Cdata {
            state = State::Ampersand;
            continue;
        }
        state = match state {
            State::Plain => {
                if c != ' ' || mode == Mode::Attribute || !after_space {
                    out.push(c);
                }
                after_space = c == ' ';
                State::Plain
            }
            State::Ampersand if c == '#' => State::Hash,
            State::Ampersand if c.is_ascii_alphabetic() => {
                match named_entity(&text[at..]) {
                    Some((length, first, second)) => {
                        out.extend(char::from_u32(first));
                        out.extend(char::from_u32(second).filter(|&c| c != '\0'));
                        // The name is ASCII; this also eats the `;` or space that ended it.
                        chars.nth(length - 1);
                        after_space = false;
                    }
                    None => {
                        out.push('&');
                        out.push(c);
                    }
                }
                State::Plain
            }
            State::Hash if c == 'x' => State::Hex(0),
            State::Hash if c.is_ascii_digit() => State::Decimal(digit(0, DECIMAL, c)),
            State::Decimal(value) if c.is_ascii_digit() => State::Decimal(digit(value, DECIMAL, c)),
            State::Hex(value) if c.is_ascii_hexdigit() => State::Hex(digit(value, HEX, c)),
            State::Hash | State::Decimal(_) | State::Hex(_) if c == ';' => {
                let value = match state {
                    State::Decimal(value) | State::Hex(value) => value,
                    _ => 0,
                };
                if value != 0 {
                    out.push(numbered_character(value));
                }
                after_space = false;
                State::Plain
            }
            // Not a reference after all: crengine drops what it has read of it.
            _ => State::Plain,
        };
    }
}

// The bases of numbered character references.
const DECIMAL: u32 = 10;
const HEX: u32 = 16;

fn digit(value: u32, base: u32, c: char) -> u32 {
    value
        .wrapping_mul(base)
        .wrapping_add(c.to_digit(base).unwrap_or(0))
}

/// Looks up the name at the start of `text`; returns its length and code points.
fn named_entity(text: &str) -> Option<(usize, u32, u32)> {
    /// How far the end of a name is looked for.
    const NAME_SEARCH_BYTES: usize = 32;
    let end = text
        .bytes()
        .take(NAME_SEARCH_BYTES)
        .position(|b| b == b';' || b == b' ')?;
    let name = &text[..end];
    let index = ENTITIES
        .binary_search_by_key(&name, |&(name, ..)| name)
        .ok()?;
    let (_, first, second) = ENTITIES[index];
    Some((end, first, second))
}

/// Numbers 128 to 159 mean Windows-1252 characters, as in HTML.
fn numbered_character(value: u32) -> char {
    const WINDOWS_1252: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    /// The reference number that the first character above stands for.
    const FIRST_WINDOWS_1252: u32 = 128;
    value
        .checked_sub(FIRST_WINDOWS_1252)
        .and_then(|at| WINDOWS_1252.chars().nth(at as usize))
        .or_else(|| char::from_u32(value))
        .unwrap_or(char::REPLACEMENT_CHARACTER)
}
