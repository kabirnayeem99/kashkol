//! A lossless scanner for XHTML, HTML and XML.
//!
//! Books are edited by cutting and replacing ranges of the original text, never by
//! parsing and writing it back, so everything an action does not touch stays as it was.

use std::borrow::Cow;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Text,
    RawText,
    Cdata,
    Comment,
    Instruction,
    Doctype,
    Start { self_closing: bool },
    End,
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
    pub name: Range<usize>,
}

impl Token {
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.range.clone()]
    }

    pub fn local_name(&self, source: &str) -> String {
        local_name(&source[self.name.clone()]).to_ascii_lowercase()
    }
}

pub(crate) fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

pub(crate) fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut text_start = 0;
    let mut pos = 0;
    while let Some(offset) = source[pos..].find('<') {
        let start = pos + offset;
        let Some(token) = scan_markup(source, start) else {
            pos = start + 1;
            continue;
        };
        push_text(&mut tokens, text_start..start, TokenKind::Text);
        pos = token.range.end;
        text_start = pos;
        let raw_until = match token.kind {
            TokenKind::Start {
                self_closing: false,
            } => match token.local_name(source).as_str() {
                name @ ("script" | "style") => find_end_tag(source, pos, name),
                _ => None,
            },
            _ => None,
        };
        tokens.push(token);
        if let Some(end) = raw_until {
            push_text(&mut tokens, pos..end, TokenKind::RawText);
            pos = end;
            text_start = end;
        }
    }
    push_text(&mut tokens, text_start..source.len(), TokenKind::Text);
    tokens
}

fn push_text(tokens: &mut Vec<Token>, range: Range<usize>, kind: TokenKind) {
    if !range.is_empty() {
        tokens.push(Token {
            kind,
            name: range.start..range.start,
            range,
        });
    }
}

fn find_end_tag(source: &str, from: usize, name: &str) -> Option<usize> {
    let mut pos = from;
    while let Some(offset) = source[pos..].find("</") {
        let start = pos + offset;
        let tag = source[start + 2..]
            .split(|c: char| c.is_whitespace() || c == '>')
            .next()
            .unwrap_or_default();
        if local_name(tag).eq_ignore_ascii_case(name) {
            return Some(start);
        }
        pos = start + 2;
    }
    None
}

fn scan_markup(source: &str, start: usize) -> Option<Token> {
    let rest = &source[start..];
    let simple = |kind, end: Option<usize>| {
        Some(Token {
            kind,
            range: start..end.map_or(source.len(), |e| start + e),
            name: start..start,
        })
    };
    let until = |marker: &str| rest.find(marker).map(|i| i + marker.len());
    if let Some(body) = rest.strip_prefix("<!--") {
        return simple(TokenKind::Comment, body.find("-->").map(|i| i + 7));
    }
    if rest.starts_with("<![CDATA[") {
        return simple(TokenKind::Cdata, until("]]>"));
    }
    if rest.starts_with("<?") {
        return simple(TokenKind::Instruction, until("?>").or_else(|| until(">")));
    }
    if rest.starts_with("<!") {
        return simple(TokenKind::Doctype, doctype_end(rest));
    }

    let closing = rest.starts_with("</");
    let name_start = start + if closing { 2 } else { 1 };
    let first = source[name_start..].chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let name_len = source[name_start..]
        .find(|c: char| c.is_whitespace() || matches!(c, '/' | '>' | '<'))
        .unwrap_or(source.len() - name_start);
    let name = name_start..name_start + name_len;
    let end = tag_end(source, name.end)?;
    let self_closing = source[start..end].ends_with("/>");
    Some(Token {
        kind: if closing {
            TokenKind::End
        } else {
            TokenKind::Start { self_closing }
        },
        range: start..end,
        name,
    })
}

fn doctype_end(rest: &str) -> Option<usize> {
    let close = rest.find('>')?;
    match rest.find('[') {
        Some(open) if open < close => {
            let subset = rest[open..].find(']')? + open;
            Some(rest[subset..].find('>')? + subset + 1)
        }
        _ => Some(close + 1),
    }
}

fn tag_end(source: &str, from: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut pos = from;
    let mut after_equals = false;
    while pos < bytes.len() {
        match bytes[pos] {
            b'>' => return Some(pos + 1),
            quote @ (b'"' | b'\'') if after_equals => {
                match source[pos + 1..].find(quote as char) {
                    Some(len) => pos += len + 1,
                    None => return source[pos..].find('>').map(|i| pos + i + 1),
                }
                after_equals = false;
            }
            b'=' => after_equals = true,
            c if !c.is_ascii_whitespace() => after_equals = false,
            _ => {}
        }
        pos += 1;
    }
    None
}

#[derive(Debug, Clone)]
pub(crate) struct Attribute {
    pub name: String,
    pub value: String,
    pub value_range: Range<usize>,
    pub range: Range<usize>,
}

pub(crate) fn attributes(source: &str, tag: &Token) -> Vec<Attribute> {
    let bytes = source.as_bytes();
    let end = tag.range.end.saturating_sub(1);
    let skip_space = |mut pos: usize| {
        while pos < end && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        pos
    };
    let mut result = Vec::new();
    let mut pos = tag.name.end;
    while pos < end {
        let start = pos;
        pos = skip_space(pos);
        let name_start = pos;
        while pos < end && !bytes[pos].is_ascii_whitespace() && !matches!(bytes[pos], b'=' | b'/') {
            pos += 1;
        }
        if pos == name_start {
            pos += 1;
            continue;
        }
        let name = source[name_start..pos].to_owned();
        let mut value = pos..pos;
        let equals = skip_space(pos);
        if equals < end && bytes[equals] == b'=' {
            let open = skip_space(equals + 1);
            if open < end && matches!(bytes[open], b'"' | b'\'') {
                let close = source[open + 1..end]
                    .find(bytes[open] as char)
                    .map_or(end, |i| open + 1 + i);
                value = open + 1..close;
                pos = (close + 1).min(end);
            } else {
                let len = source[open..end]
                    .find(|c: char| c.is_whitespace())
                    .unwrap_or(end - open);
                value = open..open + len;
                if value.end == end && source[value.clone()].ends_with('/') {
                    value.end -= 1;
                }
                pos = open + len;
            }
        }
        result.push(Attribute {
            name,
            value: decode_entities(&source[value.clone()]).into_owned(),
            value_range: value,
            range: start..pos,
        });
    }
    result
}

pub(crate) fn decode_entities(text: &str) -> Cow<'_, str> {
    html_escape::decode_html_entities(text)
}

#[derive(Debug, Default)]
pub(crate) struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    pub fn replace(&mut self, range: Range<usize>, with: impl Into<String>) {
        self.0.push((range, with.into()));
    }

    pub fn delete(&mut self, range: Range<usize>) {
        self.replace(range, "");
    }

    pub fn delete_line(&mut self, source: &str, range: Range<usize>) {
        self.delete(with_line(source, range));
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn apply(mut self, source: &str) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        self.0
            .sort_by(|(a, _), (b, _)| (a.start, b.end).cmp(&(b.start, a.end)));
        let mut result = String::with_capacity(source.len());
        let mut pos = 0;
        for (range, text) in self.0 {
            if range.start < pos {
                continue;
            }
            result.push_str(&source[pos..range.start]);
            result.push_str(&text);
            pos = range.end;
        }
        result.push_str(&source[pos..]);
        (result != source).then_some(result)
    }
}

fn with_line(source: &str, range: Range<usize>) -> Range<usize> {
    let before = source[..range.start].trim_end_matches([' ', '\t']);
    let after = source[range.end..].trim_start_matches([' ', '\t']);
    if before.ends_with('\n') && (after.is_empty() || after.starts_with(['\n', '\r'])) {
        let line = before.strip_suffix('\n').unwrap_or(before);
        line.strip_suffix('\r').unwrap_or(line).len()..source.len() - after.len()
    } else {
        range
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_cover_the_source() {
        for source in [
            "<?xml version='1.0'?><!DOCTYPE html [<!ENTITY a \"b>\">]><html><p a=\"x>y\" b>1 < 2 &amp; 3</p></html>",
            "<script>if (a<b) {'</p>'}</script><style/>text<br/>",
            "<p title='it\"s'>a</p <b>broken",
            "<p class=\"unclosed>text</p>",
            "<!-- open",
            "<",
            "",
        ] {
            let tokens = tokenize(source);
            let mut pos = 0;
            for t in &tokens {
                assert_eq!(t.range.start, pos, "{source}");
                pos = t.range.end;
            }
            assert_eq!(pos, source.len(), "{source}");
        }
    }

    #[test]
    fn script_is_raw() {
        let source = "<script>a</p>b</script><p>";
        let kinds: Vec<_> = tokenize(source).iter().map(|t| t.kind).collect();
        assert_eq!(kinds[1], TokenKind::RawText);
        assert_eq!(kinds.len(), 4);
    }

    #[test]
    fn attribute_forms() {
        let source = "<a  b = 'x &amp; \"y\"' c d=e/>";
        let tokens = tokenize(source);
        let attrs = attributes(source, &tokens[0]);
        let pairs: Vec<_> = attrs.iter().map(|a| (&*a.name, &*a.value)).collect();
        assert_eq!(pairs, [("b", "x & \"y\""), ("c", ""), ("d", "e")]);
    }

    #[test]
    fn deleting_a_line_never_joins_words() {
        let cut = |source: &str| {
            let start = source.find("<x/>").unwrap();
            let mut edits = Edits::default();
            edits.delete_line(source, start..start + 4);
            edits.apply(source).unwrap()
        };
        assert_eq!(cut("a\n  <x/>\nb"), "a\nb");
        assert_eq!(cut("a\r\n<x/>\r\nb"), "a\r\nb");
        assert_eq!(cut("a\n<x/>b"), "a\nb");
        assert_eq!(cut("a <x/> b"), "a  b");
    }
}
