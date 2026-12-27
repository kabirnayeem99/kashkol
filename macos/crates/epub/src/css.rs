use crate::markup::Edits;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AtRule {
    FontFace,
    XpgtImport,
}

/// The stylesheet without the given rules and how many were removed, or `None` if it
/// has none. A rule that is never closed is left alone.
pub(crate) fn remove_rules(css: &str, rule: AtRule) -> Option<(String, usize)> {
    let keyword = match rule {
        AtRule::FontFace => "font-face",
        AtRule::XpgtImport => "import",
    };
    let mut edits = Edits::default();
    let mut pos = 0;
    while pos < css.len() {
        let rest = &css[pos..];
        let is_rule = rest.starts_with('@')
            && rest
                .get(1..1 + keyword.len())
                .is_some_and(|name| name.eq_ignore_ascii_case(keyword));
        if is_rule {
            let closer = if rule == AtRule::FontFace { b'}' } else { b';' };
            let Some(end) = find(css, pos, closer) else {
                break;
            };
            if rule == AtRule::FontFace || imports_xpgt(&css[pos..end]) {
                let space = css[end..].len() - css[end..].trim_start().len();
                edits.delete(pos..end + space);
            }
            pos = end;
        } else {
            pos += skip(rest);
        }
    }
    let count = edits.len();
    edits.apply(css).map(|text| (text, count))
}

fn imports_xpgt(rule: &str) -> bool {
    rule.to_ascii_lowercase()
        .split(['"', '\'', '(', ')', ';'])
        .any(|part| part.trim().ends_with(".xpgt"))
}

fn find(css: &str, mut pos: usize, target: u8) -> Option<usize> {
    while pos < css.len() {
        if css.as_bytes()[pos] == target {
            return Some(pos + 1);
        }
        pos += skip(&css[pos..]);
    }
    None
}

fn skip(rest: &str) -> usize {
    if let Some(body) = rest.strip_prefix("/*") {
        return body.find("*/").map_or(rest.len(), |i| i + 4);
    }
    match rest.chars().next() {
        Some(quote @ ('"' | '\'')) => string_length(rest, quote).unwrap_or(1),
        Some(c) => c.len_utf8(),
        None => 1,
    }
}

fn string_length(rest: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            // An unescaped line end means the quote was never a string.
            '\n' => return None,
            c if c == quote => return Some(i + 1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts(css: &str) -> Option<(String, usize)> {
        remove_rules(css, AtRule::FontFace)
    }

    #[test]
    fn font_faces() {
        let css = "/* @font-face { } */\n@FONT-FACE {\n font-family: \"a}b\"; src: url(x.ttf) }\n\np { color: red }\n@font-face{src:url(y)}";
        assert_eq!(
            fonts(css),
            Some(("/* @font-face { } */\np { color: red }\n".into(), 2))
        );
        assert_eq!(fonts("p{}"), None);
        assert_eq!(fonts("@font-face { src: url(x)"), None);
        assert_eq!(fonts("p { content: '\\'@font-face{}' }"), None);
    }

    #[test]
    fn xpgt_imports() {
        let css = "@import url(\"a.css\");\n@import url(page.xpgt);\n@import 'b.XPGT' all;\np{}";
        assert_eq!(
            remove_rules(css, AtRule::XpgtImport),
            Some(("@import url(\"a.css\");\np{}".into(), 2))
        );
    }
}
