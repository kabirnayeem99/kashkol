//! The scroll bar's triangles on real pages: first, middle and last screenful,
//! one row too many, long lists, and a list that got shorter.

mod common;

use common::{Sample, fonts, show};
use ui::canvas::Canvas;
use ui::data::{Key, Purpose, Value};
use ui::screens::Page;
use ui::text::Fonts;
use ui::ui::{Damage, Reply, Ui};
use ui::widgets::{Kind, Look, Node};

/// The triangle, and whether there is more in its direction.
fn arrow(ui: &Ui, up: bool) -> Option<(Node, bool)> {
    ui.nodes().iter().find_map(|n| match n.kind {
        Kind::Arrow {
            up: u,
            on,
            strip: false,
        } if u == up => Some((n.clone(), on)),
        _ => None,
    })
}

fn titles(ui: &Ui) -> Vec<String> {
    ui.nodes()
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Row(row) => Some(row.title.clone()),
            _ => None,
        })
        .collect()
}

fn tap(ui: &mut Ui, up: bool, data: &mut Sample) -> Reply {
    let (node, _) = arrow(ui, up).expect("a scroll bar");
    let a = node.area;
    ui.tap(a.x + a.w / 2, a.y + a.h / 2, data)
}

fn networks(count: usize) -> Sample {
    let mut data = Sample::new();
    data.put(Key::NetworkCount, Value::Int(count as i64));
    for i in 0..count {
        data.put(Key::NetworkName(i), Value::Text(&format!("Network {i}")));
    }
    data
}

fn draw(ui: &mut Ui, canvas: &mut Canvas, fonts: &mut Fonts, data: &Sample) -> Vec<Damage> {
    ui.render(canvas, fonts, data).to_vec()
}

fn on(ui: &Ui) -> (bool, bool) {
    let get = |up| arrow(ui, up).expect("a scroll bar").1;
    (get(true), get(false))
}

#[test]
fn first_middle_and_last() {
    let mut fonts = fonts();
    let mut data = networks(25);
    let (mut ui, mut canvas) = show(Look::PW4, Page::Wifi, &data, &mut fonts);
    assert_eq!(on(&ui), (false, true));
    // Nothing happens above the start.
    assert_eq!(tap(&mut ui, true, &mut data), Reply::Nothing);
    let first = titles(&ui);
    assert_eq!(tap(&mut ui, false, &mut data), Reply::Redraw);
    let damage = draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert_eq!(
        damage.len(),
        1,
        "list, bar and triangles at once: {damage:?}"
    );
    assert!(damage[0].area.right() > 1072 - 100);
    assert_eq!(on(&ui), (true, true));
    // The last row stays, as the first.
    assert_eq!(titles(&ui).first(), first.last());
    tap(&mut ui, false, &mut data);
    draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert_eq!(on(&ui), (true, false));
    assert_eq!(
        titles(&ui).last().map(String::as_str),
        Some("Turn Wi-Fi off after use")
    );
    assert_eq!(tap(&mut ui, false, &mut data), Reply::Nothing);
}

#[test]
fn one_row_too_many_and_one_that_fits() {
    let mut fonts = fonts();
    let fits = (0..40)
        .take_while(|&n| {
            let (ui, _) = show(Look::PW4, Page::Wifi, &networks(n), &mut fonts);
            arrow(&ui, true).is_none()
        })
        .last()
        .expect("some fit");
    let mut data = networks(fits + 1);
    let (mut ui, mut canvas) = show(Look::PW4, Page::Wifi, &data, &mut fonts);
    assert_eq!(on(&ui), (false, true));
    tap(&mut ui, false, &mut data);
    draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert_eq!(on(&ui), (true, false));
}

#[test]
fn a_very_long_list_with_rows_of_different_heights() {
    let mut fonts = fonts();
    let mut data = Sample::long();
    data.put(Key::FoundCount, Value::Int(60));
    for i in 0..60 {
        let sub = if i % 3 == 0 { "A. N. Author" } else { "" };
        data.put(Key::FoundTitle(i), Value::Text(&format!("{i}")));
        data.put(Key::FoundNote(i), Value::Text(sub));
    }
    let search = Page::TextEntry(Purpose::Search);
    let (mut ui, mut canvas) = show(Look::PW4, search, &data, &mut fonts);
    let mut seen = 0;
    loop {
        let numbers: Vec<usize> = titles(&ui).iter().map(|t| t.parse().expect("i")).collect();
        assert!(numbers[0] <= seen, "rows skipped before {}", numbers[0]);
        seen = numbers[numbers.len() - 1] + 1;
        if !on(&ui).1 {
            break;
        }
        tap(&mut ui, false, &mut data);
        draw(&mut ui, &mut canvas, &mut fonts, &data);
    }
    assert_eq!(seen, 60);

    // The list gets shorter meanwhile.
    data.put(Key::FoundCount, Value::Int(12));
    draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert_eq!(titles(&ui).last().map(String::as_str), Some("11"));
    assert!(!on(&ui).1);
    data.put(Key::FoundCount, Value::Int(2));
    draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert!(arrow(&ui, true).is_none());
    assert_eq!(titles(&ui), ["0", "1"]);
}

#[test]
fn many_notices_scroll_inside_the_panel() {
    let mut fonts = fonts();
    let mut data = Sample::long();
    let (mut ui, mut canvas) = show(Look::PW4, Page::Panel, &data, &mut fonts);
    assert_eq!(on(&ui), (false, true));
    assert_eq!(tap(&mut ui, false, &mut data), Reply::Redraw);
    let damage = draw(&mut ui, &mut canvas, &mut fonts, &data);
    assert!(damage.iter().all(|d| d.area.y > 600), "{damage:?}");
    assert_eq!(on(&ui), (true, true));
}
