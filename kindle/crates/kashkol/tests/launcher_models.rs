//! What the launcher switches for a Kindle with page sensors or a light
//! sensor, and that each is put back however a run ends.

#[path = "common/kindle.rs"]
mod kindle;

use std::fs;

use kindle::*;

/// The settings of the page sensors, with one already on, and of the
/// automatic light.
const SETTINGS: [(&str, &str); 4] = [
    ("fsrkeypadEnable", "1"),
    ("fsrkeypadPrevEnable", "0"),
    ("fsrkeypadNextEnable", "0"),
    ("flAuto", "1"),
];

/// A Kindle whose input devices name `input_name`, with the settings.
fn with_settings(name: &str, input_name: &str) -> Kindle {
    let kindle = Kindle::new(name);
    fs::create_dir_all(kindle.path("proc/bus/input")).unwrap();
    fs::write(
        kindle.path("proc/bus/input/devices"),
        format!("N: Name=\"{input_name}\"\n"),
    )
    .unwrap();
    for (setting, value) in SETTINGS {
        fs::write(kindle.path(&format!("sys/prop-{setting}")), value).unwrap();
    }
    kindle
}

fn run(kindle: &Kindle, fake: &str, codename: &str) {
    let mut command = kindle.command("", fake);
    command
        .env("KASHKOL_PROC", kindle.path("proc"))
        .env("CODENAME", codename);
    command.status().unwrap();
}

fn value(kindle: &Kindle, setting: &str) -> String {
    let text = fs::read_to_string(kindle.path(&format!("sys/prop-{setting}"))).unwrap();
    text.trim().to_owned()
}

fn position(calls: &[String], call: &str) -> usize {
    let found = calls.iter().position(|c| c == call);
    found.unwrap_or_else(|| panic!("no call {call}: {calls:#?}"))
}

#[test]
fn sensors_and_automatic_light_are_switched_and_put_back_however_it_ends() {
    for (m, fake) in ["", "crash", "killed"].into_iter().enumerate() {
        let kindle = with_settings(&format!("sensors{m}"), "fsr_keypad");
        run(&kindle, fake, "Icewine");
        let calls = kindle.calls();
        let app = position(&calls, "app-started");
        for (setting, during, service) in [
            ("fsrkeypadPrevEnable", "1", "com.lab126.deviced"),
            ("fsrkeypadNextEnable", "1", "com.lab126.deviced"),
            ("flAuto", "0", "com.lab126.powerd"),
        ] {
            let set = format!("lipc-set-prop -i {service} {setting} {during}");
            assert!(position(&calls, &set) < app, "{setting}");
        }
        for (setting, before) in SETTINGS {
            assert_eq!(value(&kindle, setting), before, "{fake} {setting}");
        }
        let untouched = "lipc-set-prop -i com.lab126.deviced fsrkeypadEnable";
        assert!(!calls.iter().any(|c| c.starts_with(untouched)));
    }
}

#[test]
fn a_paperwhite_4_is_asked_nothing() {
    let kindle = with_settings("no-sensors", "zforce2");
    run(&kindle, "", "Moonshine");
    let calls = kindle.calls();
    assert!(
        !calls
            .iter()
            .any(|c| c.contains("com.lab126.deviced") || c.contains("flAuto")),
        "{calls:#?}"
    );
}

#[test]
fn settings_a_kindle_does_not_have_are_left_alone() {
    let kindle = with_settings("no-settings", "fsr_keypad");
    for (setting, _) in SETTINGS {
        fs::remove_file(kindle.path(&format!("sys/prop-{setting}"))).unwrap();
    }
    run(&kindle, "", "Icewine");
    let calls = kindle.calls();
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with("lipc-set-prop -i com.lab126")),
        "{calls:#?}"
    );
}
