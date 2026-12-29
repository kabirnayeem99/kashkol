//! An article's HTML, as MediaWiki makes it, to plain blocks.

/// One piece of an article, in reading order
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `level` 2 is a section, 3 and more are inside it
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    /// `depth` is 1 for an outer list, `number` is set in numbered lists
    Item {
        depth: u8,
        number: Option<u32>,
        text: String,
    },
    /// A table was here; the app says so in a short note
    Table,
}

const MAX_BLOCKS: usize = 20_000;

/// Elements with no closing tag
const VOID: [&str; 10] = [
    "br", "img", "hr", "meta", "link", "input", "wbr", "source", "area", "col",
];

/// Parts that are about the page and not the subject: left out silently
const HIDDEN_CLASSES: [&str; 20] = [
    "reference",
    "reflist",
    "mw-references-wrap",
    "references",
    "mw-editsection",
    "navbox",
    "infobox",
    "metadata",
    "noprint",
    "hatnote",
    "thumb",
    "toc",
    "mw-empty-elt",
    "sidebar",
    "shortdescription",
    "sistersitebox",
    "mbox-small",
    "ambox",
    "navbar",
    "gallery",
];

struct Reader {
    blocks: Vec<Block>,
    text: String,
    /// What the collected text will become
    kind: Kind,
    /// Numbered lists count, others do not
    lists: Vec<Option<u32>>,
    /// The element being left out, and how many of the same are inside it
    skip: Option<(String, u32)>,
}

#[derive(Clone, Copy)]
enum Kind {
    Paragraph,
    Heading(u8),
    Item(u8, Option<u32>),
}

impl Reader {
    fn flush(&mut self) {
        let text = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.text.clear();
        let kind = std::mem::replace(&mut self.kind, Kind::Paragraph);
        if text.is_empty() || self.blocks.len() >= MAX_BLOCKS {
            return;
        }
        self.blocks.push(match kind {
            Kind::Paragraph => Block::Paragraph(text),
            Kind::Heading(level) => Block::Heading { level, text },
            Kind::Item(depth, number) => Block::Item {
                depth,
                number,
                text,
            },
        });
    }

    fn open(&mut self, name: &str, attributes: &str) {
        if let Some((skipped, depth)) = &mut self.skip {
            *depth += u32::from(name == skipped);
            return;
        }
        let classes = attribute(attributes, "class").unwrap_or_default();
        let hidden = classes
            .split_ascii_whitespace()
            .any(|c| HIDDEN_CLASSES.contains(&c))
            || attributes.contains("display:none")
            || matches!(name, "style" | "script" | "figure" | "math" | "table");
        if hidden && !VOID.contains(&name) {
            // Tables that are only layout or page furniture have these classes
            let furniture = classes
                .split_ascii_whitespace()
                .any(|c| HIDDEN_CLASSES.contains(&c));
            if name == "table" && !furniture {
                self.flush();
                if self.blocks.last() != Some(&Block::Table) {
                    self.blocks.push(Block::Table);
                }
            }
            self.skip = Some((name.to_owned(), 0));
            return;
        }
        match name {
            "p" | "div" | "blockquote" | "pre" | "dl" | "dt" | "dd" => self.flush(),
            "br" => self.text.push(' '),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.kind = Kind::Heading(name.as_bytes()[1] - b'0');
            }
            "ul" | "ol" => {
                self.flush();
                self.lists.push((name == "ol").then_some(0));
            }
            "li" => {
                self.flush();
                let depth = u8::try_from(self.lists.len()).unwrap_or(u8::MAX).max(1);
                let number = self.lists.last_mut().and_then(|n| {
                    *n = n.map(|n| n.saturating_add(1));
                    *n
                });
                self.kind = Kind::Item(depth, number);
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if let Some((skipped, depth)) = &mut self.skip {
            if name == skipped {
                match depth.checked_sub(1) {
                    Some(left) => *depth = left,
                    None => self.skip = None,
                }
            }
            return;
        }
        match name {
            "p" | "div" | "blockquote" | "pre" | "li" | "dt" | "dd" | "h1" | "h2" | "h3" | "h4"
            | "h5" | "h6" => self.flush(),
            "ul" | "ol" => {
                self.flush();
                self.lists.pop();
            }
            _ => {}
        }
    }
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let start = attributes.find(&format!("{name}=\""))? + name.len() + 2;
    let length = attributes[start..].find('"')?;
    Some(&attributes[start..start + length])
}

/// Where the tag that starts `html` ends, skipping over quoted values
fn tag_end(html: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in html.bytes().enumerate() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if c == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

fn decode(text: &str, out: &mut String) {
    /// An entity with its `&` and `;` is not longer than this.
    const MAX_ENTITY_BYTES: usize = 12;
    const HEX: u32 = 16;
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .bytes()
            .take(MAX_ENTITY_BYTES)
            .position(|c| c == b';')
            .map(|end| (&rest[1..end], end));
        let decoded = entity.and_then(|(name, end)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, HEX).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
}

/// Headings with nothing under them, such as a list of sources that was left out
fn without_empty_sections(blocks: Vec<Block>) -> Vec<Block> {
    let mut kept: Vec<Block> = Vec::with_capacity(blocks.len());
    for block in blocks.into_iter().rev() {
        if let Block::Heading { level, .. } = block {
            match kept.last() {
                None => continue,
                Some(Block::Heading { level: next, .. }) if *next <= level => continue,
                _ => {}
            }
        }
        kept.push(block);
    }
    kept.reverse();
    kept
}

pub(crate) fn blocks(html: &str) -> Vec<Block> {
    let mut reader = Reader {
        blocks: Vec::new(),
        text: String::new(),
        kind: Kind::Paragraph,
        lists: Vec::new(),
        skip: None,
    };
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        if reader.skip.is_none() {
            decode(&rest[..at], &mut reader.text);
        }
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment
                .find("-->")
                .map_or("", |end| &comment[end + "-->".len()..]);
            continue;
        }
        let Some(end) = tag_end(rest) else {
            rest = "";
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let (closing, tag) = match tag.strip_prefix('/') {
            Some(tag) => (true, tag),
            None => (false, tag),
        };
        let name_end = tag
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(tag.len());
        let (name, attributes) = tag.split_at(name_end);
        let name = name.to_ascii_lowercase();
        if closing {
            reader.close(&name);
        } else {
            reader.open(&name, attributes);
            if attributes.ends_with('/') && !VOID.contains(&name.as_str()) {
                reader.close(&name);
            }
        }
    }
    if reader.skip.is_none() {
        decode(rest, &mut reader.text);
    }
    reader.flush();
    without_empty_sections(reader.blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Block {
        Block::Paragraph(text.into())
    }

    fn h(level: u8, text: &str) -> Block {
        Block::Heading {
            level,
            text: text.into(),
        }
    }

    fn li(depth: u8, number: Option<u32>, text: &str) -> Block {
        Block::Item {
            depth,
            number,
            text: text.into(),
        }
    }

    #[test]
    fn headings_paragraphs_lists_and_tables() {
        let got = blocks(
            r##"<div class="mw-parser-output"><table class="infobox"><tr><td><table></table></td></tr></table>
<!-- a > comment --><p>A&amp;B <a href="#x" title="a>b">নদী</a><sup class="reference"><a>[1]</a></sup> &#x6A9;&#1578;</p>
<div class="mw-heading mw-heading2"><h2 id="x">History</h2><span class="mw-editsection">[edit]</span></div>
<figure><img src="x"><figcaption>no</figcaption></figure>
<ul><li>one<ul><li>inner</li></ul></li><li>two<br/>lines</li></ul><ol><li>first</li><li>second</li></ol>
<table class="wikitable"><tr><td><table><tr><td>x</td></tr></table></td></tr></table><style>p{}</style>
<h2>References</h2><div class="reflist"><ol><li>book</li></ol></div></div>"##,
        );
        assert_eq!(
            got,
            [
                p("A&B নদী کت"),
                h(2, "History"),
                li(1, None, "one"),
                li(2, None, "inner"),
                li(1, None, "two lines"),
                li(1, Some(1), "first"),
                li(1, Some(2), "second"),
                Block::Table,
            ]
        );
    }

    #[test]
    fn broken_html_never_panics() {
        let html = "<p>a &amp; &#99999999; & é<div class=\"x\"><table><tr></p></div><ul><li>ب</li>";
        for end in (0..=html.len()).filter(|&i| html.is_char_boundary(i)) {
            blocks(&html[..end]);
        }
        assert_eq!(blocks("a</li></ul></table></div>b"), [p("a"), p("b")]);
        blocks(&"<ul>".repeat(1000));
    }
}
