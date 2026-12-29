/// A page counted from 1, as KOReader's records and statistics count. The app
/// and the engine count from 0, in a plain number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageNumber(pub u32);

impl PageNumber {
    /// Of the page at `index`, counted from 0.
    pub fn of_index(index: u32) -> Self {
        PageNumber(index.saturating_add(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Place, RecordFolders};

    #[test]
    fn the_first_page_is_page_one() {
        assert_eq!(PageNumber::of_index(0), PageNumber(1));
        assert_eq!(PageNumber::of_index(u32::MAX), PageNumber(u32::MAX));
    }

    /// The record is KOReader's too: its line stays as it was.
    #[test]
    fn a_record_keeps_the_number_from_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let book = folder.path().join("made-up.pdf");
        std::fs::write(&book, "made up").expect("a book");
        let mut record = RecordFolders::default()
            .open(book.to_str().expect("a name"))
            .expect("its record");
        record.set_place(&Place::Page(PageNumber::of_index(29)), 0.5);
        record.save().expect("saved");
        let file = folder.path().join("made-up.sdr/metadata.pdf.lua");
        let saved = std::fs::read_to_string(file).expect("read");
        assert!(saved.contains("[\"last_page\"] = 30,"), "{saved}");
        assert_eq!(record.saved_place().page, Some(PageNumber(30)));
    }
}
