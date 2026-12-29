//! What the sort and filter page offers of subjects, and what picking one
//! does to the filter.

use kashkol_services::subjects::Subjects;

use crate::view::{Filter, SubjectFilter};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_without_books_offers_only_all() {
        let choices = subject_choices(&Subjects::default());
        assert_eq!(choices, [("All".to_owned(), SubjectFilter::All)]);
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
