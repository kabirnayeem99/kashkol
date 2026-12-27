//! Kashkol's interface for e-ink.
//!
//! The app gives [`ui::Ui`] a canvas, the fonts and its [`data::Data`]. It opens
//! a [`screens::Page`], passes taps and swipes on, calls `render` and shows the
//! damaged areas on the panel. Nothing moves by itself and nothing is drawn
//! again unless it changed.

pub mod book;
pub mod canvas;
pub mod data;
pub mod draw;
pub mod icons;
pub mod keyboard;
pub mod rich;
pub mod screens;
pub mod scroll;
pub mod text;
pub mod ui;
pub mod widgets;
