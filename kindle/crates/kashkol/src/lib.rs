//! Kashkol: the library, book details and test page of an e-reader made for the
//! Kindle Paperwhite 4.

pub mod app;
pub mod canvas;
pub mod decorations;
pub mod desktop;
#[cfg(target_os = "linux")]
pub mod kindle;
pub mod layout;
pub mod library;
pub mod loading;
pub mod log;
pub mod model;
pub mod picture;
pub mod reading_look;
pub mod reading_time;
pub mod refresh;
pub mod screen_info;
pub mod screens;
pub mod settings;
pub mod statistics;
pub mod text;
pub mod touch;
