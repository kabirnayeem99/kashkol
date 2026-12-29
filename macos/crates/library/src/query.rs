//! The words of the search box, as far as they go like calibre's, turned into an
//! SQL condition on `books`. Never fails on what is typed: what is unfinished is
//! left out, what makes no sense is searched for as it stands.

mod date;
mod field;
mod grammar;
mod language;
mod matching;
mod meaning;
mod number;
mod sql;
mod words;

pub(crate) use sql::search_condition;
