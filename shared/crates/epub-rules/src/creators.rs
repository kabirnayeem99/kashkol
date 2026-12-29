//! Which creators of a book are its authors.

/// What calibre writes for an author it does not know
pub const UNKNOWN_AUTHOR: &str = "Unknown";
/// The role of an author in the MARC list of relators
const AUTHOR_ROLE: &str = "aut";

/// A creator with no role, or the role of an author: not a translator or an
/// illustrator
pub fn is_author_role(role: Option<&str>) -> bool {
    role.map(str::trim)
        .is_none_or(|role| role.is_empty() || role.eq_ignore_ascii_case(AUTHOR_ROLE))
}

/// Keeps the creators who are authors. Where none is, all stay, as an editor's
/// name is better than none.
pub fn keep_authors<T>(creators: &mut Vec<T>, is_author: impl Fn(&T) -> bool) {
    if creators.iter().any(&is_author) {
        creators.retain(is_author);
    }
}

/// Whether a name says who it is
pub fn is_real_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name != UNKNOWN_AUTHOR
}

#[cfg(test)]
mod tests {
    use super::*;

    fn authors<'a>(creators: &[(&'a str, Option<&str>)]) -> Vec<&'a str> {
        let mut kept = creators.to_vec();
        keep_authors(&mut kept, |c| is_author_role(c.1));
        kept.iter()
            .map(|c| c.0)
            .filter(|n| is_real_name(n))
            .collect()
    }

    #[test]
    fn translators_and_illustrators_are_not_authors() {
        let creators = [
            ("T", Some("trl")),
            ("A", Some("aut")),
            ("I", Some("ill")),
            ("B", None),
            ("C", Some(" ")),
        ];
        assert_eq!(authors(&creators), ["A", "B", "C"]);
    }

    #[test]
    fn without_an_author_all_stay() {
        assert_eq!(
            authors(&[("E", Some("edt")), ("T", Some("trl"))]),
            ["E", "T"]
        );
    }

    #[test]
    fn an_unknown_name_is_no_author() {
        assert!(authors(&[(UNKNOWN_AUTHOR, None), (" ", None)]).is_empty());
    }
}
