//! A highlight's note: saved into the book's reading record, and while it is
//! typed, the words not yet saved kept in a file of Kashkol's own.

use std::fs;
use std::path::{Path, PathBuf};

use reading_data::{AnnotationId, ReadingRecord};
use replace_file::{Leftover, Safety, replace};

/// FNV-1a, so that a draft's name does not change from one build to the next.
const HASH_START: u64 = 0xcbf2_9ce4_8422_2325;
const HASH_PRIME: u64 = 0x100_0000_01b3;

/// A name for the draft that stays the same from one run to the next.
fn draft_of(data: &Path, book: &str, start: &str, end: &str) -> PathBuf {
    let parts = [book, start, end];
    let hash = parts
        .iter()
        .flat_map(|p| p.bytes().chain([0]))
        .fold(HASH_START, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(HASH_PRIME)
        });
    data.join("drafts").join(format!("note-{hash:016x}.txt"))
}

/// Takes away the unsaved words of a highlight that is no more.
pub fn forget(data: Option<&Path>, book: &str, start: &str, end: &str) {
    if let Some(data) = data {
        // Mostly there is none.
        let _ = fs::remove_file(draft_of(data, book, start, end));
    }
}

fn write_draft(path: &Path, text: &str) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    fs::create_dir_all(folder)?;
    let new = path.with_extension("new");
    replace(
        path,
        &new,
        Safety::DurableFile,
        Leftover::Left,
        text.as_bytes(),
    )
}

/// The words of a note being typed.
pub(crate) struct Draft {
    /// The note as it is saved.
    saved: String,
    /// Where unsaved words are kept, if anywhere, and what is in there.
    file: Option<PathBuf>,
    kept: String,
}

impl Draft {
    /// The draft of one highlight's note, and the words to start typing with:
    /// those kept from before, else the saved ones. `place` is the book and
    /// the two ends of the highlight.
    pub(crate) fn open(
        data: Option<&Path>,
        place: (&str, &str, &str),
        saved: String,
    ) -> (Draft, String) {
        let (book, start, end) = place;
        let file = data.map(|data| draft_of(data, book, start, end));
        let kept = file.as_deref().and_then(|p| fs::read_to_string(p).ok());
        let text = kept.clone().unwrap_or_else(|| saved.clone());
        let draft = Draft {
            kept: kept.unwrap_or_else(|| saved.clone()),
            saved,
            file,
        };
        (draft, text)
    }

    /// Whether the words differ from the saved note.
    pub(crate) fn changed(&self, text: &str) -> bool {
        text.trim() != self.saved.trim()
    }

    /// Whether the words are not yet as the file has them.
    pub(crate) fn behind(&self, text: &str) -> bool {
        text != self.kept
    }

    pub(crate) fn keep(&mut self, text: &str) {
        if !self.behind(text) {
            return;
        }
        let Some(path) = &self.file else {
            return;
        };
        // One that fails is tried again at the next rest.
        let kept = if self.changed(text) {
            write_draft(path, text).is_ok()
        } else {
            let _ = fs::remove_file(path);
            true
        };
        if kept {
            text.clone_into(&mut self.kept);
        }
    }

    /// The words are saved or given up: the file goes.
    pub(crate) fn discard(&self) {
        if let Some(path) = &self.file {
            let _ = fs::remove_file(path);
        }
    }
}

/// Marked words as they are shown: in quotes and on one line, though they may
/// cross paragraphs.
pub(crate) fn quoted(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    format!("“{}”", words.join(" "))
}

/// Writes the words as the highlight's note; blank words take it away. False
/// if the record could not be saved; it is tried again when the book closes.
pub(crate) fn save(record: &mut ReadingRecord, id: &AnnotationId, words: &str, now: &str) -> bool {
    let note = Some(words.trim()).filter(|n| !n.is_empty());
    record.edit_annotation(id, now, |a| a.set_note(note));
    record.save().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: (&str, &str, &str) = ("/books/made-up.epub", "/body/p[1]", "/body/p[2]");

    fn open(data: &Path, saved: &str) -> (Draft, String) {
        Draft::open(Some(data), PLACE, saved.to_owned())
    }

    #[test]
    fn unsaved_words_are_there_the_next_time_until_discarded() {
        let data = tempfile::tempdir().expect("a folder");
        let (mut draft, text) = open(data.path(), "old");
        assert_eq!(text, "old");
        assert!(!draft.behind("old"));
        draft.keep("new words");
        assert!(!draft.behind("new words"));
        assert_eq!(open(data.path(), "old").1, "new words");
        draft.discard();
        assert_eq!(open(data.path(), "old").1, "old");
    }

    #[test]
    fn words_back_to_the_saved_ones_leave_no_file() {
        let data = tempfile::tempdir().expect("a folder");
        let (mut draft, _) = open(data.path(), "old");
        draft.keep("new");
        draft.keep("old ");
        assert!(!draft.changed("old "));
        assert_eq!(open(data.path(), "other").1, "other");
    }

    #[test]
    fn a_highlight_that_goes_takes_its_draft() {
        let data = tempfile::tempdir().expect("a folder");
        let (mut draft, _) = open(data.path(), "");
        draft.keep("words");
        forget(Some(data.path()), PLACE.0, PLACE.1, PLACE.2);
        assert_eq!(open(data.path(), "").1, "");
    }

    #[test]
    fn marked_words_are_quoted_on_one_line() {
        assert_eq!(quoted(" made up\nwords "), "“made up words”");
    }

    #[test]
    fn without_a_data_folder_nothing_is_kept() {
        let (mut draft, _) = Draft::open(None, PLACE, String::new());
        draft.keep("words");
        assert!(draft.behind("words"));
    }
}
