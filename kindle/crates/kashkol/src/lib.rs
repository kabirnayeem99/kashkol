//! Kashkol: the library, book details and test page of an e-reader made for the
//! Kindle Paperwhite 4.

/// A share of a whole, in percent
pub const PERCENT: u32 = 100;
/// The whole of a book, as the saved list keeps progress
pub const PERMILLE: u16 = 1000;
/// How far work nobody waits for gives way to the rest
#[cfg(target_os = "linux")]
pub(crate) const BACKGROUND_NICENESS: i32 = 10;

pub mod ahead;
pub mod app;
pub mod appearance;
pub mod appearance_choices;
pub(crate) mod book_details;
pub(crate) mod bookmarks;
pub mod calibre_transfer;
pub mod canvas;
pub mod catalogue;
pub(crate) mod clock;
pub mod counted;
pub mod cover_cache;
pub mod decorations;
pub mod description;
pub mod desktop;
pub mod gesture_actions;
pub mod goal;
pub mod hardware;
pub(crate) mod highlight_list;
pub(crate) mod highlighting;
mod identity;
pub mod idle;
#[cfg(target_os = "linux")]
pub mod kindle;
pub mod launch_logo;
pub mod layout;
pub mod layout_job;
pub mod library;
pub(crate) mod library_filter;
pub(crate) mod library_update;
pub mod light;
mod light_line;
pub mod loading;
pub mod log;
pub mod model;
pub mod notes;
pub mod picture;
pub mod picture_chooser;
pub(crate) mod quick_panel;
pub mod reading_time;
pub mod refresh;
pub mod screen_info;
pub mod screens;
pub mod search;
pub(crate) mod search_parts;
pub mod section_log;
pub mod settings;
pub mod settings_data;
pub mod sleep_pictures;
pub(crate) mod sleep_screen;
pub mod statistics;
pub mod statistics_views;
pub mod statistics_words;
pub mod text;
pub mod toolbar_state;
pub mod touch;
pub mod view;
pub mod wifi;
pub mod wifi_networks;
