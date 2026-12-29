//! What a change to a book may hold

use crate::error::{Error, Result};
use crate::model::{date_prefix, BookDetails, CustomColumn, CustomValue, DetailsChange};

pub(crate) fn apply(mut details: BookDetails, change: DetailsChange) -> Result<BookDetails> {
    fn set<T>(field: &mut T, value: Option<T>) {
        if let Some(value) = value {
            *field = value;
        }
    }
    if change.rating_half_stars.is_some_and(|r| !r.is_valid()) {
        return Err(Error::invalid("rating", "must be from 0 to 10 half stars"));
    }
    if change.series_index.is_some_and(|i| !i.is_finite()) {
        return Err(Error::invalid("series index", "must be a number"));
    }
    if let Some(date) = change.pubdate.as_deref().map(str::trim) {
        if !date.is_empty() && date_prefix(date).as_deref() != Some(date) {
            return Err(Error::invalid(
                "pubdate",
                "must be YYYY, YYYY-MM or YYYY-MM-DD",
            ));
        }
    }
    set(&mut details.title, change.title);
    set(&mut details.authors, change.authors);
    set(&mut details.tags, change.tags);
    set(&mut details.languages, change.languages);
    set(&mut details.identifiers, change.identifiers);
    set(&mut details.series, change.series.map(Some));
    set(&mut details.series_index, change.series_index.map(Some));
    set(
        &mut details.rating_half_stars,
        change.rating_half_stars.map(Some),
    );
    set(&mut details.publisher, change.publisher.map(Some));
    set(&mut details.pubdate, change.pubdate.map(Some));
    set(&mut details.description, change.description.map(Some));
    details.tidy();
    if details.title.is_empty() {
        return Err(Error::invalid("title", "can't be empty"));
    }
    Ok(details)
}

pub(crate) fn check_custom_value(column: &CustomColumn, value: &CustomValue) -> Result<()> {
    let fits = match (column.datatype.as_str(), value) {
        ("text", CustomValue::List(_)) => column.is_multiple,
        ("text", CustomValue::Text(_)) => !column.is_multiple,
        ("comments" | "enumeration", CustomValue::Text(_))
        | ("int", CustomValue::Integer(_))
        | ("bool", CustomValue::Bool(_))
        | ("series", CustomValue::Series { .. }) => true,
        ("float", CustomValue::Float(f)) => f.is_finite(),
        ("rating", CustomValue::Integer(r)) => (0..=10).contains(r),
        ("datetime", CustomValue::Date(d)) => date_prefix(d).is_some(),
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(Error::invalid(
            &column.label,
            format!(
                "the value does not fit a column of type {}",
                column.datatype
            ),
        ))
    }
}
