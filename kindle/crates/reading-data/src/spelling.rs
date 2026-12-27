//! On the Kindle one folder has two names, `/mnt/us` and `/mnt/base-us` (the
//! first is a view of the second, not a link). KOReader has written both;
//! Kashkol uses `/mnt/us` and turns every book's path into that.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

const ALIASES: (&str, &str) = ("/mnt/base-us", "/mnt/us");

#[cfg(test)]
thread_local! {
    /// Stands in for [`ALIASES`], so that both names can exist in a test
    pub(crate) static TEST: std::cell::RefCell<Option<(PathBuf, PathBuf)>> =
        const { std::cell::RefCell::new(None) };
}

fn aliases() -> (PathBuf, PathBuf) {
    #[cfg(test)]
    if let Some(pair) = TEST.with_borrow(Clone::clone) {
        return pair;
    }
    (ALIASES.0.into(), ALIASES.1.into())
}

fn swap<'a>(path: &'a str, from: &Path, to: &Path) -> Option<Cow<'a, str>> {
    let rest = path.strip_prefix(from.to_str()?)?;
    (rest.is_empty() || rest.starts_with('/'))
        .then(|| Cow::Owned(format!("{}{rest}", to.to_string_lossy())))
}

/// `path` in the spelling Kashkol uses. Compare paths of books after this.
pub fn canonical(path: &str) -> Cow<'_, str> {
    let (other, ours) = aliases();
    swap(path, &other, &ours).unwrap_or(Cow::Borrowed(path))
}

/// The other name of a path that is in Kashkol's spelling, if it has one
pub(crate) fn other(path: &str) -> Option<String> {
    let (other, ours) = aliases();
    swap(path, &ours, &other).map(Cow::into_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_names_of_the_kindles_folder() {
        assert_eq!(
            canonical("/mnt/base-us/books/a.epub"),
            "/mnt/us/books/a.epub"
        );
        assert_eq!(canonical("/mnt/us/books/a.epub"), "/mnt/us/books/a.epub");
        assert_eq!(canonical("/mnt/base-usb/a"), "/mnt/base-usb/a");
        assert_eq!(other("/mnt/us/a").as_deref(), Some("/mnt/base-us/a"));
        assert_eq!(other("/mnt/usb/a"), None);
    }
}
