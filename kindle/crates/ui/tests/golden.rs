//! Every screen at the Paperwhite 4's size against a kept picture. Run with
//! `KASHKOL_BLESS=1` after a change that is meant to be seen, and look at them.

mod common;

use std::path::Path;

use common::{PAGES, Sample, centre, fonts, load, save, show, sixteen};
use ui::data::{Key, Purpose, Value};
use ui::keyboard::Press;
use ui::screens::ScreenId::{self, ReadingDefaults};
use ui::widgets::{Act, ScreenSize};

#[test]
fn screens_look_as_before() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let update = std::env::var_os("KASHKOL_BLESS").is_some();
    let mut fonts = fonts();
    let sample = Sample::new();
    let mut bare = sample.clone();
    bare.put(Key::NoticeCount, Value::Int(0));
    let mut busy = sample.clone();
    busy.put(Key::Busy, Value::Text("Opening the book…"));
    busy.put(Key::Message, Value::Text("Saved"));
    let mut screens: Vec<_> = PAGES.iter().map(|&(n, p)| (n, p, &sample)).collect();
    screens.push(("panel-bare", ScreenId::Panel, &bare));
    screens.push(("busy", ScreenId::Settings, &busy));
    let mut warm = sample.clone();
    warm.put(Key::Warmth, Value::Int(6));
    warm.put(Key::WarmthMax, Value::Int(24));
    screens.push(("panel-warmth", ScreenId::Panel, &warm));
    let mut updating = sample.clone();
    updating.put(Key::Scanning, Value::Int(1));
    updating.put(Key::ScanDone, Value::Int(37));
    updating.put(Key::ScanTotal, Value::Int(216));
    screens.push(("library-updating", ScreenId::Library, &updating));
    let mut empty = sample.clone();
    empty.put(Key::SubfolderCount, Value::Int(0));
    screens.push(("folder-empty", ScreenId::FolderPicker, &empty));
    let mut missing = empty.clone();
    missing.put(Key::FolderMissing, Value::Bool(true));
    screens.push(("folder-missing", ScreenId::FolderPicker, &missing));
    let search = ScreenId::TextEntry(Purpose::Search);
    let mut licence = sample.clone();
    let phosphor = include_str!("../icons/LICENSE-phosphor");
    let number = (0..)
        .find(|&i| ui::credits::get(i).is_none_or(|e| e.name == "Phosphor Icons"))
        .expect("an entry");
    licence.put(Key::LicenceText(number), Value::Text(phosphor));
    screens.push(("licence-text", ScreenId::Licence(number), &licence));
    screens.push(("credits-end", ScreenId::Credits, &sample));
    let mut own = sample.clone();
    own.put(Key::BookFonts, Value::Bool(false));
    screens.push(("reading-defaults-own-fonts", ReadingDefaults, &own));
    let updates: Vec<_> = [
        ("about-update-idle", 0),
        ("about-update-available", 3),
        ("about-update-ready", 5),
    ]
    .into_iter()
    .map(|(name, state)| {
        let mut data = sample.clone();
        data.put(Key::UpdateState, Value::Int(state));
        data.put(Key::UpdateVersion, Value::Text("0.2"));
        data.put(Key::UpdateSize, Value::Text("6.4 MB"));
        data.put(
            Key::UpdateNews,
            Value::Text("faster pages, better Urdu search."),
        );
        (name, data)
    })
    .collect();
    for (name, data) in &updates {
        screens.push((name, ScreenId::About, data));
    }
    // Taps on the language key, and on shift.
    screens.push(("keyboard-bangla", search, &sample));
    screens.push(("keyboard-bangla-shift", search, &sample));
    screens.push(("keyboard-urdu", search, &sample));
    screens.push(("keyboard-symbols", search, &sample));
    screens.push(("keyboard-shift", search, &sample));
    let mut wrong = Vec::new();
    for (name, page, data) in screens {
        let (mut ui, mut canvas) = show(ScreenSize::PW4, page, data, &mut fonts);
        let presses: &[Press] = match name {
            "keyboard-bangla" => &[Press::Language],
            "keyboard-bangla-shift" => &[Press::Language, Press::Shift],
            "keyboard-urdu" => &[Press::Language, Press::Language],
            "keyboard-shift" => &[Press::Shift],
            "keyboard-symbols" => &[Press::Symbols],
            _ => &[],
        };
        let mut data = data.clone();
        for &press in presses {
            let (x, y) = centre(&ui, Act::Key(press));
            ui.tap(x, y, &mut data);
            ui.render(&mut canvas, &mut fonts, &data);
        }
        if name == "credits-end" {
            while ui.swipe(700, -300) == ui::ui::Reply::Redraw {
                ui.render(&mut canvas, &mut fonts, &data);
            }
        }
        let path = folder.join(format!("{name}.png"));
        if update {
            save(&path, &canvas);
            continue;
        }
        let kept = load(&path).unwrap_or_default();
        let now: Vec<u8> = canvas.pixels.iter().map(|&p| sixteen(p)).collect();
        if kept != now {
            save(
                &std::env::temp_dir().join(format!("ui-{name}.png")),
                &canvas,
            );
            wrong.push(name);
        }
    }
    assert!(
        wrong.is_empty(),
        "changed (new pictures are in the temporary folder): {wrong:?}"
    );
}
