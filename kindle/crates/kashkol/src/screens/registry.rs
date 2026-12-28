//! The screens that are opened by name, from a menu, the toolbar or the quick
//! panel. Each builds itself in its own file. One not built yet gives `None`,
//! and nothing happens.

use crate::screens::{Context, Screen};
use crate::screens::{
    appearance, book_search, calibre, collections, contents, highlights, panel, search, settings,
    statistics, wifi,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Search,
    /// In the open book.
    BookSearch,
    Calibre,
    Collections,
    Settings,
    /// The Aa sheet, over the open book.
    Appearance,
    Statistics,
    Highlights,
    Contents,
    QuickPanel,
    Wifi,
}

pub fn open(place: Place, context: &mut Context) -> Option<Box<dyn Screen>> {
    match place {
        Place::Search => search::open(context),
        Place::BookSearch => book_search::open(context),
        Place::Calibre => calibre::open(context),
        Place::Collections => collections::open(context),
        Place::Settings => settings::open(context),
        Place::Appearance => appearance::open(context),
        Place::Statistics => statistics::open(context),
        Place::Highlights => highlights::open(context),
        Place::Contents => contents::open(context),
        Place::Wifi => wifi::open(context),
        Place::QuickPanel => Some(Box::new(panel::open(context))),
    }
}
