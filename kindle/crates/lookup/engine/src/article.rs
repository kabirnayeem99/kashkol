//! Turns one article of the data file into the text the original prints.

/// Field types that are zero-terminated text for every consumer.
const TEXT_TYPES: &[u8] = b"mtylgxk";
/// The 32-bit length before a field of known size.
const LENGTH_BYTES: usize = size_of::<u32>();

fn until_zero(bytes: &[u8]) -> &[u8] {
    bytes
        .iter()
        .position(|&byte| byte == 0)
        .map_or(bytes, |end| &bytes[..end])
}

/// A 32-bit length followed by that many bytes, as the original reads it.
fn sized_length(bytes: &[u8]) -> Option<usize> {
    let length: [u8; LENGTH_BYTES] = bytes.get(..LENGTH_BYTES)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(length))
        .ok()?
        .checked_add(LENGTH_BYTES)
}

/// Whether the bytes look overwritten by zeros rather than written that way.
pub fn looks_zeroed(data: &[u8], sequence: &[u8]) -> bool {
    /// This many zero bytes in a row are not written on purpose.
    const ZERO_RUN: usize = 16;
    let binary = sequence.iter().any(u8::is_ascii_uppercase);
    !data.is_empty()
        && (data.iter().all(|&byte| byte == 0)
            || (!sequence.is_empty()
                && !binary
                && data.windows(ZERO_RUN).any(|run| run == [0; ZERO_RUN])))
}

/// Rebuilds the layout the original works on: every field preceded by its
/// type, which `sametypesequence` leaves out of the file.
fn fields(data: &[u8], sequence: &[u8]) -> Option<Vec<u8>> {
    let Some((&last, head)) = sequence.split_last() else {
        return Some(data.to_vec());
    };
    let mut out = Vec::with_capacity(data.len() + sequence.len() + LENGTH_BYTES);
    let mut rest = data;
    for &kind in head {
        let length = if kind.is_ascii_uppercase() {
            sized_length(rest)?
        } else {
            until_zero(rest).len() + 1
        };
        out.push(kind);
        out.extend_from_slice(rest.get(..length)?);
        rest = &rest[length..];
    }
    out.push(last);
    if last.is_ascii_uppercase() {
        out.extend_from_slice(&u32::try_from(rest.len()).ok()?.to_le_bytes());
        out.extend_from_slice(rest);
    } else {
        out.extend_from_slice(rest);
        out.push(0);
    }
    Some(out)
}

/// Calls `part` with the type and text of every field that is shown, in order.
/// `None` if the article is cut short.
pub fn parts(data: &[u8], sequence: &[u8], mut part: impl FnMut(u8, &[u8])) -> Option<()> {
    let fields = fields(data, sequence)?;
    let mut at = 0;
    // Kept between fields: an unknown type advances by the previous length.
    let mut length = 0;
    while at < fields.len() {
        let kind = fields[at];
        at += 1;
        let rest = fields.get(at..).unwrap_or_default();
        let text = until_zero(rest);
        match kind {
            b'h' | b'w' | b'm' | b'l' | b'g' | b'x' | b't' | b'k' | b'y' => {
                if !text.is_empty() {
                    part(kind, text);
                }
                length = text.len() + 1;
            }
            b'W' | b'P' => match sized_length(rest) {
                Some(sized) => length = sized,
                None => break,
            },
            _ => {}
        }
        at = at.saturating_add(length);
    }
    Some(())
}

/// The article's text, or `None` if the article is cut short.
pub fn render(data: &[u8], sequence: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() + 1);
    parts(data, sequence, |kind, text| {
        if !matches!(kind, b'k' | b'y') {
            out.push(b'\n');
        }
        match kind {
            b'g' | b'x' => xdxf_to_text(text, &mut out),
            b't' => {
                out.push(b'[');
                out.extend_from_slice(text);
                out.push(b']');
            }
            _ => out.extend_from_slice(text),
        }
    })?;
    Some(out)
}

/// Drops XDXF markup, keeping the text and the transcription brackets.
fn xdxf_to_text(mut text: &[u8], out: &mut Vec<u8>) {
    const ENTITIES: [(&[u8], u8); 5] = [
        (b"&gt;", b'>'),
        (b"&lt;", b'<'),
        (b"&amp;", b'&'),
        (b"&quot;", b'"'),
        (b"&apos;", b'\''),
    ];
    while let Some(&byte) = text.first() {
        let mut used = 1;
        if byte != b'<' {
            match ENTITIES.iter().find(|entity| text.starts_with(entity.0)) {
                Some(&(name, plain)) => {
                    out.push(plain);
                    used = name.len();
                }
                None => out.push(byte),
            }
        } else if let Some(end) = text.iter().position(|&byte| byte == b'>') {
            used = end + 1;
            match &text[1..end] {
                // The headword is repeated in the article: leave it out.
                b"k" => {
                    const CLOSE: &[u8] = b"</k>";
                    if let Some(at) = text[end..]
                        .windows(CLOSE.len())
                        .position(|tag| tag == CLOSE)
                    {
                        used = end + at + CLOSE.len();
                    }
                }
                b"tr" => out.push(b'['),
                b"/tr" => out.push(b']'),
                _ => {}
            }
        }
        // An unclosed "<" is dropped, and the text after it kept.
        text = &text[used..];
    }
}

/// Whether a full-text search looks at dictionaries with this type sequence.
pub fn searchable(sequence: &[u8]) -> bool {
    sequence.is_empty() || sequence.iter().any(|kind| b"mlgxty".contains(kind))
}

fn contains(text: &[u8], word: &[u8]) -> bool {
    word.is_empty() || text.windows(word.len()).any(|part| part == word)
}

/// Whether every word occurs in the article's text fields.
pub fn has_words(data: &[u8], sequence: &[u8], words: &[Vec<u8>]) -> bool {
    let mut missing: Vec<&[u8]> = words.iter().map(Vec::as_slice).collect();
    let mut found_in = |text: &[u8]| {
        missing.retain(|word| !contains(text, word));
        missing.is_empty()
    };
    let mut rest = data;
    let mut head = sequence.split_last().map(|(_, head)| head.iter());
    while !rest.is_empty() {
        // Without a sequence each field starts with its type, which the
        // original counts as part of the field.
        let kind = match &mut head {
            Some(head) => match head.next() {
                Some(&kind) => kind,
                None => break,
            },
            None => rest[0],
        };
        let text = until_zero(rest);
        let length = if TEXT_TYPES.contains(&kind) {
            if found_in(text) {
                return true;
            }
            text.len() + 1
        } else if kind.is_ascii_uppercase() {
            match sized_length(rest) {
                Some(length) => length,
                None => return false,
            }
        } else {
            text.len() + 1
        };
        rest = rest.get(length..).unwrap_or_default();
    }
    match sequence.last() {
        Some(last) if TEXT_TYPES.contains(last) => found_in(until_zero(rest)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_html_field() {
        assert_eq!(render(b"<b>x</b>", b"h").unwrap(), b"\n<b>x</b>");
        assert_eq!(render(b"", b"h").unwrap(), b"");
    }

    #[test]
    fn several_fields_with_and_without_a_sequence() {
        assert_eq!(render(b"ipa\0meaning", b"tm").unwrap(), b"\n[ipa]\nmeaning");
        assert_eq!(
            render(b"tipa\0mmeaning\0", b"").unwrap(),
            b"\n[ipa]\nmeaning"
        );
        let sound = [3, 0, 0, 0, 9, 9, 9, b'k'];
        assert_eq!(render(&sound, b"Wm").unwrap(), b"\nk");
    }

    #[test]
    fn xdxf_markup_is_stripped() {
        let data = b"<k>word</k><tr>w</tr> <b>a &amp; b</b> <";
        assert_eq!(render(data, b"x").unwrap(), b"\n[w] a & b ");
    }

    #[test]
    fn cut_short_articles_are_refused() {
        assert_eq!(render(&[200, 0, 0, 0], b"Wm"), None);
        assert_eq!(render(b"no end", b"mm"), None);
    }

    #[test]
    fn full_text_search() {
        let words = vec![b"two".to_vec(), b"one".to_vec()];
        assert!(has_words(b"one\0and two", b"mm", &words));
        assert!(has_words(b"mone\0mtwo\0", b"", &words));
        assert!(!has_words(b"one", b"m", &words));
        assert!(!searchable(b"h"));
    }
}
