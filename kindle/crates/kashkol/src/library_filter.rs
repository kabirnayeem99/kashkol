//! What the sort and filter page offers of subjects, and what picking one
//! does to the filter.

use std::path::{Path, PathBuf};

use kashkol_services::subjects::Subjects;

use crate::library::Library;
use crate::view::{Filter, Group, Item, Language, Show, SubjectFilter};

/// All books, each subject with how many it has, and those without one.
pub(crate) fn subject_choices(subjects: &Subjects) -> Vec<(String, SubjectFilter)> {
    let mut list = vec![("All".to_owned(), SubjectFilter::All)];
    for c in subjects.subjects() {
        let label = format!("{} · {}", c.name, c.books.len());
        list.push((label, SubjectFilter::Named(c.name)));
    }
    let without = subjects.without_subject().len();
    if without > 0 {
        list.push((format!("No subject · {without}"), SubjectFilter::Without));
    }
    list
}

/// An author or series picked elsewhere gives way to the subject.
pub(crate) fn pick_subject(filter: &mut Filter, subject: SubjectFilter) {
    (filter.author, filter.series) = (None, None);
    filter.subject = subject;
}

/// Shows the books that `filter` picks, and no others.
pub(crate) fn show_only(library: &mut Library, filter: Filter) {
    library.filter = filter;
    library.arrange();
}

/// The book shown apart, above the grid: the one being read, on the library's
/// first page only.
pub(crate) fn strip_book(library: &Library) -> Option<usize> {
    let filter = &library.filter;
    let first_page = filter.folder.as_os_str().is_empty() && filter.group.is_none();
    library.catalogue.current().filter(|_| first_page)
}

/// The places in the list that are in the grid: all but the book `apart`.
pub(crate) fn grid_items(library: &Library, apart: Option<usize>) -> Vec<usize> {
    (0..library.items.len())
        .filter(|&at| match library.items[at] {
            Item::Book(book) => apart != Some(book as usize),
            Item::Folder { .. } | Item::Group { .. } => true,
        })
        .collect()
}

/// The subjects to offer: in a folder, only those of the books in it.
/// `books` are the paths of the list's books.
pub(crate) fn subjects_in(library: &Library, books: &[PathBuf]) -> Vec<String> {
    let folder = &library.filter.folder;
    let within = !folder.as_os_str().is_empty();
    let folder = library.folder().join(folder);
    let inside = |&book: &u64| {
        books
            .get(book as usize)
            .is_some_and(|p| p.starts_with(&folder))
    };
    library
        .subjects
        .subjects()
        .into_iter()
        .filter(|c| !within || c.books.iter().any(inside))
        .map(|c| c.name)
        .collect()
}

/// What is picked besides a subject, for the chip that says so.
pub(crate) fn picked(filter: &Filter) -> Option<String> {
    let show = match filter.show {
        Show::All => None,
        Show::Unread => Some("Unread"),
        Show::Reading => Some("Reading"),
        Show::Finished => Some("Finished"),
    };
    let language = match filter.language {
        Language::All => None,
        Language::English => Some("English"),
        Language::Bangla => Some("বাংলা"),
        Language::Urdu => Some("اردو"),
    };
    filter
        .author
        .clone()
        .or_else(|| filter.series.clone())
        .or_else(|| show.or(language).map(str::to_owned))
}

/// Shows the books of one subject, or of all, in the folder now open.
pub(crate) fn choose_subject(library: &mut Library, subject: SubjectFilter) {
    let folder = library.filter.folder.clone();
    let filter = Filter {
        folder,
        subject,
        ..Filter::default()
    };
    show_only(library, filter);
}

pub(crate) fn open_folder(library: &mut Library, folder: &Path) {
    folder.clone_into(&mut library.filter.folder);
    library.arrange();
}

/// Back out of the folder now open.
pub(crate) fn leave_folder(library: &mut Library) {
    library.filter.folder.pop();
    library.arrange();
}

/// Opens a series or subject, or with `None` leaves the one open.
pub(crate) fn open_group(library: &mut Library, group: Option<Group>) {
    library.filter.group = group;
    library.arrange();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_without_books_offers_only_all() {
        let choices = subject_choices(&Subjects::default());
        assert_eq!(choices, [("All".to_owned(), SubjectFilter::All)]);
    }

    #[test]
    fn the_chip_names_what_else_is_picked() {
        let mut filter = Filter {
            show: Show::Unread,
            language: Language::Urdu,
            ..Filter::default()
        };
        assert_eq!(picked(&filter).as_deref(), Some("Unread"));
        filter.series = Some("A Series".into());
        assert_eq!(picked(&filter).as_deref(), Some("A Series"));
        assert_eq!(picked(&Filter::default()), None);
    }

    #[test]
    fn a_subject_replaces_an_author_or_series() {
        let mut filter = Filter {
            author: Some("A Writer".into()),
            series: Some("A Series".into()),
            ..Filter::default()
        };
        pick_subject(&mut filter, SubjectFilter::Without);
        assert_eq!((filter.author, filter.series), (None, None));
        assert_eq!(filter.subject, SubjectFilter::Without);
    }
}
