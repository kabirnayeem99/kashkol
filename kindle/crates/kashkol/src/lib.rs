//! Kashkol: the library, book details and test page of an e-reader made for the
//! Kindle Paperwhite 4.

pub mod ahead;
pub mod app;
pub mod appearance;
pub mod backlight;
pub mod canvas;
pub mod catalogue;
pub mod counted;
pub mod cover_cache;
pub mod decorations;
pub mod description;
pub mod desktop;
pub mod gesture_actions;
pub mod goal;
pub mod idle;
#[cfg(target_os = "linux")]
pub mod kindle;
pub mod layout;
pub mod library;
mod light;
pub mod loading;
pub mod log;
pub mod model;
pub mod picture;
pub mod reading_time;
pub mod refresh;
pub mod screen_info;
pub mod screens;
pub mod search;
pub mod section_log;
pub mod settings;
pub mod sleep_pictures;
pub mod statistics;
pub mod text;
pub mod touch;
pub mod view;
pub mod wifi;
