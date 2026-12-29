//! Which book of the library each book on an e-reader is: by what [`find_book`]
//! knows, else by the partial MD5 that KOReader knows a file by

use crate::progress::{library_book_for, AT_ONCE};
use crate::Result;
use kashkol_koreader::{partial_md5_of, EReaderBook, EReaderConnection};
use kashkol_library::{Book, Library};
use std::collections::HashMap;

/// The partial MD5s of the library's books, with what was sent of them before.
/// Only one that a single book has tells anything.
pub(crate) struct Fingerprints(HashMap<String, Option<i64>>);

impl Fingerprints {
    pub(crate) fn read(library: &Library) -> Result<Self> {
        let mut all = Self(HashMap::new());
        for (book_id, path) in library.book_files()? {
            // A file that cannot be read now is not recognised now
            if let Ok(md5) = partial_md5_of(&path) {
                all.add(md5, book_id);
            }
        }
        for copy in library.sent_copies()? {
            all.add(copy.md5, copy.book_id);
        }
        Ok(all)
    }

    fn add(&mut self, md5: String, book_id: i64) {
        let of = self.0.entry(md5).or_insert(Some(book_id));
        if *of != Some(book_id) {
            *of = None;
        }
    }

    pub(crate) fn book(&self, library: &Library, md5: &str) -> Result<Option<Book>> {
        let id = self.0.get(md5).copied().flatten();
        Ok(id.map(|id| library.book(id)).transpose()?)
    }
}

/// The partial MD5s already asked for, by path and size, as reading the books
/// of an e-reader takes time
#[derive(Default)]
pub(crate) struct Hashes(HashMap<(String, Option<u64>), String>);

impl Hashes {
    fn ask(&mut self, ereader: &mut dyn EReaderConnection, books: &[&EReaderBook]) -> Result<()> {
        let key = |book: &EReaderBook| (book.path.clone(), book.size);
        let new: Vec<&&EReaderBook> = books
            .iter()
            .filter(|b| !self.0.contains_key(&key(b)))
            .collect();
        for some in new.chunks(AT_ONCE) {
            let paths: Vec<&str> = some.iter().map(|b| b.path.as_str()).collect();
            let mut md5s = ereader.file_md5s(&paths)?;
            if md5s.iter().all(Option::is_none) {
                md5s = ereader.partial_md5s(&paths)?;
            }
            for (book, md5) in some.iter().zip(md5s) {
                if let Some(md5) = md5 {
                    self.0.insert(key(book), md5);
                }
            }
        }
        Ok(())
    }

    fn of(&self, book: &EReaderBook) -> Option<&str> {
        let md5 = self.0.get(&(book.path.clone(), book.size))?;
        Some(md5)
    }
}

/// The book of the library that each of `books` is, if it is one
pub(crate) fn identify(
    library: &Library,
    ereader: &mut dyn EReaderConnection,
    books: &[EReaderBook],
    hashes: &mut Hashes,
) -> Result<Vec<Option<Book>>> {
    let mut found = Vec::with_capacity(books.len());
    for book in books {
        found.push(library_book_for(library, book)?);
    }
    let unknown: Vec<&EReaderBook> = books
        .iter()
        .zip(&found)
        .filter_map(|(book, known)| known.is_none().then_some(book))
        .collect();
    if unknown.is_empty() {
        return Ok(found);
    }
    hashes.ask(ereader, &unknown)?;
    let prints = Fingerprints::read(library)?;
    for (book, known) in books.iter().zip(&mut found) {
        if let (None, Some(md5)) = (&known, hashes.of(book)) {
            *known = prints.book(library, md5)?;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kashkol_koreader::{BookToSend, DeviceInfo, Error, Sidecar};
    use kashkol_library::SentCopy;

    /// As over Wi-Fi: only KOReader's records can be asked for
    struct Wireless;

    impl EReaderConnection for Wireless {
        fn info(&self) -> &DeviceInfo {
            unreachable!()
        }
        fn free_space(&mut self) -> kashkol_koreader::Result<u64> {
            Err(Error::Disconnected)
        }
        fn books(&mut self) -> kashkol_koreader::Result<Vec<EReaderBook>> {
            Err(Error::Disconnected)
        }
        fn send_book(
            &mut self,
            _: &BookToSend,
            _: &mut dyn FnMut(u64, u64),
        ) -> kashkol_koreader::Result<()> {
            Err(Error::Disconnected)
        }
        fn delete_books(&mut self, _: &[String]) -> kashkol_koreader::Result<()> {
            Err(Error::Disconnected)
        }
        fn sidecars(
            &mut self,
            paths: &[&str],
        ) -> kashkol_koreader::Result<Vec<kashkol_koreader::Result<Option<Sidecar>>>> {
            Ok(paths
                .iter()
                .map(|path| {
                    Ok(Some(Sidecar {
                        partial_md5: Some((*path).to_owned()),
                        ..Sidecar::default()
                    }))
                })
                .collect())
        }
        fn keep_alive(&mut self) -> kashkol_koreader::Result<()> {
            Ok(())
        }
        fn eject(&mut self) -> kashkol_koreader::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn what_was_sent_before_is_still_known() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("Books")).unwrap();
        let file = dir.path().join("Book - Writer.epub");
        std::fs::write(&file, "as it is now").unwrap();
        let book_id = library.add(file).unwrap().book_id;
        let md5 = "0123456789abcdef0123456789abcdef";
        let copy = SentCopy {
            book_id,
            path: "Old Name.epub".into(),
            md5: md5.into(),
        };
        library.remember_sent(&copy).unwrap();
        // The path stands for the checksum in the record of the book there
        let on_ereader = |path: &str| EReaderBook {
            path: path.into(),
            uuid: None,
            title: "Untold".into(),
            authors: Vec::new(),
            size: None,
        };
        let books = [on_ereader(md5), on_ereader("another")];
        let found = identify(&library, &mut Wireless, &books, &mut Hashes::default()).unwrap();
        let ids: Vec<_> = found.iter().map(|b| b.as_ref().map(|b| b.id)).collect();
        assert_eq!(ids, [Some(book_id), None]);
    }
}
