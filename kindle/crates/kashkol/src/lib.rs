//! Kashkol: the library, book details and test page of an e-reader made for the
//! Kindle Paperwhite 4.

/// A share of a whole, in percent
pub const PERCENT: u32 = 100;
/// How far work nobody waits for gives way to the rest
#[cfg(target_os = "linux")]
pub(crate) const BACKGROUND_NICENESS: i32 = 10;

pub mod ahead;
pub mod app;
pub mod appearance_choices;
pub(crate) mod book_details;
pub(crate) mod book_opening;
pub mod calibre_transfer;
pub mod canvas;
pub mod catalogue;
pub(crate) mod clock;
pub mod cover_cache;
pub mod decorations;
pub mod description;
pub mod device;
pub mod file_details;
pub(crate) mod font_samples;
pub mod gesture_actions;
pub mod goal;
pub(crate) mod highlight_list;
pub mod launch_logo;
pub mod layout;
pub mod library;
pub(crate) mod library_filter;
pub(crate) mod library_rows;
pub(crate) mod library_update;
pub(crate) mod library_watch;
pub mod loading;
pub mod log;
#[cfg(test)]
mod made_up;
pub mod picture;
pub mod picture_chooser;
pub(crate) mod quick_panel;
pub mod reader;
pub mod screens;
pub mod search;
pub mod settings;
pub mod settings_data;
pub mod sleep_pictures;
pub(crate) mod sleep_plan;
pub(crate) mod sleep_screen;
pub(crate) mod ssh_switch;
pub mod statistics;
pub mod statistics_views;
pub mod statistics_words;
pub mod text;
pub mod view;
pub mod wifi_networks;
pub(crate) mod wifi_page;
