//! Raw input records to presses, taps, holds and swipes (multitouch slot
//! protocol).

/// One `struct input_event` of a 32-bit kernel: two 32-bit times, type, code, value.
pub const RECORD: usize = 16;

/// A touch is a `Press`, perhaps some `Move`s, and then one of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A finger came down.
    Press {
        x: i32,
        y: i32,
    },
    /// It has left the place where it came down, and moved again.
    Move {
        x: i32,
        y: i32,
    },
    Tap {
        x: i32,
        y: i32,
    },
    /// From `x`, `y`; `dy` is the finger's travel, negative upwards.
    Swipe {
        x: i32,
        y: i32,
        dy: i32,
    },
    /// Travel to the side; negative is leftwards.
    Side {
        x: i32,
        y: i32,
        dx: i32,
    },
    /// Two fingers that came down together, both travelled down and are up.
    TwoDown,
    /// A short swipe at a slant, from `x`, `y`. Where a slant means nothing
    /// it is what [`Gesture::otherwise`] says.
    Slant {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
    },
    /// A finger that stayed still, and was lifted.
    Hold {
        x: i32,
        y: i32,
    },
    /// Lifted after a movement that is none of these, or given up.
    Lift {
        x: i32,
        y: i32,
    },
}

const EV_SYN: u16 = 0;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const SLOT: u16 = 0x2f;
const POSITION_X: u16 = 0x35;
const POSITION_Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;

/// The density the lengths here are given for.
const FINE: i32 = 300;
const THOUSAND: i64 = 1000;
/// Where in an event of the kernel its time's microseconds are
const MICROSECONDS_AT: usize = 4;
// At 300 ppi: a finger that stays this close to where it came down is a tap.
const TAP_RADIUS: i32 = 40;
const SWIPE_LENGTH: i32 = 100;
/// A slant travels at most this far either way: longer is a plain swipe.
const SLANT_LONGEST: i32 = 350;
/// And its shorter way is at least this many thousandths of its longer one:
/// between 35 and 55 degrees. A thumb's page swipe is an arc and stays
/// under that.
const SLANT_LEAST: i64 = 700;
/// Milliseconds.
const HOLD: i64 = 600;
/// A second finger that comes down this soon after the first belongs to it,
/// in milliseconds; a later one is a palm or a mistake.
const TOGETHER: i64 = 250;

/// One axis of the touch sensor: the range it reports and the pixels it covers.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub min: i32,
    pub max: i32,
    pub pixels: i32,
}

impl Axis {
    fn apply(&self, raw: i32) -> i32 {
        let range = i64::from(self.max) - i64::from(self.min);
        if range <= 0 {
            return raw;
        }
        let at = (i64::from(raw) - i64::from(self.min)) * i64::from(self.pixels - 1) / range;
        at.clamp(0, i64::from(self.pixels - 1)) as i32
    }
}

/// How the touch sensor's figures relate to the screen.
#[derive(Clone, Copy, Debug)]
pub struct TouchSensor {
    pub x: Axis,
    pub y: Axis,
    pub dpi: i32,
}

impl Default for TouchSensor {
    /// Figures that are already screen pixels, at 300 ppi.
    fn default() -> Self {
        let same = Axis {
            min: 0,
            max: 0,
            pixels: 0,
        };
        TouchSensor {
            x: same,
            y: same,
            dpi: FINE,
        }
    }
}
const SLOTS: usize = 10;

/// The kernel sends a place only when it changes, also from one finger to the
/// next, so it is kept after the finger is up. `None` until it is first sent.
#[derive(Clone, Copy, Default)]
struct Slot {
    x: Option<i32>,
    y: Option<i32>,
    down: bool,
}

impl Slot {
    fn place(&self) -> Option<(i32, i32)> {
        self.x.zip(self.y)
    }
}

struct Track {
    slot: usize,
    start: Option<(i32, i32)>,
    moved: bool,
    /// When the finger came down, in milliseconds.
    since: i64,
    /// Where it was last reported.
    at: (i32, i32),
}

/// One of two fingers that came down together.
#[derive(Clone, Copy)]
struct Finger {
    slot: usize,
    start: Option<(i32, i32)>,
}

#[derive(Default)]
pub struct Recogniser {
    /// The time of the event at hand, in milliseconds.
    now: i64,
    sensor: TouchSensor,
    slots: [Slot; SLOTS],
    current: usize,
    track: Option<Track>,
    /// A second finger came down: ignore everything until all are up.
    spoiled: bool,
    /// The two that spoiled it, while they may still be a gesture.
    pair: Option<[Finger; 2]>,
    lifted: bool,
    /// A press was reported and must be ended.
    cancelled: bool,
    /// Events were lost: the rest up to the next report belongs to them.
    lost: bool,
}

impl Recogniser {
    pub fn new(sensor: TouchSensor) -> Self {
        Recogniser {
            sensor,
            ..Recogniser::default()
        }
    }

    /// Forgets a half-seen touch. The places stay: the kernel does not send
    /// them again for a finger that comes down where the last one was.
    pub fn reset(&mut self) {
        let slots = self.slots.map(|slot| Slot {
            down: false,
            ..slot
        });
        *self = Recogniser {
            slots,
            current: self.current,
            ..Recogniser::new(self.sensor)
        };
    }

    pub fn record(&mut self, record: &[u8; RECORD]) -> Option<Gesture> {
        let kind = u16::from_le_bytes([record[8], record[9]]);
        let code = u16::from_le_bytes([record[10], record[11]]);
        let value = i32::from_le_bytes([record[12], record[13], record[14], record[15]]);
        let part = |at: usize| i32::from_le_bytes(std::array::from_fn(|i| record[at + i]));
        self.at(i64::from(part(0)) * THOUSAND + i64::from(part(MICROSECONDS_AT)) / THOUSAND);
        self.event(kind, code, value)
    }

    /// Sets the time of the events that follow.
    pub fn at(&mut self, milliseconds: i64) {
        self.now = milliseconds;
    }

    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Gesture> {
        if self.lost {
            self.lost = (kind, code) != (EV_SYN, SYN_REPORT);
            return None;
        }
        match (kind, code) {
            (EV_ABS, SLOT) => self.current = usize::try_from(value).unwrap_or(0),
            (EV_ABS, _) if self.current >= SLOTS => {}
            (EV_ABS, POSITION_X) => {
                self.slots[self.current].x = Some(self.sensor.x.apply(value));
            }
            (EV_ABS, POSITION_Y) => {
                self.slots[self.current].y = Some(self.sensor.y.apply(value));
            }
            (EV_ABS, TRACKING_ID) => {
                let down = value >= 0;
                self.slots[self.current].down = down;
                match &self.track {
                    None if down && !self.spoiled => {
                        self.track = Some(Track {
                            slot: self.current,
                            start: None,
                            moved: false,
                            since: self.now,
                            at: (0, 0),
                        });
                    }
                    Some(t) if down && t.slot != self.current => {
                        let finger = |slot, start| Finger { slot, start };
                        self.pair = (self.now - t.since <= TOGETHER)
                            .then(|| [finger(t.slot, t.start), finger(self.current, None)]);
                        self.spoiled = true;
                        self.cancelled = t.start.is_some();
                        self.track = None;
                    }
                    Some(t) if !down && t.slot == self.current => self.lifted = true,
                    // A third finger, or one set down again.
                    _ if down => self.pair = None,
                    _ => {}
                }
            }
            (EV_SYN, SYN_REPORT) => return self.report(),
            (EV_SYN, SYN_DROPPED) => {
                *self = Recogniser::new(self.sensor);
                self.lost = true;
            }
            _ => {}
        }
        None
    }

    /// Whether both fingers travelled far enough, and downwards.
    fn both_down(&self, pair: [Finger; 2]) -> bool {
        let length = SWIPE_LENGTH * self.sensor.dpi / FINE;
        pair.iter().all(|finger| {
            let slot = self.slots[finger.slot];
            finger.start.zip(slot.place()).is_some_and(|(from, to)| {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                dy >= length && dy > dx.abs()
            })
        })
    }

    fn report(&mut self) -> Option<Gesture> {
        for finger in self.pair.iter_mut().flatten() {
            let slot = self.slots[finger.slot];
            finger.start = finger.start.or(slot.place());
        }
        let all_up = self.spoiled && self.slots.iter().all(|s| !s.down);
        if all_up {
            self.spoiled = false;
        }
        if std::mem::take(&mut self.cancelled) {
            return Some(Gesture::Lift { x: 0, y: 0 });
        }
        if all_up && let Some(pair) = self.pair.take() {
            return self.both_down(pair).then_some(Gesture::TwoDown);
        }
        let track = self.track.as_mut()?;
        let Some(at) = self.slots[track.slot].place() else {
            // Nobody knows where it is, so it does nothing.
            if std::mem::take(&mut self.lifted) {
                self.track = None;
            }
            return None;
        };
        let first = track.start.is_none();
        // Positions of a new contact arrive before the first report.
        let (x0, y0) = *track.start.get_or_insert(at);
        let (dx, dy) = (at.0 - x0, at.1 - y0);
        let radius = TAP_RADIUS * self.sensor.dpi / FINE;
        track.moved |= dx.abs() > radius || dy.abs() > radius;
        let changed = std::mem::replace(&mut track.at, at) != at;
        if !std::mem::take(&mut self.lifted) {
            return if first {
                Some(Gesture::Press { x: x0, y: y0 })
            } else if track.moved && changed {
                Some(Gesture::Move { x: at.0, y: at.1 })
            } else {
                None
            };
        }
        let (moved, held) = (track.moved, self.now - track.since >= HOLD);
        self.track = None;
        let length = SWIPE_LENGTH * self.sensor.dpi / FINE;
        Some(if !moved && held {
            Gesture::Hold { x: x0, y: y0 }
        } else if !moved {
            Gesture::Tap { x: x0, y: y0 }
        } else if slanted(dx, dy, self.sensor.dpi) {
            Gesture::Slant {
                x: x0,
                y: y0,
                dx,
                dy,
            }
        } else {
            straight((x0, y0), (dx, dy), length)
        })
    }
}

fn slanted(dx: i32, dy: i32, dpi: i32) -> bool {
    let (short, long) = (dx.abs().min(dy.abs()), dx.abs().max(dy.abs()));
    (SWIPE_LENGTH * dpi / FINE..=SLANT_LONGEST * dpi / FINE).contains(&long)
        && i64::from(short) * THOUSAND >= i64::from(long) * SLANT_LEAST
}

/// A movement that is a swipe up or down, to the side, or neither.
fn straight((x, y): (i32, i32), (dx, dy): (i32, i32), length: i32) -> Gesture {
    if dy.abs() >= length && dy.abs() > dx.abs() {
        Gesture::Swipe { x, y, dy }
    } else if dx.abs() >= length && dx.abs() > dy.abs() {
        Gesture::Side { x, y, dx }
    } else {
        Gesture::Lift {
            x: x + dx,
            y: y + dy,
        }
    }
}

impl Gesture {
    /// A slant as the swipe it is where slants mean nothing; anything else as
    /// it is.
    pub fn otherwise(self) -> Gesture {
        match self {
            // It was long enough either way, or it would be no slant.
            Gesture::Slant { x, y, dx, dy } => straight((x, y), (dx, dy), 0),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(r: &mut Recogniser, events: &[(u16, u16, i32)]) -> Vec<Gesture> {
        events
            .iter()
            .filter_map(|&(k, c, v)| r.event(k, c, v))
            .collect()
    }

    /// What a touch ended as.
    fn feed(r: &mut Recogniser, events: &[(u16, u16, i32)]) -> Vec<Gesture> {
        all(r, events)
            .into_iter()
            .filter(|g| !matches!(g, Gesture::Press { .. } | Gesture::Move { .. }))
            .collect()
    }

    const UP: [(u16, u16, i32); 2] = [(3, TRACKING_ID, -1), (0, 0, 0)];

    fn down(x: i32, y: i32) -> [(u16, u16, i32); 4] {
        [
            (3, TRACKING_ID, 7),
            (3, POSITION_X, x),
            (3, POSITION_Y, y),
            (0, 0, 0),
        ]
    }

    #[test]
    fn taps_and_swipes() {
        let mut r = Recogniser::default();
        assert_eq!(feed(&mut r, &down(10, 20)), []);
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 10, y: 20 }]);
        feed(&mut r, &down(500, 900));
        feed(&mut r, &[(3, POSITION_Y, 400), (0, 0, 0)]);
        assert_eq!(
            feed(&mut r, &UP),
            [Gesture::Swipe {
                x: 500,
                y: 900,
                dy: -500
            }]
        );
        // An unchanged X is not sent again.
        feed(
            &mut r,
            &[(3, TRACKING_ID, 8), (3, POSITION_Y, 50), (0, 0, 0)],
        );
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 500, y: 50 }]);
    }

    #[test]
    fn holds_and_sideways_swipes() {
        let mut r = Recogniser::default();
        r.at(1000);
        feed(&mut r, &down(10, 20));
        r.at(1700);
        assert_eq!(feed(&mut r, &UP), [Gesture::Hold { x: 10, y: 20 }]);
        feed(&mut r, &down(700, 900));
        feed(&mut r, &[(3, POSITION_X, 200), (0, 0, 0)]);
        assert_eq!(
            feed(&mut r, &UP),
            [Gesture::Side {
                x: 700,
                y: 900,
                dx: -500
            }]
        );
    }

    #[test]
    fn a_press_and_its_movements_are_reported_at_once() {
        let mut r = Recogniser::default();
        assert_eq!(
            all(&mut r, &down(300, 300)),
            [Gesture::Press { x: 300, y: 300 }]
        );
        assert_eq!(all(&mut r, &[(3, POSITION_X, 310), (0, 0, 0)]), []);
        assert_eq!(
            all(&mut r, &[(3, POSITION_X, 360), (0, 0, 0)]),
            [Gesture::Move { x: 360, y: 300 }]
        );
        assert_eq!(all(&mut r, &UP), [Gesture::Lift { x: 360, y: 300 }]);
    }

    #[test]
    fn two_fingers_and_strays_give_nothing() {
        let mut r = Recogniser::default();
        // A lift whose touch began before the grab.
        assert_eq!(feed(&mut r, &UP), []);
        feed(&mut r, &down(1, 1));
        assert_eq!(
            feed(&mut r, &[(3, SLOT, 1), (3, TRACKING_ID, 9), (0, 0, 0)]),
            [Gesture::Lift { x: 0, y: 0 }]
        );
        assert_eq!(feed(&mut r, &UP), []);
        assert_eq!(feed(&mut r, &[(3, SLOT, 0)]), []);
        assert_eq!(feed(&mut r, &UP), []);
        feed(&mut r, &down(2, 2));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 2, y: 2 }]);
        // A nonsense slot number is ignored, not a panic.
        feed(&mut r, &[(3, SLOT, 99), (3, POSITION_X, 5), (3, SLOT, -1)]);
    }

    #[test]
    fn a_finger_at_the_same_place_after_a_long_pause_is_still_there() {
        let mut r = Recogniser::default();
        feed(&mut r, &down(900, 700));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 900, y: 700 }]);
        r.reset();
        // Neither place has changed, so the kernel sends none.
        let same = [(3, TRACKING_ID, 8), (0, 0, 0)];
        feed(&mut r, &same);
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 900, y: 700 }]);
        // Nor does it say again which finger it speaks of.
        feed(&mut r, &put(1, 800, 600));
        feed(&mut r, &[(0, 0, 0)]);
        feed(&mut r, &UP);
        r.reset();
        feed(&mut r, &same);
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 800, y: 600 }]);
    }

    #[test]
    fn a_finger_at_an_unknown_place_does_nothing() {
        // The first touch: its x is that of a touch before the program began.
        let half = [(3, TRACKING_ID, 8), (3, POSITION_Y, 50), (0, 0, 0)];
        let mut r = Recogniser::default();
        assert_eq!(all(&mut r, &half), []);
        assert_eq!(all(&mut r, &UP), []);
        feed(&mut r, &down(900, 700));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 900, y: 700 }]);
        // Events were lost: what follows up to the report belongs to them.
        let lost = [(0, SYN_DROPPED, 0), (3, POSITION_X, 3), (0, 0, 0)];
        assert_eq!(all(&mut r, &lost), []);
        assert_eq!(all(&mut r, &half), []);
        assert_eq!(all(&mut r, &UP), []);
        feed(&mut r, &down(900, 700));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 900, y: 700 }]);
    }

    /// Sets a finger's slot down, at a place.
    fn put(slot: i32, x: i32, y: i32) -> [(u16, u16, i32); 4] {
        [
            (3, SLOT, slot),
            (3, TRACKING_ID, 20 + slot),
            (3, POSITION_X, x),
            (3, POSITION_Y, y),
        ]
    }

    fn to(slot: i32, x: i32, y: i32) -> [(u16, u16, i32); 3] {
        [(3, SLOT, slot), (3, POSITION_X, x), (3, POSITION_Y, y)]
    }

    fn off(slot: i32) -> [(u16, u16, i32); 2] {
        [(3, SLOT, slot), (3, TRACKING_ID, -1)]
    }

    const SYN: [(u16, u16, i32); 1] = [(0, 0, 0)];

    /// Two fingers, the second `later` ms after the first, moving to the
    /// places given, lifted in the order given.
    fn two(later: i64, ends: [(i32, i32); 2], lifted: [i32; 2]) -> Vec<Gesture> {
        let mut r = Recogniser::default();
        r.at(5000);
        let mut got = feed(&mut r, &[&put(0, 300, 400)[..], &SYN].concat());
        r.at(5000 + later);
        got.extend(feed(&mut r, &[&put(1, 600, 420)[..], &SYN].concat()));
        // A little jitter on the way.
        got.extend(feed(&mut r, &[&to(0, 303, 470)[..], &SYN].concat()));
        got.extend(feed(&mut r, &[&to(1, 596, 480)[..], &SYN].concat()));
        for (slot, (x, y)) in ends.into_iter().enumerate() {
            got.extend(feed(&mut r, &[&to(slot as i32, x, y)[..], &SYN].concat()));
        }
        for slot in lifted {
            got.extend(feed(&mut r, &[&off(slot)[..], &SYN].concat()));
        }
        // The next touch is an ordinary one.
        got.extend(feed(&mut r, &[&put(0, 10, 10)[..], &SYN].concat()));
        got.extend(feed(&mut r, &[&off(0)[..], &SYN].concat()));
        assert_eq!(got.pop(), Some(Gesture::Tap { x: 10, y: 10 }));
        got
    }

    #[test]
    fn two_fingers_travelling_down_are_one_gesture() {
        let cancelled = Gesture::Lift { x: 0, y: 0 };
        let down = [(310, 700), (590, 640)];
        for (later, order) in [(0, [0, 1]), (40, [1, 0]), (250, [0, 1])] {
            assert_eq!(two(later, down, order), [cancelled, Gesture::TwoDown]);
        }
        for (later, ends, why) in [
            (251, down, "the second came late"),
            (40, [(310, 700), (600, 425)], "a palm that rests"),
            (40, [(300, 401), (596, 700)], "only one travels"),
            (40, [(300, 100), (600, 120)], "upwards"),
            (40, [(800, 600), (1000, 620)], "sideways"),
            (40, [(305, 490), (605, 505)], "too short"),
        ] {
            assert_eq!(two(later, ends, [0, 1]), [cancelled], "{why}");
        }
    }

    #[test]
    fn two_fingers_in_one_packet_and_a_third() {
        let mut r = Recogniser::default();
        let both = [&put(0, 300, 400)[..], &put(1, 600, 400), &SYN].concat();
        let moved = [&to(0, 300, 700)[..], &to(1, 600, 700), &SYN].concat();
        let up = [&off(0)[..], &off(1), &SYN].concat();
        assert_eq!(all(&mut r, &both), []);
        assert_eq!(all(&mut r, &moved), []);
        assert_eq!(all(&mut r, &up), [Gesture::TwoDown]);
        all(&mut r, &both);
        all(&mut r, &[&put(2, 800, 400)[..], &SYN].concat());
        all(&mut r, &moved);
        assert_eq!(all(&mut r, &[&off(2)[..], &up].concat()), []);
    }

    /// What one finger is, moving by this much.
    fn moved(dx: i32, dy: i32) -> Gesture {
        let mut r = Recogniser::default();
        feed(&mut r, &down(500, 700));
        let to = [
            (3, POSITION_X, 500 + dx),
            (3, POSITION_Y, 700 + dy),
            (0, 0, 0),
        ];
        feed(&mut r, &to);
        feed(&mut r, &UP)[0]
    }

    #[test]
    fn only_a_short_slant_is_a_slant() {
        let slant = |dx, dy| Gesture::Slant {
            x: 500,
            y: 700,
            dx,
            dy,
        };
        // 45, just over 35 and just under 55 degrees, in all directions.
        for (dx, dy) in [(150, 150), (-200, 145), (145, -200), (-350, -350)] {
            assert_eq!(moved(dx, dy), slant(dx, dy));
        }
        for (dx, dy) in [
            // Page turns, with a thumb's arc.
            (-400, 60),
            (-300, 120),
            // 30 and 60 degrees.
            (260, 150),
            (150, 260),
            // Long, so a swipe.
            (400, 300),
            (300, -500),
        ] {
            assert!(!matches!(moved(dx, dy), Gesture::Slant { .. }), "{dx} {dy}");
        }
        // Too short to be a swipe at all.
        assert_eq!(moved(70, 70), Gesture::Lift { x: 570, y: 770 });
    }

    #[test]
    fn a_thumbs_arc_is_a_page_swipe() {
        // About 30 degrees from start to end, steeper on the way, both ways.
        for (side, lift) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            let mut r = Recogniser::default();
            feed(&mut r, &down(500, 700));
            for (dx, dy) in [(40, 45), (110, 100), (200, 140), (290, 165)] {
                let to = [
                    (3, POSITION_X, 500 + side * dx),
                    (3, POSITION_Y, 700 + lift * dy),
                    (0, 0, 0),
                ];
                feed(&mut r, &to);
            }
            let turn = Gesture::Side {
                x: 500,
                y: 700,
                dx: side * 290,
            };
            assert_eq!(feed(&mut r, &UP), [turn]);
        }
    }

    #[test]
    fn a_slant_that_means_nothing_is_the_swipe_it_was() {
        let (x, y) = (500, 700);
        assert_eq!(
            moved(-200, 160).otherwise(),
            Gesture::Side { x, y, dx: -200 }
        );
        assert_eq!(
            moved(160, -200).otherwise(),
            Gesture::Swipe { x, y, dy: -200 }
        );
        assert_eq!(
            moved(150, 150).otherwise(),
            Gesture::Lift { x: 650, y: 850 }
        );
    }

    #[test]
    fn the_panel_range_is_scaled_to_the_screen() {
        let x = Axis {
            min: 0,
            max: 4095,
            pixels: 1236,
        };
        let y = Axis {
            min: 100,
            max: 1747,
            pixels: 1648,
        };
        let mut r = Recogniser::new(TouchSensor { x, y, dpi: 300 });
        feed(&mut r, &down(4095, 100));
        assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 1235, y: 0 }]);
    }

    #[test]
    fn records_are_sixteen_bytes() {
        let mut bytes = [0; RECORD];
        bytes[8] = 3;
        bytes[10] = 0x2f;
        bytes[12] = 1;
        let mut r = Recogniser::default();
        r.record(&bytes);
        assert_eq!(r.current, 1);
    }
}
