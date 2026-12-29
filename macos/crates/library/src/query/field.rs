//! The fields a search can name, such as `author:` and `#label:`.

use super::date::Date;
use super::number::Number;

/// id, label and datatype
pub(super) type Columns = [(i64, String, String)];

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Field {
    /// title, authors, tags or series, in their folded columns
    Column(&'static str),
    Publisher,
    Language,
    Format,
    Identifier,
    Isbn,
    Description,
    Status,
    Cover,
    Number(Number),
    Date(Date),
    Custom(i64, String),
}

pub(super) fn field(prefix: &str, custom: &Columns) -> Option<Field> {
    let prefix = prefix.to_lowercase();
    if let Some(label) = prefix.strip_prefix('#') {
        return custom
            .iter()
            .find(|(_, l, _)| l.to_lowercase() == label)
            .map(|(id, _, datatype)| Field::Custom(*id, datatype.clone()));
    }
    Some(match prefix.as_str() {
        "title" => Field::Column("find_title"),
        "author" | "authors" => Field::Column("find_authors"),
        "tag" | "tags" => Field::Column("find_tags"),
        "series" => Field::Column("find_series"),
        "publisher" => Field::Publisher,
        "language" | "languages" => Field::Language,
        "format" | "formats" => Field::Format,
        "identifier" | "identifiers" => Field::Identifier,
        "isbn" => Field::Isbn,
        "description" | "comments" => Field::Description,
        "status" => Field::Status,
        "cover" => Field::Cover,
        "highlights" => Field::Number(Number::Highlights),
        "rating" => Field::Number(Number::Rating),
        "progress" | "percent" => Field::Number(Number::Progress),
        "pages" => Field::Number(Number::Pages),
        "words" => Field::Number(Number::Words),
        "series_index" => Field::Number(Number::SeriesIndex),
        "pubdate" => Field::Date(Date::Published),
        "added" | "date" => Field::Date(Date::Added),
        "modified" => Field::Date(Date::Modified),
        "last_read" => Field::Date(Date::LastRead),
        _ => return None,
    })
}
