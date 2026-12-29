//! What the library shows of the catalogue: folder stacks and books, filtered and
//! sorted, moved over in whole rows.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use kashkol_services::subjects::Subjects;
use languages::{author_key, title_key, two_letter_code};

use crate::catalogue::{AUTHORS_APART, Book, Catalogue, ReadingStatus};
use languages::search::fold;

/// A folder's or group's tile shows this many of its books' covers
const COVERS_OF_A_TILE: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Recent,
    Title,
    Author,
    Added,
    /// A tile for each series, then the other books.
    Series,
    /// A tile for each subject.
    Subjects,
}

/// The orders there are to choose from, as every place that offers them lists
/// them: with the name in full and the short one.
pub const SORTS: [(Sort, &str, &str); 6] = [
    (Sort::Recent, "Recently read", "Recent"),
    (Sort::Title, "Title", "Title"),
    (Sort::Author, "Author", "Author"),
    (Sort::Added, "Recently added", "Added"),
    (Sort::Series, "Series", "Series"),
    (Sort::Subjects, "Subjects", "Subjects"),
];

/// A tile that was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    Series(String),
    Subject(String),
    NoSubject,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    All,
    Unread,
    Reading,
    Finished,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    All,
    English,
    Bangla,
    Urdu,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SubjectFilter {
    #[default]
    All,
    Named(String),
    Without,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    /// The folder looked into, from the books folder; empty at the top.
    pub folder: PathBuf,
    pub subject: SubjectFilter,
    pub show: Show,
    pub language: Language,
    pub author: Option<String>,
    pub series: Option<String>,
    /// The series or subject looked into.
    pub group: Option<Group>,
}

impl Filter {
    /// Whether books are picked out, and so no folders are shown.
    pub fn picks(&self) -> bool {
        self.subject != SubjectFilter::All
            || self.show != Show::All
            || self.language != Language::All
            || self.author.is_some()
            || self.series.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Folder {
        path: PathBuf,
        name: String,
        books: usize,
        /// Up to four of them, for the stack's picture.
        covers: Vec<u32>,
    },
    Book(u32),
    Group {
        group: Group,
        books: usize,
        /// Up to four of them.
        covers: Vec<u32>,
    },
}

/// The subjects of the books, the largest first.
pub fn subjects_of(catalogue: &Catalogue) -> Subjects {
    let mut subjects = Subjects::default();
    for (i, book) in catalogue.books.iter().enumerate() {
        if !book.tags.is_empty() {
            subjects.set_book(i as u64, book.tags.as_bytes());
        } else {
            subjects.set_book(i as u64, b"");
        }
    }
    subjects
}

/// The language a book is in: what it says, else what its title is written in.
fn language(book: &Book) -> Language {
    let code = two_letter_code(&book.language);
    match code.as_str() {
        "en" | "english" => Language::English,
        "bn" | "bangla" | "bengali" => Language::Bangla,
        "ur" | "urdu" => Language::Urdu,
        _ if !code.is_empty() => Language::All,
        _ => {
            let first = book.title.chars().find(|c| c.is_alphabetic());
            match first {
                Some('\u{980}'..='\u{9ff}') => Language::Bangla,
                Some('\u{600}'..='\u{6ff}') => Language::Urdu,
                _ => Language::English,
            }
        }
    }
}

fn newest(book: &Book, sort: Sort) -> i64 {
    match sort {
        Sort::Added => book.modified,
        _ => book.read,
    }
}

fn order(catalogue: &Catalogue, books: &mut [u32], filter: &Filter, sort: Sort) {
    let book = |i: u32| &catalogue.books[i as usize];
    if filter.series.is_some() || matches!(filter.group, Some(Group::Series(_))) {
        books.sort_by(|&a, &b| book(a).series_index.total_cmp(&book(b).series_index));
        return;
    }
    match sort {
        Sort::Recent | Sort::Added => {
            books.sort_by_key(|&i| {
                let at = std::cmp::Reverse(newest(book(i), sort));
                (at, std::cmp::Reverse(book(i).modified), i)
            });
        }
        Sort::Title | Sort::Series | Sort::Subjects => {
            books.sort_by_cached_key(|&i| (title_key(&fold(&book(i).title)), i))
        }
        Sort::Author => books.sort_by_cached_key(|&i| {
            let b = book(i);
            // Books without an author last.
            (
                b.authors.is_empty(),
                first_author_key(&b.authors),
                fold(&b.series),
                b.series_index.to_bits(),
                title_key(&fold(&b.title)),
                i,
            )
        }),
    }
}

/// The stacks of the folder, then its books; or all the picked books under it.
pub fn items(catalogue: &Catalogue, subjects: &Subjects, filter: &Filter, sort: Sort) -> Vec<Item> {
    let wanted: Option<Vec<u64>> = match &filter.subject {
        SubjectFilter::All => None,
        SubjectFilter::Named(name) => Some(
            subjects
                .subjects()
                .into_iter()
                .find(|c| c.name == *name)
                .map_or_else(Vec::new, |c| c.books),
        ),
        SubjectFilter::Without => Some(subjects.without_subject()),
    };
    let mut wanted = wanted;
    if let Some(wanted) = &mut wanted {
        wanted.sort_unstable();
    }
    let picks = filter.picks();
    let group = match &filter.group {
        Some(Group::Subject(name)) => Some(
            subjects
                .subjects()
                .into_iter()
                .find(|c| c.name == *name)
                .map_or_else(Vec::new, |c| c.books),
        ),
        Some(Group::NoSubject) => Some(subjects.without_subject()),
        _ => None,
    };
    let group = group.map(|mut g| {
        g.sort_unstable();
        g
    });
    let mut folders: BTreeMap<&Path, Vec<u32>> = BTreeMap::new();
    let mut books = Vec::new();
    for (i, book) in catalogue.books.iter().enumerate() {
        let Ok(below) = book.path.as_path().strip_prefix(&filter.folder) else {
            continue;
        };
        let shown = wanted
            .as_ref()
            .is_none_or(|w| w.binary_search(&(i as u64)).is_ok())
            && match filter.show {
                Show::All => true,
                Show::Unread => book.status == ReadingStatus::Unread,
                Show::Reading => book.status == ReadingStatus::Reading,
                Show::Finished => book.status == ReadingStatus::Finished,
            }
            && (filter.language == Language::All || language(book) == filter.language)
            && filter
                .author
                .as_ref()
                .is_none_or(|a| book.authors.split(AUTHORS_APART).any(|name| name == a))
            && filter.series.as_ref().is_none_or(|s| *book.series == **s)
            && match &filter.group {
                Some(Group::Series(s)) => *book.series == **s,
                Some(Group::Subject(_) | Group::NoSubject) => group
                    .as_ref()
                    .is_some_and(|g| g.binary_search(&(i as u64)).is_ok()),
                None => true,
            };
        if !shown {
            continue;
        }
        let mut parts = below.components();
        let grouped = matches!(sort, Sort::Series | Sort::Subjects) || filter.group.is_some();
        match (parts.next(), parts.next()) {
            (Some(first), Some(_)) if !picks && !grouped => {
                folders
                    .entry(Path::new(first.as_os_str()))
                    .or_default()
                    .push(i as u32);
            }
            _ => books.push(i as u32),
        }
    }
    order(catalogue, &mut books, filter, sort);
    match sort {
        Sort::Series if filter.group.is_none() => return by_series(catalogue, books),
        Sort::Subjects if filter.group.is_none() => {
            return by_subject(catalogue, subjects, filter, &books);
        }
        _ => {}
    }
    let stacks = folders.into_iter().map(|(name, mut inside)| {
        order(catalogue, &mut inside, filter, sort);
        Item::Folder {
            path: filter.folder.join(name),
            name: name.to_string_lossy().into_owned(),
            books: inside.len(),
            covers: inside.into_iter().take(COVERS_OF_A_TILE).collect(),
        }
    });
    stacks.chain(books.into_iter().map(Item::Book)).collect()
}

/// A tile for every series of two books or more, by name; then the rest.
fn by_series(catalogue: &Catalogue, books: Vec<u32>) -> Vec<Item> {
    let mut series: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for &i in &books {
        let name = &*catalogue.books[i as usize].series;
        if !name.is_empty() {
            series.entry(name).or_default().push(i);
        }
    }
    series.retain(|_, inside| inside.len() > 1);
    let rest: Vec<Item> = books
        .into_iter()
        .filter(|&i| !series.contains_key(&*catalogue.books[i as usize].series))
        .map(Item::Book)
        .collect();
    let mut tiles: Vec<Item> = series
        .into_iter()
        .map(|(name, mut inside)| {
            inside.sort_by(|&a, &b| {
                let at = |i: u32| catalogue.books[i as usize].series_index;
                at(a).total_cmp(&at(b))
            });
            Item::Group {
                group: Group::Series(name.to_owned()),
                books: inside.len(),
                covers: inside.into_iter().take(COVERS_OF_A_TILE).collect(),
            }
        })
        .collect();
    tiles.extend(rest);
    tiles
}

/// A tile for every subject of the books shown, and one for those in none.
fn by_subject(
    catalogue: &Catalogue,
    subjects: &Subjects,
    filter: &Filter,
    books: &[u32],
) -> Vec<Item> {
    let mut shown = vec![false; catalogue.books.len()];
    for &i in books {
        shown[i as usize] = true;
    }
    let tile = |group, all: Vec<u64>| {
        let mut inside: Vec<u32> = all
            .into_iter()
            .filter(|&i| shown.get(i as usize) == Some(&true))
            .map(|i| i as u32)
            .collect();
        order(catalogue, &mut inside, filter, Sort::Recent);
        (!inside.is_empty()).then(|| Item::Group {
            group,
            books: inside.len(),
            covers: inside.into_iter().take(COVERS_OF_A_TILE).collect(),
        })
    };
    let mut tiles: Vec<Item> = subjects
        .subjects()
        .into_iter()
        .filter_map(|c| tile(Group::Subject(c.name), c.books))
        .collect();
    tiles.extend(tile(Group::NoSubject, subjects.without_subject()));
    tiles
}

/// "1 book", "2 books".
pub fn books_count(count: usize) -> String {
    counted(count, "book")
}

/// Where a book is listed by its first author, whose last name counts.
fn first_author_key(authors: &str) -> String {
    let first = authors.split(AUTHORS_APART).next().unwrap_or_default();
    author_key(first, &fold(first))
}

pub fn counted(count: usize, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {one}s")
    }
}

/// A list of `items` in rows of `columns`, of which `rows` fit on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    pub items: usize,
}

impl Grid {
    pub fn total_rows(self) -> usize {
        self.items.div_ceil(self.columns)
    }

    pub fn last_top(self) -> usize {
        self.total_rows().saturating_sub(self.rows)
    }

    /// The items on the screen.
    pub fn visible(self, top: usize) -> Range<usize> {
        let from = (top * self.columns).min(self.items);
        from..(from + self.rows * self.columns).min(self.items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn book(path: &str, title: &str, authors: &str) -> Book {
        Book {
            path: path.into(),
            title: title.into(),
            authors: authors.into(),
            ..Book::default()
        }
    }

    fn catalogue() -> Catalogue {
        let mut a = book("a.epub", "Zebra", "Ann");
        (a.read, a.modified, a.status) = (10, 1, ReadingStatus::Reading);
        let mut b = book("b.epub", "apple", "Bob");
        (b.read, b.modified, b.tags) = (5, 9, "Science Fiction".into());
        let mut c = book("shelf/c.epub", "নদী", "");
        c.tags = "Science Fiction".into();
        let mut d = book("shelf/deeper/d.epub", "دریا", "Ann");
        d.status = ReadingStatus::Finished;
        Catalogue {
            books: vec![a, b, c, d],
        }
    }

    fn ids(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Group { group, .. } => format!("{group:?}"),
                Item::Folder { name, books, .. } => format!("{name}/{books}"),
                Item::Book(i) => i.to_string(),
            })
            .collect()
    }

    #[test]
    fn folders_stack_until_books_are_picked_out() {
        let catalogue = catalogue();
        let subjects = subjects_of(&catalogue);
        let show = |filter: &Filter, sort| ids(&items(&catalogue, &subjects, filter, sort));
        let mut filter = Filter::default();
        assert_eq!(show(&filter, Sort::Recent), ["shelf/2", "0", "1"]);
        assert_eq!(show(&filter, Sort::Added), ["shelf/2", "1", "0"]);
        assert_eq!(show(&filter, Sort::Title), ["shelf/2", "1", "0"]);
        filter.folder = "shelf".into();
        assert_eq!(show(&filter, Sort::Recent), ["deeper/1", "2"]);
        filter = Filter {
            show: Show::Finished,
            ..Filter::default()
        };
        assert_eq!(show(&filter, Sort::Recent), ["3"]);
        filter = Filter {
            language: Language::Bangla,
            ..Filter::default()
        };
        assert_eq!(show(&filter, Sort::Recent), ["2"]);
        filter.language = Language::Urdu;
        assert_eq!(show(&filter, Sort::Recent), ["3"]);
        filter = Filter {
            author: Some("Ann".into()),
            ..Filter::default()
        };
        assert_eq!(show(&filter, Sort::Title), ["0", "3"]);
        filter = Filter {
            subject: SubjectFilter::Without,
            ..Filter::default()
        };
        // Two books do not make a subject.
        assert_eq!(show(&filter, Sort::Recent), ["0", "1", "2", "3"]);
    }

    #[test]
    fn a_book_says_its_language_in_two_letters_or_three() {
        let said = |code: &str| {
            let mut book = book("a.epub", "Zebra", "");
            book.language = code.into();
            language(&book)
        };
        for code in ["bn", "ben", "BN-BD", "bn_IN", " ben "] {
            assert_eq!(said(code), Language::Bangla, "{code}");
        }
        assert_eq!(said("eng"), Language::English);
        assert_eq!(said("urd"), Language::Urdu);
        assert_eq!(said(""), Language::English);
        for code in ["be", "de"] {
            assert_eq!(said(code), Language::All, "{code}");
        }
    }

    #[test]
    fn titles_are_listed_as_on_the_mac() {
        let mut catalogue = catalogue();
        let titles = ["The Hobbit", "پانی", "Ivanhoe", "تارا"];
        catalogue.books = titles
            .iter()
            .enumerate()
            .map(|(i, title)| book(&format!("{i}.epub"), title, ""))
            .collect();
        let subjects = subjects_of(&catalogue);
        let listed = items(&catalogue, &subjects, &Filter::default(), Sort::Title);
        assert_eq!(ids(&listed), ["0", "2", "1", "3"]);
    }

    #[test]
    fn a_subject_needs_three_books() {
        let mut catalogue = catalogue();
        catalogue.books[3].tags = "Science Fiction".into();
        let subjects = subjects_of(&catalogue);
        let list = subjects.subjects();
        assert_eq!(list.len(), 1);
        let filter = Filter {
            subject: SubjectFilter::Named(list[0].name.clone()),
            ..Filter::default()
        };
        let found = items(&catalogue, &subjects, &filter, Sort::Recent);
        assert_eq!(ids(&found), ["1", "2", "3"]);
    }

    #[test]
    fn one_book_is_not_one_books() {
        assert_eq!(books_count(1), "1 book");
        assert_eq!(books_count(0), "0 books");
        assert_eq!(counted(2, "page"), "2 pages");
    }

    #[test]
    fn five_thousand_books_are_filtered_and_sorted_quickly() {
        let books = (0..5000)
            .map(|i| {
                let mut b = book(
                    &format!("f{}/{i:05}.epub", i % 20),
                    &format!("Title {}", i * 7919 % 5000),
                    &format!("Author {}", i % 300),
                );
                b.tags = ["Fantasy", "History", "Poetry"][i % 3].into();
                b.read = i64::from(i as u32 % 977);
                b
            })
            .collect();
        let mut catalogue = Catalogue { books };
        catalogue.books.sort_by(|a, b| a.path.cmp(&b.path));
        let started = Instant::now();
        let subjects = subjects_of(&catalogue);
        println!("5000 books: categories {:?}", started.elapsed());
        for sort in [Sort::Recent, Sort::Title, Sort::Author] {
            let started = Instant::now();
            let found = items(&catalogue, &subjects, &Filter::default(), sort);
            assert_eq!(found.len(), 20);
            println!("5000 books: {sort:?} {:?}", started.elapsed());
        }
        let filter = Filter {
            subject: SubjectFilter::Named("Fantasy".into()),
            ..Filter::default()
        };
        let started = Instant::now();
        assert_eq!(
            items(&catalogue, &subjects, &filter, Sort::Title).len(),
            1667
        );
        let index = crate::search::Index::new(&catalogue.books);
        assert!(!index.find("author 12").is_empty());
        println!("5000 books: category and search {:?}", started.elapsed());
    }
}
