//! Where the web reader opens a book. The script is run by Node, which
//! `./check.sh typescript` needs too.

use std::io::Write;
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/place.js"));

/// A made-up book: a cover that is left out when turning pages, then two chapters.
const BOOK: &str = "const spine = [{ name: 'cover', linear: false }, \
    { name: 'one', linear: true }, { name: 'two', linear: true }];";

/// What `openingPlace` gives for each saved place, as "index:at".
fn opens(saved: &[&str]) -> Vec<String> {
    let calls: String = saved
        .iter()
        .map(|place| {
            format!(
                "{{ const p = openingPlace(spine, {place}); console.log(p.index + ':' + p.at) }}\n"
            )
        })
        .collect();
    let mut node = Command::new("node")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Node is needed: brew install node");
    node.stdin
        .take()
        .unwrap()
        .write_all(format!("{SCRIPT}\n{BOOK}\n{calls}").as_bytes())
        .unwrap();
    let done = node.wait_with_output().unwrap();
    assert!(done.status.success());
    let text = String::from_utf8(done.stdout).unwrap();
    text.lines().map(str::to_owned).collect()
}

#[test]
fn a_saved_place_is_taken() {
    assert_eq!(
        opens(&["{ name: 'two', at: 0.5 }", "{ name: 'cover', at: 0 }"]),
        ["2:0.5", "0:0"]
    );
}

#[test]
fn a_height_outside_the_section_goes_to_its_nearest_end() {
    assert_eq!(
        opens(&[
            "{ name: 'two', at: 7 }",
            "{ name: 'two', at: -1 }",
            "{ name: 'two', at: 'x' }",
            "{ name: 'two' }",
        ]),
        ["2:1", "2:0", "2:0", "2:0"]
    );
}

#[test]
fn a_place_in_no_section_opens_the_start_of_the_book() {
    assert_eq!(
        opens(&[
            "{ name: 'gone', at: 0.5 }",
            "{ at: 0.5 }",
            "'broken'",
            "7",
            "[]",
            "null"
        ]),
        ["1:0", "1:0", "1:0", "1:0", "1:0", "1:0"]
    );
}
