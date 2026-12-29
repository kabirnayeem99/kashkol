# SPDX-License-Identifier: AGPL-3.0-only
"""Tests of the count of unnamed numbers."""

import unittest

import limits
import magic_numbers


def rust(source: str) -> list[str]:
    """The unnamed numbers of Rust code."""
    return [number.text for number in magic_numbers.rust_numbers(source)]


def swift(source: str) -> list[str]:
    """The unnamed numbers of Swift code."""
    return [number.text for number in magic_numbers.swift_numbers(source)]


class RustLexing(unittest.TestCase):
    """What is a number in Rust."""

    def test_comments_nest(self) -> None:
        """A comment in a comment ends only the inner one."""
        self.assertEqual(rust("/* 3 /* 4 */ 5 */ // 6\nlet a = 7;"), ["7"])

    def test_strings_and_characters(self) -> None:
        """Raw, byte and escaped literals hold no numbers."""
        source = r"""f(r#"a " 3"#, br"4", b"5\" 6", '7', b'8', '\'', '\u{39}', c"9", 10);"""
        self.assertEqual(rust(source), ["10"])

    def test_lifetimes_are_no_characters(self) -> None:
        """A lifetime does not open a literal."""
        self.assertEqual(rust("fn f<'a>(x: &'a u8) -> [u8; 3] { g::<'a>(4, 'b') }"), ["3", "4"])

    def test_macros(self) -> None:
        """A macro's numbers count, its format string's do not."""
        self.assertEqual(rust('println!("{:>5}", 6); vec![7]'), ["6", "7"])

    def test_forms(self) -> None:
        """Separators, bases, exponents and suffixes."""
        source = "[1_000, 0xFFu8, 0b101, 0o17, 1e5, 2.5e-3, 7u32, 3., 1_0.5f32]"
        self.assertEqual(len(rust(source)), 9)
        self.assertEqual(rust("[0, 1, 2, 0.0, 1u32, -1, 0x02, 2.0f64, 1e0, 1., 0b1_0]"), [])

    def test_ranges_methods_and_fields(self) -> None:
        """A dot after a number is not always a fraction."""
        self.assertEqual(rust("for i in 0..10 { 3.max(i); }"), ["10", "3"])
        self.assertEqual(rust("x(3..=4, t.3, t.0.4, 5.0.sqrt())"), ["3", "4", "5.0"])

    def test_indexes(self) -> None:
        """An index is no number to name; an array of one is."""
        self.assertEqual(rust("a[3] + f()[4] + b[5][6]"), [])
        self.assertEqual(
            rust("let a = [7]; g(&[8]); for x in [9] {} a[10 + i]"), "7 8 9 10".split()
        )


class RustNames(unittest.TestCase):
    """Where a number needs no name."""

    def test_constants(self) -> None:
        """Const and static items, with arrays and structs."""
        source = """
        const A: u8 = 3;
        pub(crate) static mut B: [(u8, u8); 4] = [(5, 6); 4];
        pub const C: Size = Size { wide: 7, tall: { 8 + 9 } };
        impl T { const D: u8 = 10; }
        fn f() { const E: u8 = 11; }
        """
        self.assertEqual(rust(source), [])

    def test_const_that_is_no_item(self) -> None:
        """Const functions, blocks, pointers and generics name nothing."""
        source = """
        const fn f() -> u8 { 3 }
        struct S<const N: usize>([u8; 4]);
        fn g(p: *const u8) { p.add(5); const { 6 }; }
        """
        self.assertEqual(rust(source), ["3", "4", "5", "6"])

    def test_enum_discriminants(self) -> None:
        """Values of variants, not what variants hold."""
        source = "enum E<T> { A = 3, B = -4, C([u8; 5]), D { x: T } = 1 << 6 }\nfn f() { 7 }"
        self.assertEqual(rust(source), ["5", "7"])

    def test_attributes(self) -> None:
        """Numbers in attributes are the compiler's."""
        source = '#![recursion_limit = "256"]\n#[repr(align(8))]\nstruct S;\n#[x(9)] fn f() {}'
        self.assertEqual(rust(source), [])

    def test_tests(self) -> None:
        """Test items are left out, whatever follows them is not."""
        source = """
        #[cfg(test)]
        mod tests { fn f() { 3 } }
        #[test]
        fn t<A, B>() { 4 }
        #[cfg(all(test, unix))] use a::b;
        struct S { #[cfg(test)] a: [u8; 5], b: [u8; 6] }
        #[cfg(not(test))] fn g() { 7 }
        """
        self.assertEqual(rust(source), ["6", "7"])
        self.assertEqual(rust("#![cfg(test)]\nfn f() { 3 }"), [])

    def test_ffi(self) -> None:
        """Declarations of C are as C has them."""
        source = 'extern "C" { fn f(a: [u8; 3]); }\n#[repr(C)]\nstruct S { a: [u8; 4] }'
        self.assertEqual(rust(source), [])
        self.assertEqual(rust('extern "C" fn f() { 5 }'), ["5"])


class Swift(unittest.TestCase):
    """What is a number in Swift, and where it is named."""

    def test_literals_and_comments(self) -> None:
        """Strings hold numbers only where code is put in."""
        source = """
        /* 3 /* 4 */ 5 */
        f("6 \\(g(7)) 8", #"9 \\(10) \\#(11)"#, \"""
          12 " \\("13 \\(14)")
          \""", #/[0-9]{15}/#)
        s.replacing(/\\d{16}"/, with: "")
        """
        self.assertEqual(swift(source), ["7", "11", "14"])

    def test_forms(self) -> None:
        """Ranges, fields, shorthand arguments and indexes."""
        self.assertEqual(swift("for i in 0..<10 { a[3] = t.4 + $5 + 1_000 }"), ["10", "1_000"])

    def test_constants(self) -> None:
        """Static lets and lets of a file or type."""
        source = """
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
        """
        self.assertEqual(swift(source), [])

    def test_not_named(self) -> None:
        """Locals, variables, defaults and what follows a constant."""
        source = """
        struct S {
            let a = 3
            var b = 4
            func f(x: Int = 5) {
                let c = 6
                if let d = g(7) {}
            }
            class func h() { let e = 8 }
        }
        """
        self.assertEqual(swift(source), ["4", "5", "6", "7", "8"])

    def test_cases_and_versions(self) -> None:
        """Enum values and versions of macOS."""
        source = """
        enum E: Int { case a = 3, b = 4 }
        @available(macOS 15.4, *)
        func f() { if #available(macOS 26, *) { switch x { case 5: g() } } }
        """
        self.assertEqual(swift(source), ["5"])


class Files(unittest.TestCase):
    """Which files are counted."""

    def test_left_out(self) -> None:
        """Tests, examples, build scripts and made files."""
        for name in ("a/tests/b.rs", "a/examples/b.rs", "a/src/x_tests.rs", "a/build.rs"):
            self.assertFalse(limits.is_counted(name, ""), name)
        self.assertFalse(limits.is_counted("a/src/t.rs", "// Made by x.\n// Do not edit.\n"))
        self.assertTrue(limits.is_counted("a/src/test_page.rs", 'const A: &str = "do not edit";'))

    def test_lines(self) -> None:
        """The line is that of the number, after literals of many lines."""
        found = magic_numbers.rust_numbers('/*\n*/ let a = "\n";\nlet b = 3;')
        self.assertEqual(found, [magic_numbers.Number(4, "3")])


if __name__ == "__main__":
    unittest.main()
