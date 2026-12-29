use super::*;
use crate::data::{Data, Key, Value};
use crate::draw::{Refresh, Retained};
use crate::icons::{self, Icon};
use crate::size::{height, line};
use crate::text::Fonts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tap(usize);

struct NoData;

impl Data for NoData {
    fn get(&self, _: Key) -> Value<'_> {
        Value::None
    }
    fn set(&mut self, _: Key, _: Value<'_>) {}
}

fn page() -> Build<Tap> {
    Build::page(ScreenSize::PW4)
}

fn fonts() -> Fonts {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
    Fonts::open(&folder).expect("the fonts")
}

/// The areas of the nodes but the white page.
fn areas(b: &Build<Tap>) -> Vec<Rect> {
    b.nodes[1..].iter().map(|n| n.area).collect()
}

fn inside_the_screen(b: &Build<Tap>) {
    for node in &b.nodes {
        let a = node.area;
        let screen = b.screen;
        assert!(a.x >= 0 && a.y >= 0, "{node:?}");
        assert!(
            a.right() <= screen.width && a.bottom() <= screen.height,
            "{node:?}"
        );
    }
}

#[test]
fn a_title_bar_has_its_button_at_the_side_and_a_finger_fits() {
    let mut b = page();
    b.title_bar("Contents", Lead::Back(Tap(0)));
    assert_eq!(
        areas(&b),
        [Rect::new(18, 3, 106, 106), Rect::new(115, 0, 933, 112)]
    );
    assert_eq!(b.taps, [(Rect::new(0, 0, 132, 112), Tap(0))]);
    let mut b = page();
    b.title_bar("Contents", Lead::Close(Tap(1)));
    assert_eq!(
        areas(&b),
        [Rect::new(948, 3, 106, 106), Rect::new(60, 0, 888, 112)]
    );
    assert!(b.taps[0].0.contains(1000, 56));
    let mut b = page();
    b.title_bar("Contents", Lead::None);
    assert_eq!((b.nodes.len(), b.taps.len()), (2, 0));
}

#[test]
fn tabs_share_the_width_and_mark_the_chosen_one() {
    let mut b = page();
    let names = ["One", "Two", "Three", "Four"].map(|n| (n, Some(Icon(&icons::CLOCK))));
    b.tabs(&names, 1, 112, Tap);
    assert_eq!(b.nodes[1].icon, Some(Icon(&icons::CLOCK)));
    let taps: Vec<Rect> = b.taps.iter().map(|t| t.0).collect();
    assert_eq!(taps[0], Rect::new(16, 112, 260, height::ROW + line::RULE));
    assert_eq!(taps[3].x, 16 + 3 * 260);
    // The second one's mark, as wide as the tab, and the line under all.
    assert!(areas(&b).contains(&Rect::new(276, 212, 260, line::MARK)));
    assert_eq!(areas(&b).last(), Some(&Rect::new(0, 222, 1072, line::RULE)));
    inside_the_screen(&b);
}

#[test]
fn a_sheet_starts_with_a_line_and_counts_from_it() {
    let mut b: Build<Tap> = Build::sheet(ScreenSize::PW4, 540);
    b.sheet_title("Page view");
    assert_eq!(b.top, 908);
    assert_eq!(b.nodes[1].area, Rect::new(0, 908, 1072, line::RULE));
    assert_eq!(b.nodes[2].area, Rect::new(60, 940, 952, height::TOUCH));
}

#[test]
fn headings_and_rows_stay_between_the_margins() {
    let mut b = page();
    b.heading("Speed", 300);
    b.list_row(Row::new("A row"), 400, Some(Tap(2)));
    b.list_row(Row::new("Another"), 510, None);
    assert_eq!(areas(&b)[1], Rect::new(60, 400, 952, height::ROW));
    assert_eq!(b.taps, [(Rect::new(60, 400, 952, height::ROW), Tap(2))]);
    inside_the_screen(&b);
}

#[test]
fn choices_take_the_tap_over_the_whole_row() {
    let mut b = page();
    b.choices(
        (368, 200),
        (112, 76),
        &[("On", 322), ("Off", 322)],
        Some(0),
        Tap,
    );
    assert_eq!(areas(&b)[0], Rect::new(368, 219, 322, 76));
    assert_eq!(b.taps[1], (Rect::new(690, 200, 322, 112), Tap(1)));
    let mut b = page();
    b.button_pair(1120, [("Keep", true, Tap(0)), ("Delete", false, Tap(1))]);
    let taps: Vec<Rect> = b.taps.iter().map(|t| t.0).collect();
    assert_eq!(
        taps,
        [
            Rect::new(60, 1120, 461, 106),
            Rect::new(551, 1120, 461, 106)
        ]
    );
}

#[test]
fn an_icon_button_is_tapped_where_its_box_is() {
    let mut b = page();
    b.icon_button(Icon(&icons::PLUS), (906, 40, 106, 100), 56, Tap(3));
    assert_eq!(b.taps, [(Rect::new(906, 40, 106, 100), Tap(3))]);
}

#[test]
fn chips_go_on_to_the_next_line() {
    let mut b = page();
    let names = [
        "Novels",
        "History",
        "Poetry",
        "Science",
        "Travel",
        "Philosophy",
    ];
    let high = b.chips(&mut fonts(), &names, Some(0), (60, 300), 500, Tap);
    assert!(high > 104 && high % 104 == 0, "{high}");
    for &(area, _) in &b.taps {
        assert!(area.x >= 60 && area.right() <= 560, "{area:?}");
        assert!(area.w >= 92 && area.h == 104);
    }
    assert!(matches!(b.nodes[1].kind, Kind::Chosen(_)));
    assert_eq!(b.chips(&mut fonts(), &[], None, (60, 0), 500, Tap), 0);
}

#[test]
fn figures_stand_side_by_side_and_the_empty_state_in_the_middle() {
    let mut b = page();
    b.figures(
        250,
        &[("1".into(), "day", None), ("2".into(), "books", None)],
    );
    assert_eq!(areas(&b)[2], Rect::new(16 + 520, 250, 520, 80));
    let mut b = page();
    b.empty(Some(Icon(&icons::BOOK)), "Nothing yet", "Read a page.", 520);
    let ys: Vec<i32> = areas(&b).iter().map(|a| a.y).collect();
    assert_eq!(ys, [520, 690, 780]);
    assert_eq!(areas(&b)[0].x, 472);
    let mut b = page();
    b.empty(None, "Nothing yet", "", 420);
    assert_eq!(areas(&b), [Rect::new(60, 420, 952, 72)]);
}

#[test]
fn a_progress_bar_is_as_long_as_what_is_done() {
    let mut b = page();
    b.progress(60, 700, 952, 500);
    assert_eq!(
        areas(&b),
        [Rect::new(60, 700, 952, 8), Rect::new(60, 700, 476, 8)]
    );
    let over = progress_nodes(Rect::new(0, 0, 100, 8), 3000);
    assert_eq!(over[1].area.w, 100);
}

#[test]
fn a_dialog_holds_its_choices_stacked_or_side_by_side() {
    let choices = [
        Choice {
            label: "Cancel",
            strong: true,
            icon: sign("Cancel"),
        },
        Choice {
            label: "Delete",
            strong: false,
            icon: None,
        },
    ];
    let screen = ScreenSize::PW4;
    let mut fonts = fonts();
    for arrange in [Arrange::Stacked, Arrange::SideBySide] {
        let d = dialog(
            screen,
            &mut fonts,
            "Delete this book?",
            "It goes for good.",
            &choices,
            arrange,
        );
        assert_eq!((d.area.w, d.area.x), (800, 136));
        assert!(d.area.y >= 0 && d.area.bottom() <= screen.height);
        for node in &d.choices {
            assert!(node.area.h >= height::TOUCH, "{node:?}");
            assert_eq!(node.area.intersect(d.area), node.area);
        }
        let [a, b] = [d.choices[0].area, d.choices[1].area];
        assert!(a.intersect(b).is_empty());
        assert_eq!(a.y == b.y, arrange == Arrange::SideBySide);
    }
}

/// The grey at a point after drawing one box on white, at 300 ppi.
fn drawn(box_: (i32, i32, i32, i32), flat: Flat) -> impl Fn(i32, i32) -> u8 {
    let mut b: Build<()> = Build::new(ScreenSize::PW4, 0);
    b.rounded(box_, 10, BLACK, flat);
    let mut canvas = crate::canvas::Canvas::new(200, 200);
    let mut retained = Retained::default();
    retained.render(
        b.screen,
        &mut canvas,
        &mut fonts(),
        &NoData,
        b.nodes,
        Refresh::Normal,
    );
    move |x, y| canvas.pixels[(y * 200 + x) as usize]
}

#[test]
fn a_bar_is_round_above_and_flat_below() {
    let at = drawn((50, 50, 80, 100), Flat::Bottom);
    assert_eq!((at(50, 50), at(129, 50)), (255, 255));
    assert_eq!((at(50, 149), at(129, 149), at(90, 50)), (0, 0, 0));
    assert_eq!(at(90, 150), 255);
    assert!((50..60).any(|x| !matches!(at(x, 53), 0 | 255)), "smoothed");
    // A very low bar is rounded as far as it is high, and nothing for none.
    let low = drawn((50, 50, 80, 6), Flat::Bottom);
    assert!(low(50, 50) > 128 && low(90, 50) == 0 && low(50, 55) < 128);
    assert_eq!(low(90, 56), 255);
    assert_eq!(drawn((50, 50, 80, 0), Flat::Bottom)(90, 50), 255);
}

#[test]
fn the_ends_of_a_split_bar_are_round_and_the_joins_straight() {
    let at = drawn((50, 50, 80, 50), Flat::Right);
    assert_eq!((at(50, 50), at(129, 50), at(129, 99)), (255, 0, 0));
    assert_eq!(at(130, 75), 255);
    let at = drawn((50, 50, 80, 50), Flat::Left);
    assert_eq!((at(50, 50), at(129, 50), at(49, 75)), (0, 255, 255));
}
