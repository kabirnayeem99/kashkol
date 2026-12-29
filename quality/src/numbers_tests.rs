// SPDX-License-Identifier: AGPL-3.0-only
//! Tests of the count of unnamed numbers.

use super::*;
use crate::repo::{read_text, repo_files, root};

fn rust(source: &str) -> Vec<String> {
    let found = rust_numbers(source).expect("the code can be read");
    found.into_iter().map(|n| n.text).collect()
}

fn swift(source: &str) -> Vec<String> {
    let found = swift_numbers(source).expect("the code can be read");
    found.into_iter().map(|n| n.text).collect()
}

fn typescript(source: &str) -> Vec<String> {
    let found = typescript_numbers(source).expect("the code can be read");
    found.into_iter().map(|n| n.text).collect()
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

#[test]
fn comments_nest() {
    assert_eq!(rust("/* 3 /* 4 */ 5 */ // 6\nlet a = 7;"), ["7"]);
}

#[test]
fn strings_and_characters() {
    let source = r###"f(r#"a " 3"#, br"4", b"5\" 6", '7', b'8', '\'', '\u{39}', c"9", 10);"###;
    assert_eq!(rust(source), ["10"]);
}

#[test]
fn lifetimes_are_no_characters() {
    let source = "fn f<'a>(x: &'a u8) -> [u8; 3] { g::<'a>(4, 'b') }";
    assert_eq!(rust(source), ["3", "4"]);
}

#[test]
fn macros() {
    assert_eq!(rust(r#"println!("{:>5}", 6); vec![7]"#), ["6", "7"]);
}

#[test]
fn forms() {
    let source = "[1_000, 0xFFu8, 0b101, 0o17, 1e5, 2.5e-3, 7u32, 3., 1_0.5f32]";
    assert_eq!(rust(source).len(), 9);
    let plain = "[0, 1, 2, 0.0, 1u32, -1, 0x02, 2.0f64, 1e0, 1., 0b1_0]";
    assert_eq!(rust(plain), Vec::<String>::new());
}

#[test]
fn ranges_methods_and_fields() {
    assert_eq!(rust("for i in 0..10 { 3.max(i); }"), ["10", "3"]);
    assert_eq!(rust("x(3..=4, t.3, t.0.4, 5.0.sqrt())"), ["3", "4", "5.0"]);
}

#[test]
fn indexes() {
    assert!(rust("a[3] + f()[4] + b[5][6]").is_empty());
    let source = "let a = [7]; g(&[8]); for x in [9] {} a[10 + i]";
    assert_eq!(rust(source), words("7 8 9 10"));
}

#[test]
fn constants() {
    let source = "
        const A: u8 = 3;
        pub(crate) static mut B: [(u8, u8); 4] = [(5, 6); 4];
        pub const C: Size = Size { wide: 7, tall: { 8 + 9 } };
        impl T { const D: u8 = 10; }
        fn f() { const E: u8 = 11; }
    ";
    assert!(rust(source).is_empty());
}

#[test]
fn const_that_is_no_item() {
    let source = "
        const fn f() -> u8 { 3 }
        struct S<const N: usize>([u8; 4]);
        fn g(p: *const u8) { p.add(5); const { 6 }; }
    ";
    assert_eq!(rust(source), words("3 4 5 6"));
}

#[test]
fn enum_discriminants() {
    let source = "enum E<T> { A = 3, B = -4, C([u8; 5]), D { x: T } = 1 << 6 }\nfn f() { 7 }";
    assert_eq!(rust(source), ["5", "7"]);
}

#[test]
fn attributes() {
    let source = "#![recursion_limit = \"256\"]\n#[repr(align(8))]\nstruct S;\n#[x(9)] fn f() {}";
    assert!(rust(source).is_empty());
}

#[test]
fn test_items() {
    let source = "
        #[cfg(test)]
        mod tests { fn f() { 3 } }
        #[test]
        fn t<A, B>() { 4 }
        #[cfg(all(test, unix))] use a::b;
        struct S { #[cfg(test)] a: [u8; 5], b: [u8; 6] }
        #[cfg(not(test))] fn g() { 7 }
    ";
    assert_eq!(rust(source), ["6", "7"]);
    assert!(rust("#![cfg(test)]\nfn f() { 3 }").is_empty());
}

#[test]
fn ffi() {
    let source = "extern \"C\" { fn f(a: [u8; 3]); }\n#[repr(C)]\nstruct S { a: [u8; 4] }";
    assert!(rust(source).is_empty());
    assert_eq!(rust("extern \"C\" fn f() { 5 }"), ["5"]);
}

#[test]
fn swift_literals_and_comments() {
    let source = r####"
        /* 3 /* 4 */ 5 */
        f("6 \(g(7)) 8", #"9 \(10) \#(11)"#, """
          12 " \("13 \(14)")
          """, #/[0-9]{15}/#)
        s.replacing(/\d{16}"/, with: "")
    "####;
    assert_eq!(swift(source), ["7", "11", "14"]);
}

#[test]
fn swift_forms() {
    let source = "for i in 0..<10 { a[3] = t.4 + $5 + 1_000 }";
    assert_eq!(swift(source), ["10", "1_000"]);
}

#[test]
fn swift_constants() {
    let source = "
        let top: CGFloat = 3
        struct S {
            private let gap = 4.0
            static let sizes: [CGFloat] = [
                5,
                6,
            ]
            static let long = 7
                + 8
            let box = Box(a: 9)
                .padded(10)
        }
        func f() { enum K { static let x = 11 } }
    ";
    assert!(swift(source).is_empty());
}

#[test]
fn swift_not_named() {
    let source = "
        struct S {
            let a = 3
            var b = 4
            func f(x: Int = 5) {
                let c = 6
                if let d = g(7) {}
            }
            class func h() { let e = 8 }
        }
    ";
    assert_eq!(swift(source), words("4 5 6 7 8"));
}

#[test]
fn swift_cases_and_versions() {
    let source = "
        enum E: Int { case a = 3, b = 4 }
        @available(macOS 15.4, *)
        func f() { if #available(macOS 26, *) { switch x { case 5: g() } } }
    ";
    assert_eq!(swift(source), ["5"]);
}

#[test]
fn swift_hexadecimal() {
    assert_eq!(swift("f(0x1p0, 0x1.8p1, 0x2, 0x10)"), ["0x1.8p1", "0x10"]);
}

#[test]
fn lines() {
    let found = rust_numbers("/*\n*/ let a = \"\n\";\nlet b = 3;").expect("readable");
    let third = Number {
        line: 4,
        text: "3".into(),
    };
    assert_eq!(found, [third]);
}

#[test]
fn what_cannot_be_read() {
    assert_eq!(
        rust_numbers("/* 3").unwrap_err(),
        "line 1: a comment has no end"
    );
    let raw = rust_numbers("\nr#\"3\"").unwrap_err();
    assert_eq!(raw, "line 2: a string has no end");
    assert!(swift_numbers("\"3").is_err());
}

#[test]
fn this_program_names_its_numbers() {
    for name in repo_files(&["quality/src/*.rs"]).expect("git lists the files") {
        let source = read_text(&root().join(&name)).expect("readable");
        if crate::limits::is_counted(&name, &source) {
            assert_eq!(rust(&source), Vec::<String>::new(), "{name}");
        }
    }
}

#[test]
fn typescript_literals_and_comments() {
    let source = r#"
// 3
/* 4 */
f('5', "6 \" 7", `8 ${9} 10 ${ { a: 11 }.a } 12`, 13)
g(/[0-9]{14}/g.test(x), 100 / 15 / b, `${`${16}`}`)
"#;
    assert_eq!(typescript(source), words("9 11 13 100 15 16"));
}

#[test]
fn typescript_forms() {
    assert_eq!(
        typescript("f(0x10, 1_000, 10n, .5, 2.5e-3, 0, 1n, 2, a?.[3], b[4])"),
        words("0x10 1_000 10n .5 2.5e-3")
    );
    assert_eq!(typescript("for (const x of [7]) {}"), ["7"]);
}

#[test]
fn typescript_constants() {
    let source = "
const A = 3
export const B: readonly number[] = [4, 5]
const C = {
  size: 6,
}
const D = 7 +
  8
class E { static readonly F = 9 }
";
    assert!(typescript(source).is_empty());
}

#[test]
fn typescript_not_named() {
    let source = "
function f() { const a = 3 }
let b = 4
const g = () => { h(5) }
const i = list.map(x => x * 6)
const j = function () { return 7 }
k(8)
";
    assert_eq!(typescript(source), words("3 4 5 6 7 8"));
}

#[test]
fn typescript_that_cannot_be_read() {
    assert!(typescript_numbers("`3").is_err());
    assert!(typescript_numbers("'3").is_err());
}
