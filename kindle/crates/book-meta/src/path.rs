//! crengine's handling of the paths written inside an EPUB.

const MAX_PATH: usize = 4096;

/// Decodes `%xx` escapes; an invalid one leaves the whole string as it was.
pub(crate) fn percent_decode(text: &str) -> String {
    try_percent_decode(text).unwrap_or_else(|| text.to_owned())
}

fn try_percent_decode(text: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        const HEX: u32 = 16;
        let high = char::from(bytes.next()?).to_digit(HEX)?;
        let low = char::from(bytes.next()?).to_digit(HEX)?;
        let value = (high * HEX + low) as u8;
        if value == 0 {
            return None;
        }
        decoded.push(value);
    }
    String::from_utf8(decoded).ok()
}

/// The part of `path` up to and including the last separator, or `empty` if there is none.
pub(crate) fn directory<'a>(path: &'a str, empty: &'a str) -> &'a str {
    path.rfind(['/', '\\']).map_or(empty, |at| &path[..=at])
}

/// Resolves `path` against the directory `base`, as `LVCombinePaths` does. A result too
/// long to be a real entry name comes back empty.
pub(crate) fn combine(base: &str, path: &str) -> String {
    if path.starts_with(['/', '\\']) {
        return path.to_owned();
    }
    if base.len() + path.len() > MAX_PATH {
        return String::new();
    }
    let mut joined: Vec<char> = base.chars().collect();
    let separator = base
        .chars()
        .chain(path.chars())
        .find(|&c| c == '/' || c == '\\')
        .unwrap_or('/');
    if joined.last().is_some_and(|&c| c != separator) {
        joined.push(separator);
    }
    joined.extend(path.chars());
    for c in &mut joined {
        if *c == '/' || *c == '\\' {
            *c = separator;
        }
    }

    /// The characters of `/../`, and where its last one is.
    const PARENT_STEP: usize = 4;
    const PARENT_STEP_END: usize = 3;
    // Remove "directory/.." pairs, one at a time from the left.
    loop {
        let mut element_start = 0;
        let mut removed = false;
        for at in 0..joined.len().saturating_sub(PARENT_STEP) {
            if joined[at] != separator {
                continue;
            }
            if joined[at + 1] != '.' {
                element_start = at + 1;
            } else if joined[at + 2] == '.' && joined[at + PARENT_STEP_END] == separator {
                joined.drain(element_start..at + PARENT_STEP);
                removed = true;
                break;
            }
        }
        if !removed || joined.len() < PARENT_STEP {
            break;
        }
    }

    let mut result: String = joined.into_iter().collect();
    let dot = format!("{separator}.{separator}");
    while result.contains(&dot) {
        result = result.replacen(&dot, &separator.to_string(), 1);
    }
    let start = format!(".{separator}");
    match result.strip_prefix(&start) {
        Some(rest) if !rest.is_empty() => rest.to_owned(),
        _ => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_like_crengine() {
        assert_eq!(combine("OPS/", "images/a.jpg"), "OPS/images/a.jpg");
        assert_eq!(combine("OPS/text/", "../images/a.jpg"), "OPS/images/a.jpg");
        assert_eq!(combine("OPS/", "./a.jpg"), "OPS/a.jpg");
        assert_eq!(combine("", "a.jpg"), "a.jpg");
        assert_eq!(combine("./", "a.jpg"), "a.jpg");
        assert_eq!(combine("OPS/", "/a.jpg"), "/a.jpg");
    }

    #[test]
    fn decodes_percent_escapes_only_when_all_are_valid() {
        assert_eq!(percent_decode("a%20b%E0%A6%95"), "a bক");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%20%zz"), "%20%zz");
        assert_eq!(percent_decode("%FF"), "%FF");
    }
}
