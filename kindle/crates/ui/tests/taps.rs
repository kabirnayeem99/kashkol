//! Every control of every page is tapped, and what changes is drawn: the same
//! picture as drawing the page afresh, and nothing outside the damaged areas.

mod common;

use common::{PAGES, Sample, centre, fonts, show};
use ui::canvas::{Canvas, WHITE};
use ui::data::{Action, Data, Key, Shows, Value};
use ui::keyboard::Press;
use ui::screens::ScreenId;
use ui::text::Fonts;
use ui::ui::{Damage, Refresh, Reply, Ui};
use ui::widgets::{Act, Kind, ScreenSize};

/// Draws the changes, then checks them against a picture drawn from nothing.
fn render(ui: &mut Ui, canvas: &mut Canvas, fonts: &mut Fonts, data: &Sample) -> Vec<Damage> {
    let before = canvas.pixels.clone();
    let damage = ui.render(canvas, fonts, data).to_vec();
    let width = canvas.width();
    for (i, (old, new)) in before.iter().zip(&canvas.pixels).enumerate() {
        let (x, y) = (i as i32 % width, i as i32 / width);
        assert!(
            old == new || damage.iter().any(|d| d.area.contains(x, y)),
            "changed outside the damage at {x}, {y}"
        );
    }
    if ui.page().is_some_and(|p| !p.is_overlay()) {
        ui.forget();
        let mut fresh = Canvas::new(width as u32, canvas.height() as u32);
        ui.render(&mut fresh, fonts, data);
        assert!(
            fresh.pixels == canvas.pixels,
            "{:?} differs from a fresh picture",
            ui.page()
        );
    }
    damage
}

fn tap_every_control(screen_size: ScreenSize) {
    let mut fonts = fonts();
    let sample = Sample::new();
    for (name, page) in PAGES {
        let (first, _) = show(screen_size, page, &sample, &mut fonts);
        let acts: Vec<Act> = first.nodes().iter().filter_map(|n| n.act).collect();
        assert!(!acts.is_empty(), "{name} has nothing to tap");
        for act in acts {
            let mut data = sample.clone();
            let (mut ui, mut canvas) = show(screen_size, page, &data, &mut fonts);
            let (x, y) = centre(&ui, act);
            let reply = ui.tap(x, y, &mut data);
            let what = format!("{name}: {act:?} gave {reply:?}");
            match act {
                Act::Back => assert!(matches!(reply, Reply::Closed(_) | Reply::Redraw), "{what}"),
                Act::Open(to) => assert_eq!(ui.page(), Some(to), "{what}"),
                Act::Toggle(key) => {
                    assert_eq!(reply, Reply::Changed(key), "{what}");
                    assert_ne!(data.get(key).on(), sample.get(key).on(), "{what}");
                }
                Act::Choose(key, i) => {
                    assert_eq!(data.get(key).int(), i as i64, "{what}");
                }
                Act::Step(key, by) => {
                    assert_eq!(data.get(key).int(), sample.get(key).int() + by, "{what}");
                }
                Act::Do(action) => assert_eq!(reply, Reply::Do(action), "{what}"),
                Act::Scroll { .. } => assert_eq!(reply, Reply::Redraw, "{what}"),
                Act::Key(press) => match press {
                    Press::Char(c) => assert!(data.get(Key::Entry).text().ends_with(c), "{what}"),
                    Press::Backspace => assert_eq!(data.get(Key::Entry).text(), "lanter", "{what}"),
                    Press::Clear => assert_eq!(data.get(Key::Entry).text(), "", "{what}"),
                    Press::Language => assert_eq!(data.get(Key::KeyboardLanguage).int(), 1),
                    _ => assert_eq!(reply, Reply::Redraw, "{what}"),
                },
                Act::Finish(action) => assert_eq!(reply, Reply::Do(action), "{what}"),
                Act::Set(key, on) => assert_eq!(data.get(key), Value::Bool(on), "{what}"),
                Act::Cursor => assert_eq!(reply, Reply::Redraw, "{what}"),
                Act::Reading(_) => panic!("{what}: only the reading screen has these"),
                // The light bar: where the finger is decides.
                Act::Quick(_) => assert!(matches!(reply, Reply::Changed(_)), "{what}"),
                Act::Language(to) => {
                    assert_eq!(data.get(Key::KeyboardLanguage).int(), to.number() as i64);
                }
            }
            if ui.page().is_some() {
                render(&mut ui, &mut canvas, &mut fonts, &data);
            }
        }
    }
}

#[test]
fn every_control_does_its_work() {
    tap_every_control(ScreenSize::PW4);
}

#[test]
fn every_control_does_its_work_on_a_small_screen() {
    tap_every_control(ScreenSize::new(600, 800, 167));
}

#[test]
fn only_what_changed_is_drawn_again() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    let (mut ui, mut canvas) = show(ScreenSize::PW4, ScreenId::Wifi, &data, &mut fonts);
    assert_eq!(ui.render(&mut canvas, &mut fonts, &data), []);

    data.put(Key::Clock, Value::Text("10:43"));
    let damage = render(&mut ui, &mut canvas, &mut fonts, &data);
    assert_eq!(damage.len(), 1);
    assert!(damage[0].area.bottom() <= 80, "{damage:?}");

    ui.render(&mut canvas, &mut fonts, &data);
    let (x, y) = centre(&ui, Act::Toggle(Key::WifiOffAfterUse));
    ui.tap(x, y, &mut data);
    let damage = ui.render(&mut canvas, &mut fonts, &data);
    assert_eq!(damage.len(), 1);
    // Only the switch.
    let a = damage[0].area;
    assert!(
        a.w <= 130 && a.h <= 70 && a.y < y && a.bottom() > y,
        "{damage:?}"
    );
    assert_eq!(damage[0].refresh, Refresh::Normal);

    ui.flash();
    assert_eq!(
        ui.render(&mut canvas, &mut fonts, &data)[0].refresh,
        Refresh::Full
    );
}

#[test]
fn a_pressed_button_shows_at_once_and_goes_back() {
    let mut fonts = fonts();
    let data = Sample::new();
    let (mut ui, mut canvas) = show(ScreenSize::PW4, ScreenId::Panel, &data, &mut fonts);
    let clean = canvas.pixels.clone();
    let (x, y) = centre(&ui, Act::Toggle(Key::NightMode));
    let pressed = ui.press(&mut canvas, x, y).expect("a button");
    assert_eq!(pressed.refresh, Refresh::Fast);
    assert!(canvas.pixels != clean);
    ui.render(&mut canvas, &mut fonts, &data);
    assert!(canvas.pixels == clean);
}

#[test]
fn the_panel_leads_on_and_closes() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    let mut ui = Ui::new(ScreenSize::PW4);
    let mut canvas = Canvas::new(1072, 1448);
    // Over the app's own screen: what is below the panel stays.
    canvas.pixels.fill(0x55);
    ui.open(ScreenId::Panel);
    ui.render(&mut canvas, &mut fonts, &data);
    assert_eq!(*canvas.pixels.last().expect("pixels"), 0x55);
    assert_eq!(ui.tap(20, 300, &mut data), Reply::Nothing, "bare panel");
    let (x, y) = centre(&ui, Act::Open(ScreenId::Settings));
    ui.tap(x, y, &mut data);
    ui.render(&mut canvas, &mut fonts, &data);
    assert_eq!(ui.page(), Some(ScreenId::Settings));
    assert!(canvas.pixels[canvas.pixels.len() - 1] == WHITE);
    assert!(matches!(ui.back(), Reply::Closed(_)));

    ui.open(ScreenId::Panel);
    ui.render(&mut canvas, &mut fonts, &data);
    assert!(matches!(ui.swipe(600, -300), Reply::Closed(_)));
}

#[test]
fn a_dialog_over_a_page_gives_the_page_back() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    let (mut ui, mut canvas) = show(ScreenSize::PW4, ScreenId::Settings, &data, &mut fonts);
    let page = canvas.pixels.clone();
    ui.open(ScreenId::Exit);
    ui.render(&mut canvas, &mut fonts, &data);
    let (x, y) = centre(&ui, Act::Do(Action::Restart));
    assert_eq!(ui.tap(x, y, &mut data), Reply::Do(Action::Restart));
    assert_eq!(ui.tap(x, 100, &mut data), Reply::Redraw);
    ui.render(&mut canvas, &mut fonts, &data);
    assert!(canvas.pixels == page);
}

#[test]
fn typing_in_three_scripts() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    data.put(Key::Entry, Value::Text(""));
    let search = ScreenId::TextEntry(ui::data::Purpose::Search);
    let (mut ui, mut canvas) = show(ScreenSize::PW4, search, &data, &mut fonts);
    let mut press = |ui: &mut Ui, data: &mut Sample, press| {
        let (x, y) = centre(ui, Act::Key(press));
        ui.tap(x, y, data);
        ui.render(&mut canvas, &mut fonts, data);
    };
    for key in [Press::Shift, Press::Char('A'), Press::Char('b')] {
        press(&mut ui, &mut data, key);
    }
    press(&mut ui, &mut data, Press::Language);
    for key in [Press::Char('ন'), Press::Char('দ'), Press::Char('ী')] {
        press(&mut ui, &mut data, key);
    }
    press(&mut ui, &mut data, Press::Language);
    press(&mut ui, &mut data, Press::Char('و'));
    assert_eq!(data.get(Key::Entry).text(), "Abনদীو");
}

/// The damage holds every change, is as small as can be, and tells truly
/// whether only black and white are involved.
fn check_damage(before: &Canvas, after: &Canvas, damage: &[Damage]) {
    let width = after.width() as usize;
    let at = |c: &Canvas, x: i32, y: i32| c.pixels[y as usize * width + x as usize];
    for d in damage {
        let a = d.area;
        let changed = |x, y| at(before, x, y) != at(after, x, y);
        assert!((a.x..a.right()).any(|x| changed(x, a.y)), "top of {a:?}");
        assert!(
            (a.x..a.right()).any(|x| changed(x, a.bottom() - 1)),
            "bottom of {a:?}"
        );
        assert!((a.y..a.bottom()).any(|y| changed(a.x, y)), "left of {a:?}");
        assert!(
            (a.y..a.bottom()).any(|y| changed(a.right() - 1, y)),
            "right of {a:?}"
        );
        let plain = (a.y..a.bottom()).all(|y| {
            (a.x..a.right()).all(|x| {
                [before, after]
                    .iter()
                    .all(|c| matches!(at(c, x, y), 0 | 255))
            })
        });
        assert_eq!(d.black_and_white, plain, "{a:?}");
    }
}

fn copy_of(canvas: &Canvas) -> Canvas {
    let mut copy = Canvas::new(canvas.width() as u32, canvas.height() as u32);
    copy.pixels.copy_from_slice(&canvas.pixels);
    copy
}

#[test]
fn damage_is_exact_after_every_control() {
    let mut fonts = fonts();
    let sample = Sample::new();
    let screen_size = ScreenSize::PW4;
    for (name, page) in PAGES {
        let (first, _) = show(screen_size, page, &sample, &mut fonts);
        let acts: Vec<Act> = first.nodes().iter().filter_map(|n| n.act).collect();
        for act in acts.into_iter().filter(|&a| a != Act::Back) {
            let mut data = sample.clone();
            let (mut ui, mut canvas) = show(screen_size, page, &data, &mut fonts);
            let (x, y) = centre(&ui, act);
            ui.tap(x, y, &mut data);
            let before = copy_of(&canvas);
            let damage = ui.render(&mut canvas, &mut fonts, &data).to_vec();
            check_damage(&before, &canvas, &damage);
            // This switch adds a line, and the rows under it move.
            let moves = act == Act::Toggle(Key::BookFonts);
            if !moves && matches!(act, Act::Toggle(_) | Act::Choose(..) | Act::Step(..)) {
                let changed: i32 = damage.iter().map(|d| d.area.w * d.area.h).sum();
                assert!(
                    changed < 1072 * 1448 / 4,
                    "{name}: {act:?} redrew {damage:?}"
                );
            }
        }
    }
}

#[test]
fn menus_and_dialogs_give_their_area_back() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    // Over the app's own screen, here plain grey.
    let app = |canvas: &mut Canvas| canvas.pixels.fill(0x55);
    for page in [
        ScreenId::Menu,
        ScreenId::Exit,
        ScreenId::Panel,
        ScreenId::Rebuild,
    ] {
        let mut ui = Ui::new(ScreenSize::PW4);
        let mut canvas = Canvas::new(1072, 1448);
        app(&mut canvas);
        ui.open(page);
        let before = copy_of(&canvas);
        let damage = ui.render(&mut canvas, &mut fonts, &data).to_vec();
        check_damage(&before, &canvas, &damage);
        let Reply::Closed(area) = ui.back() else {
            panic!("{page:?} is still open");
        };
        for (i, &p) in canvas.pixels.iter().enumerate() {
            let (x, y) = (i as i32 % 1072, i as i32 / 1072);
            assert!(p == 0x55 || area.contains(x, y), "{page:?}: {x}, {y}");
        }
        assert!(damage.iter().all(|d| area.union(d.area) == area));
    }
    // A menu that leads to a dialog.
    let mut ui = Ui::new(ScreenSize::PW4);
    let mut canvas = Canvas::new(1072, 1448);
    ui.open(ScreenId::Menu);
    ui.render(&mut canvas, &mut fonts, &data);
    let (x, y) = centre(&ui, Act::Open(ScreenId::Exit));
    assert!(matches!(ui.tap(x, y, &mut data), Reply::Replaced(area) if area.contains(x, y)));

    // Over one of our pages, closing puts the page back by itself.
    for page in [
        ScreenId::Menu,
        ScreenId::Exit,
        ScreenId::Panel,
        ScreenId::Rebuild,
    ] {
        let (mut ui, mut canvas) = show(ScreenSize::PW4, ScreenId::Wifi, &data, &mut fonts);
        let clean = copy_of(&canvas);
        ui.open(page);
        render(&mut ui, &mut canvas, &mut fonts, &data);
        assert_eq!(ui.back(), Reply::Redraw);
        let damage = render(&mut ui, &mut canvas, &mut fonts, &data);
        assert!(canvas.pixels == clean.pixels, "{page:?}");
        assert!(!damage.is_empty());
    }
}

#[test]
fn a_long_page_moves_by_whole_screens_and_back() {
    let mut fonts = fonts();
    let data = Sample::new();
    let screen_size = ScreenSize::new(600, 640, 167);
    let (mut ui, mut canvas) = show(screen_size, ScreenId::Gestures, &data, &mut fonts);
    let first = copy_of(&canvas);
    assert_eq!(ui.swipe(400, 100), Reply::Nothing);
    assert_eq!(ui.swipe(400, -100), Reply::Redraw);
    let damage = render(&mut ui, &mut canvas, &mut fonts, &data);
    check_damage(&first, &canvas, &damage);
    assert_eq!(ui.swipe(400, 900), Reply::Redraw);
    render(&mut ui, &mut canvas, &mut fonts, &data);
    assert!(canvas.pixels == first.pixels);
}

/// A search field, empty, with the keyboard.
struct Typing {
    ui: Ui,
    canvas: Canvas,
    data: Sample,
    fonts: Fonts,
}

impl Typing {
    fn new(purpose: ui::data::Purpose, entry: &str) -> Self {
        let mut fonts = fonts();
        let mut data = Sample::new();
        data.put(Key::Entry, Value::Text(entry));
        let page = ScreenId::TextEntry(purpose);
        let (ui, canvas) = show(ScreenSize::PW4, page, &data, &mut fonts);
        Typing {
            ui,
            canvas,
            data,
            fonts,
        }
    }

    fn at(&self, press: Press) -> (i32, i32) {
        centre(&self.ui, Act::Key(press))
    }

    fn draw(&mut self) -> Vec<Damage> {
        render(&mut self.ui, &mut self.canvas, &mut self.fonts, &self.data)
    }

    fn press(&mut self, press: Press) {
        let (x, y) = self.at(press);
        self.ui.tap(x, y, &mut self.data);
        self.draw();
    }

    fn text(&self) -> &str {
        self.data.get(Key::Entry).text()
    }
}

use ui::data::Purpose;

#[test]
fn every_tap_counts_before_the_screen_is_drawn() {
    let mut t = Typing::new(Purpose::Search, "");
    let shift = t.at(Press::Shift);
    t.ui.tap(shift.0, shift.1, &mut t.data);
    t.draw();
    let (a, b) = (t.at(Press::Char('A')), t.at(Press::Char('B')));
    // Three taps while the panel is busy: nothing is lost, and shift was for one.
    for (x, y) in [a, b, b] {
        t.ui.tap(x, y, &mut t.data);
    }
    assert_eq!(t.text(), "Abb");
}

#[test]
fn a_key_press_repaints_only_key_and_field_in_black_and_white() {
    let mut t = Typing::new(Purpose::Password, "ab");
    for press in [Press::Char('q'), Press::Backspace] {
        let (x, y) = t.at(press);
        let pressed = t.ui.press(&mut t.canvas, x, y).expect("a key");
        assert!(pressed.black_and_white && pressed.refresh == Refresh::Fast);
        t.ui.tap(x, y, &mut t.data);
        let damage = t.ui.render(&mut t.canvas, &mut t.fonts, &t.data).to_vec();
        for d in &damage {
            assert!(d.black_and_white, "{press:?}: {damage:?}");
            assert_eq!(d.refresh, Refresh::Fast);
            assert!(d.area.h <= 110, "{press:?}: {damage:?}");
        }
        assert_eq!(damage.len(), 2, "{damage:?}");
    }
}

#[test]
fn gaps_go_to_the_nearest_key_and_sliding_off_types_nothing() {
    let mut t = Typing::new(Purpose::Search, "");
    let (q, w) = (t.at(Press::Char('q')), t.at(Press::Char('w')));
    // Just right of q, in the gap; and left of the row's end.
    t.ui.tap(q.0 + 52, q.1, &mut t.data);
    assert_eq!(t.text(), "q");
    t.draw();
    t.ui.tap(2, q.1, &mut t.data);
    assert_eq!(t.text(), "qq");
    assert_eq!(t.ui.touch(q, w, &mut t.data), Reply::Nothing);
    assert_eq!(t.text(), "qq");
    t.ui.touch(w, (w.0 + 30, w.1 + 30), &mut t.data);
    assert_eq!(t.text(), "qqw");
}

#[test]
fn shift_twice_stays_on() {
    let mut t = Typing::new(Purpose::Search, "");
    t.press(Press::Shift);
    t.press(Press::Shift);
    t.press(Press::Char('A'));
    t.press(Press::Char('B'));
    t.press(Press::Shift);
    t.press(Press::Char('c'));
    assert_eq!(t.text(), "ABc");
    // Bangla goes back after one letter too.
    t.press(Press::Language);
    t.press(Press::Shift);
    t.press(Press::Char('অ'));
    t.press(Press::Char('ক'));
    assert_eq!(t.text(), "ABcঅক");
}

#[test]
fn held_delete_takes_words_and_tapped_delete_one_sign() {
    let mut t = Typing::new(Purpose::Search, "নদী আর বাড়ি");
    t.press(Press::Backspace);
    assert_eq!(t.text(), "নদী আর বাড়");
    t.press(Press::Backspace);
    assert_eq!(t.text(), "নদী আর বা", "the nukta stays with its letter");
    let (x, y) = t.at(Press::Backspace);
    t.ui.long_press(x, y, &mut t.data);
    assert_eq!(t.text(), "নদী আর ");
    t.draw();
    t.ui.long_press(x, y, &mut t.data);
    assert_eq!(t.text(), "নদী ");
}

#[test]
fn the_language_key_goes_through_those_switched_on_and_is_remembered() {
    let mut t = Typing::new(Purpose::Search, "");
    t.data.put(Key::KeyboardLanguageOn(1), Value::Bool(false));
    t.press(Press::Language);
    assert_eq!(t.data.get(Key::KeyboardLanguage).int(), 2);
    // The next field starts there, but a password starts in English.
    for (purpose, first) in [(Purpose::Search, 'ا'), (Purpose::Password, 'q')] {
        let page = ScreenId::TextEntry(purpose);
        let (ui, _) = show(ScreenSize::PW4, page, &t.data, &mut t.fonts);
        centre(&ui, Act::Key(Press::Char(first)));
    }
    // With one left the key is gone.
    let mut one = t.data.clone();
    one.put(Key::KeyboardLanguageOn(2), Value::Bool(false));
    let (ui, _) = show(
        ScreenSize::PW4,
        ScreenId::TextEntry(Purpose::Search),
        &one,
        &mut t.fonts,
    );
    let language = Some(Act::Key(Press::Language));
    assert!(ui.nodes().iter().all(|n| n.act != language));
    // A long press lists them.
    let (x, y) = t.at(Press::Language);
    assert_eq!(t.ui.long_press(x, y, &mut t.data), Reply::Redraw);
    t.draw();
    assert_eq!(t.ui.page(), Some(ScreenId::Languages));
    let (x, y) = centre(
        &t.ui,
        Act::Language(ui::keyboard::KeyboardLanguage::English),
    );
    t.ui.tap(x, y, &mut t.data);
    t.draw();
    assert_eq!(t.data.get(Key::KeyboardLanguage).int(), 0);
    t.press(Press::Char('a'));
    assert_eq!(t.text(), "a");
}

#[test]
fn a_tap_in_the_text_moves_the_cursor() {
    for (text, typed, wanted) in [("abcd", 'x', "xabcd"), ("دریا", 'و', "ودریا")] {
        let mut t = Typing::new(Purpose::Search, text);
        if typed == 'و' {
            t.press(Press::Language);
            t.press(Press::Language);
        }
        let field = t.ui.nodes().iter().find(|n| n.act == Some(Act::Cursor));
        let a = field.expect("a field").area;
        // Before the first letter: at the left in English, at the right in Urdu.
        let x = if typed == 'x' { a.x + 1 } else { a.right() - 1 };
        t.ui.tap(x, a.y + a.h / 2, &mut t.data);
        t.draw();
        t.press(Press::Char(typed));
        assert_eq!(t.text(), wanted);
    }
}

#[test]
fn hide_clear_and_show() {
    let mut t = Typing::new(Purpose::Password, "secret");
    t.press(Press::Reveal);
    t.press(Press::Hide);
    assert!(
        t.ui.nodes()
            .iter()
            .all(|n| n.act != Some(Act::Key(Press::Hide)))
    );
    let (x, y) = centre(&t.ui, Act::Cursor);
    t.ui.tap(x, y, &mut t.data);
    t.draw();
    t.press(Press::Clear);
    assert_eq!(t.text(), "");
}

#[test]
fn the_library_while_it_reads() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    let (mut ui, mut canvas) = show(ScreenSize::PW4, ScreenId::Library, &data, &mut fonts);
    data.put(Key::Scanning, Value::Int(1));
    data.put(Key::ScanDone, Value::Int(37));
    data.put(Key::ScanTotal, Value::Int(216));
    render(&mut ui, &mut canvas, &mut fonts, &data);
    let acts: Vec<Act> = ui.nodes().iter().filter_map(|n| n.act).collect();
    assert!(acts.contains(&Act::Do(Action::CancelScan)));
    assert!(
        !acts.contains(&Act::Open(ScreenId::Rebuild)),
        "one at a time"
    );
    assert!(!acts.contains(&Act::Do(Action::UpdateLibrary)));
}

#[test]
fn the_warmth_row_is_only_there_with_a_warm_light() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    let warm = Act::Step(Key::Warmth, 1);
    let (ui, _) = show(ScreenSize::PW4, ScreenId::Panel, &data, &mut fonts);
    assert!(ui.nodes().iter().all(|n| n.act != Some(warm)));
    data.put(Key::Warmth, Value::Int(24));
    data.put(Key::WarmthMax, Value::Int(24));
    for screen_size in [ScreenSize::PW4, ScreenSize::new(600, 800, 167)] {
        let (mut ui, mut canvas) = show(screen_size, ScreenId::Panel, &data, &mut fonts);
        let (x, y) = centre(&ui, warm);
        assert_eq!(ui.tap(x, y, &mut data), Reply::Nothing, "at the top step");
        let (x, y) = centre(&ui, Act::Step(Key::Warmth, -1));
        assert_eq!(ui.tap(x, y, &mut data), Reply::Changed(Key::Warmth));
        render(&mut ui, &mut canvas, &mut fonts, &data);
        data.put(Key::Warmth, Value::Int(24));
    }
}

/// The sample, with parts the app has no use for yet.
struct Fewer(Sample);

impl Data for Fewer {
    fn get(&self, key: Key) -> Value<'_> {
        self.0.get(key)
    }

    fn set(&mut self, key: Key, value: Value<'_>) {
        self.0.set(key, value);
    }

    fn shows(&self, what: Shows) -> bool {
        !matches!(
            what,
            Shows::Group(ScreenId::Ssh | ScreenId::Usb | ScreenId::Gestures)
                | Shows::Setting(Key::RefreshEvery)
        )
    }
}

#[test]
fn what_the_app_leaves_out_leaves_no_gap() {
    let mut fonts = fonts();
    let data = Fewer(Sample::new());
    let gone = [
        Act::Open(ScreenId::Ssh),
        Act::Open(ScreenId::Usb),
        Act::Open(ScreenId::Gestures),
        Act::Toggle(Key::Ssh),
        Act::Choose(Key::RefreshEvery, 0),
    ];
    for page in [ScreenId::Settings, ScreenId::Panel, ScreenId::Display] {
        let (ui, _) = show(ScreenSize::PW4, page, &data, &mut fonts);
        assert!(
            ui.nodes()
                .iter()
                .all(|n| !gone.iter().any(|&g| n.act == Some(g)))
        );
    }
    // The row after a left-out one moves up into its place.
    let (all, _) = show(ScreenSize::PW4, ScreenId::Settings, &data.0, &mut fonts);
    let (few, _) = show(ScreenSize::PW4, ScreenId::Settings, &data, &mut fonts);
    let was = centre(&all, Act::Open(ScreenId::Ssh));
    assert_eq!(centre(&few, Act::Open(ScreenId::Library)), was);
}

#[test]
fn an_unknown_battery_is_not_shown() {
    let mut fonts = fonts();
    let mut data = Sample::new();
    data.put(Key::Battery, Value::None);
    for page in [ScreenId::Settings, ScreenId::Panel, ScreenId::About] {
        let (ui, _) = show(ScreenSize::PW4, page, &data, &mut fonts);
        for node in ui.nodes() {
            match &node.kind {
                Kind::Status(bar) => assert!(bar.battery.is_empty(), "{page:?}"),
                Kind::Row(row) => assert_ne!(row.title, "Battery"),
                _ => {}
            }
        }
    }
}
