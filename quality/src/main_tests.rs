// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the command line.

use super::*;

fn asked(line: &str) -> Result<Asked> {
    let arguments: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    command_line(&arguments)
}

fn runs(check: Check, shrink: bool, new: bool) -> Result<Asked> {
    Ok(Asked::Run { check, shrink, new })
}

#[test]
fn shrink_before_and_after() {
    assert_eq!(asked("files"), runs(Check::Files, false, false));
    assert_eq!(asked("--shrink words"), runs(Check::Words, true, false));
    assert_eq!(asked("clippy --shr"), runs(Check::Clippy, true, false));
    assert_eq!(asked("numbers --new"), runs(Check::Numbers, false, true));
    assert_eq!(asked("files -h"), Ok(Asked::Help(Some(Check::Files))));
    assert_eq!(asked("--help"), Ok(Asked::Help(None)));
}

#[test]
fn what_is_refused() {
    for line in [
        "",
        "--shrink",
        "sizes",
        "files --new",
        "--new numbers",
        "files words",
    ] {
        assert!(asked(line).is_err(), "{line}");
    }
    let out = outcome(&["sizes".into()]);
    assert_eq!(out.status, USAGE_ERROR);
    assert!(out.err.starts_with(USAGE));
    let out = outcome(&["words".into(), "x".into()]);
    assert!(out.err.starts_with("usage: quality words"));
}
