//! Every page at several screen sizes, with ordinary and very long texts in all
//! three scripts: nothing leaves the screen, nothing is cut, controls are large
//! enough and apart, and every row can be scrolled to.

mod common;

use common::{PAGES, Sample, fonts, show};
use ui::canvas::Canvas;
use ui::text::Fonts;
use ui::ui::{Reply, Ui};
use ui::widgets::{Act, Kind, Look, Node, height_of, row_text};

const LOOKS: [Look; 6] = [
    Look::PW4,
    Look::new(1236, 1648, 300),
    Look::new(1264, 1680, 300),
    Look::new(1860, 2480, 300),
    Look::new(600, 800, 167),
    Look::new(758, 1024, 212),
];

/// Full-screen areas behind a dialog or menu.
fn backdrop(node: &Node, look: Look) -> bool {
    node.area.w == look.width && node.area.h == look.height
}

fn check(look: Look, name: &str, ui: &Ui, fonts: &mut Fonts) {
    let at = format!("{name} at {}×{}", look.width, look.height);
    for node in ui.nodes() {
        let a = node.area;
        assert!(
            a.x >= 0 && a.y >= 0 && a.right() <= look.width && a.bottom() <= look.height,
            "{at}: off the screen: {node:?}"
        );
        if node.act.is_some() && !backdrop(node, look) {
            let least = look.s(100);
            // A button in a row is narrow, and as tall as its row.
            let narrow = matches!(node.kind, Kind::RowButton { .. });
            let wide = if narrow { look.s(90) } else { least };
            assert!(
                a.w >= wide && a.h >= least,
                "{at}: too small to touch: {node:?}"
            );
        }
        match &node.kind {
            Kind::Text {
                text,
                px,
                bold,
                lines,
                ..
            } => {
                let mut style = look.text(*px);
                if *bold {
                    style = style.bold();
                }
                let shaped = fonts.wrap(text, style, a.w as f32, *lines);
                assert!(
                    !shaped.is_empty() || text.is_empty(),
                    "{at}: no room: {node:?}"
                );
                let high = height_of(&shaped, 1.35 * style.px);
                assert!(high <= a.h as f32 + 2.0, "{at}: cut, {high} high: {node:?}");
                for line in shaped {
                    assert!(line.width <= a.w as f32 + 1.0, "{at}: too wide: {node:?}");
                }
            }
            Kind::Row(row) => {
                let text = row_text(look, fonts, row, a.w);
                let high = text.title_height + text.sub_height;
                assert!(high <= a.h as f32, "{at}: row cut: {node:?}");
                for line in text.title.iter().chain(&text.sub) {
                    assert!(
                        line.width <= (a.w - text.text_x) as f32 + 1.0,
                        "{at}: row too wide: {node:?}"
                    );
                }
            }
            _ => {}
        }
    }
    // Triangles with nothing more in their direction take room all the same.
    let targets: Vec<&Node> = ui
        .nodes()
        .iter()
        .filter(|n| n.act.is_some() || matches!(n.kind, Kind::Arrow { .. }))
        .filter(|n| !backdrop(n, look))
        .collect();
    for (i, a) in targets.iter().enumerate() {
        for b in &targets[i + 1..] {
            assert!(
                a.area.intersect(b.area).is_empty(),
                "{at}: {a:?} and {b:?} overlap"
            );
        }
    }
}

/// Whether the page's triangle in one direction can be tapped, if it is there.
fn arrow(ui: &Ui, down: bool) -> Option<bool> {
    ui.nodes().iter().find_map(|n| match n.kind {
        Kind::Arrow { up, on } if up != down => Some(on),
        _ => None,
    })
}

#[test]
fn every_page_fits_every_screen() {
    let mut fonts = fonts();
    for look in LOOKS {
        for data in [Sample::new(), Sample::long()] {
            for (name, page) in PAGES {
                let (mut ui, mut canvas): (Ui, Canvas) = show(look, page, &data, &mut fonts);
                check(look, name, &ui, &mut fonts);
                // Down to the end, one swipe at a time.
                let from = look.height / 2;
                let mut swipes = 0;
                while ui.page() == Some(page) && ui.swipe(from, -look.s(300)) == Reply::Redraw {
                    ui.render(&mut canvas, &mut fonts, &data);
                    check(look, name, &ui, &mut fonts);
                    swipes += 1;
                    assert!(swipes < 100, "{name} never ends");
                }
                if ui.page() == Some(page) && arrow(&ui, true).is_some() {
                    assert_eq!(arrow(&ui, true), Some(false), "{name}: not at the end");
                    assert_eq!(arrow(&ui, false), Some(true), "{name}: no way back");
                }
            }
        }
    }
}

#[test]
fn the_back_arrow_stays_put() {
    let mut fonts = fonts();
    for (name, page) in PAGES {
        if page.is_overlay() {
            continue;
        }
        let (ui, _) = show(Look::PW4, page, &Sample::new(), &mut fonts);
        let back = ui.nodes().iter().find(|n| n.act == Some(Act::Back));
        assert!(back.is_some(), "{name} has no way back");
    }
}

#[test]
fn a_search_has_the_arrow_and_the_field_on_one_line() {
    use ui::data::Purpose;
    use ui::screens::Page;
    let mut fonts = fonts();
    let data = Sample::new();
    for look in LOOKS {
        let [library, book] = [Purpose::Search, Purpose::BookSearch].map(|purpose| {
            let (ui, _) = show(look, Page::TextEntry(purpose), &data, &mut fonts);
            let area = |wanted: fn(&Node) -> bool| {
                let node = ui.nodes().iter().find(|n| wanted(n));
                node.unwrap().area
            };
            let back = area(|n| n.act == Some(Act::Back));
            let field = area(|n| matches!(n.kind, Kind::Panel { .. }));
            let middles = [back, field].map(|a| a.y + a.h / 2);
            assert!(
                (middles[0] - middles[1]).abs() <= 1,
                "{purpose:?} at {}: {back:?} {field:?}",
                look.width
            );
            (back, field)
        });
        // In a book as in the library.
        assert_eq!(library, book, "at {}", look.width);
    }
}
