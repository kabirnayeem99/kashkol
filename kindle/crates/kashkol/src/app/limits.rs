//! How long a run may last, and how it ends.

use std::time::Duration;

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
