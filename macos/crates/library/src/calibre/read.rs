use super::{SkipKind, SkippedItem};
use crate::error::{Error, Result};
use crate::model::{BookDetails, CustomColumn, CustomValue};
use crate::values::HalfStars;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub(super) struct CalibreBook {
    pub id: i64,
    pub uuid: String,
    pub folder: PathBuf,
    pub has_cover: bool,
    /// Unix seconds
    pub added_at: Option<i64>,
    pub details: BookDetails,
    pub formats: Vec<CalibreFormat>,
    pub custom: Vec<(String, CustomValue)>,
}

pub(super) struct CalibreFormat {
    pub format: String,
    pub file_name: String,
}

pub(super) struct Contents {
    pub columns: Vec<CustomColumn>,
    pub books: Vec<CalibreBook>,
}

type ByBook<T> = HashMap<i64, Vec<T>>;

pub(super) fn read(conn: &Connection, skipped: &mut Vec<SkippedItem>) -> Result<Contents> {
    read_all(conn, skipped).map_err(|e| Error::Calibre(e.to_string()))
}

fn read_all(conn: &Connection, skipped: &mut Vec<SkippedItem>) -> rusqlite::Result<Contents> {
    let linked = |table: &str, link: &str, column: &str, value: &str, order: &str| {
        by_book(
            conn,
            &format!(
                "SELECT l.book, CAST(t.{value} AS TEXT) FROM books_{table}_link l
                 JOIN {table} t ON t.id = l.{column} ORDER BY l.book, {link}{order}"
            ),
            |r| r.get::<_, String>(1),
        )
    };
    let mut authors = linked("authors", "l.", "author", "name", "id")?;
    let mut tags = linked("tags", "t.", "tag", "name", "name")?;
    let mut series = linked("series", "l.", "series", "name", "id")?;
    let mut publishers = linked("publishers", "l.", "publisher", "name", "id")?;
    let mut ratings = linked("ratings", "l.", "rating", "rating", "id")?;
    let mut languages = linked("languages", "l.", "lang_code", "lang_code", "item_order")?;
    let mut comments = by_book(conn, "SELECT book, text FROM comments", |r| {
        r.get::<_, String>(1)
    })?;
    let mut identifiers = by_book(
        conn,
        "SELECT book, CAST(type AS TEXT), CAST(val AS TEXT) FROM identifiers",
        |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
    )?;
    let mut formats = by_book(
        conn,
        "SELECT book, upper(format), CAST(name AS TEXT) FROM data ORDER BY book, id",
        |r| {
            let format: String = r.get(1)?;
            let name: String = r.get(2)?;
            Ok(CalibreFormat {
                file_name: format!("{name}.{}", format.to_lowercase()),
                format,
            })
        },
    )?;
    let (columns, mut custom) = custom_columns(conn, skipped)?;

    let library_id: String = conn.query_row(
        "SELECT coalesce((SELECT uuid FROM library_id LIMIT 1), '')",
        [],
        |r| r.get(0),
    )?;
    let mut uuids = HashSet::new();
    // calibre keeps dates in UTC and shows them in local time, so midnight here
    // may be the day before there. Exact midnight in UTC is a bare date.
    let mut statement = conn.prepare(
        "SELECT id, CAST(title AS TEXT), uuid, path, coalesce(has_cover, 0), series_index,
            CAST(strftime('%s', timestamp) AS INTEGER),
            CASE WHEN time(pubdate) = '00:00:00' THEN date(pubdate)
                 ELSE date(pubdate, 'localtime') END
         FROM books ORDER BY id",
    )?;
    let books = statement
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let first =
                |map: &mut ByBook<String>| map.remove(&id).and_then(|v| v.into_iter().next());
            let mut uuid = r.get::<_, Option<String>>(2)?.unwrap_or_default();
            if uuid.is_empty() || !uuids.insert(uuid.clone()) {
                uuid = format!("{uuid}/{library_id}/{id}");
            }
            let series = first(&mut series);
            let mut details = BookDetails {
                title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                // calibre stores a comma in a name as a bar
                authors: take(&mut authors, id)
                    .iter()
                    .map(|a| a.replace('|', ","))
                    .collect(),
                tags: take(&mut tags, id),
                series_index: series.is_some().then(|| r.get(5)).transpose()?,
                series,
                rating_half_stars: first(&mut ratings)
                    .and_then(|r| r.parse().ok().map(HalfStars))
                    .filter(|r| r.is_valid()),
                publisher: first(&mut publishers),
                pubdate: r.get::<_, Option<String>>(7)?.filter(|d| is_known(d)),
                languages: take(&mut languages, id),
                description: first(&mut comments),
                identifiers: take(&mut identifiers, id).into_iter().collect(),
            };
            details.languages.retain(|l| l != "und");
            details.tidy();
            if details.title.is_empty() {
                details.title = "Untitled".to_owned();
            }
            Ok(CalibreBook {
                id,
                uuid,
                folder: PathBuf::from(r.get::<_, String>(3)?),
                has_cover: r.get(4)?,
                added_at: r.get(6)?,
                details,
                formats: take(&mut formats, id),
                custom: take(&mut custom, id),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Contents { columns, books })
}

/// calibre writes a date in the year 101 for "unknown"
fn is_known(date: &str) -> bool {
    !date.starts_with("0101") && !date.starts_with("0100")
}

fn take<T>(map: &mut ByBook<T>, id: i64) -> Vec<T> {
    map.remove(&id).unwrap_or_default()
}

fn by_book<T>(
    conn: &Connection,
    sql: &str,
    value: impl Fn(&Row) -> rusqlite::Result<T>,
) -> rusqlite::Result<ByBook<T>> {
    let mut map = ByBook::new();
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        map.entry(row.get(0)?).or_default().push(value(row)?);
    }
    Ok(map)
}

struct CalibreColumn {
    id: i64,
    normalized: bool,
    /// calibre stores a comma in a name as a bar
    is_names: bool,
    column: CustomColumn,
}

type CustomValues = ByBook<(String, CustomValue)>;

fn custom_columns(
    conn: &Connection,
    skipped: &mut Vec<SkippedItem>,
) -> rusqlite::Result<(Vec<CustomColumn>, CustomValues)> {
    let columns: Vec<CalibreColumn> = conn
        .prepare(
            "SELECT id, label, name, datatype, is_multiple, display, normalized
             FROM custom_columns WHERE NOT mark_for_delete ORDER BY id",
        )?
        .query_map([], |r| {
            let display: String = r.get(5)?;
            let is_names = serde_json::from_str::<serde_json::Value>(&display)
                .ok()
                .and_then(|d| d.get("is_names")?.as_bool())
                .unwrap_or(false);
            Ok(CalibreColumn {
                id: r.get(0)?,
                normalized: r.get(6)?,
                is_names,
                column: CustomColumn {
                    label: r.get(1)?,
                    name: r.get(2)?,
                    datatype: r.get(3)?,
                    is_multiple: r.get(4)?,
                    display,
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut kept = Vec::new();
    let mut all = CustomValues::new();
    for column in columns {
        let mut skip = |reason: String| {
            skipped.push(SkippedItem {
                calibre_id: 0,
                title: column.column.label.clone(),
                format: None,
                kind: SkipKind::CustomColumn,
                reason,
            });
        };
        if column.column.datatype == "composite" {
            skip("calibre computes this column from others, it holds no data".to_owned());
            continue;
        }
        match custom_values(conn, &column) {
            Ok((values, unreadable)) => {
                if unreadable > 0 {
                    skip(format!("{unreadable} values could not be read"));
                }
                for (book, value) in values {
                    let entry = (column.column.label.clone(), value);
                    all.entry(book).or_default().push(entry);
                }
                kept.push(column.column);
            }
            Err(e) => skip(e.to_string()),
        }
    }
    Ok((kept, all))
}

fn custom_values(
    conn: &Connection,
    column: &CalibreColumn,
) -> rusqlite::Result<(BTreeMap<i64, CustomValue>, u32)> {
    let id = column.id;
    let is_series = column.column.datatype == "series";
    let sql = if column.normalized {
        let extra = if is_series { "l.extra" } else { "NULL" };
        format!(
            "SELECT l.book, t.value, {extra} FROM books_custom_column_{id}_link l
             JOIN custom_column_{id} t ON t.id = l.value ORDER BY l.book, l.id"
        )
    } else {
        format!("SELECT book, value, NULL FROM custom_column_{id} WHERE value IS NOT NULL")
    };
    let mut statement = conn.prepare(&sql)?;
    let mut rows = statement.query([])?;
    let mut values = BTreeMap::new();
    let mut unreadable = 0;
    while let Some(row) = rows.next()? {
        let Some(book) = row.get::<_, Option<i64>>(0)? else {
            continue;
        };
        let raw = CalibreValue::from(row.get_ref(1)?);
        if column.column.is_multiple {
            let text = if column.is_names {
                raw.text().replace('|', ",")
            } else {
                raw.text()
            };
            match values
                .entry(book)
                .or_insert_with(|| CustomValue::List(Vec::new()))
            {
                CustomValue::List(list) => list.push(text),
                _ => unreadable += 1,
            }
            continue;
        }
        let value = if is_series {
            Some(CustomValue::Series {
                name: raw.text(),
                index: row.get(2)?,
            })
        } else {
            raw.convert(&column.column.datatype)
        };
        match value {
            Some(value) => {
                values.insert(book, value);
            }
            None => unreadable += 1,
        }
    }
    Ok((values, unreadable))
}

enum CalibreValue {
    Number(f64),
    Text(String),
}

impl From<ValueRef<'_>> for CalibreValue {
    fn from(value: ValueRef) -> Self {
        match value {
            ValueRef::Integer(i) => CalibreValue::Number(i as f64),
            ValueRef::Real(f) => CalibreValue::Number(f),
            ValueRef::Text(t) | ValueRef::Blob(t) => {
                CalibreValue::Text(String::from_utf8_lossy(t).into_owned())
            }
            ValueRef::Null => CalibreValue::Text(String::new()),
        }
    }
}

impl CalibreValue {
    fn text(self) -> String {
        match self {
            CalibreValue::Number(n) => n.to_string(),
            CalibreValue::Text(t) => t,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            CalibreValue::Number(n) => Some(*n),
            CalibreValue::Text(t) => t.trim().parse().ok(),
        }
        .filter(|n: &f64| n.is_finite())
    }

    fn convert(self, datatype: &str) -> Option<CustomValue> {
        match datatype {
            "int" | "rating" => self.number().map(|n| CustomValue::Integer(n as i64)),
            "float" => self.number().map(CustomValue::Float),
            "bool" => match &self {
                CalibreValue::Text(t) if t.eq_ignore_ascii_case("true") => Some(true),
                CalibreValue::Text(t) if t.eq_ignore_ascii_case("false") => Some(false),
                other => other.number().map(|n| n != 0.0),
            }
            .map(CustomValue::Bool),
            "datetime" => Some(CustomValue::Date(self.text().replacen(' ', "T", 1))),
            _ => Some(CustomValue::Text(self.text())),
        }
    }
}

/// A path from calibre's database below its folder. Anything that would lead
/// out of it is refused.
pub(super) fn path_inside(root: &Path, folder: &Path, name: &str) -> Option<PathBuf> {
    let relative = folder.join(name);
    relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| root.join(relative))
}
