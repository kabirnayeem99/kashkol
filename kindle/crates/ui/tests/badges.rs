//! Badges on covers and the sheets of folders.

mod common;

use std::path::Path;

use common::{fonts, load, save, sixteen};
use ui::badges::{self, CoverBadge};
use ui::canvas::{BLACK, Canvas, MID, PALE, Rect, WHITE};
use ui::draw::{Refresh, Retained};
use ui::widgets::{Kind, Node, ScreenSize};

fn picture() -> (Canvas, Vec<Rect>) {
    let screen_size = ScreenSize::PW4;
    let mut fonts = fonts();
    let mut nodes = Vec::new();
    let mut covers = Vec::new();
    let all = [
        CoverBadge::Read(450),
        CoverBadge::Read(1),
        CoverBadge::Read(1000),
        CoverBadge::Finished,
    ];
    // Covers of every grey, so that each badge shows its white edge.
    for (row, grey) in [WHITE, PALE, MID, BLACK].into_iter().enumerate() {
        for (column, &badge) in all.iter().enumerate() {
            let cover = Rect::new(60 + 244 * column as i32, 60 + 330 * row as i32, 214, 300);
            nodes.push(Node::new(cover, Kind::Fill(grey)));
            nodes.push(Node::new(cover, Kind::CoverBadge(badge)));
            covers.push(cover);
        }
    }
    let folder = Rect::new(60, 1380, 214, 300);
    nodes.push(Node::new(folder, Kind::Fill(WHITE)));
    nodes.push(Node::new(folder, Kind::Stack));
    let name = badges::front(screen_size, folder);
    let words = Kind::Text {
        text: "Poetry".into(),
        px: 36,
        bold: true,
        centred: true,
        lines: 1,
    };
    nodes.push(Node::new(name, words));
    let chip = Rect::new(320, 1480, 200, 104);
    nodes.push(Node::new(chip, Kind::Chosen("All".into())));
    let mut canvas = Canvas::new(1072, 1700);
    Retained::default().render(
        screen_size,
        &mut canvas,
        &mut fonts,
        &(),
        nodes,
        Refresh::Normal,
    );
    (canvas, covers)
}

#[test]
fn badges_look_as_before_and_stay_on_their_cover() {
    let (canvas, covers) = picture();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/badges.png");
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        save(&path, &canvas);
    } else {
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        assert!(load(&path) == Some(now), "marks changed");
    }
    for cover in covers {
        for badge in [
            CoverBadge::Read(0),
            CoverBadge::Read(u16::MAX),
            CoverBadge::Finished,
        ] {
            let mut drawn = Canvas::new(1072, 1448);
            badges::draw(&mut drawn, ScreenSize::PW4, cover, badge);
            for (i, &p) in drawn.pixels.iter().enumerate() {
                let (x, y) = (i as i32 % 1072, i as i32 / 1072);
                assert!(p == WHITE || cover.contains(x, y), "{badge:?} at {x}, {y}");
            }
        }
    }
}
