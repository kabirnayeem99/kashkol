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
    let mut r = Recogniser::new(TouchSensor {
        x,
        y,
        ..TouchSensor::default()
    });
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

fn without_slots() -> Recogniser {
    Recogniser::new(TouchSensor {
        slotted: false,
        ..TouchSensor::default()
    })
}

const BUTTON_UP: [(u16, u16, i32); 2] = [(1, BTN_TOUCH, 0), (0, 0, 0)];

/// A finger as a panel without slots reports it, in every report.
fn named(id: i32, x: i32, y: i32) -> [(u16, u16, i32); 3] {
    [(3, TRACKING_ID, id), (3, POSITION_X, x), (3, POSITION_Y, y)]
}

#[test]
fn without_slots_a_finger_named_again_is_the_same_one() {
    let mut r = without_slots();
    let first = [&named(40, 500, 900)[..], &SYN].concat();
    assert_eq!(all(&mut r, &first), [Gesture::Press { x: 500, y: 900 }]);
    all(&mut r, &[&named(40, 500, 400)[..], &SYN].concat());
    assert_eq!(
        all(&mut r, &BUTTON_UP),
        [Gesture::Swipe {
            x: 500,
            y: 900,
            dy: -500
        }]
    );
    // The number may be used again by the next one.
    all(&mut r, &first);
    assert_eq!(all(&mut r, &BUTTON_UP), [Gesture::Tap { x: 500, y: 900 }]);
}

#[test]
fn without_slots_two_fingers_are_told_apart_by_number() {
    let mut r = without_slots();
    let both = |dy| [&named(1, 300, 400 + dy)[..], &named(2, 600, 400 + dy), &SYN].concat();
    assert_eq!(all(&mut r, &both(0)), []);
    assert_eq!(all(&mut r, &both(300)), []);
    assert_eq!(all(&mut r, &BUTTON_UP), [Gesture::TwoDown]);
}

#[test]
fn an_id_of_minus_one_means_the_panel_has_slots() {
    let mut r = without_slots();
    feed(&mut r, &down(10, 20));
    assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 10, y: 20 }]);
    // From now on the button says nothing, as on the others.
    r.reset();
    feed(&mut r, &down(10, 20));
    assert_eq!(all(&mut r, &BUTTON_UP), []);
    assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 10, y: 20 }]);
}

const SPOTS: &[DeadSpot] = &[DeadSpot {
    x: 0,
    y: 500,
    radius: 80,
}];

#[test]
fn a_finger_in_a_dead_spot_is_no_touch_and_blocks_no_other() {
    let mut r = Recogniser::new(TouchSensor {
        dead_spots: SPOTS,
        ..TouchSensor::default()
    });
    let thumb = [&put(0, 10, 500)[..], &SYN].concat();
    assert_eq!(all(&mut r, &thumb), []);
    let finger = [&put(1, 600, 420)[..], &SYN].concat();
    assert_eq!(all(&mut r, &finger), [Gesture::Press { x: 600, y: 420 }]);
    // It stays ignored also when it leaves the spot.
    assert_eq!(all(&mut r, &[&to(0, 400, 500)[..], &SYN].concat()), []);
    let lifted = all(&mut r, &[&off(1)[..], &SYN].concat());
    assert_eq!(lifted, [Gesture::Tap { x: 600, y: 420 }]);
    // One that comes while another is down does not spoil it.
    all(&mut r, &[&off(0)[..], &SYN].concat());
    all(&mut r, &finger);
    assert_eq!(all(&mut r, &thumb), []);
    let lifted = all(&mut r, &[&off(1)[..], &off(0), &SYN].concat());
    assert_eq!(lifted, [Gesture::Tap { x: 600, y: 420 }]);
}

#[test]
fn a_dead_spot_ignores_a_finger_without_slots_until_all_are_up() {
    let mut r = Recogniser::new(TouchSensor {
        slotted: false,
        dead_spots: SPOTS,
        ..TouchSensor::default()
    });
    assert_eq!(all(&mut r, &[&named(5, 10, 500)[..], &SYN].concat()), []);
    assert_eq!(all(&mut r, &[&named(5, 400, 500)[..], &SYN].concat()), []);
    assert_eq!(all(&mut r, &BUTTON_UP), []);
    all(&mut r, &[&named(5, 400, 500)[..], &SYN].concat());
    assert_eq!(all(&mut r, &BUTTON_UP), [Gesture::Tap { x: 400, y: 500 }]);
}

#[test]
fn a_kindle_held_upside_down_mirrors_both_ways() {
    let axis = |pixels| Axis {
        min: 0,
        max: 0,
        pixels,
    };
    let mut r = Recogniser::new(TouchSensor {
        x: axis(1072),
        y: axis(1448),
        turned: true,
        ..TouchSensor::default()
    });
    feed(&mut r, &down(0, 10));
    assert_eq!(feed(&mut r, &UP), [Gesture::Tap { x: 1071, y: 1437 }]);
}
