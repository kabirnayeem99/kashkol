//! The screens that are opened by name, from a menu, the toolbar or the quick
//! panel. Each builds itself in its own file. One not built yet gives `None`,
//! and nothing happens.

use crate::screens::{Context, Screen};
use crate::screens::{
    appearance, book_search, calibre, collections, contents, highlights, panel, search, settings,
    statistics, wifi,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenName {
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

pub fn open(name: ScreenName, context: &mut Context) -> Option<Box<dyn Screen>> {
    match name {
        ScreenName::Search => search::open(context),
        ScreenName::BookSearch => book_search::open(context),
        ScreenName::Calibre => calibre::open(context),
        ScreenName::Collections => collections::open(context),
        ScreenName::Settings => settings::open(context),
        ScreenName::Appearance => appearance::open(context),
        ScreenName::Statistics => statistics::open(context),
        ScreenName::Highlights => highlights::open(context),
        ScreenName::Contents => contents::open(context),
        ScreenName::Wifi => wifi::open(context),
        ScreenName::QuickPanel => Some(Box::new(panel::open(context))),
    }
}
