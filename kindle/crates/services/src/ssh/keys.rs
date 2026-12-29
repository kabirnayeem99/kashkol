//! Whose keys may log in. Only their number is ever taken out of the file.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The file of allowed keys, in Kashkol's folder and in KOReader's.
pub const FILE: &str = "authorized_keys";
/// No more of the file is read.
const MOST: u64 = 64 << 10;

/// Where the allowed keys are read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Kashkol,
    /// Kashkol has no file of its own; KOReader's is read, never changed.
    KoReader,
}

/// The keys in use: how many, and the folder dropbear reads them from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub count: usize,
    pub source: Option<KeySource>,
    pub(crate) folder: PathBuf,
}

/// The number of lines that hold a public key.
fn count(text: &str) -> usize {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter(|line| {
            let mut words = line.split_whitespace();
            // Options may stand before the kind of key; the key follows it.
            words.any(|w| w.starts_with("ssh-") || w.starts_with("ecdsa-sha2-"))
                && words.next().is_some()
        })
        .count()
}

/// The keys in `folder`, if it has the file at all.
fn read(folder: &Path) -> Option<usize> {
    let mut bytes = Vec::new();
    let file = File::open(folder.join(FILE)).ok()?;
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    Some(count(&String::from_utf8_lossy(&bytes)))
}

/// Kashkol's own file decides as soon as it is there, also when it is empty:
/// emptying it takes every key's leave away. Without one, KOReader's.
pub(crate) fn find(own: &Path, koreader: Option<&Path>) -> Keys {
    let from = |folder: &Path, source| {
        read(folder).map(|count| Keys {
            count,
            source: Some(source),
            folder: folder.to_owned(),
        })
    };
    from(own, KeySource::Kashkol)
        .or_else(|| from(koreader?, KeySource::KoReader))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_lines_with_a_key_count() {
        let text = "# ssh-rsa AAAA not me\n\nssh-ed25519 AAAA ada@laptop\n  \
                    no-pty,command=\"x\" ecdsa-sha2-nistp256 BBBB\nssh-rsa\nnonsense here\n";
        assert_eq!(count(text), 2);
    }

    #[test]
    fn kashkols_file_comes_first_and_an_empty_one_allows_nobody() {
        let folder = tempfile::tempdir().unwrap();
        let (own, theirs) = (folder.path().join("own"), folder.path().join("koreader"));
        fs::create_dir_all(&own).unwrap();
        fs::create_dir_all(&theirs).unwrap();
        assert_eq!(find(&own, Some(&theirs)), Keys::default());
        fs::write(theirs.join(FILE), "ssh-rsa AAAA\nssh-rsa BBBB\n").unwrap();
        let found = find(&own, Some(&theirs));
        assert_eq!((found.count, found.source), (2, Some(KeySource::KoReader)));
        assert_eq!(found.folder, theirs);
        fs::write(own.join(FILE), "").unwrap();
        let found = find(&own, Some(&theirs));
        assert_eq!((found.count, found.source), (0, Some(KeySource::Kashkol)));
        assert_eq!(find(&own, None).folder, own);
    }
}
