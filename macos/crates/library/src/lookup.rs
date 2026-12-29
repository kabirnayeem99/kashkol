//! Finding one book, by one of the names it is known by

use crate::error::Result;
use crate::library::Library;
use crate::model::Book;
use crate::{search, store};

impl Library {
    pub fn book(&self, id: i64) -> Result<Book> {
        store::read_book(&self.db(), self.root(), id)
    }

    pub fn book_by_uuid(&self, uuid: String) -> Result<Option<Book>> {
        let db = self.db();
        store::book_id_by(&db, "uuid", &uuid)?
            .map(|id| store::read_book(&db, self.root(), id))
            .transpose()
    }

    /// By the uuid calibre knows it by, for a book imported from calibre
    pub fn book_by_calibre_uuid(&self, uuid: &str) -> Result<Option<Book>> {
        let db = self.db();
        store::book_id_by(&db, "calibre_uuid", uuid)?
            .map(|id| store::read_book(&db, self.root(), id))
            .transpose()
    }

    pub fn book_by_file_name(&self, name: String) -> Result<Option<Book>> {
        let db = self.db();
        store::file_by_name(&db, &name)?
            .map(|file| store::read_book(&db, self.root(), file.book_id))
            .transpose()
    }

    pub fn book_by_title(&self, title: &str, authors: &[String]) -> Result<Option<Book>> {
        let db = self.db();
        search::book_by_title_and_authors(&db, title, authors)?
            .map(|id| store::read_book(&db, self.root(), id))
            .transpose()
    }
}
