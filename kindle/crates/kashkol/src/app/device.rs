//! What comes into the app, what it asks of the hardware, and how a run ends.

use std::io;
use std::time::Duration;

use crate::canvas::{Canvas, Rect};
use crate::screens::{Message, Refresh};
use crate::touch::Gesture;

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Touch(Gesture),
    Sleep,
    Wake,
    /// The book list has been read.
    Listed,
    /// The touchscreen can no longer be read.
    InputLost,
    /// A result for the screens.
    Message(Message),
    /// The desktop script has ended.
    Quit,
}

pub trait Device {
    fn show(&mut self, canvas: &Canvas, refresh: Refresh) -> io::Result<()>;
    /// Shows a change that is all inside `area`.
    fn show_area(&mut self, canvas: &Canvas, _area: Rect, refresh: Refresh) -> io::Result<()> {
        self.show(canvas, refresh)
    }
    /// Takes the touchscreen for the app alone, or gives it back.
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

#[derive(Clone, Copy)]
pub struct Limits {
    /// Ends the program after this long without a touch.
    pub idle: Duration,
    /// Ends the program after this long in any case.
    pub total: Duration,
}

impl Default for Limits {
    /// None: the Kindle puts itself to sleep, and a hang is the launcher's to
    /// notice.
    fn default() -> Self {
        Limits {
            idle: Duration::MAX,
            total: Duration::MAX,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Exit,
    Idle,
    TimeLimit,
    InputLost,
    Quit,
}
