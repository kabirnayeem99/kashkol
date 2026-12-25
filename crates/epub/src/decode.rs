use encoding_rs::{Encoding, ISO_2022_JP, UTF_16BE, UTF_16LE, UTF_8};

use crate::markup::{attributes, tokenize, Edits, TokenKind};

#[derive(Debug)]
pub(crate) struct Decoded {
    pub text: String,
    pub encoding: &'static Encoding,
    pub lossy: bool,
}

impl Decoded {
    fn new(bytes: &[u8], encoding: &'static Encoding) -> Self {
        let (text, encoding, lossy) = encoding.decode(bytes);
        Self {
            text: text.into_owned(),
            encoding,
            lossy,
        }
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Decoded {
    if let Some((encoding, _)) = Encoding::for_bom(bytes) {
        return Decoded::new(bytes, encoding);
    }
    if bytes.starts_with(b"<\0") {
        return Decoded::new(bytes, UTF_16LE);
    }
    if bytes.starts_with(b"\0<") {
        return Decoded::new(bytes, UTF_16BE);
    }
    let declared = declared_encoding(bytes);
    let escaped = declared == Some(ISO_2022_JP) && bytes.contains(&0x1b);
    if !escaped && std::str::from_utf8(bytes).is_ok() {
        return Decoded::new(bytes, UTF_8);
    }
    Decoded::new(bytes, declared.unwrap_or(UTF_8))
}

fn declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(50 * 1024)];
    let (head, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(head);
    let (range, _) = declarations(&head).into_iter().next()?;
    Encoding::for_label(head[range].as_bytes())
}

fn declarations(text: &str) -> Vec<(std::ops::Range<usize>, Option<std::ops::Range<usize>>)> {
    if let Some(rest) = text.strip_prefix("@charset \"") {
        let end = rest.find('"').unwrap_or(0);
        return vec![(10..10 + end, None)];
    }
    let mut found = Vec::new();
    for token in tokenize(text) {
        match token.kind {
            TokenKind::Instruction if token.text(text).starts_with("<?xml ") => {
                let mut tag = token.clone();
                tag.name = token.range.start..token.range.start + 5;
                tag.range.end -= 1;
                found.extend(
                    attributes(text, &tag)
                        .into_iter()
                        .filter(|a| a.name == "encoding")
                        .map(|a| (a.value_range, None)),
                );
            }
            TokenKind::Start { .. } => match token.local_name(text).as_str() {
                "meta" => {
                    for attribute in attributes(text, &token) {
                        let raw = &text[attribute.value_range.clone()];
                        let start = attribute.value_range.start;
                        if attribute.name.eq_ignore_ascii_case("charset") {
                            found.push((attribute.value_range, Some(token.range.clone())));
                        } else if attribute.name.eq_ignore_ascii_case("content") {
                            if let Some(at) = raw.to_ascii_lowercase().find("charset=") {
                                let from = at + "charset=".len();
                                let len = raw[from..]
                                    .find(|c: char| {
                                        !(c.is_ascii_alphanumeric() || "-_".contains(c))
                                    })
                                    .unwrap_or(raw.len() - from);
                                found.push((
                                    start + from..start + from + len,
                                    Some(token.range.clone()),
                                ));
                            }
                        }
                    }
                }
                "body" => break,
                _ => {}
            },
            _ => {}
        }
    }
    found
}

pub(crate) fn declare_utf8(text: &str) -> String {
    let mut edits = Edits::default();
    for (range, _) in declarations(text) {
        if !text[range.clone()].eq_ignore_ascii_case("utf-8") {
            edits.replace(range, "utf-8");
        }
    }
    edits.apply(text).unwrap_or_else(|| text.to_owned())
}

pub(crate) fn charset_metas(text: &str) -> Vec<std::ops::Range<usize>> {
    declarations(text)
        .into_iter()
        .filter_map(|(_, meta)| meta)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects() {
        let utf8 = decode("<?xml version='1.0' encoding='iso-8859-1'?><p>اردو</p>".as_bytes());
        assert_eq!((utf8.encoding, utf8.lossy), (UTF_8, false));

        let latin = decode(b"<meta charset=\"windows-1252\"/><p>\x93caf\xe9\x94</p>");
        assert!(latin.text.ends_with("<p>\u{201c}café\u{201d}</p>"));
        assert!(!latin.lossy);

        let pragma = decode(b"<meta content='text/html; charset=windows-1256'/>\xc7\xd1\xcf\xe6");
        assert!(pragma.text.ends_with("اردو"));

        let undeclared = decode(b"<p>\xe9</p>");
        assert!(undeclared.lossy);

        let utf16: Vec<u8> = "\u{feff}<p>x</p>"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&utf16).text, "<p>x</p>");
        assert_eq!(decode(&utf16[2..]).text, "<p>x</p>");
    }

    #[test]
    fn redeclares() {
        assert_eq!(
            declare_utf8("<?xml version=\"1.0\" encoding=\"big5\"?><meta charset='big5'>"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><meta charset='utf-8'>"
        );
        assert_eq!(
            declare_utf8("@charset \"big5\";a{}"),
            "@charset \"utf-8\";a{}"
        );
    }
}
