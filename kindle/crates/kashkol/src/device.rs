//! What knows that this is a Kindle and talks to its hardware and system, or
//! stands in for one on a desktop. It knows nothing of screens or the reader.

pub mod desktop;
pub mod events;
pub mod hardware;
pub(crate) mod identity;
pub mod idle;
#[cfg(target_os = "linux")]
pub mod kindle;
pub mod light;
pub(crate) mod light_line;
pub mod model;
pub mod page_buttons;
pub mod refresh;
pub mod screen_info;
pub mod touch;
pub mod wifi;

use std::io;

use crate::canvas::{Canvas, Rect};
use crate::device::refresh::Refresh;

/// What the app asks of the hardware.
pub trait Device {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()>;
    /// Shows a change that is all inside `area`.
    fn show_area(&mut self, canvas: &Canvas, _area: Rect, refresh: Refresh) -> io::Result<()> {
        self.show(canvas, refresh)
    }
    /// Takes the touchscreen and the page buttons for the app alone, or gives
    /// them back.
    fn grab(&mut self, on: bool) -> io::Result<()>;
    /// Called when going to sleep and, before anything is drawn, after waking.
    fn sleeping(&mut self, _on: bool) {}
    /// Whether the Kindle shows its own sleep screen, as those with ads do.
    /// The app then draws none and gives the touchscreen back while asleep.
    fn system_sleeps(&self) -> bool {
        false
    }
    /// Called when the screen is complete and there is nothing to do but wait.
    fn idle(&mut self) {}
    /// Starts the Kindle's sleep timer anew: the reader touched the screen,
    /// which it does not see by itself, or the app means to stay awake longer
    /// than it. It must not wait for anything.
    fn user_active(&mut self) {}
    /// Whether the battery is being charged.
    fn charging(&self) -> bool {
        false
    }
    /// Puts the Kindle to sleep, the time without a touch being over. It must
    /// not wait for anything.
    fn go_to_sleep(&mut self) {}
    /// Whether everything is shown inverted from now on.
    fn set_night(&mut self, _on: bool) {}
    /// Whether the settings ask for "Faster" page turns, not "Clean" ones.
    fn set_faster(&mut self, _on: bool) {}
    /// Returns once the display has taken the last change, so that the next one
    /// can be written.
    fn wait(&mut self) -> io::Result<()> {
        Ok(())
    }
}
