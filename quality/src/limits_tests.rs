// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the files' sizes and of the comparing of lists.

use super::*;

fn sizes(rows: &[(&str, &[i64])]) -> Sizes<String> {
    rows.iter()
        .map(|(name, sizes)| ((*name).to_string(), sizes.to_vec()))
        .collect()
}

fn problems(found: &Sizes<String>, allowed: &Sizes<String>) -> Vec<String> {
    compare(found, allowed, size_and_name).0
}

#[test]
fn what_is_left_out() {
    for name in [
        "a/tests/b.rs",
        "a/examples/b.rs",
        "a/src/x_tests.rs",
        "a/build.rs",
    ] {
        assert!(!is_counted(name, ""), "{name}");
    }
    assert!(!is_counted(
        "a/src/t.rs",
        "// Made by x.\n// Do not edit.\n"
    ));
    assert!(is_counted(
        "a/src/test_page.rs",
        "const A: &str = \"do not edit\";"
    ));
}

#[test]
fn too_long_files() {
    let long = "\n".repeat(MAX_LINES + 1);
    assert_eq!(too_long("a.rs", long.as_bytes()), Some(801));
    assert_eq!(too_long("a.rs", &long.as_bytes()[1..]), None);
    assert_eq!(too_long("vendor/a.rs", long.as_bytes()), None);
    assert_eq!(too_long(TABLES[0], long.as_bytes()), None);
}

#[test]
fn every_change_is_named() {
    let allowed = sizes(&[("a", &[5]), ("b", &[5]), ("c", &[5]), ("d", &[5])]);
    let found = sizes(&[("a", &[6]), ("b", &[4]), ("d", &[5]), ("e", &[7])]);
    let expected = [
        "grew from 5: 6 a",
        "shrank from 5: 4 b",
        "no longer needed: 5 c",
        "new: 7 e",
    ];
    assert_eq!(problems(&found, &allowed), expected);
}

#[test]
fn a_list_only_shrinks() {
    let allowed = sizes(&[("a", &[5, 9]), ("b", &[5])]);
    let found = sizes(&[("a", &[10, 3]), ("c", &[7])]);
    let (_, kept) = compare(&found, &allowed, size_and_name);
    assert_eq!(kept, sizes(&[("a", &[9, 3]), ("b", &[]), ("c", &[])]));
}

#[test]
fn exit_status() {
    let status = |problems: &[&str], shrink| {
        let problems: Vec<String> = problems.iter().map(|&p| p.into()).collect();
        let mut out = Outcome::default();
        finish(&mut out, &problems, "files", shrink);
        (out.status, out.out.contains("./check.sh --shrink files"))
    };
    assert_eq!(status(&[], false), (0, false));
    assert_eq!(status(&["new: 1 a"], false), (1, false));
    assert_eq!(status(&["shrank from 2: 1 a"], false), (1, true));
    assert_eq!(status(&["shrank from 2: 1 a"], true), (0, false));
    assert_eq!(
        status(&["new: 1 a", "no longer needed: 1 b"], true),
        (1, false)
    );
}

#[test]
fn a_new_list_never_replaces_one() {
    let said = check_numbers(false, true).err();
    assert!(said.is_some_and(|s| s.starts_with("numbers.txt is there already")));
}

#[test]
fn typescript_is_counted_too() {
    let files = repo_files(&NUMBERED).expect("git lists the files");
    let name = "macos/crates/web/scripts/reader.ts";
    assert!(files.iter().any(|file| file == name));
}
