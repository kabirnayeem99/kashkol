"""Tests of the KPM package: its scripts run here, on a folder as the Kindle.

python3 -m unittest discover -s kindle/tests
"""

from __future__ import annotations

import json
import os
import subprocess
import tarfile
import time
import unittest
import zipfile
from typing import TYPE_CHECKING

import test_install
from test_install import OTHERS, PROGRAM, fill, note_of, tree

import kashkol_package
import make_release
from kashkol_models import CORTEX_A9
from kashkol_package import PACKAGE_NOTE, SLEEP_PICTURES, json_array, json_object

if TYPE_CHECKING:
    from pathlib import Path

PICTURE = SLEEP_PICTURES[0]
# What the owner of the Kindle has in Kashkol's folder.
OWN = {
    "kashkol/data/books.json": b"places",
    "kashkol/ssh/authorized_keys": b"a key",
    "kashkol/settings": b"settings",
    "kashkol/fonts/My Font.ttf": b"the owner's font",
    "kashkol/sleep/holiday.png": b"the owner's picture",
}
# Seconds a script may take.
PATIENCE = 20


class Kpm(test_install.Case):
    def setUp(self) -> None:
        super().setUp()
        fill(self.package, {PICTURE: b"our picture"})
        self.fakes = self.base / "fakes"
        self.fakes.mkdir()
        self.built_for("cortex-a9")
        self.usid = self.base / "usid"
        # A made-up serial number of a Paperwhite 4.
        self.usid.write_text("G000PP0000000000")
        # Nothing runs, unless a test says so.
        self.fake("pidof", "exit 1")

    def fake(self, name: str, text: str) -> None:
        """A command of the Kindle's that this computer may lack."""
        path = self.fakes / name
        path.write_text(f"#!/bin/sh\n{text}\n")
        path.chmod(0o755)

    def unpacked(self, version: str = "0.1.0") -> Path:
        """A release's package, unpacked as KPM does it."""
        out = self.base / "out"
        make_release.make_release(version, [str(self.package)], str(out))
        folder = self.base / f"kpm-{version}"
        with tarfile.open(out / f"kashkol-{version}-kindle-{CORTEX_A9.slug}.kpkg") as archive:
            for member in archive.getmembers():
                self.assertTrue(member.isfile(), member.name)
                read = archive.extractfile(member)
                assert read is not None
                target = folder / member.name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(read.read())
                target.chmod(member.mode)
        return folder

    def script(self, path: Path, *argv: str) -> tuple[int, str]:
        done = subprocess.run(
            ["/bin/sh", str(path), *argv],
            env={
                "PATH": f"{self.fakes}:{os.defpath}",
                "KASHKOL_STORAGE": str(self.root),
                "KASHKOL_USID": str(self.usid),
            },
            capture_output=True,
            text=True,
            timeout=PATIENCE,
            check=False,
        )
        return done.returncode, done.stdout + done.stderr

    def test_install_and_uninstall(self) -> None:
        fill(self.root, {**OWN, PICTURE: b"changed by the owner"})
        folder = self.unpacked()
        self.assertEqual(self.script(folder / "install.sh"), (0, "Kashkol is installed.\n"))
        kept = {**OTHERS, **OWN, PICTURE: b"changed by the owner"}
        self.assertEqual(tree(self.root), {**kept, **PROGRAM, PACKAGE_NOTE: note_of(CORTEX_A9)})
        self.assertTrue(os.access(self.root / "kashkol/bin/kashkol", os.X_OK))
        self.assertFalse((folder / "payload").exists())
        made_again = {"kashkol/cache/cover": b"", "kashkol/kashkol.log": b"", "kashkol/layout": b""}
        fill(self.root, made_again)
        status, said = self.script(folder / "uninstall.sh")
        self.assertEqual(status, 0, said)
        self.assertIn("reading data stays", said)
        self.assertEqual(tree(self.root), kept)
        self.assertFalse((self.root / "extensions/kashkol").exists())

    def test_nothing_left_without_reading_data(self) -> None:
        (self.package / PICTURE).unlink()
        folder = self.unpacked()
        self.assertEqual(self.script(folder / "install.sh")[0], 0)
        self.assertEqual(self.script(folder / "uninstall.sh")[0], 0)
        self.assertEqual(tree(self.root), OTHERS)

    def test_upgrade(self) -> None:
        old = self.unpacked()
        self.assertEqual(self.script(old / "install.sh")[0], 0)
        fill(self.package, {"kashkol/bin/kashkol": b"newer program"})
        new = self.unpacked("0.2.0")
        before = tree(self.root)
        self.assertEqual(self.script(old / "uninstall.sh", "upgrade")[0], 0)
        self.assertEqual(tree(self.root), before)
        # One that fails, after which KPM runs its uninstall script.
        missing = new / "payload/kashkol/kashkol.sh"
        missing.rename(new / "away")
        self.assertEqual(self.script(new / "install.sh", "upgrade")[0], 1)
        self.assertEqual(self.script(new / "uninstall.sh")[0], 0)
        self.assertEqual(tree(self.root), before)
        (new / "away").rename(missing)
        self.assertEqual(self.script(new / "install.sh", "upgrade")[0], 0)
        self.assertEqual(tree(self.root), {**before, "kashkol/bin/kashkol": b"newer program"})

    def test_refused(self) -> None:
        folder = self.unpacked()
        self.fake("pidof", "exit 0")
        for name in ("install.sh", "uninstall.sh"):
            status, said = self.script(folder / name)
            self.assertEqual(status, 1)
            self.assertIn("Close it and try again", said)
        self.fake("pidof", "exit 1")
        names = (folder / "files.txt").read_text()
        for bad in (
            "kashkol/missing",
            "documents/A Book.epub",
            "kashkol/../koreader/fbink",
            "kashkol/data/books.json",
            "koreader/fbink",
            "/etc/passwd",
        ):
            (folder / "files.txt").write_text(f"{names}{bad}\n")
            self.assertEqual(self.script(folder / "install.sh")[0], 1, bad)
            self.assertEqual(tree(self.root), OTHERS, bad)

    def test_another_kindle_is_refused(self) -> None:
        folder = self.unpacked()
        # A Paperwhite 5, an Oasis 3, one that is too old and none at all.
        for serial in ("G0002BJ000000000", "G000XX0000000000", "B00F000000000000", ""):
            self.usid.write_text(serial)
            status, said = self.script(folder / "install.sh")
            self.assertEqual(status, 1, serial)
            self.assertIn("Nothing was changed", said)
        self.usid.unlink()
        self.assertEqual(self.script(folder / "install.sh")[0], 1)
        self.assertEqual(tree(self.root), OTHERS)
        # A Voyage, whose older serial number names the model in hex.
        self.usid.write_text("B013000000000000")
        self.assertEqual(self.script(folder / "install.sh")[0], 0)

    def test_launch(self) -> None:
        folder = self.unpacked()
        self.assertEqual(self.script(folder / "launch.sh")[0], 1)
        self.fake("setsid", 'exec "$@"')
        self.fake("usleep", "exit 0")
        # The library's starter is there twice, then gone.
        asked = self.base / "asked"
        self.fake("pidof", f'echo x >>"{asked}"; [ "$(wc -l <"{asked}")" -le 2 ]')
        started = self.base / "started"
        fill(
            self.root,
            {
                "kashkol/kashkol.sh": f'echo "$#" >"{started}.part"\n'
                f'mv "{started}.part" "{started}"\n'.encode()
            },
        )
        self.assertEqual(self.script(folder / "launch.sh"), (0, ""))
        end = time.monotonic() + PATIENCE
        while not started.exists() and time.monotonic() < end:
            time.sleep(0.01)
        self.assertEqual(started.read_text(), "0\n")
        self.assertEqual(asked.read_text(), "x\n" * 3)

    def test_unpacked_onto_the_kindle(self) -> None:
        fill(self.root, {**OWN, "kashkol/bin/kashkol": b"older program"})
        self.unpacked()
        archive = self.base / f"out/kashkol-unpack-0.1.0-kindle-{CORTEX_A9.slug}.zip"
        found = kashkol_package.asset_of([archive.name], CORTEX_A9.slug, old=True)
        self.assertIsNone(found)
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(self.root)
        now = tree(self.root)
        self.assertIn(b"DO NOT drag", now.pop("kashkol/INSTALL.txt"))
        self.assertEqual(
            now,
            {**OTHERS, **OWN, **PROGRAM, PICTURE: b"our picture", PACKAGE_NOTE: note_of(CORTEX_A9)},
        )

    def test_manifests(self) -> None:
        manifest = json_object(json.loads((self.unpacked() / "manifest.json").read_text()))
        self.assertEqual((manifest["id"], manifest["version"]), ("kashkol", [0, 1, 0]))
        out = self.base / "out"
        listing = out / "kpm-cortex-a9.json"
        repository = json_object(json.loads(listing.read_text()))
        listed = json_object(json_object(repository["packages"])["kashkol"])
        release = json_object(json_array(listed["artifacts"])[0])
        self.assertEqual(release["version"], manifest["version"])
        self.assertEqual(
            release["url"],
            f"https://github.com/{kashkol_package.REPOSITORY}/releases/download/v0.1.0/"
            f"kashkol-0.1.0-kindle-{CORTEX_A9.slug}.kpkg",
        )
        self.assertEqual(len((out / "SHA256SUMS").read_text().splitlines()), 4)
        # KPM cannot tell a pre-release from the release, so it is not told of one.
        self.unpacked("0.2.0-beta.1")
        self.assertFalse(listing.exists())


if __name__ == "__main__":
    unittest.main()
