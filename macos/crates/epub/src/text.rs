use std::borrow::Cow;

use crate::markup::{decode_entities, tokenize, Token, TokenKind};

pub(crate) const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdi", "bdo", "big", "cite", "code", "del", "dfn", "em", "font",
    "i", "ins", "kbd", "label", "mark", "math", "q", "rb", "rp", "rt", "ruby", "s", "samp",
    "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u", "var", "wbr",
];

pub(crate) fn body_strings(source: &str) -> Vec<String> {
    let mut strings = Vec::new();
    for_each_body_token(source, |_, text| {
        let text = text.unwrap_or_default();
        let text = text.trim();
        if !text.is_empty() {
            strings.push(text.to_owned());
        }
    });
    strings
}

pub(crate) fn body_text(source: &str) -> String {
    let mut result = String::new();
    let mut in_annotation = 0_usize;
    for_each_body_token(source, |token, text| {
        if let Some(text) = text {
            if in_annotation == 0 {
                result.push_str(&text);
            }
            return;
        }
        let name = token.local_name(source);
        if matches!(name.as_str(), "rt" | "rp") {
            match token.kind {
                TokenKind::Start {
                    self_closing: false,
                } => in_annotation += 1,
                TokenKind::End => in_annotation = in_annotation.saturating_sub(1),
                _ => {}
            }
        } else if !INLINE.contains(&name.as_str()) {
            result.push('\n');
        }
    });
    result
}

fn for_each_body_token<'a>(source: &'a str, mut visit: impl FnMut(&Token, Option<Cow<'a, str>>)) {
    let tokens = tokenize(source);
    let is_body = |token: &Token| {
        matches!(token.kind, TokenKind::Start { .. }) && token.local_name(source) == "body"
    };
    let start = tokens.iter().position(is_body).map_or(0, |i| i + 1);
    let mut in_title = false;
    for token in &tokens[start..] {
        match token.kind {
            TokenKind::Text if !in_title => {
                visit(token, Some(decode_entities(token.text(source))));
            }
            TokenKind::Cdata if !in_title => {
                let text = token.text(source);
                let text = text.strip_prefix("<![CDATA[").unwrap_or(text);
                let text = text.strip_suffix("]]>").unwrap_or(text);
                visit(token, Some(Cow::Borrowed(text)));
            }
            TokenKind::Start { .. } | TokenKind::End => {
                let name = token.local_name(source);
                if name == "title" {
                    in_title = matches!(
                        token.kind,
                        TokenKind::Start {
                            self_closing: false
                        }
                    );
                }
                visit(token, None);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<html><head><title>T</title></head><body><style>x{}</style><p><b>O</b>nce &amp; a&nbsp;time</p><p>two<br/>three</p><script>no</script><!-- no --></body></html>";

    #[test]
    fn extraction() {
        assert_eq!(
            body_strings(PAGE),
            ["O", "nce & a\u{a0}time", "two", "three"]
        );
        let text = body_text(PAGE);
        let lines: Vec<_> = text.split('\n').filter(|l| !l.is_empty()).collect();
        assert_eq!(lines, ["Once & a\u{a0}time", "two", "three"]);
        assert_eq!(body_text("<ruby>漢<rt>かん</rt></ruby>"), "漢");
    }
}
