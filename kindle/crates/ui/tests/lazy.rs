//! Long lists and long texts: only what is near the screen is asked for and laid
//! out, and scrolling through them keeps the memory flat.

mod common;

use std::cell::RefCell;
use std::collections::BTreeSet;

use common::{Sample, fonts, show};
use ui::data::{Data, Key, List, Picture, Value};
use ui::rich::{self, Paragraph};
use ui::screens::ScreenId;
use ui::ui::Reply;
use ui::widgets::{Kind, ScreenSize};

const ROWS: usize = 5000;

/// Gives the names of 5,000 files and notes which were asked for.
struct Counted(Sample, RefCell<BTreeSet<usize>>);

impl Data for Counted {
    fn get(&self, key: Key) -> Value<'_> {
        match key {
            Key::FailedCount => Value::Int(ROWS as i64),
            Key::FailedName(i) => {
                self.1.borrow_mut().insert(i);
                // Every seventh is not ready yet.
                if i % 7 == 3 {
                    Value::None
                } else {
                    Value::Text("A file that could not be read.epub")
                }
            }
            key => self.0.get(key),
        }
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        self.0.set(key, value);
    }

    fn picture(&self, which: Picture, width: usize, height: usize) -> Option<&[u8]> {
        self.0.picture(which, width, height)
    }
}

fn resident() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("kilobytes")
}

#[test]
fn five_thousand_rows_to_the_end_and_back() {
    let mut fonts = fonts();
    let data = Counted(Sample::new(), RefCell::default());
    // A small screen, so that the test is quick.
    let screen_size = ScreenSize::new(600, 800, 167);
    let (mut ui, mut canvas) = show(screen_size, ScreenId::Unreadable, &data, &mut fonts);
    let mut early = 0;
    let (mut turns, mut last) = (0, 0);
    for way in [-300, 300] {
        loop {
            data.1.borrow_mut().clear();
            if ui.swipe(400, way) != Reply::Redraw {
                break;
            }
            ui.render(&mut canvas, &mut fonts, &data);
            let shown = ui.nodes().iter();
            let shown = shown.filter(|n| matches!(n.kind, Kind::Row(_))).count();
            let asked = data.1.borrow().len();
            assert!(asked <= 2 * shown + 1, "{asked} asked, {shown} shown");
            let (list, rows) = ui.wanted().expect("a list");
            assert_eq!(list, List::Failed);
            assert!(rows.len() <= 2 * shown + 1);
            last = last.max(rows.end);
            turns += 1;
            if turns == 50 {
                early = resident();
            }
            assert!(turns < 3 * ROWS, "no end");
        }
    }
    assert_eq!(last, ROWS);
    assert_eq!(ui.wanted().expect("a list").1.start, 0);
    let grown = resident().saturating_sub(early);
    assert!(grown < 4 * 1024, "{grown} KB more after {turns} screens");
}

#[test]
fn a_long_text_is_laid_out_only_near_the_screen() {
    let mut fonts = fonts();
    let text: Vec<Paragraph> = (0..600)
        .flat_map(|i| rich::plain(&format!("Paragraph {i}. {}", "Words go on. ".repeat(12))))
        .collect();
    let screen_size = ScreenSize::PW4;
    let mut counts = Vec::new();
    let mut top = 0;
    let mut reached = 0;
    loop {
        let (blocks, laid) = rich::window(
            screen_size,
            &mut fonts,
            &text,
            50,
            900,
            &mut counts,
            top,
            1200,
        );
        assert!(laid.len() <= 40, "{laid:?}");
        reached = reached.max(laid.end);
        let there = blocks.iter().skip(top).take(10);
        assert!(there.clone().all(|b| !b.nodes.is_empty()), "blank at {top}");
        if top + 20 >= blocks.len() {
            break;
        }
        top += 20;
    }
    assert_eq!(reached, text.len());
}
