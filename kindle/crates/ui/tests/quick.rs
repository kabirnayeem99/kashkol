//! The quick panel, as the app shows it over a page.

mod common;

use std::path::Path;

use common::{fonts, load, save, sixteen};
use ui::canvas::{Canvas, Rect};
use ui::draw::{Damage, Refresh, Retained};
use ui::quick::{self, Light, Notice, NoticeIcon, Panel, Tap, Toggle, Wifi};
use ui::text::Fonts;
use ui::widgets::{Act, ScreenSize};

/// The grey of the page under the panel.
const PAGE: u8 = 0x55;

fn light(level: u8) -> Light {
    Light {
        level: Some(level),
        max: 24,
    }
}

fn notice(icon: NoticeIcon, text: &str) -> Notice {
    Notice {
        icon,
        text: text.into(),
    }
}

fn panel() -> Panel {
    Panel {
        time: "10:42".into(),
        date: "Friday, 25 June".into(),
        battery: 15,
        wifi: Wifi::Connected {
            bars: 3,
            no_internet: false,
        },
        night: Toggle::Off,
        light: Some(light(9)),
        ssh: Some(Toggle::Off),
        usb: Some(Toggle::Off),
        notices: vec![
            notice(NoticeIcon::Battery, "Battery low: 15%"),
            notice(NoticeIcon::Books, "2 books added"),
        ],
        ..Panel::default()
    }
}

fn draw(
    screen: &mut Retained,
    canvas: &mut Canvas,
    fonts: &mut Fonts,
    screen_size: ScreenSize,
    of: &Panel,
) -> Vec<Damage> {
    let nodes = quick::panel(screen_size, fonts, of);
    screen.render(screen_size, canvas, fonts, &(), nodes, Refresh::Fast)
}

fn over_a_page(fonts: &mut Fonts, screen_size: ScreenSize, of: &Panel) -> (Retained, Canvas) {
    let mut screen = Retained::default();
    let mut canvas = Canvas::new(screen_size.width as u32, screen_size.height as u32);
    canvas.pixels.fill(PAGE);
    draw(&mut screen, &mut canvas, fonts, screen_size, of);
    (screen, canvas)
}

/// The states of the design's screens 15 to 15E, and those it has none for.
fn states() -> Vec<(&'static str, Panel)> {
    let mut warm = panel();
    warm.battery = 76;
    warm.warm = Some(light(6));
    warm.notices.clear();
    let mut off = warm.clone();
    off.warm = None;
    off.wifi = Wifi::Off;
    let mut busy = off.clone();
    busy.wifi = Wifi::Connecting;
    busy.ssh = Some(Toggle::Busy);
    let mut failed = off.clone();
    failed.wifi = Wifi::NoKnownNetwork;
    failed.ssh = Some(Toggle::Failed);
    failed.night = Toggle::On;
    let mut three = panel();
    three.notices.push(notice(
        NoticeIcon::Downloaded,
        "A very long book title that has no room to be shown whole in one line downloaded",
    ));
    let waiting = Panel {
        time: "10:42".into(),
        date: "Friday, 25 June".into(),
        battery: 76,
        light: Some(Light {
            level: None,
            max: 24,
        }),
        ssh: None,
        usb: None,
        ..Panel::default()
    };
    vec![
        ("quick", panel()),
        ("quick-off", off),
        ("quick-warm", warm),
        ("quick-busy", busy),
        ("quick-failed", failed),
        ("quick-three", three),
        ("quick-waiting", waiting),
    ]
}

#[test]
fn the_panel_looks_as_before() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut fonts = fonts();
    let update = std::env::var_os("KASHKOL_BLESS").is_some();
    let mut wrong = Vec::new();
    for (name, of) in states() {
        let (_, canvas) = over_a_page(&mut fonts, ScreenSize::PW4, &of);
        let path = folder.join(format!("{name}.png"));
        if update {
            save(&path, &canvas);
        } else {
            let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
            if load(&path).unwrap_or_default() != now {
                wrong.push(name);
            }
        }
    }
    assert!(wrong.is_empty(), "changed: {wrong:?}");
}

#[test]
fn it_draws_only_its_own_rectangle_and_the_same_each_time() {
    let mut fonts = fonts();
    for screen_size in [
        ScreenSize::PW4,
        ScreenSize::new(600, 800, 167),
        ScreenSize::new(1264, 1680, 300),
    ] {
        for (name, of) in states() {
            let tall = quick::height(screen_size, &of);
            let (_, canvas) = over_a_page(&mut fonts, screen_size, &of);
            let edge = (tall * screen_size.width) as usize;
            assert!(canvas.pixels[edge..].iter().all(|&p| p == PAGE), "{name}");
            assert!(canvas.pixels[edge - 1] != PAGE, "{name}: short");
            let (_, again) = over_a_page(&mut fonts, screen_size, &of);
            assert!(again.pixels == canvas.pixels, "{name}");
            for node in quick::panel(screen_size, &mut fonts, &of) {
                let a = node.area;
                assert!(
                    a.x >= 0 && a.y >= 0 && a.right() <= screen_size.width && a.bottom() <= tall,
                    "{name} at {}: {node:?}",
                    screen_size.width
                );
            }
        }
    }
    // The states arriving do not move anything.
    let mut later = panel();
    let before = quick::height(ScreenSize::PW4, &later);
    later.wifi = Wifi::Unknown;
    later.light = Some(Light {
        level: None,
        ..light(0)
    });
    assert_eq!(quick::height(ScreenSize::PW4, &later), before);
}

/// Changes one thing, and checks that nothing outside the damage changed, and
/// that the picture is as if drawn afresh.
fn changes(fonts: &mut Fonts, from: &Panel, to: &Panel) -> Vec<Rect> {
    let (mut screen, mut canvas) = over_a_page(fonts, ScreenSize::PW4, from);
    let before = canvas.pixels.clone();
    let damage = draw(&mut screen, &mut canvas, fonts, ScreenSize::PW4, to);
    for (i, (old, new)) in before.iter().zip(&canvas.pixels).enumerate() {
        let (x, y) = (i as i32 % 1072, i as i32 / 1072);
        assert!(
            old == new || damage.iter().any(|d| d.area.contains(x, y)),
            "{x}, {y} outside {damage:?}"
        );
    }
    let (_, afresh) = over_a_page(fonts, ScreenSize::PW4, to);
    assert!(afresh.pixels == canvas.pixels);
    damage.iter().map(|d| d.area).collect()
}

#[test]
fn one_change_redraws_one_small_part() {
    let mut fonts = fonts();
    let from = panel();
    assert!(changes(&mut fonts, &from, &from).is_empty());

    let mut night = from.clone();
    night.night = Toggle::On;
    let damage = changes(&mut fonts, &from, &night);
    assert_eq!(damage.len(), 1, "{damage:?}");
    assert!(damage[0].w <= 140 && damage[0].h <= 164, "{damage:?}");

    let mut ssh = from.clone();
    ssh.ssh = Some(Toggle::Busy);
    let damage = changes(&mut fonts, &from, &ssh);
    assert_eq!(damage.len(), 1, "{damage:?}");
    assert!(damage[0].w <= 170 && damage[0].h <= 164, "{damage:?}");

    let mut brighter = from.clone();
    brighter.light = Some(light(20));
    let damage = changes(&mut fonts, &from, &brighter);
    assert!(damage.iter().all(|a| a.h <= 106), "{damage:?}");

    // Wi-Fi also has its sign in the status line.
    let mut wifi = from.clone();
    wifi.wifi = Wifi::Connecting;
    let damage = changes(&mut fonts, &from, &wifi);
    assert!(damage.iter().all(|a| a.h <= 164), "{damage:?}");
}

#[test]
fn every_control_answers() {
    let mut fonts = fonts();
    let mut all = states().remove(5).1;
    all.warm = Some(light(6));
    for screen_size in [
        ScreenSize::PW4,
        ScreenSize::new(600, 800, 167),
        ScreenSize::new(1264, 1680, 300),
    ] {
        let nodes = quick::panel(screen_size, &mut fonts, &all);
        let mut found = Vec::new();
        for node in &nodes {
            let Some(Act::Quick(tap)) = node.act else {
                continue;
            };
            if tap == Tap::Inside {
                continue;
            }
            let a = node.area;
            assert!(
                a.w >= screen_size.s(90) && a.h >= screen_size.s(90),
                "{node:?}"
            );
            let got = quick::hit(&nodes, a.x + a.w / 2, a.y + a.h / 2);
            let same =
                got.is_some_and(|g| std::mem::discriminant(&g) == std::mem::discriminant(&tap));
            assert!(same, "{tap:?}: {got:?} at {}", screen_size.width);
            found.push(got);
            if let Tap::Light(max) | Tap::Warm(max) = tap {
                let at = |x| quick::hit(&nodes, x, a.y + a.h / 2);
                let (low, high) = match tap {
                    Tap::Light(_) => (Tap::Light(0), Tap::Light(max)),
                    _ => (Tap::Warm(0), Tap::Warm(max)),
                };
                assert_eq!(at(a.x), Some(low));
                assert_eq!(at(a.right() - 1), Some(high));
            }
        }
        // Wi-Fi, night, SSH, USB, sleep, settings; two bars with two steps
        // each, and the light's switch; three crosses, clear all and the arrow.
        assert_eq!(found.len(), 18, "{found:?}");
        let tall = quick::height(screen_size, &all);
        assert_eq!(quick::hit(&nodes, 1, tall - 10), Some(Tap::Close));
        assert_eq!(quick::hit(&nodes, 1, tall), None);
        assert_eq!(quick::hit(&nodes, 1, 1), Some(Tap::Inside));
    }
}

#[test]
fn without_a_light_there_is_no_row_and_the_panel_is_shorter() {
    let mut fonts = fonts();
    let with = panel();
    let without = Panel {
        light: None,
        ..with.clone()
    };
    let screen_size = ScreenSize::PW4;
    let row = quick::height(screen_size, &with) - quick::height(screen_size, &without);
    assert_eq!(row, screen_size.s(ui::size::height::TOUCH));
    let nodes = quick::panel(screen_size, &mut fonts, &without);
    assert!(!nodes.iter().any(|n| matches!(
        n.act,
        Some(Act::Quick(
            Tap::Light(_) | Tap::LightStep(_) | Tap::LightSwitch
        ))
    )));
}
