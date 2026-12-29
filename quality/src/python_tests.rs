// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the names of Python code.

use super::*;

fn names(source: &str) -> String {
    let found = python_names(source).expect("readable");
    let texts: Vec<String> = found.into_iter().map(|n| n.text).collect();
    texts.join(" ")
}

#[test]
fn comments_strings_and_numbers() {
    let source = "a = 'b' # c\nd = \"e \\\" f\" + rb'g' + 0x1F + 1e5 + 2j\nif 1.else_: h\n";
    assert_eq!(names(source), "a d if else_ h");
}

#[test]
fn triple_quotes() {
    let source = "x = \"\"\"a \" b\n'''c''' \"\"\"\ny = '''d\n\\''' e'''\nz\n";
    assert_eq!(names(source), "x y z");
    let last = python_names(source).expect("readable").pop();
    assert_eq!(last.map(|n| n.line), Some(5));
}

#[test]
fn code_in_f_strings() {
    let source = r#"f"a {b} {{c}} {d!r:>{e}} {f['g']} {"h"} {f"{i}"} {j != k}""#;
    assert_eq!(names(source), "b d r e f i j k");
    let nested = "f'''{a(\n  b)}''' rF\"\\{c}\" f\"\\N{DASH} {d:=^5}\" f'{ {e: f}[g]}'";
    assert_eq!(names(nested), "a b c d e f g");
}

#[test]
fn what_cannot_be_read() {
    for source in ["'a", "'''a", "(a", "a)", "f'{a'"] {
        assert!(python_names(source).is_err(), "{source}");
    }
}
