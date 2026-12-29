//! A book's description, HTML from the book or from the user, as paragraphs
//! with its basic formatting. Everything else in it is left out.

use ui::rich::{BOLD, ITALIC, Paragraph, Run, SUBSCRIPT, SUPERSCRIPT, Sort, UNDERLINE};

/// Lists nested deeper are indented no further
const DEEPEST_LIST: usize = 3;

/// Such a space may not end a line; here every space may.
const NO_BREAK: char = '\u{a0}';
/// The most letters kept.
const MAX: usize = 6000;

#[derive(Default)]
struct Builder {
    paragraphs: Vec<Paragraph>,
    runs: Vec<Run>,
    text: String,
    bold: u32,
    italic: u32,
    underline: u32,
    superscript: u32,
    subscript: u32,
    heading: u32,
    quote: u32,
    /// The lists around, each with the number of its last item if numbered.
    lists: Vec<Option<u32>>,
    item: Option<Sort>,
    letters: usize,
}

impl Builder {
    fn style(&self) -> u8 {
        [
            (self.bold, BOLD),
            (self.italic, ITALIC),
            (self.underline, UNDERLINE),
            (self.superscript, SUPERSCRIPT),
            (self.subscript, SUBSCRIPT),
        ]
        .into_iter()
        .filter(|s| s.0 > 0)
        .fold(0, |all, s| all | s.1)
    }

    /// Ends the words in one style.
    fn end_run(&mut self) {
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            let style = self.style();
            self.runs.push(Run { text, style });
        }
    }

    fn end_paragraph(&mut self) {
        self.end_run();
        let sort = match self.item {
            _ if self.heading > 0 => Sort::Heading,
            Some(item) => item,
            None if self.quote > 0 => Sort::Quote,
            None => Sort::Text,
        };
        let runs = std::mem::take(&mut self.runs);
        if runs.iter().any(|r| !r.text.trim().is_empty()) {
            self.paragraphs.push(Paragraph { sort, runs });
            // What follows in the same item goes on without a marker.
            self.item = None;
        }
    }

    fn push(&mut self, c: char) {
        if self.letters < MAX {
            self.text
                .push(if c.is_ascii_whitespace() { ' ' } else { c });
            self.letters += 1;
        }
    }

    fn tag(&mut self, name: &str, closing: bool) {
        let count = |n: &mut u32| *n = if closing { n.saturating_sub(1) } else { *n + 1 };
        match name {
            "b" | "strong" => {
                self.end_run();
                count(&mut self.bold);
            }
            "i" | "em" | "cite" => {
                self.end_run();
                count(&mut self.italic);
            }
            "u" => {
                self.end_run();
                count(&mut self.underline);
            }
            "sup" => {
                self.end_run();
                count(&mut self.superscript);
            }
            "sub" => {
                self.end_run();
                count(&mut self.subscript);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_paragraph();
                count(&mut self.heading);
            }
            "blockquote" => {
                self.end_paragraph();
                count(&mut self.quote);
            }
            "ul" | "ol" => {
                self.end_paragraph();
                if closing {
                    self.lists.pop();
                } else {
                    self.lists.push((name == "ol").then_some(0));
                }
            }
            "li" => {
                self.end_paragraph();
                self.item = None;
                if !closing {
                    let depth = self.lists.len().saturating_sub(1).min(DEEPEST_LIST) as u8;
                    self.item = Some(match self.lists.last_mut() {
                        Some(Some(number)) => {
                            *number += 1;
                            Sort::Numbered {
                                number: *number,
                                depth,
                            }
                        }
                        _ => Sort::Bullet { depth },
                    });
                }
            }
            "hr" => {
                self.end_paragraph();
                self.paragraphs.push(Paragraph {
                    sort: Sort::Divider,
                    runs: Vec::new(),
                });
            }
            "p" | "br" | "div" | "tr" | "table" => self.end_paragraph(),
            _ => {}
        }
    }
}

/// The description without its formatting, a line for each paragraph.
pub fn plain_text(html: &str) -> String {
    let lines = paragraphs(html).into_iter().map(|p| {
        let words: String = p.runs.into_iter().map(|r| r.text).collect();
        words.trim().to_owned()
    });
    let lines: Vec<String> = lines.filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

pub fn paragraphs(html: &str) -> Vec<Paragraph> {
    let mut built = Builder::default();
    // Text without any tag keeps its lines.
    let plain = !html.contains('<');
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        if built.letters >= MAX {
            break;
        }
        if c == '<' {
            let Some(end) = rest.find('>') else { break };
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase();
            if matches!(name.as_str(), "script" | "style") && !closing {
                // Its end tag, of whatever case.
                let close = format!("</{name}");
                let lower = rest.to_ascii_lowercase();
                rest = lower.find(&close).map_or("", |at| &rest[at..]);
                continue;
            }
            built.tag(&name, closing);
            continue;
        }
        if c == '&'
            && let Some(((first, second), length)) = html_characters::reference(rest)
        {
            let plain = |c| if c == NO_BREAK { ' ' } else { c };
            built.push(plain(first));
            if let Some(second) = second {
                built.push(plain(second));
            }
            rest = &rest[length..];
            continue;
        }
        if plain && c == '\n' {
            built.end_paragraph();
        } else {
            built.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    built.end_paragraph();
    built.paragraphs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(html: &str) -> Vec<(Sort, Vec<(String, u8)>)> {
        paragraphs(html)
            .into_iter()
            .map(|p| {
                let runs = p.runs.into_iter().map(|r| (r.text, r.style)).collect();
                (p.sort, runs)
            })
            .collect()
    }

    #[test]
    fn plain_text_is_the_paragraphs_without_their_markup() {
        let html = "<div><p>One &amp; two&#x2014;</p><P class=x>three &bogus; <b>four</b>";
        assert_eq!(plain_text(html), "One & two—\nthree &bogus; four");
        assert_eq!(plain_text("a < b"), "a");
        let styled = "<style>p{}</style><p>Caf&eacute;&nbsp;Goi&acirc;nia</p>";
        assert_eq!(plain_text(styled), "Café Goiânia");
        assert_eq!(plain_text("one\n\ntwo"), "one\ntwo");
    }

    #[test]
    fn basic_formatting_is_kept_and_the_rest_left_out() {
        let run = |text: &str, style| (text.to_owned(), style);
        assert_eq!(
            told(
                "<h2>About</h2><p>A <b>bold</b> &amp; <I>leaning</i> word.</p><script>x()</script>"
            ),
            [
                (Sort::Heading, vec![run("About", 0)]),
                (
                    Sort::Text,
                    vec![
                        run("A ", 0),
                        run("bold", BOLD),
                        run(" & ", 0),
                        run("leaning", ITALIC),
                        run(" word.", 0)
                    ]
                ),
            ]
        );
        let list = told("<ol><li>one</li><li>two</li></ol><hr><blockquote>said</blockquote>");
        let sorts: Vec<Sort> = list.iter().map(|p| p.0).collect();
        assert_eq!(
            sorts,
            [
                Sort::Numbered {
                    number: 1,
                    depth: 0
                },
                Sort::Numbered {
                    number: 2,
                    depth: 0
                },
                Sort::Divider,
                Sort::Quote
            ]
        );
        assert_eq!(told("first\nsecond").len(), 2);
        // Broken input ends quietly.
        assert_eq!(told("a <b unfinished").len(), 1);
        assert!(told("<style>never closed").is_empty());
        let long = "x".repeat(MAX * 2);
        assert_eq!(told(&long)[0].1[0].0.len(), MAX);
    }
}
