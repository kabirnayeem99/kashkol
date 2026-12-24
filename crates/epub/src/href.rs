use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

const PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub(crate) fn is_external(href: &str) -> bool {
    if href.starts_with("//") {
        return true;
    }
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

pub(crate) fn decode(href: &str) -> String {
    percent_decode_str(href).decode_utf8_lossy().into_owned()
}

pub(crate) fn resolve(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if is_external(href) {
        return None;
    }
    let path = href.split(['#', '?']).next().unwrap_or_default();
    if path.is_empty() {
        return Some(base.to_owned());
    }
    Some(join(dirname(base), &decode(path)))
}

pub(crate) fn resolve_manifest(opf: &str, href: &str) -> Option<String> {
    match (href.find('#'), href.find('.')) {
        (Some(hash), Some(dot)) if hash > 0 && hash < dot && !is_external(href) => {
            Some(join(dirname(opf), &decode(href)))
        }
        _ => resolve(opf, href),
    }
}

fn join(dir: &str, path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    let base = if path.starts_with('/') { "" } else { dir };
    for part in base.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            // A leading ".." is kept, so the result never matches a file in the book.
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

pub(crate) fn dirname(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(crate) fn basename(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, base)| base)
}

pub(crate) fn extension(name: &str) -> String {
    basename(name)
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase())
}

/// A percent-encoded link from the file `from` to the file `to`.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let dir: Vec<&str> = dirname(from).split('/').filter(|p| !p.is_empty()).collect();
    let target: Vec<&str> = to.split('/').collect();
    let shared = dir
        .iter()
        .zip(target.iter().take(target.len().saturating_sub(1)))
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts = vec![".."; dir.len() - shared];
    parts.extend(&target[shared..]);
    encode(&parts.join("/"))
}

pub(crate) fn encode(path: &str) -> String {
    utf8_percent_encode(path, PATH).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolving() {
        let r = |base, href| resolve(base, href).unwrap();
        assert_eq!(
            r("OEBPS/toc.ncx", "Text/a%20b.xhtml#x"),
            "OEBPS/Text/a b.xhtml"
        );
        assert_eq!(r("OEBPS/Text/a.xhtml", "../i/b.jpg"), "OEBPS/i/b.jpg");
        assert_eq!(r("a.xhtml", "../../x"), "../../x");
        assert_eq!(r("d/a.xhtml", "#frag"), "d/a.xhtml");
        assert_eq!(r("d/a.xhtml", "/b.css"), "b.css");
        assert_eq!(resolve("a", "https://x.org/a"), None);
        assert_eq!(resolve("a", "data:image/png;base64,xx"), None);
        assert_eq!(resolve_manifest("c.opf", "a#1.xhtml").unwrap(), "a#1.xhtml");
        assert_eq!(
            relative("OEBPS/content.opf", "OEBPS/a b.html"),
            "a%20b.html"
        );
        assert_eq!(relative("OEBPS/x/c.opf", "f/z.ttf"), "../../f/z.ttf");
        assert_eq!(
            resolve("x/c.opf", &relative("x/c.opf", "y/باب #1.x")).unwrap(),
            "y/باب #1.x"
        );
    }
}
