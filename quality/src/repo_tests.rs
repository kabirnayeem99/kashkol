// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the reading and writing of lists.

use std::fs;

use super::*;

/// A list in the system's folder for short-lived files.
fn list(name: &str, text: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("quality-{}-{name}", std::process::id()));
    fs::write(&path, text).expect("can be written");
    path
}

#[test]
fn rows_and_comments() {
    let path = list("rows", "# head\r\n\r\n3  a b c \n# more\n");
    assert_eq!(
        read_list(&path, 2),
        Ok(vec![vec!["3".into(), "a b c ".into()]])
    );
    write_list(&path, &["1 d".into()]).expect("can be written");
    let written = read_text(&path).expect("readable");
    assert_eq!(written, "# head\n# more\n1 d\n");
    fs::remove_file(path).expect("can be removed");
}

#[test]
fn a_short_row() {
    let path = list("short", "3\n");
    let said = read_list(&path, 2).unwrap_err();
    assert!(said.ends_with("short: a line has not 2 words: 3"), "{said}");
    fs::remove_file(path).expect("can be removed");
}

#[test]
fn no_list() {
    let path = Path::new("/nowhere/list.txt");
    assert_eq!(read_list(path, 2), Ok(Vec::new()));
    let said = write_list(path, &[]).unwrap_err();
    assert_eq!(
        said,
        "[Errno 2] No such file or directory: '/nowhere/list.txt'"
    );
}

#[test]
fn endings() {
    assert_eq!(suffix("a/b.tar.gz"), ".gz");
    assert_eq!(suffix("a.d/.hidden"), "");
    assert_eq!(suffix("a.d/tool"), "");
}

#[test]
fn not_a_number() {
    assert_eq!(whole("12"), Ok(12));
    assert!(whole("x").unwrap_err().contains("'x'"));
}
