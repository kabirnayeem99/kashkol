//! Typographic punctuation.
//!
//! The rules are ported from calibre's `smartypants.py` (SmartyPants by John Gruber,
//! Python port by Chad Miller, maintained by Kovid Goyal; GPL v3), which the plugin calls.
//! Differences:
//! - quotes see the text around inline tags, so `<i>Yes</i>", she said` closes;
//! - blocks with right-to-left text are left alone: whether a curly quote opens or
//!   closes in Urdu and Arabic depends on the font and convention, so a guess would
//!   often be wrong;
//! - backslashes are ordinary characters, and rows of four or more dashes stay.

use std::ops::Range;

use unicode_normalization::char::is_combining_mark;

use crate::markup::{decode_entities, tokenize, Edits, TokenKind};
use crate::text::INLINE;

const SKIPPED: &[&str] = &[
    "style", "pre", "code", "kbd", "script", "math", "samp", "tt", "textarea",
];
/// Stands for skipped content such as code: part of the sentence, never changed.
const PLACEHOLDER: char = 'x';

#[derive(Debug, Clone)]
struct Piece {
    ch: char,
    source: Range<usize>,
    replaced: bool,
}

pub(super) fn smarten(source: &str) -> Option<(String, usize)> {
    let is_rtl_page = decode_entities(source).chars().any(is_rtl);
    let mut edits = Edits::default();
    let mut block: Vec<Piece> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for token in tokenize(source) {
        match token.kind {
            TokenKind::Text if skipped.is_empty() => {
                push_text(source, token.range.clone(), &mut block);
            }
            TokenKind::Start { self_closing } => {
                let name = token.local_name(source);
                if SKIPPED.contains(&name.as_str()) {
                    block.push(virtual_piece(PLACEHOLDER));
                    if !self_closing {
                        skipped.push(name);
                    }
                } else if name == "br" {
                    block.push(virtual_piece('\n'));
                } else if !INLINE.contains(&name.as_str()) && skipped.is_empty() {
                    finish(&mut block, is_rtl_page, &mut edits);
                }
            }
            TokenKind::End => {
                let name = token.local_name(source);
                if skipped.last() == Some(&name) {
                    skipped.pop();
                } else if !INLINE.contains(&name.as_str()) && skipped.is_empty() {
                    finish(&mut block, is_rtl_page, &mut edits);
                }
            }
            TokenKind::Cdata => block.push(virtual_piece(PLACEHOLDER)),
            _ => {}
        }
    }
    finish(&mut block, is_rtl_page, &mut edits);
    let count = edits.len();
    edits.apply(source).map(|text| (text, count))
}

fn virtual_piece(ch: char) -> Piece {
    Piece {
        ch,
        source: 0..0,
        replaced: false,
    }
}

fn push_text(source: &str, range: Range<usize>, block: &mut Vec<Piece>) {
    let mut pos = range.start;
    while pos < range.end {
        let rest = &source[pos..range.end];
        let Some(first) = rest.chars().next() else {
            break;
        };
        let mut length = first.len_utf8();
        let mut ch = first;
        if first == '&' {
            if let Some(end) = rest.bytes().take(40).position(|b| b == b';') {
                let decoded = decode_entities(&rest[..=end]);
                if let Some(entity) = decoded.chars().next().filter(|_| *decoded != rest[..=end]) {
                    ch = entity;
                    length = end + 1;
                }
            }
        }
        block.push(Piece {
            ch,
            source: pos..pos + length,
            replaced: false,
        });
        pos += length;
    }
}

fn finish(block: &mut Vec<Piece>, is_rtl_page: bool, edits: &mut Edits) {
    let pieces = std::mem::take(block);
    if !pieces.iter().any(|p| is_mark(p.ch)) || pieces.iter().any(|p| is_rtl(p.ch)) {
        return;
    }
    if is_rtl_page && !pieces.iter().any(|p| p.ch.is_alphabetic()) {
        return;
    }
    let mut pieces = join_marks(pieces);
    smarten_quotes(&mut pieces);
    for piece in pieces.into_iter().filter(|p| p.replaced) {
        edits.replace(piece.source, piece.ch);
    }
}

fn is_mark(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '-' | '.' | '`')
}

fn is_rtl(ch: char) -> bool {
    matches!(ch,
        '\u{590}'..='\u{8ff}'
        | '\u{fb1d}'..='\u{fdff}'
        | '\u{fe70}'..='\u{fefe}'
        | '\u{10800}'..='\u{10fff}'
        | '\u{1e800}'..='\u{1efff}'
        | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}')
}

fn join_marks(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut result: Vec<Piece> = Vec::with_capacity(pieces.len());
    let mut i = 0;
    while i < pieces.len() {
        let rest = &pieces[i..];
        let matched = match rest[0].ch {
            '-' => match rest.iter().take_while(|p| p.ch == '-').count() {
                2 => Some((2, '\u{2014}')),
                3 => Some((3, '\u{2013}')),
                run if run > 3 => {
                    result.extend_from_slice(&rest[..run]);
                    i += run;
                    continue;
                }
                _ => None,
            },
            '.' if spells(rest, "...") => Some((3, '\u{2026}')),
            '.' if spells(rest, ". . .") => Some((5, '\u{2026}')),
            '`' if spells(rest, "``") => Some((2, '\u{201c}')),
            '\'' if spells(rest, "''") => Some((2, '"')),
            _ => None,
        };
        let joined = matched.filter(|(length, _)| {
            rest[..*length]
                .windows(2)
                .all(|pair| pair[0].source.end == pair[1].source.start)
        });
        match joined {
            Some((length, ch)) => {
                result.push(Piece {
                    ch,
                    source: rest[0].source.start..rest[length - 1].source.end,
                    replaced: true,
                });
                i += length;
            }
            None => {
                result.push(rest[0].clone());
                i += 1;
            }
        }
    }
    result
}

fn spells(pieces: &[Piece], word: &str) -> bool {
    let mut chars = pieces.iter().map(|p| p.ch);
    word.chars().all(|c| chars.next() == Some(c))
}

fn smarten_quotes(pieces: &mut [Piece]) {
    const OPEN: (char, char) = ('\u{201c}', '\u{2018}');
    const CLOSE: (char, char) = ('\u{201d}', '\u{2019}');
    let pick = |ch: char, (double, single): (char, char)| if ch == '"' { double } else { single };

    primes(pieces);
    let mut i = 0;
    while i < pieces.len() {
        let ch = pieces[i].ch;
        if !is_quote(ch) {
            i += 1;
            continue;
        }
        let next = pieces.get(i + 1).map(|p| p.ch);
        if next.is_some_and(is_quote) {
            let after = pieces.get(i + 2).map(|p| p.ch);
            let previous = previous(pieces, i);
            let opens =
                after.is_some_and(is_word) || (opens_after(previous) && !closes_before(after));
            let side = if opens { OPEN } else { CLOSE };
            set(pieces, i, pick(ch, side));
            let second = pieces[i + 1].ch;
            set(pieces, i + 1, pick(second, side));
            i += 2;
            continue;
        }
        let previous = previous(pieces, i);
        let is_decade =
            ch == '\'' && previous.is_none_or(|p| !is_word(p)) && spells_decade(&pieces[i + 1..]);
        let opens = if is_decade {
            false
        } else if next.is_some_and(is_word) {
            previous.is_none_or(|p| !is_word(p))
        } else {
            opens_after(previous) && !closes_before(next)
        };
        set(pieces, i, pick(ch, if opens { OPEN } else { CLOSE }));
        i += 1;
    }
}

fn primes(pieces: &mut [Piece]) {
    let is_number = |ch: char| ch.is_ascii_digit() || matches!(ch, '-' | '.');
    for i in 0..pieces.len() {
        if pieces[i].ch != '\'' {
            continue;
        }
        let before: Vec<char> = pieces[..i]
            .iter()
            .rev()
            .map(|p| p.ch)
            .skip_while(|c| c.is_whitespace())
            .collect();
        let digits = before.iter().take_while(|c| is_number(**c)).count();
        let starts_clean = before.get(digits).is_none_or(|c| !is_word(*c));
        let spaces = count(&pieces[i + 1..], char::is_whitespace);
        let from = i + 1 + spaces;
        let end = from + count(&pieces[from..], is_number);
        let is_digit = |c: char| c.is_ascii_digit();
        if starts_clean
            && before[..digits].iter().copied().any(is_digit)
            && pieces[from..end].iter().any(|p| is_digit(p.ch))
            && pieces.get(end).is_some_and(|p| p.ch == '"')
        {
            set(pieces, i, '\u{2032}');
            set(pieces, end, '\u{2033}');
        }
    }
}

fn count(pieces: &[Piece], test: impl Fn(char) -> bool) -> usize {
    pieces.iter().take_while(|p| test(p.ch)).count()
}

fn set(pieces: &mut [Piece], index: usize, ch: char) {
    pieces[index].ch = ch;
    pieces[index].replaced = true;
}

fn previous(pieces: &[Piece], index: usize) -> Option<char> {
    index.checked_sub(1).map(|i| pieces[i].ch)
}

fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '\'')
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || is_combining_mark(ch)
}

fn opens_after(previous: Option<char>) -> bool {
    previous.is_none_or(|p| {
        p.is_whitespace() || matches!(p, '[' | '{' | '(' | '-' | '\u{201c}' | '\u{2018}')
    })
}

fn closes_before(next: Option<char>) -> bool {
    next.is_none_or(char::is_whitespace)
}

fn spells_decade(rest: &[Piece]) -> bool {
    let mut chars = rest.iter().map(|p| p.ch);
    let mut next_is = |test: fn(&char) -> bool| chars.next().as_ref().is_some_and(test);
    next_is(char::is_ascii_digit) && next_is(char::is_ascii_digit) && next_is(|c| *c == 's')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(source: &str, expected: &str) {
        let result = smarten(source).map_or_else(|| source.to_owned(), |(text, _)| text);
        assert_eq!(result, expected);
    }

    #[test]
    fn examples_from_calibre() {
        check("one two '60s", "one two ’60s");
        check("1440-80's", "1440-80’s");
        check("1440-'80s", "1440-’80s");
        check("1440---'80s", "1440–’80s");
        check("1960s", "1960s");
        check("1960's", "1960’s");
        check("one two 1.1'2.2\"", "one two 1.1′2.2″");
        check("1' 2\"", "1′ 2″");
        check("\"Isn't this fun?\"", "“Isn’t this fun?”");
        check("'abc'", "‘abc’");
        check("<script/><p>It's ok</p>", "<script/><p>It’s ok</p>");
    }

    #[test]
    fn sentences() {
        check(
            "<p title=\"a 'b'\">He said, \"'Yes,' she--well...\"</p>",
            "<p title=\"a 'b'\">He said, “‘Yes,’ she—well…”</p>",
        );
        check(
            "<p>\"<i>Yes</i>\", he said</p>",
            "<p>“<i>Yes</i>”, he said</p>",
        );
        check(
            "<p><b>\"</b>No.\"</p><p>\"</p>",
            "<p><b>“</b>No.”</p><p>”</p>",
        );
        check("don&#39;t &quot;go&quot;", "don’t “go”");
        check("``Hi,'' ''you''", "“Hi,” “you”");
        check("the dogs' (\"big\") bowl", "the dogs’ (“big”) bowl");
        check("a ----- b -- c &nbsp;\"d\"", "a ----- b — c &nbsp;“d”");
        check("He said—\"no\"—and", "He said—“no”—and");
        check("\"...and\"", "“…and”");
        check("C:\\.x \\\"", "C:\\.x \\”");
        check("\"কি?\" \"কি\"", "“কি?” “কি”");
    }

    #[test]
    fn code_is_untouched() {
        for source in [
            "<pre>\"a\" -- 'b'...</pre>",
            "<p><code>\"a\"</code></p>",
            "<style>a{content:\"'\"}</style>",
            "<script>x = \"'\"--</script>",
            "<!-- \"a\" -->",
            "<pre>a <b>\"b\"</b><br/> \"c\"</pre>",
        ] {
            assert_eq!(smarten(source), None, "{source}");
        }
        check(
            "<p>\"<code>\"x\"</code>\"</p>",
            "<p>“<code>\"x\"</code>”</p>",
        );
    }

    #[test]
    fn right_to_left_text_is_untouched() {
        for source in [
            "<p>اس نے کہا \"ہاں\"... -- 'اچھا'</p>",
            "<p>قال: \"نعم\"</p>",
            "<p>The word \"کتاب\" means book.</p>",
            "<p>&#1705; \"</p>",
            "<p>اردو</p><p>\"...\"</p>",
        ] {
            assert_eq!(smarten(source), None, "{source}");
        }
        check("<p>اردو</p><p>\"Urdu\"</p>", "<p>اردو</p><p>“Urdu”</p>");
    }
}
