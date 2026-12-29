// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the check of the names against the word list.

use super::*;

const TABLE: &str = "# Words

## Replaced words

Text with `code` in it.

| Not in a name | Write instead | Why |
|---|---|---|
| `device` | e-reader | |
| `shelf` `shelves` | library | |
| `on hold` | set aside | |

## Words with a narrow use

| `panel` | box |
";

fn rules() -> Vec<Rule> {
    read_rules(TABLE).expect("the table can be read")
}

/// The line and name of each replaced word found.
fn refused(file: &str, source: &str) -> Vec<(usize, String)> {
    let rules = rules();
    let anywhere = found_somewhere(&rules).expect("a pattern");
    let hits = check_file(file, source, &rules, &anywhere).expect("readable");
    hits.into_iter().map(|h| (h.line, h.name)).collect()
}

fn expect(file: &str, source: &str, found: &[(usize, &str)]) {
    let found: Vec<(usize, String)> = found.iter().map(|&(l, n)| (l, n.into())).collect();
    assert_eq!(refused(file, source), found, "{file}");
}

fn glossary() -> Vec<Rule> {
    let text = read_text(&root().join("docs/glossary.md")).expect("readable");
    read_rules(&text).expect("the table can be read")
}

#[test]
fn rows_of_the_section() {
    let rules = rules();
    let keys: Vec<&str> = rules.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, ["device", "shelf", "shelf", "on_hold"]);
    assert_eq!(rules[3].words, ["on", "hold"]);
    assert_eq!(rules[2].instead, "library");
}

#[test]
fn no_table() {
    for text in ["# Words\n", "\n## Replaced words\n\nnone\n"] {
        assert!(read_rules(text).is_err(), "{text}");
    }
    let empty = "\n## Replaced words\n| `a` | |\n";
    assert!(read_rules(empty).unwrap_err().contains("instead of a"));
}

#[test]
fn the_word_list_itself() {
    assert!(glossary().iter().any(|rule| rule.key == "device"));
}

#[test]
fn splitting() {
    assert_eq!(split("MTLDevice2_info"), ["mtl", "device", "info"]);
    assert_eq!(split("EReaderDEVICEs"), ["e", "reader", "devic", "es"]);
    assert_eq!(split("kashkol-device"), ["kashkol", "device"]);
}

#[test]
fn rust() {
    let source = "// device\nstruct DeviceList { on_hold: u8 }\n\
                  let devices = \"shelf\";\ndevicetree();";
    let found = [(2, "DeviceList"), (2, "on_hold"), (3, "devices")];
    expect("a.rs", source, &found);
}

#[test]
fn swift() {
    let source = "enum E { case onHold }\nText(\"device \\(shelfCount)\")";
    expect("a.swift", source, &[(1, "onHold"), (2, "shelfCount")]);
}

#[test]
fn typescript() {
    let source = "/* device\n*/ const a = `device` + 'shelf';\nlet myShelf = a; // device";
    expect("a.ts", source, &[(3, "myShelf")]);
}

#[test]
fn python() {
    let source = "#!/usr/bin/env python3\n\"\"\"A device.\"\"\"\ndef find_device():\n    pass\n";
    expect("tool", source, &[(3, "find_device")]);
    expect("a.py", "device = 1\n", &[(1, "device")]);
}

#[test]
fn shell() {
    let source = r#"#!/bin/sh
# device=1
eject device --device="$x" 'device=2'
cat <<END
device=3
END
local a b_device=4
for shelf in one two; do :; done
on_hold() { :; }
true && DEVICE_NAME=5
"#;
    let mut found = refused("a.sh", source);
    found.sort();
    let names: Vec<(usize, &str)> = found.iter().map(|(l, n)| (*l, n.as_str())).collect();
    let expected = [
        (7, "b_device"),
        (8, "shelf"),
        (9, "on_hold"),
        (10, "DEVICE_NAME"),
    ];
    assert_eq!(names, expected);
}

#[test]
fn files() {
    expect("src/device/mod.rs", "", &[(1, "mod.rs")]);
    expect("Shelf.swift", "", &[(1, "Shelf.swift")]);
    expect("a.js", "// Made from a.ts. Do not edit\nlet device;", &[]);
    expect("device.md", "device", &[]);
}

#[test]
fn places_and_names() {
    let rules = rules();
    let anywhere = found_somewhere(&rules).expect("a pattern");
    let hits = check_file("a/b/c.rs", "Device; device;", &rules, &anywhere).expect("readable");
    let entry = |place: &str, name: &str| Entry {
        key: "device".into(),
        place: place.into(),
        name: name.into(),
        reason: "why".into(),
    };
    let folder = entry("a/", "Device");
    let other = entry("a/b", "*");
    let (refused, used, unused) = check(&hits, &[folder.clone(), other.clone()]);
    let names: Vec<&str> = refused.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["device"]);
    assert_eq!((used, unused), (vec![folder], vec![other]));
    assert!(check(&hits, &[entry("a/b/c.rs", "*")]).0.is_empty());
}

#[test]
fn each_line_has_a_reason() {
    let rules = glossary();
    let entries = read_entries().expect("the list can be read");
    assert!(!entries.is_empty());
    for entry in entries {
        assert!(rules.iter().any(|r| r.key == entry.key), "{}", entry.key);
    }
}
