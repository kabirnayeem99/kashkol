//! Article fields to a short list of blocks for drawing. This reads the small
//! part of HTML, XDXF and Pango markup that dictionaries use; it is no HTML
//! engine, and takes any damaged input.

/// Nesting beyond this is ignored.
const MAX_DEPTH: usize = 64;
/// No tag or entity name of interest is longer.
const MAX_ENTITY: usize = 10;

/// The writing system of a run, which decides the font and shaping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Script {
    /// Latin and everything not named here.
    #[default]
    Latin,
    Arabic,
    Bengali,
}

/// Text in one style and one script.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub script: Script,
    /// The `lang` attribute in force, if the dictionary gives one.
    pub lang: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    /// The first line of a list item, numbered in an ordered list.
    Item {
        number: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// How many lists the block is inside.
    pub depth: u8,
    /// Laid out right to left.
    pub rtl: bool,
    pub spans: Vec<Span>,
}

struct Element {
    name: String,
    bold: bool,
    italic: bool,
    lang: Option<String>,
    rtl: Option<bool>,
    /// For a list: whether it is numbered, and the last number.
    list: Option<(bool, u32)>,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    open: Vec<Element>,
    /// Set by `<li>` until its first block is out.
    item: Option<Kind>,
    rtl: Option<bool>,
    space: bool,
}

fn script_of(c: char) -> Option<Script> {
    match c {
        '\u{600}'..='\u{6ff}'
        | '\u{750}'..='\u{77f}'
        | '\u{8a0}'..='\u{8ff}'
        | '\u{fb50}'..='\u{fdff}'
        | '\u{fe70}'..='\u{fefc}' => Some(Script::Arabic),
        '\u{980}'..='\u{9ff}' => Some(Script::Bengali),
        c if c.is_alphabetic() => Some(Script::Latin),
        // Spaces, digits and punctuation go with their neighbours.
        _ => None,
    }
}

impl Builder {
    fn depth(&self) -> u8 {
        let lists = self.open.iter().filter(|e| e.list.is_some()).count();
        u8::try_from(lists).unwrap_or(u8::MAX)
    }

    fn end_block(&mut self) {
        self.space = false;
        let spans = std::mem::take(&mut self.spans);
        if spans.is_empty() {
            return;
        }
        let strong = |wanted: bool| {
            let mut chars = spans.iter().flat_map(|span| span.text.chars());
            chars.any(|c| script_of(c).is_some_and(|s| (s == Script::Arabic) == wanted))
        };
        // Only a block wholly in Arabic script turns: a headword followed by
        // its transliteration stays left to right.
        let rtl = self.rtl.unwrap_or_else(|| strong(true) && !strong(false));
        let depth = self.depth();
        self.blocks.push(Block {
            kind: self.item.take().unwrap_or(Kind::Paragraph),
            depth,
            rtl,
            spans,
        });
    }

    fn push(&mut self, c: char) {
        if c.is_ascii_whitespace() {
            self.space = !self.spans.is_empty();
            return;
        }
        if self.spans.is_empty() {
            self.rtl = self.open.iter().rev().find_map(|e| e.rtl);
        }
        let space = std::mem::take(&mut self.space);
        let bold = self.open.iter().any(|e| e.bold);
        let italic = self.open.iter().any(|e| e.italic);
        let lang = self.open.iter().rev().find_map(|e| e.lang.as_deref());
        let script = script_of(c);
        if let Some(last) = self.spans.last_mut() {
            if space {
                last.text.push(' ');
            }
            let same_style =
                last.bold == bold && last.italic == italic && last.lang.as_deref() == lang;
            // A run of neutral characters takes the script of its first letter.
            let undecided = !last.text.chars().any(|c| script_of(c).is_some());
            if same_style && (undecided || script.is_none_or(|s| s == last.script)) {
                if undecided && let Some(script) = script {
                    last.script = script;
                }
                last.text.push(c);
                return;
            }
        }
        self.spans.push(Span {
            text: c.to_string(),
            bold,
            italic,
            script: script.unwrap_or_default(),
            lang: lang.map(str::to_owned),
        });
    }

    fn text(&mut self, text: &str) {
        text.chars().for_each(|c| self.push(c));
    }

    /// Closes the innermost element of this name and all inside it.
    fn close(&mut self, name: &str) {
        if let Some(at) = self.open.iter().rposition(|e| e.name == name) {
            if matches!(name, "ul" | "ol" | "li") || is_block(name) {
                self.end_block();
            }
            self.open.truncate(at);
        }
    }

    fn open_tag(&mut self, name: &str, attributes: &str) {
        if name == "br" || name == "hr" {
            self.end_block();
            return;
        }
        if matches!(name, "img" | "meta" | "link" | "input" | "wbr") {
            return;
        }
        if name == "li" {
            self.end_block();
            // An unclosed item ends where the next one starts.
            let list = self.open.iter().rposition(|e| e.list.is_some());
            let from = list.map_or(0, |at| at + 1);
            if let Some(at) = self.open[from..].iter().position(|e| e.name == "li") {
                self.open.truncate(from + at);
            }
            let number = list.and_then(|at| {
                let (ordered, number) = self.open[at].list.as_mut()?;
                *number += 1;
                ordered.then_some(*number)
            });
            self.item = Some(Kind::Item { number });
        } else if is_block(name) || name == "ul" || name == "ol" {
            self.end_block();
        }
        if name == "tr" && attributes.is_empty() {
            // XDXF's transcription and HTML's table row.
            self.push('[');
        }
        if self.open.len() >= MAX_DEPTH {
            return;
        }
        let rtl = attribute(attributes, "dir").and_then(|dir| match dir.as_str() {
            "rtl" => Some(true),
            "ltr" => Some(false),
            _ => None,
        });
        self.open.push(Element {
            bold: matches!(
                name,
                "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th"
            ),
            italic: matches!(name, "i" | "em" | "cite" | "var" | "dfn" | "ex"),
            lang: attribute(attributes, "lang").or_else(|| attribute(attributes, "xml:lang")),
            rtl,
            list: match name {
                "ol" => Some((true, 0)),
                "ul" => Some((false, 0)),
                _ => None,
            },
            name: name.to_owned(),
        });
    }

    /// Reads markup. `lines` keeps newlines as breaks, as XDXF and Pango do,
    /// and XDXF's `<tr>` is a transcription rather than a table row.
    fn markup(&mut self, mut text: &str, lines: bool) {
        while let Some(c) = text.chars().next() {
            let mut used = c.len_utf8();
            match c {
                '<' if text[1..]
                    .starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) =>
                {
                    if let Some(rest) = text.strip_prefix("<!--") {
                        const COMMENT_MARKS: usize = "<!--".len() + "-->".len();
                        used = rest.find("-->").map_or(text.len(), |at| at + COMMENT_MARKS);
                    } else if let Some(end) = text.find('>') {
                        used = end + 1;
                        used += self.tag(&text[1..end], &text[used..], lines);
                    } else {
                        // Cut off inside a tag.
                        used = text.len();
                    }
                }
                '&' => match entity(text) {
                    Some((plain, length)) => {
                        self.push(plain);
                        used = length;
                    }
                    None => self.push(c),
                },
                '\n' if lines => self.end_block(),
                _ => self.push(c),
            }
            text = &text[used.min(text.len())..];
        }
    }

    /// Handles what is between `<` and `>`, and returns how much of what
    /// follows is to be skipped.
    fn tag(&mut self, tag: &str, after: &str, lines: bool) -> usize {
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/');
        let end = tag.find(|c: char| c.is_ascii_whitespace() || c == '/');
        let (name, attributes) = tag.split_at(end.unwrap_or(tag.len()));
        let name = name.to_ascii_lowercase();
        let self_closing = attributes.ends_with('/');
        if lines && name == "tr" {
            self.push(if closing { ']' } else { '[' });
            return 0;
        }
        if closing {
            self.close(&name);
            return 0;
        }
        // Style sheets, scripts, and XDXF's repetition of the headword.
        if matches!(name.as_str(), "style" | "script") || (lines && name == "k") {
            let close = format!("</{name}>");
            return after.find(&close).map_or(0, |at| at + close.len());
        }
        if name == "tr" {
            self.end_block();
            return 0;
        }
        self.open_tag(&name, attributes);
        if self_closing {
            self.close(&name);
        }
        0
    }

    fn plain(&mut self, text: &str) {
        for line in text.lines() {
            self.text(line);
            self.end_block();
        }
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "blockquote"
            | "table"
            | "dl"
            | "dt"
            | "dd"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

/// The value of an attribute, quoted or not.
fn attribute(attributes: &str, wanted: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let end = rest.find(|c: char| c == '=' || c.is_ascii_whitespace());
        let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
        let after = after.trim_start();
        let Some(value) = after.strip_prefix('=') else {
            rest = after;
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
            _ => {
                let end = value.find(|c: char| c.is_ascii_whitespace());
                value.split_at(end.unwrap_or(value.len()))
            }
        };
        if name.eq_ignore_ascii_case(wanted) {
            return Some(value.to_ascii_lowercase());
        }
        rest = after;
    }
}

/// The character an entity at the start of `text` stands for, and its length.
fn entity(text: &str) -> Option<(char, usize)> {
    const HEX: u32 = 16;
    let end = text.bytes().take(MAX_ENTITY + 2).position(|b| b == b';')?;
    let name = &text[1..end];
    let plain = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, HEX).ok()?,
            None => number.parse().ok()?,
        };
        char::from_u32(code).filter(|&c| c != '\0')?
    } else {
        match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            "ndash" => '–',
            "mdash" => '—',
            "hellip" => '…',
            "lsquo" => '‘',
            "rsquo" => '’',
            "ldquo" => '“',
            "rdquo" => '”',
            "middot" => '·',
            "times" => '×',
            "deg" => '°',
            "zwnj" => '\u{200c}',
            "zwj" => '\u{200d}',
            _ => return None,
        }
    };
    Some((plain, end + 1))
}

/// The blocks of an article, from its fields and their StarDict type letters.
pub fn blocks<'a>(fields: impl IntoIterator<Item = (u8, &'a [u8])>) -> Vec<Block> {
    let mut builder = Builder::default();
    for (kind, bytes) in fields {
        let text = String::from_utf8_lossy(bytes);
        match kind {
            b'h' => builder.markup(&text, false),
            b'x' | b'g' => builder.markup(&text, true),
            b't' => {
                builder.push('[');
                builder.text(&text);
                builder.push(']');
            }
            _ => builder.plain(&text),
        }
        builder.end_block();
        builder.open.clear();
        builder.item = None;
    }
    builder.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(text: &str) -> Vec<Block> {
        blocks([(b'h', text.as_bytes())])
    }

    fn text(block: &Block) -> String {
        block.spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn breaks_lists_and_styles() {
        let found =
            html("<b>word</b> (w)<br><i>noun</i><br><ol><li>one</li><li>two<br>more</ol>end");
        let texts: Vec<String> = found.iter().map(text).collect();
        assert_eq!(texts, ["word (w)", "noun", "one", "two", "more", "end"]);
        assert!(found[0].spans[0].bold && !found[0].spans[1].bold);
        assert!(found[1].spans[0].italic);
        assert_eq!(found[2].kind, Kind::Item { number: Some(1) });
        assert_eq!(found[3].kind, Kind::Item { number: Some(2) });
        assert_eq!((found[4].kind, found[4].depth), (Kind::Paragraph, 1));
        assert_eq!(found[5].depth, 0);
    }

    #[test]
    fn scripts_directions_and_languages() {
        let found = html("<b>قد</b> (qad)<br>قد ہے۔<br>a বই");
        assert_eq!(found[0].spans[0].script, Script::Arabic);
        assert_eq!(found[0].spans[1].script, Script::Latin);
        assert_eq!(
            (found[0].rtl, found[1].rtl, found[2].rtl),
            (false, true, false)
        );
        assert_eq!(found[2].spans[1].script, Script::Bengali);
        let found = html(r#"<div dir="rtl" lang='UR'>x</div><span class=a>y</span>"#);
        assert!(found[0].rtl && !found[1].rtl);
        assert_eq!(found[0].spans[0].lang.as_deref(), Some("ur"));
        assert_eq!(found[1].spans[0].lang, None);
    }

    #[test]
    fn entities_and_damaged_markup() {
        assert_eq!(
            text(&html("a &amp; &#x27;b&#39; &bogus; & <1")[0]),
            "a & 'b' &bogus; & <1"
        );
        assert_eq!(
            text(&html("x<style>p {}</style><!-- c -->y<b unclosed")[0]),
            "xy"
        );
        for bad in [
            "",
            "<",
            "&",
            "</",
            "<!--",
            "<li></ol></b>",
            "&#99999999;",
            "é<é>é",
            "<a b='>",
        ] {
            html(bad);
        }
        assert!(html(&"<ol><li>".repeat(10_000)).is_empty());
    }

    #[test]
    fn xdxf_plain_and_transcriptions() {
        let found = blocks([
            (b'x', &b"<k>word</k>\n<tr>w</tr> <b>a</b>\nsecond"[..]),
            (b't', b"ipa"),
            (b'm', b"<b>\n\nplain"),
        ]);
        let texts: Vec<String> = found.iter().map(text).collect();
        assert_eq!(texts, ["[w] a", "second", "[ipa]", "<b>", "plain"]);
    }
}
