//! The check for changes gives way to the finger.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long after a touch the check for changes waits.
const QUIET: Duration = Duration::from_millis(400);
/// How often a waiting check looks whether it was cancelled
const QUIET_POLL: Duration = Duration::from_millis(50);

/// Lets the check for changes wait while the screen is being touched.
#[derive(Clone, Default)]
pub struct TouchPause {
    touched: Arc<Mutex<Option<Instant>>>,
}

impl TouchPause {
    pub fn touched(&self) {
        *self.touched.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub(super) fn wait(&self, cancel: &AtomicBool) {
        while !cancel.load(Ordering::Relaxed) {
            let touched = *self.touched.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(left) = touched.and_then(|t| QUIET.checked_sub(t.elapsed())) else {
                return;
            };
            std::thread::sleep(left.min(QUIET_POLL));
        }
    }
}
