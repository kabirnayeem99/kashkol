// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the sizes of functions.

use std::fs;

use serde_json::json;

use super::*;

const SOURCE: &str = "impl<T> Draw for Sheet<T> where T: Sized {
    #[inline]
    pub(crate) fn build(&self) {
        if a {
            b();
        }
    }
}
fn alone() {}
";

#[test]
fn names_of_functions() {
    let source = lines(SOURCE);
    // At the function and in it
    for line in [2, 4] {
        assert_eq!(function_name(&source, line), "Sheet::build", "line {line}");
    }
    // At the attribute above it, the type is not found
    assert_eq!(function_name(&source, 1), "build");
    assert_eq!(function_name(&source, 8), "alone");
    assert_eq!(function_name(&["// x"], 0), "(outside functions)");
}

fn message(file: &str, lint: &str, said: &str, line: usize) -> String {
    let manifest = root().join("kindle/crates/a/b/Cargo.toml");
    let span = json!({"is_primary": true, "file_name": file,
                      "line_start": line, "column_start": 1});
    let inside = json!({"code": {"code": format!("clippy::{lint}")},
                        "message": said, "spans": [span]});
    let all = json!({"reason": "compiler-message", "manifest_path": manifest,
                     "message": inside});
    all.to_string()
}

#[test]
fn sizes_and_counts() {
    let path = std::env::temp_dir().join(format!("quality-{}.rs", std::process::id()));
    fs::write(&path, SOURCE).expect("can be written");
    let file = path.to_string_lossy();
    let long = message(&file, "too_many_lines", "too long (120/100)", 3);
    let deep = message(&file, "excessive_nesting", "too deep", 4);
    let deeper = message(&file, "excessive_nesting", "too deep", 5);
    let input = [&long, &long, &deep, &deeper, "   Compiling a", ""].join("\n");
    let clippy = read_clippy(&input).expect("readable");
    assert!(!clippy.built);
    assert_eq!(clippy.findings.len(), 3, "the same place is read once");
    let found = sizes_of(&clippy.findings).expect("readable");
    let rows: Vec<String> = found.iter().map(|(k, s)| label(k, s[0])).collect();
    let expected = [
        "a/b excessive_nesting 2 Sheet::build",
        "a/b too_many_lines 120 Sheet::build",
    ];
    assert_eq!(rows, expected);
    fs::remove_file(path).expect("can be removed");
}

#[test]
fn a_build_that_failed() {
    let error = json!({"reason": "compiler-message",
                       "message": {"code": null, "level": "error",
                                   "spans": [1], "rendered": "error: no\n"}});
    let input = format!("{error}\n{error}\n");
    let out = check_clippy(&input, false).expect("readable");
    assert_eq!((out.status, out.out.as_str()), (1, "error: no\n"));
    assert!(out.err.contains("the build failed"));
}

#[test]
fn messages_that_are_not_as_expected() {
    for input in [r#"{"reason": "compiler-message"}"#, "{"] {
        assert!(read_clippy(input).is_err(), "{input}");
    }
}
