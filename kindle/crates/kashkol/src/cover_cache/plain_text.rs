//! A book's description in HTML, as plain text.

use super::{MAX_DESCRIPTION, clip};

/// No entity of HTML that is read is longer
pub(crate) const MOST_ENTITY: usize = 10;
const HEX: u32 = 16;

/// Removes HTML tags and decodes the common character references.
pub fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            let Some(end) = rest.find('>') else { break };
            let tag = rest[1..end].trim_start_matches('/').to_ascii_lowercase();
            let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next();
            if matches!(
                name,
                Some("p" | "br" | "div" | "li" | "h1" | "h2" | "h3" | "h4")
            ) {
                out.push('\n');
            }
            rest = &rest[end + 1..];
            continue;
        }
        let entity = rest
            .find(';')
            .filter(|&end| end <= MOST_ENTITY)
            .and_then(|end| Some((decode_entity(&rest[1..end])?, end)));
        match entity {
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
    if !rest.starts_with('<') {
        out.push_str(rest);
    }
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    clip(lines.join("\n"), MAX_DESCRIPTION)
}

pub(crate) fn decode_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        _ => {
            let number = name.strip_prefix('#')?;
            let value = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, HEX).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(value)?
        }
    })
}
