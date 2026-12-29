"""Tests of what install.py does with files of a Kindle that it cannot read."""

from __future__ import annotations

import contextlib
import errno
import io
import json
import os
import shutil
import unittest
from pathlib import Path
from typing import TYPE_CHECKING
from unittest import mock

from test_install import Case, fill, tree

import install
import kashkol_package
from kashkol_package import Problem

if TYPE_CHECKING:
    from collections.abc import Generator, Iterator


@contextlib.contextmanager
def unopenable(*paths: Path) -> Generator[None]:
    """As macOS shows some names on a Kindle: listed, yet it cannot open them."""
    real_stat, real_digest, real_scandir = Path.stat, kashkol_package.digest, os.scandir

    def refuse(path: Path) -> None:
        if path in paths:
            raise FileNotFoundError(errno.ENOENT, "No such file or directory", str(path))

    def status(path: Path, **options: bool) -> os.stat_result:
        refuse(path)
        return real_stat(path, **options)

    def digest(path: Path) -> str:
        refuse(path)
        return real_digest(path)

    def scandir(path: Path | int) -> contextlib.AbstractContextManager[Iterator[os.DirEntry[str]]]:
        if not isinstance(path, int):  # rmtree names a folder by its number
            refuse(Path(path))
        return real_scandir(path)

    with mock.patch.object(Path, "stat", status), mock.patch.object(install, "digest", digest):
        with mock.patch.object(os, "scandir", scandir):
            yield


class Unreadable(Case):
    # Made-up names with Bangla letters.
    def setUp(self) -> None:
        super().setUp()
        self.install(yes=True)
        shutil.rmtree(self.backups)
        self.folder = self.root / "kashkol/data/বই"
        self.file = self.root / "kashkol/data/পাতা"
        fill(self.root, {"kashkol/data/বই/place": b"1", "kashkol/data/পাতা": b"2"})
        fill(self.package, {"kashkol/bin/kashkol": b"newer program"})

    def data(self) -> dict[str, bytes]:
        return tree(self.root / "kashkol/data")

    def test_unread_reading_data_does_not_stop_an_update(self) -> None:
        before = self.data()
        with unopenable(self.folder, self.file):
            said = self.install(yes=True)
        self.assertIn("WARNING", said)
        self.assertIn("kashkol/data/বই/", said)
        self.assertIn("kashkol/data/পাতা", said)
        self.assertEqual((self.root / "kashkol/bin/kashkol").read_bytes(), b"newer program")
        self.assertEqual(self.data(), before)
        saved = self.saved()[0]
        self.assertIn("kashkol/data/বই/", (saved / "INCOMPLETE.txt").read_text("utf-8"))
        listed = json.loads((saved / "backup.json").read_text())
        self.assertEqual(listed["unread"], ["kashkol/data/পাতা", "kashkol/data/বই/"])

    def test_an_update_with_the_warning_ends_well(self) -> None:
        line = ["install", str(self.package), "--yes", "--backups", str(self.backups)]
        out = io.StringIO()
        with unopenable(self.folder), contextlib.redirect_stdout(out):
            self.assertEqual(install.main(line), 0)
        self.assertIn("kashkol/data/বই/", out.getvalue())

    def test_an_unread_program_file_stops_and_every_name_is_said(self) -> None:
        before = tree(self.root)
        program = self.root / "kashkol/bin/kashkol"
        with unopenable(program, self.folder), self.assertRaises(Problem) as stopped:
            self.install(yes=True)
        said = str(stopped.exception)
        self.assertIn("INCOMPLETE", said)
        self.assertIn("kashkol/bin/kashkol", said)
        self.assertIn("kashkol/data/বই/", said)
        self.assertEqual(tree(self.root), before)
        self.assertFalse((self.saved()[0] / "backup.json").exists())

    def test_an_unread_ssh_file_stops_an_update(self) -> None:
        key = self.root / "kashkol/ssh/authorized_keys"
        fill(self.root, {"kashkol/ssh/authorized_keys": b"made up"})
        with unopenable(key), self.assertRaises(Problem):
            self.install(yes=True)

    def test_restore_from_an_incomplete_backup_leaves_the_unread_alone(self) -> None:
        before = self.data()
        with unopenable(self.folder, self.file):
            self.install(yes=True)
            saved = str(self.saved()[0])
            for data in (False, True):
                said = install.restore(saved, yes=True, data=data, backups=self.backups)
                self.assertIn("INCOMPLETE", said)
                self.assertIn("kashkol/data/বই/", said)
        self.assertEqual((self.root / "kashkol/bin/kashkol").read_bytes(), b"new program")
        self.assertEqual(self.data(), before)

    def test_restore_stops_before_replacing_reading_data_it_cannot_read(self) -> None:
        self.install(yes=True)
        saved = str(self.saved()[0])
        before = tree(self.root)
        with unopenable(self.folder), self.assertRaisesRegex(Problem, "INCOMPLETE"):
            install.restore(saved, yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root), before)
        with unopenable(self.folder):
            install.restore(saved, yes=True, backups=self.backups)

    def test_remove_stops_only_if_reading_data_goes_too(self) -> None:
        before = self.data()
        with unopenable(self.file), self.assertRaisesRegex(Problem, "INCOMPLETE"):
            install.remove(yes=True, data=True, backups=self.backups)
        self.assertTrue((self.root / "kashkol/bin/kashkol").exists())
        with unopenable(self.file):
            self.assertIn("kashkol/data/পাতা", install.remove(yes=True, backups=self.backups))
        self.assertFalse((self.root / "kashkol/bin/kashkol").exists())
        self.assertEqual(self.data(), before)


if __name__ == "__main__":
    unittest.main()
