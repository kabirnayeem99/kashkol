# SPDX-License-Identifier: AGPL-3.0-only
"""Tests of the check of the names against the word list."""

import unittest

import limits
import words

TABLE = """# Words

## Replaced words

Text with `code` in it.

| Not in a name | Write instead | Why |
|---|---|---|
| `device` | e-reader | |
| `shelf` `shelves` | library | |
| `on hold` | set aside | |

## Words with a narrow use

| `panel` | box |
"""
RULES = words.read_rules(TABLE)


def refused(file: str, source: str) -> list[tuple[int, str]]:
    """The line and name of each replaced word found."""
    return [(hit.line, hit.name) for hit in words.check_file(file, source, RULES)]


class Table(unittest.TestCase):
    """What is read from the word list."""

    def test_rows_of_the_section(self) -> None:
        """Each word as code is a rule; a row is named by its first one."""
        self.assertEqual([rule.key for rule in RULES], ["device", "shelf", "shelf", "on_hold"])
        self.assertEqual(RULES[3].words, ("on", "hold"))
        self.assertEqual(RULES[2].instead, "library")

    def test_no_table(self) -> None:
        """A word list without the table is an error, not a check that passes."""
        for text in ("# Words\n", "\n## Replaced words\n\nnone\n"):
            with self.assertRaises(limits.LimitsError):
                words.read_rules(text)

    def test_the_word_list_itself(self) -> None:
        """docs/glossary.md can be read."""
        self.assertIn("device", [rule.key for rule in words.read_rules(words.GLOSSARY.read_text())])


class Names(unittest.TestCase):
    """What a name is, and which words it holds."""

    def test_splitting(self) -> None:
        """Capitals, underscores, acronyms and digits end a word."""
        self.assertEqual(words.split("MTLDevice2_info"), ["mtl", "device", "info"])
        self.assertEqual(words.split("EReaderDEVICEs"), ["e", "reader", "devic", "es"])
        self.assertEqual(words.split("kashkol-device"), ["kashkol", "device"])

    def test_rust(self) -> None:
        """Names in any case, plurals too; no comments, strings or parts of words."""
        source = "// device\nstruct DeviceList { on_hold: u8 }\n"
        source += 'let devices = "shelf";\ndevicetree();'
        self.assertEqual(
            refused("a.rs", source), [(2, "DeviceList"), (2, "on_hold"), (3, "devices")]
        )

    def test_swift(self) -> None:
        """Enum cases, and code put into a string."""
        source = 'enum E { case onHold }\nText("device \\(shelfCount)")'
        self.assertEqual(refused("a.swift", source), [(1, "onHold"), (2, "shelfCount")])

    def test_typescript(self) -> None:
        """Strings, templates and comments are not read."""
        source = "/* device\n*/ const a = `device` + 'shelf';\nlet myShelf = a; // device"
        self.assertEqual(refused("a.ts", source), [(3, "myShelf")])

    def test_python(self) -> None:
        """Python by its ending or its first line."""
        source = '#!/usr/bin/env python3\n"""A device."""\ndef find_device():\n    pass\n'
        self.assertEqual(refused("tool", source), [(3, "find_device")])
        self.assertEqual(refused("a.py", "device = 1\n"), [(1, "device")])

    def test_shell(self) -> None:
        """Only what is declared: not commands, arguments, quotes or here-documents."""
        source = """#!/bin/sh
# device=1
eject device --device="$x" 'device=2'
cat <<END
device=3
END
local a b_device=4
for shelf in one two; do :; done
on_hold() { :; }
true && DEVICE_NAME=5
"""
        self.assertEqual(
            sorted(refused("a.sh", source)),
            [(7, "b_device"), (8, "shelf"), (9, "on_hold"), (10, "DEVICE_NAME")],
        )

    def test_files(self) -> None:
        """The names of a file and its folders; made files and other files are left alone."""
        self.assertEqual(refused("src/device/mod.rs", ""), [(1, "mod.rs")])
        self.assertEqual(refused("Shelf.swift", ""), [(1, "Shelf.swift")])
        self.assertEqual(refused("a.js", "// Made from a.ts. Do not edit\nlet device;"), [])
        self.assertEqual(refused("device.md", "device"), [])


class Exceptions(unittest.TestCase):
    """What words.txt allows."""

    def test_places_and_names(self) -> None:
        """A folder or a file, a name or every name; a line that allows nothing is found."""
        hits = words.check_file("a/b/c.rs", "Device; device;", RULES)
        folder = words.Entry("device", "a/", "Device", "why")
        other = words.Entry("device", "a/b", "*", "a file, not a folder")
        refused_hits, used, unused = words.check(hits, [folder, other])
        self.assertEqual([hit.name for hit in refused_hits], ["device"])
        self.assertEqual((used, unused), ([folder], [other]))
        every = words.Entry("device", "a/b/c.rs", "*", "why")
        self.assertEqual(words.check(hits, [every])[0], [])

    def test_each_line_has_a_reason(self) -> None:
        """The list is read, and no line is without a reason."""
        rows = limits.read_list(words.EXCEPTIONS, words.ENTRY_FIELDS)
        keys = {rule.key for rule in words.read_rules(words.GLOSSARY.read_text())}
        self.assertLessEqual({row[0] for row in rows}, keys)


if __name__ == "__main__":
    unittest.main()
