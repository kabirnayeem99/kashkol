//! Marks on covers and the sheets of folders.

mod common;

use std::path::Path;

use common::{fonts, load, save, sixteen};
use ui::canvas::{BLACK, Canvas, MID, PALE, Rect, WHITE};
use ui::draw::{Refresh, Retained};
use ui::marks::{self, Mark};
use ui::widgets::{Kind, Look, Node};

fn picture() -> (Canvas, Vec<Rect>) {
    let look = Look::PW4;
    let mut fonts = fonts();
    let mut nodes = Vec::new();
    let mut covers = Vec::new();
    let all = [
        Mark::Read(450),
        Mark::Read(1),
        Mark::Read(1000),
        Mark::Finished,
    ];
    // Covers of every grey, so that each mark shows its white edge.
    for (row, grey) in [WHITE, PALE, MID, BLACK].into_iter().enumerate() {
        for (column, &mark) in all.iter().enumerate() {
            let cover = Rect::new(60 + 244 * column as i32, 60 + 330 * row as i32, 214, 300);
            nodes.push(Node::new(cover, Kind::Fill(grey)));
            nodes.push(Node::new(cover, Kind::Mark(mark)));
            covers.push(cover);
        }
    }
    let folder = Rect::new(60, 1380, 214, 300);
    nodes.push(Node::new(folder, Kind::Fill(WHITE)));
    nodes.push(Node::new(folder, Kind::Stack));
    let name = marks::front(look, folder);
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
    Retained::default().render(look, &mut canvas, &mut fonts, &(), nodes, Refresh::Normal);
    (canvas, covers)
}

#[test]
fn marks_look_as_before_and_stay_on_their_cover() {
    let (canvas, covers) = picture();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/marks.png");
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        save(&path, &canvas);
    } else {
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        assert!(load(&path) == Some(now), "marks changed");
    }
    for cover in covers {
        for mark in [Mark::Read(0), Mark::Read(u16::MAX), Mark::Finished] {
            let mut drawn = Canvas::new(1072, 1448);
            marks::draw(&mut drawn, Look::PW4, cover, mark);
            for (i, &p) in drawn.pixels.iter().enumerate() {
                let (x, y) = (i as i32 % 1072, i as i32 / 1072);
                assert!(p == WHITE || cover.contains(x, y), "{mark:?} at {x}, {y}");
            }
        }
    }
}
