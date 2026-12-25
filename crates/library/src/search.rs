use crate::error::Result;
use crate::fold::fold;
use crate::model::{Facet, FacetCount, Metadata, SearchPage, SearchQuery, SortField};
use crate::{query, store};
use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub(crate) fn run(conn: &Connection, root: &Path, query: &SearchQuery) -> Result<SearchPage> {
    with(conn, root, query, None)
}

pub(crate) fn with(
    conn: &Connection,
    root: &Path,
    query: &SearchQuery,
    facet: Option<(Facet, &str)>,
) -> Result<SearchPage> {
    let tx = conn.unchecked_transaction()?;
    let (mut condition, mut values) = query::condition(&tx, &query.text)?;
    if let Some((facet, value)) = facet {
        values.push(Value::Text(value.to_owned()));
        let n = values.len();
        let of = |table: &str| {
            format!("EXISTS (SELECT 1 FROM {table} WHERE book_id = books.id AND value = ?{n})")
        };
        let has = match facet {
            Facet::Author => of("authors"),
            Facet::Tag => of("tags"),
            Facet::Language => of("languages"),
            Facet::Series => format!("series = ?{n}"),
        };
        condition = format!("({condition}) AND {has}");
    }
    let total = tx.query_row(
        &format!("SELECT count(*) FROM books WHERE {condition}"),
        params_from_iter(&values),
        |r| r.get(0),
    )?;
    let sql = format!(
        "SELECT books.id FROM books LEFT JOIN reading ON reading.book_id = books.id
         WHERE {condition} ORDER BY {} LIMIT ?{} OFFSET ?{}",
        order(query.sort, query.descending),
        values.len() + 1,
        values.len() + 2
    );
    values.push(Value::Integer(query.limit.map_or(-1, i64::from)));
    values.push(Value::Integer(i64::from(query.offset)));
    let ids: Vec<i64> = tx
        .prepare(&sql)?
        .query_map(params_from_iter(&values), |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let books = ids
        .into_iter()
        .map(|id| store::read_book(&tx, root, id))
        .collect::<Result<_>>()?;
    Ok(SearchPage { total, books })
}

fn order(sort: SortField, descending: bool) -> String {
    let direction = if descending { "DESC" } else { "ASC" };
    let by = |key: &str, empty: &str| format!("{empty}, {key} {direction}");
    let main = match sort {
        SortField::Title => format!("sort_title {direction}"),
        SortField::Author => by("sort_author", "sort_author = ''"),
        SortField::Series => format!(
            "{}, series_index {direction}",
            by("sort_series", "sort_series = ''")
        ),
        SortField::Added => format!("added_at {direction}"),
        SortField::Modified => format!("modified_at {direction}"),
        SortField::Pubdate => by("pubdate", "pubdate IS NULL"),
        SortField::Rating => by("books.rating", "books.rating IS NULL"),
        SortField::LastRead => by("last_read", "last_read IS NULL"),
        SortField::Pages => by("pages", "pages IS NULL"),
        SortField::Percent => by("percent", "percent IS NULL"),
    };
    format!("{main}, sort_title, books.id")
}

pub(crate) fn facet(conn: &Connection, facet: Facet) -> Result<Vec<FacetCount>> {
    let from = match facet {
        Facet::Author => "authors",
        Facet::Tag => "tags",
        Facet::Language => "languages",
        Facet::Series => "(SELECT series AS value FROM books WHERE series IS NOT NULL)",
    };
    let mut all: Vec<FacetCount> = conn
        .prepare_cached(&format!(
            "SELECT value, count(*) FROM {from} GROUP BY value"
        ))?
        .query_map([], |r| {
            Ok(FacetCount {
                value: r.get(0)?,
                books: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    all.sort_by_cached_key(|f| crate::fold::title_sort(&f.value));
    Ok(all)
}

pub(crate) fn same_book(conn: &Connection, meta: &Metadata, format: &str) -> Result<Option<i64>> {
    let title = format!("\n{}\n", fold(&meta.title));
    let authors: String = meta.authors.iter().map(|a| fold(a) + "\n").collect();
    Ok(conn
        .prepare_cached(
            "SELECT id FROM books WHERE find_title = ?1 AND find_authors = ?2
             AND NOT EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND format = ?3)
             ORDER BY id LIMIT 1",
        )?
        .query_row([title, format!("\n{authors}"), format.to_owned()], |r| {
            r.get(0)
        })
        .optional()?)
}

pub(crate) fn by_title(conn: &Connection, title: &str, authors: &[String]) -> Result<Option<i64>> {
    let title = words(&fold(title)).join(" ");
    let sorted = |author: &str| {
        let mut names: Vec<String> = words(author).into_iter().map(Into::into).collect();
        names.sort_unstable();
        names.join(" ")
    };
    let authors: Vec<String> = authors.iter().map(|a| sorted(&fold(a))).collect();
    if title.is_empty() {
        return Ok(None);
    }
    let mut query =
        conn.prepare_cached("SELECT id, find_title, find_authors FROM books ORDER BY id")?;
    let mut rows = query.query([])?;
    let mut found = None;
    while let Some(row) = rows.next()? {
        let other: String = row.get(1)?;
        if words(&other).join(" ") != title {
            continue;
        }
        let others: String = row.get(2)?;
        if others
            .lines()
            .map(sorted)
            .any(|a| !a.is_empty() && authors.contains(&a))
            && found.replace(row.get(0)?).is_some()
        {
            return Ok(None);
        }
    }
    Ok(found)
}

pub(crate) fn duplicates(conn: &Connection) -> Result<Vec<Vec<i64>>> {
    let books: Vec<(i64, String, String)> = conn
        .prepare_cached("SELECT id, find_title, find_authors FROM books ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;

    let mut group_of: Vec<usize> = (0..books.len()).collect();
    let mut first_with: HashMap<(String, String), usize> = HashMap::new();
    for (i, (_, title, authors)) in books.iter().enumerate() {
        let title = words(title).join(" ");
        if title.is_empty() {
            continue;
        }
        for author in authors.lines() {
            let mut names = words(author);
            names.sort_unstable();
            if names.is_empty() {
                continue;
            }
            let first = *first_with
                .entry((title.clone(), names.join(" ")))
                .or_insert(i);
            let (from, to) = (group_of[i], group_of[first]);
            for group in &mut group_of {
                if *group == from {
                    *group = to;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<i64>> = BTreeMap::new();
    for (group, (id, ..)) in group_of.into_iter().zip(&books) {
        groups.entry(group).or_default().push(*id);
    }
    let mut groups: Vec<Vec<i64>> = groups.into_values().filter(|g| g.len() > 1).collect();
    groups.sort();
    Ok(groups)
}

fn words(folded: &str) -> Vec<&str> {
    folded
        .split(|c: char| c.is_whitespace() || matches!(c, '&' | '@'))
        .filter(|w| !w.is_empty())
        .collect()
}
