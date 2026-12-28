//! The words and bar of the start, opening and closing screens.

mod common;

use std::path::Path;

use common::{fonts, load, save, sixteen};
use ui::canvas::{Canvas, WHITE};
use ui::draw::{Refresh, Retained};
use ui::waiting;
use ui::widgets::ScreenSize;

#[test]
fn a_step_redraws_only_the_bottom() {
    let screen_size = ScreenSize::PW4;
    let mut fonts = fonts();
    let mut screen = Retained::default();
    let mut canvas = Canvas::new(1072, 1448);
    let area = waiting::area(screen_size);
    let mut step = |canvas: &mut Canvas, second: &str, done| {
        let nodes = waiting::bottom(screen_size, "Reading your books", second, Some(done));
        screen.render(screen_size, canvas, &mut fonts, &(), nodes, Refresh::Fast)
    };
    step(&mut canvas, "37 of 216", 170);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/waiting.png");
    if std::env::var_os("KASHKOL_BLESS").is_some() {
        save(&path, &canvas);
    } else {
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        assert!(load(&path) == Some(now), "the waiting screen changed");
    }
    let above = (area.y * screen_size.width) as usize;
    assert!(canvas.pixels[..above].iter().all(|&p| p == WHITE));
    let damage = step(&mut canvas, "38 of 216", 176);
    assert!(damage.iter().all(|d| d.area.y >= area.y), "{damage:?}");
}
