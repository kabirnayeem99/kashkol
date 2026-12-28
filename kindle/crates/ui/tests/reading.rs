//! The reading toolbar, as the app's reading screen would show it.

mod common;

use std::path::Path;

use common::{fonts, load, save, sixteen};
use ui::canvas::{Canvas, WHITE};
use ui::draw::{Refresh, Retained};
use ui::icons;
use ui::reading::{self, Tap, Toolbar};
use ui::widgets::{Node, ScreenSize, StatusBar};

fn status() -> StatusBar {
    StatusBar {
        time: "10:42".into(),
        date: None,
        wifi: icons::wifi(true, false, false, 3),
        battery: "76%".into(),
        battery_icon: icons::battery(76, false),
    }
}

fn book(position: u16) -> Toolbar {
    let starts = [
        1, 14, 23, 37, 49, 58, 67, 78, 92, 103, 118, 129, 141, 156, 172, 184, 199, 213, 226, 241,
        262, 281, 303, 326,
    ];
    Toolbar {
        chapter: "Chapter 15".into(),
        previous: true,
        next: true,
        position: Some(position),
        chapters: starts.map(|p: u32| ((p - 1) * 1000 / 344) as u16).into(),
        page: Some((172, 345)),
        percent: Some(50),
        chapter_left: Some("11m".into()),
        book_left: Some("2h 30m".into()),
        ..Toolbar::default()
    }
}

fn nodes(screen_size: ScreenSize, fonts: &mut ui::text::Fonts, about: &Toolbar) -> Vec<Node> {
    let mut nodes = reading::top(screen_size, status(), false);
    nodes.extend(reading::bottom(screen_size, fonts, about));
    nodes
}

fn draw(screen: &mut Retained, canvas: &mut Canvas, fonts: &mut ui::text::Fonts, about: &Toolbar) {
    let nodes = nodes(ScreenSize::PW4, fonts, about);
    screen.render(ScreenSize::PW4, canvas, fonts, &(), nodes, Refresh::Normal);
}

#[test]
fn the_toolbar_looks_as_before() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut fonts = fonts();
    let first = Toolbar {
        chapter: "Chapter 1".into(),
        previous: false,
        position: Some(0),
        percent: Some(1),
        ..book(0)
    };
    let long = Toolbar {
        chapter: "Chapter 21: In which Elizabeth visits Pemberley and meets its owner again".into(),
        ..book(759)
    };
    let bangla = Toolbar {
        chapter: "ষষ্ঠ অধ্যায়: নদীর ঘাটে".into(),
        ..book(166)
    };
    let urdu = Toolbar {
        chapter: "دسواں باب: دریا کے کنارے".into(),
        rtl: true,
        ..book(296)
    };
    let waiting = Toolbar {
        chapter: "Chapter 1".into(),
        chapters: book(0).chapters,
        ..Toolbar::default()
    };
    for (name, about) in [
        ("toolbar-first", first),
        ("toolbar", book(498)),
        ("toolbar-long", long),
        ("toolbar-bangla", bangla),
        ("toolbar-urdu", urdu),
        ("toolbar-waiting", waiting),
    ] {
        let mut canvas = Canvas::new(1072, 1448);
        draw(&mut Retained::default(), &mut canvas, &mut fonts, &about);
        let path = folder.join(format!("{name}.png"));
        if std::env::var_os("KASHKOL_BLESS").is_some() {
            save(&path, &canvas);
            continue;
        }
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        assert!(load(&path) == Some(now), "{name} changed");
    }
}

#[test]
fn every_control_of_the_toolbar_is_found() {
    let mut fonts = fonts();
    for screen_size in [
        ScreenSize::PW4,
        ScreenSize::new(600, 800, 167),
        ScreenSize::new(1860, 2480, 300),
    ] {
        let mut about = book(498);
        let all = nodes(screen_size, &mut fonts, &about);
        let mut found = Vec::new();
        for node in all.iter().filter(|n| n.act.is_some()) {
            let a = node.area;
            assert!(
                a.w >= screen_size.s(100) && a.h >= screen_size.s(100),
                "{node:?}"
            );
            assert!(a.right() <= screen_size.width && a.bottom() <= screen_size.height);
            found.extend(reading::hit(&all, a.x + a.w / 2, a.y + a.h / 2));
        }
        assert_eq!(found.len(), 10, "{found:?}");
        assert!(found.contains(&Tap::QuickPanel));
        assert!(found.contains(&Tap::Previous) && found.contains(&Tap::Next));
        // The bar's two ends, in both directions.
        let bar = all
            .iter()
            .rev()
            .find(|n| n.act.is_some())
            .expect("the bar")
            .area;
        let y = bar.y + bar.h / 2;
        let ends = |all: &[Node]| {
            (
                reading::hit(all, bar.x, y),
                reading::hit(all, bar.right() - 1, y),
            )
        };
        assert_eq!(ends(&all), (Some(Tap::Seek(0)), Some(Tap::Seek(1000))));
        about.rtl = true;
        let turned = nodes(screen_size, &mut fonts, &about);
        assert_eq!(ends(&turned), (Some(Tap::Seek(1000)), Some(Tap::Seek(0))));
        // With nothing known, neither the bar nor the chapters can be tapped.
        let waiting = nodes(screen_size, &mut fonts, &Toolbar::default());
        assert_eq!(reading::hit(&waiting, bar.x + 5, y), None);
    }
}

#[test]
fn a_new_place_redraws_only_the_bottom_and_matches_a_fresh_picture() {
    let mut fonts = fonts();
    let mut screen = Retained::default();
    let mut canvas = Canvas::over(vec![WHITE; 1072 * 1448], 1072, 1448);
    draw(&mut screen, &mut canvas, &mut fonts, &book(100));
    let nodes = nodes(ScreenSize::PW4, &mut fonts, &book(600));
    let damage = screen.render(
        ScreenSize::PW4,
        &mut canvas,
        &mut fonts,
        &(),
        nodes,
        Refresh::Normal,
    );
    assert!(damage.iter().all(|d| d.area.y >= 1138), "{damage:?}");
    let mut fresh = Canvas::new(1072, 1448);
    draw(&mut Retained::default(), &mut fresh, &mut fonts, &book(600));
    assert!(fresh.pixels == canvas.pixels);
}
