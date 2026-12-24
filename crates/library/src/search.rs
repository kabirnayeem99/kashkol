use crate::error::Result;
use crate::fold::fold;
use crate::model::{Facet, FacetCount, Metadata, SearchPage, SearchQuery, SortField};
use crate::store;
use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const ALL_COLUMNS: [&str; 4] = ["find_title", "find_authors", "find_tags", "find_series"];

#[derive(Debug, PartialEq)]
struct Term {
    column: Option<&'static str>,
    text: String,
}

fn column(prefix: &str) -> Option<&'static str> {
    match prefix.to_lowercase().as_str() {
        "title" => Some("find_title"),
        "author" | "authors" => Some("find_authors"),
        "tag" | "tags" => Some("find_tags"),
        "series" => Some("find_series"),
        _ => None,
    }
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '“' | '”')
}

/// Splits at spaces outside quotes. Never fails: a missing end quote ends with
/// the text, an unknown prefix is searched for as it stands.
fn parse(query: &str) -> Vec<Term> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in query.chars() {
        if is_quote(c) {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            words.push(String::new());
            continue;
        }
        if let Some(word) = words.last_mut() {
            word.push(c);
        }
    }
    words.iter().filter_map(|word| term(word)).collect()
}

fn term(word: &str) -> Option<Term> {
    let (column, value) = match word.split_once(':') {
        Some((prefix, value)) if column(prefix).is_some() => (column(prefix), value),
        _ => (None, word),
    };
    let value = value.trim_matches(is_quote);
    let (exact, value) = match value.strip_prefix('=') {
        Some(rest) if column.is_some() => (true, rest),
        _ => (false, value),
    };
    let folded = fold(value);
    if folded.is_empty() {
        return None;
    }
    let text = if exact {
        format!("\n{folded}\n")
    } else {
        folded
    };
    Some(Term { column, text })
}

pub(crate) fn run(conn: &Connection, root: &Path, query: &SearchQuery) -> Result<SearchPage> {
    let terms = parse(&query.text);
    let mut conditions = vec!["1".to_owned()];
    for (i, term) in terms.iter().enumerate() {
        let columns = match &term.column {
            Some(column) => std::slice::from_ref(column),
            None => &ALL_COLUMNS[..],
        };
        let tests: Vec<String> = columns
            .iter()
            .map(|c| format!("instr({c}, ?{}) > 0", i + 1))
            .collect();
        conditions.push(format!("({})", tests.join(" OR ")));
    }
    let condition = conditions.join(" AND ");
    let mut values: Vec<Value> = terms.into_iter().map(|t| Value::Text(t.text)).collect();

    let tx = conn.unchecked_transaction()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn t(column: Option<&'static str>, text: &str) -> Term {
        Term {
            column,
            text: text.to_owned(),
        }
    }

    #[test]
    fn queries() {
        assert_eq!(
            parse(r#"dune author:"Frank Herbert" tag:Sci-Fi"#),
            [
                t(None, "dune"),
                t(Some("find_authors"), "frank herbert"),
                t(Some("find_tags"), "sci fi")
            ]
        );
        assert_eq!(parse(r#"tag:"=Art""#), [t(Some("find_tags"), "\nart\n")]);
        assert_eq!(
            parse(r#"“two words” title:"open end"#),
            [t(None, "two words"), t(Some("find_title"), "open end")]
        );
        assert_eq!(parse("foo:bar ?? author:"), [t(None, "foo bar")]);
        assert_eq!(parse("author:كتاب"), [t(Some("find_authors"), "کتاب")]);
    }
}
