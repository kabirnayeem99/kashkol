//! Project: Title's two sources of a page count: the file name, then calibre's `#pages`.

/// `P(123)` anywhere in the file name, without its suffix.
pub(crate) fn from_file_name(name: &str) -> Option<u32> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let digits = stem.match_indices("P(").find_map(|(at, _)| {
        let (digits, _) = stem[at + 2..].split_once(')')?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
    })?;
    digits.parse().ok().filter(|_| digits != "0")
}

pub(crate) fn is_epub(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case("epub"))
}

/// Scans the OPF line by line for calibre's custom `#pages` column, in the same order as
/// the plugin: on the line that names it, or on a later line of the multi-line form.
pub(crate) fn from_opf(opf: &[u8]) -> Option<u32> {
    let mut lines = opf.split(|&b| b == b'\n');
    let named = lines.find(|line| position(line, b"#pages").is_some())?;
    let value = match number_after(named, b"&quot;#value#&quot;: ") {
        Some(value) => value,
        None => {
            let mut found = None;
            for line in lines {
                found = number_after(line, b"\"#value#\": ");
                if found.is_some() || position(line, b"\"category_sort\":").is_some() {
                    break;
                }
            }
            found?
        }
    };
    let text = std::str::from_utf8(value).ok()?;
    text.parse().ok().filter(|_| text != "0")
}

fn position(line: &[u8], wanted: &[u8]) -> Option<usize> {
    line.windows(wanted.len()).position(|part| part == wanted)
}

/// The digits between the first `label` and a following comma.
fn number_after<'a>(line: &'a [u8], label: &[u8]) -> Option<&'a [u8]> {
    let mut rest = line;
    while let Some(at) = position(rest, label) {
        rest = &rest[at + label.len()..];
        let length = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        if length > 0 && rest.get(length) == Some(&b',') {
            return Some(&rest[..length]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_name() {
        assert_eq!(from_file_name("A Book P(321).epub"), Some(321));
        assert_eq!(from_file_name("A Book P(x) P(12).epub"), Some(12));
        assert_eq!(from_file_name("A Book P(0).epub"), None);
        assert_eq!(from_file_name("A Book.P(5)"), None);
    }

    #[test]
    fn reads_both_calibre_layouts() {
        let single = br##"<meta name="calibre:user_metadata:#pages" content="{&quot;#value#&quot;: 250, }"/>"##;
        assert_eq!(from_opf(single), Some(250));
        let multi = b"\"#pages\": {\n\"#extra#\": null,\n\"#value#\": 99,\n";
        assert_eq!(from_opf(multi), Some(99));
        let other = b"\"#pages\": {\n\"category_sort\": \"value\",\n\"#value#\": 99,\n";
        assert_eq!(from_opf(other), None);
    }
}
