//! The time without a touch. The Kindle does not see touches on a screen the
//! app has taken, so the app counts it, and holds the Kindle's own timer back
//! only for as long as it means to stay awake itself.
//!
//! What is under way may put sleep off, but only for [`LIMIT`] minutes after
//! the last real touch: whatever hangs or is forgotten, the Kindle is not kept
//! awake for good.
//!
//! The clock is the one that stands still while the Kindle is suspended, and
//! the count starts anew on waking.

use std::time::{Duration, Instant};

/// Minutes: the Kindle's own timer after a reset.
const KINDLE_TIMER: u32 = 10;
/// How long before that one ends it is not relied on.
const MARGIN: u32 = 1;
/// Between two resets while there is no touch.
const KEEP: u32 = 4;
/// After this long without a real touch nothing puts sleep off, and the
/// Kindle's timer is not reset.
pub const LIMIT: u32 = 60;

pub struct Idle {
    /// How long a minute is: shorter in tests.
    minute: Duration,
    /// Where the count to sleep starts: a touch, or a time it was put off.
    touched: Instant,
    /// The last real touch, or waking.
    real: Instant,
    /// Until when what put sleep off wanted to, if it did.
    until: Option<Instant>,
    /// When the Kindle's timer last started anew, as far as is known.
    reset: Instant,
    /// The Kindle was told to sleep: it is not told again, and its own timer
    /// runs on, until the next touch or waking.
    tried: bool,
}

impl Idle {
    pub fn new(minute: Duration, now: Instant) -> Idle {
        Idle {
            minute,
            touched: now,
            real: now,
            until: None,
            reset: now,
            tried: false,
        }
    }

    pub fn touched(&mut self, now: Instant) {
        self.touched = now;
        self.real = now;
        self.until = None;
        self.tried = false;
    }

    /// The last real touch, or waking.
    pub fn last_touch(&self) -> Instant {
        self.real
    }

    /// The Kindle starts its timer anew on waking.
    pub fn woke(&mut self, now: Instant) {
        self.touched(now);
        self.reset = now;
    }

    /// Whether a touch is to reset the Kindle's timer now: once a minute at
    /// most.
    pub fn touch_reset(&mut self, now: Instant) -> bool {
        let due = now.saturating_duration_since(self.reset) >= self.minute;
        if due {
            self.reset = now;
        }
        due
    }

    /// When nothing may put sleep off any more.
    fn limit(&self, after: u32) -> Instant {
        self.real + self.minute * LIMIT.max(after)
    }

    /// When to see about sleep: `after` minutes without a touch. Never for 0.
    pub fn sleep_at(&self, after: u32) -> Option<Instant> {
        let due = (self.touched + self.minute * after).min(self.limit(after));
        let due = self.until.map_or(due, |until| due.min(until));
        (after > 0 && !self.tried).then_some(due)
    }

    /// Whether to put the Kindle to sleep now. `wanted` is until when what is
    /// under way wants the Kindle awake: the count starts anew meanwhile.
    pub fn sleeps(&mut self, now: Instant, after: u32, wanted: Option<Instant>) -> bool {
        if self.sleep_at(after).is_none_or(|due| now < due) {
            return false;
        }
        match wanted.filter(|&until| now < until && now < self.limit(after)) {
            Some(until) => {
                self.touched = now;
                self.until = Some(until);
                false
            }
            None => {
                self.tried = true;
                true
            }
        }
    }

    /// When to reset the Kindle's timer without a touch: only while its own
    /// would otherwise end before the app's.
    pub fn keep_at(&self, after: u32) -> Option<Instant> {
        let ends = self.reset + self.minute * (KINDLE_TIMER - MARGIN);
        let due = self.reset + self.minute * KEEP;
        (ends < self.sleep_at(after)? && due < self.limit(after)).then_some(due)
    }

    /// Whether to reset it now, which is then taken as done.
    pub fn keeps(&mut self, now: Instant, after: u32) -> bool {
        let due = self.keep_at(after).is_some_and(|due| now >= due);
        if due {
            self.reset = now;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    /// The minutes at which the Kindle's timer is reset and the app sleeps,
    /// with nothing but the touches at `touches`, and the minute at which the
    /// Kindle's own timer would have ended first, if it did.
    fn run(after: u32, touches: &[u32]) -> (Vec<u32>, Option<u32>, Option<u32>) {
        run_wanted(after, touches, None)
    }

    /// The same, with something that wants the Kindle awake for `wanted`
    /// minutes after the last touch.
    fn run_wanted(
        after: u32,
        touches: &[u32],
        wanted: Option<u32>,
    ) -> (Vec<u32>, Option<u32>, Option<u32>) {
        let start = Instant::now();
        let mut idle = Idle::new(MINUTE, start);
        let (mut resets, mut kindle) = (Vec::new(), KINDLE_TIMER);
        for minute in 0..200 {
            let now = start + MINUTE * minute;
            if touches.contains(&minute) {
                idle.touched(now);
                if idle.touch_reset(now) {
                    resets.push(minute);
                    kindle = minute + KINDLE_TIMER;
                }
            }
            let until = wanted.map(|w| idle.last_touch() + MINUTE * w);
            if idle.sleeps(now, after, until) {
                return (resets, Some(minute), None);
            }
            if idle.keeps(now, after) {
                resets.push(minute);
                kindle = minute + KINDLE_TIMER;
            }
            if minute >= kindle {
                return (resets, None, Some(minute));
            }
        }
        (resets, None, None)
    }

    #[test]
    fn five_minutes_need_no_reset_without_a_touch() {
        assert_eq!(run(5, &[]), (vec![], Some(5), None));
    }

    #[test]
    fn a_long_time_holds_the_kindles_timer_back_until_it_is_over() {
        for after in [10, 15, 30] {
            let (resets, slept, kindle) = run(after, &[]);
            assert_eq!((slept, kindle), (Some(after), None), "{after}");
            // And not once more than it takes.
            assert!(
                resets
                    .iter()
                    .all(|&m| m + KINDLE_TIMER - MARGIN < after + KEEP)
            );
        }
    }

    #[test]
    fn reading_puts_sleep_off() {
        let touches: Vec<u32> = (1..=40).collect();
        let (_, slept, kindle) = run(5, &touches);
        assert_eq!((slept, kindle), (Some(45), None));
    }

    #[test]
    fn after_the_app_has_tried_the_kindles_timer_is_left_to_run() {
        let now = Instant::now();
        let mut idle = Idle::new(MINUTE, now);
        assert!(idle.sleeps(now + MINUTE * 30, 30, None));
        assert_eq!((idle.sleep_at(30), idle.keep_at(30)), (None, None));
        idle.woke(now + MINUTE);
        assert_eq!(idle.sleep_at(30), Some(now + MINUTE * 31));
    }

    #[test]
    fn nothing_keeps_the_kindle_awake_for_good() {
        // A calibre connection that only waits, something that hangs, and an
        // opening that failed, which wants nothing.
        for (wanted, at_5, at_30) in [(Some(30), 30, 30), (Some(1000), 60, 60), (None, 5, 30)] {
            for (after, at) in [(5, at_5), (30, at_30)] {
                let (resets, slept, kindle) = run_wanted(after, &[], wanted);
                assert_eq!((slept, kindle), (Some(at), None), "{wanted:?} {after}");
                assert!(resets.len() <= 15, "{resets:?}");
                assert!(resets.iter().all(|&m| m < at), "{resets:?}");
            }
        }
    }

    #[test]
    fn never_is_left_to_the_kindle() {
        let idle = Idle::new(MINUTE, Instant::now());
        assert_eq!((idle.sleep_at(0), idle.keep_at(0)), (None, None));
    }
}
