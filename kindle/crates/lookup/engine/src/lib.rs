//! The StarDict engine of the `sdcv` replacement, for that program and for
//! others that look words up in their own process. Results are the same.

pub mod article;
pub mod base_forms;
mod dictionary;
pub mod dictionary_set;
mod dictzip;
mod discover;
mod fuzzy;
mod glob;
mod ifo;
mod index;
mod similar;
mod source;
pub mod unicode;
mod unicode_tables;

use std::fmt;

/// What the engine needs from whoever uses it.
pub trait Host: Send + Sync {
    /// Something is wrong with a dictionary; the others still answer.
    fn warn(&self, message: fmt::Arguments<'_>);

    /// Asked during long work. `true` makes the current search give up, and
    /// its partial results must then be thrown away.
    fn stop(&self) -> bool;
}
