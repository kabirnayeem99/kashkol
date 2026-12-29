"""Tests of install.py. The Kindle is a temporary folder; no drive is touched.

python3 -m unittest discover -s kindle/tests
"""

from __future__ import annotations

import errno
import functools
import http.client
import http.server
import json
import plistlib
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.request
import zipfile
from pathlib import Path
from typing import IO, TYPE_CHECKING
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import install
import install_mcp
import kashkol_models
import kashkol_package
from kashkol_models import CORTEX_A9 as A9
from kashkol_models import CORTEX_A53 as A53
from kashkol_models import Support
from kashkol_package import (
    OLD_FONTS,
    PACKAGE_NOTE,
    SLEEP_PICTURES,
    Problem,
    json_array,
    json_object,
    json_text,
)

if TYPE_CHECKING:
    from collections.abc import Mapping

PROGRAM = {
    "kashkol/bin/kashkol": b"new program",
    "kashkol/kashkol.sh": b"new launcher",
    "kashkol/fonts/Mutala-Regular.ttf": b"font",
    "kashkol/fonts/MutalaNastaliq-Regular.ttf": b"urdu font",
    "kashkol/fonts/MutalaNastaliq-Bold.ttf": b"urdu bold",
    "kashkol/fonts/OFL-Gulzar.txt": b"urdu licence",
    "extensions/kashkol/menu.json": b"{}",
    "documents/kashkol.sh": b"entry",
    "documents/kashkol-no-framework.sh": b"second entry",
}
OTHERS = {
    "documents/A Book.epub": b"a book",
    "koreader/fbink": b"fbink",
    "koreader/settings.reader.lua": b"koreader's",
    "extensions/other/menu.json": b"another",
    "system/version.txt": b"Kindle 5.18.1 (made up)",
}


def fill(base: Path, files: Mapping[str, bytes]) -> None:
    for name, data in files.items():
        (base / name).parent.mkdir(parents=True, exist_ok=True)
        (base / name).write_bytes(data)


def tree(base: Path) -> dict[str, bytes]:
    return {
        p.relative_to(base).as_posix(): p.read_bytes()
        for p in sorted(base.rglob("*"))
        if p.is_file()
    }


def note_of(group: kashkol_models.Group) -> bytes:
    """The package's note as a release writes it."""
    names = "".join(f"models={m.name}\n" for m in kashkol_models.models_of(group))
    return f"processor={group.processor}\n{names}".encode()


def ask(method: str, params: object) -> dict[str, object]:
    """What the MCP server replies to a request."""
    reply = install_mcp.answer({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    assert reply is not None
    return json_object(reply["result"])


def text_of(result: dict[str, object]) -> str:
    return json_text(json_object(json_array(result["content"])[0])["text"])


class Case(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name).resolve()
        self.root = self.base / "kindle"
        self.package = self.base / "package"
        self.backups = self.base / "backups"
        fill(self.root, OTHERS)
        fill(self.package, PROGRAM)
        self.kindle = install.Kindle(self.root, "0PP")
        patch = mock.patch.object(install, "find_kindles", lambda: [self.kindle])
        patch.start()
        self.addCleanup(patch.stop)

    def install(self, *, yes: bool = False, model: str | None = None) -> str:
        return install.install(str(self.package), yes=yes, model=model, backups=self.backups)

    def built_for(self, processor: str) -> None:
        """The package says which processor it is for."""
        fill(self.package, {PACKAGE_NOTE: f"processor={processor}\n".encode()})

    def saved(self) -> list[Path]:
        return sorted(self.backups.iterdir())

    def assertOthersUntouched(self) -> None:  # noqa: N802 - as unittest names them
        now = tree(self.root)
        self.assertEqual({k: now.get(k) for k in OTHERS}, OTHERS)


class Check(Case):
    def test_target_kindle(self) -> None:
        before = tree(self.root)
        result = install.check()
        self.assertEqual(result["support"], Support.TESTED)
        self.assertEqual(result["model"], "Paperwhite 4 (2018)")
        self.assertEqual(result["problems"], [])
        self.assertFalse(result["kashkol_installed"])
        self.assertEqual(tree(self.root), before)

    def test_states(self) -> None:
        for code, support in (
            ("2BJ", Support.EXPERIMENTAL),
            ("3H2", Support.EXPERIMENTAL),
            ("D4", Support.EXPERIMENTAL),
            ("0F", Support.NOT_SUPPORTED),
            ("24", Support.NOT_SUPPORTED),
            ("ZZZ", Support.UNKNOWN),
            (None, Support.UNKNOWN),
        ):
            self.kindle.model_code = code
            self.assertEqual(install.check()["support"], support, code)
        self.assertIn("Paperwhite 2 (2013)", install.report(install.check()))
        self.kindle.model_code = "0PP"
        (self.root / "system/version.txt").write_text("Kindle 5.16.2.1.1")
        self.assertEqual(install.check()["support"], Support.EXPERIMENTAL)

    def test_model_code_is_all_that_is_kept_of_a_serial(self) -> None:
        self.assertEqual(kashkol_models.model_code("G000PP0000000000"), "0PP")
        self.assertEqual(kashkol_models.model_code("B0D4000000000000"), "D4")

    def test_without_kual_or_koreader(self) -> None:
        shutil.rmtree(self.root / "extensions")
        shutil.rmtree(self.root / "koreader")
        self.assertEqual(len(install.check()["problems"]), 2)
        with self.assertRaises(Problem):
            self.install(yes=True)
        self.assertFalse((self.root / "kashkol").exists())

    def test_no_kindle(self) -> None:
        with mock.patch.object(install, "find_kindles", return_value=[]):
            with self.assertRaises(Problem):
                install.check()
        with self.assertRaises(Problem):
            install.check(str(self.base))


class Install(Case):
    def test_only_a_plan_without_yes(self) -> None:
        before = tree(self.root)
        self.assertIn("Nothing was changed", self.install())
        self.assertEqual(tree(self.root), before)
        self.assertFalse(self.backups.exists())

    def test_fresh(self) -> None:
        self.install(yes=True)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_the_old_cover_goes_and_only_it(self) -> None:
        fill(self.root, {"kashkol/icon.png": b"shaded", "kashkol/mine.png": b"mine"})
        self.install(yes=True)
        self.assertFalse((self.root / "kashkol/icon.png").exists())
        self.assertEqual((self.root / "kashkol/mine.png").read_bytes(), b"mine")
        self.assertIn("kashkol/icon.png", tree(self.saved()[0] / "files"))

    def test_update_keeps_and_backs_up_reading_data(self) -> None:
        mine = {
            "kashkol/bin/kashkol": b"old program",
            "kashkol/bin/dropped": b"x",
            "kashkol/data/store/done": b"mine",
            "kashkol/settings": b"night",
        }
        fill(self.root, mine)
        self.install(yes=True)
        self.assertEqual(tree(self.saved()[0] / "files"), mine)
        now = tree(self.root)
        self.assertEqual(now["kashkol/data/store/done"], b"mine")
        self.assertEqual(now["kashkol/settings"], b"night")
        self.assertNotIn("kashkol/bin/dropped", now)
        self.assertOthersUntouched()

    def test_a_sleep_picture_is_added_and_no_picture_is_ever_touched(self) -> None:
        fill(self.package, {other: b"ours" for other in SLEEP_PICTURES})
        name = "kashkol/sleep/kashkol-frame.png"
        mine = {"kashkol/sleep/mine.png": b"the owner's own"}
        fill(self.root, mine)

        def folder() -> dict[str, bytes]:
            return {k: v for k, v in tree(self.root).items() if "/sleep/" in k}

        self.install(yes=True)
        ours = {other: b"ours" for other in SLEEP_PICTURES}
        self.assertEqual(folder(), {**mine, **ours})
        mine.update(ours)
        mine[name] = b"the owner's own of this name"
        fill(self.root, mine)
        self.install(yes=True)
        self.assertEqual(folder(), mine)
        for saved in self.saved():
            self.assertNotIn("/sleep/", str(tree(saved / "files").keys()))
        install.restore(str(self.saved()[0]), yes=True, path=str(self.root), backups=self.backups)
        install.remove(yes=True, path=str(self.root), backups=self.backups)
        self.assertEqual(folder(), mine)

    def test_update_takes_away_the_old_fonts_and_nothing_else(self) -> None:
        old = {name: b"old font" for name in OLD_FONTS}
        kept = {
            "kashkol/data/store/done": b"mine",
            "kashkol/settings": b"night",
            "kashkol/kashkol.log": b"log",
            "kashkol/layout": b"layout",
            "kashkol/fonts/Mine.ttf": b"the owner's own",
            "kashkol/fonts/KashkolSerif-Light.ttf": b"the owner's own",
            "fonts/KashkolSerif-Regular.ttf": b"the owner's own",
            "koreader/fonts/KashkolSerif-Regular.ttf": b"koreader's",
        }
        fill(self.root, {**PROGRAM, **old, **kept})
        self.assertIn("Delete 5 program files", self.install())
        self.install(yes=True)
        saved = tree(self.saved()[0] / "files")
        self.assertEqual({name: saved[name] for name in old}, old)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM, **kept})

    def test_old_fonts_stay_if_the_new_ones_do_not_arrive(self) -> None:
        old = {name: b"old font" for name in OLD_FONTS}
        fill(self.root, old)
        with mock.patch.object(install, "digest", side_effect=["a", "b"] * 99):
            with self.assertRaises(Problem):
                self.install(yes=True)
        for name in old:
            self.assertEqual((self.root / name).read_bytes(), b"old font")

    def test_restore_and_remove_leave_the_owners_fonts(self) -> None:
        self.install(yes=True)
        self.install(yes=True)
        mine = {"kashkol/fonts/Mine.ttf": b"the owner's own"}
        fill(self.root, mine)
        install.restore(str(self.saved()[-1]), yes=True, backups=self.backups)
        self.assertEqual((self.root / "kashkol/fonts/Mine.ttf").read_bytes(), b"the owner's own")
        self.assertIn("kashkol/fonts/Mine.ttf", install.remove(yes=True, backups=self.backups))
        self.assertEqual(tree(self.root), {**OTHERS, **mine})

    def test_package_with_a_foreign_file(self) -> None:
        for name in (
            "koreader/fbink",
            "documents/book.sh",
            "kashkol/settings",
            "kashkol/data/x",
            "extensions/other/x",
        ):
            fill(self.package, {name: b"no"})
            with self.assertRaises(Problem, msg=name):
                self.install(yes=True)
            (self.package / name).unlink()
        self.assertEqual(tree(self.root), OTHERS)

    def test_links(self) -> None:
        (self.package / "kashkol/fonts/B.ttf").symlink_to("/etc/hosts")
        with self.assertRaises(Problem):
            self.install(yes=True)
        (self.package / "kashkol/fonts/B.ttf").unlink()
        (self.root / "kashkol").symlink_to(self.root / "koreader")
        with self.assertRaises(Problem):
            self.install(yes=True)
        self.assertOthersUntouched()

    def test_too_little_space(self) -> None:
        usage = shutil.disk_usage(self.root)._replace(free=1024)
        with mock.patch.object(shutil, "disk_usage", return_value=usage):
            with self.assertRaises(Problem):
                self.install(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_cable_pulled_in_the_middle(self) -> None:
        old = {name: b"old" for name in PROGRAM}
        fill(self.root, old)
        real = shutil.copyfileobj
        count: list[int] = []

        def fail(read: IO[bytes], write: IO[bytes], length: int = 0) -> None:
            if str(self.root) in write.name:
                count.append(1)
                if len(count) == 3:
                    write.write(b"ha")
                    raise OSError(errno.EIO, "Input/output error")
            real(read, write, length)

        with mock.patch.object(shutil, "copyfileobj", fail):
            with self.assertRaisesRegex(Problem, "after 2 of 9"):
                self.install(yes=True)
        now = tree(self.root)
        # Every file is whole, the old one or the new one.
        for name in PROGRAM:
            self.assertIn(now[name], (b"old", PROGRAM[name]))
        self.assertFalse([n for n in now if n.endswith(".part")])
        self.assertOthersUntouched()
        self.install(yes=True)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})


class RestoreAndRemove(Case):
    def test_restore(self) -> None:
        old = {name: b"old" for name in PROGRAM if name != "kashkol/fonts/Mutala-Regular.ttf"}
        old["kashkol/data/note"] = b"then"
        fill(self.root, old)
        self.install(yes=True)
        backup = str(self.saved()[0])
        (self.root / "kashkol/data/note").write_bytes(b"now")
        install.restore(backup, yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, **old, "kashkol/data/note": b"now"})
        install.restore(backup, yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root)["kashkol/data/note"], b"then")

    def test_damaged_or_foreign_backup(self) -> None:
        fill(self.root, {"kashkol/bin/kashkol": b"old"})
        self.install(yes=True)
        backup = self.saved()[0]
        (backup / "files/kashkol/bin/kashkol").write_bytes(b"bad")
        with self.assertRaises(Problem):
            install.restore(str(backup), yes=True, backups=self.backups)
        (backup / "backup.json").write_text('{"files": {"koreader/fbink": "0"}}')
        with self.assertRaises(Problem):
            install.restore(str(backup), yes=True, backups=self.backups)

    def test_backup_list_that_is_none(self) -> None:
        self.backups.mkdir()
        for text in ('{"files": []}', '{"files": 1}', "[]", "1", "null"):
            (self.backups / "backup.json").write_text(text)
            with self.assertRaisesRegex(Problem, "not a backup", msg=text):
                install.restore(str(self.backups), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)

    def test_remove(self) -> None:
        self.install(yes=True)
        fill(
            self.root,
            {"kashkol/data/note": b"mine", "kashkol/cache/c": b"c", "kashkol/kashkol.log": b"log"},
        )
        install.remove(yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, "kashkol/data/note": b"mine"})
        install.remove(yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)
        self.assertFalse((self.root / "kashkol").exists())


class PrivateKey(unittest.TestCase):
    def test_only_the_keys_the_kindle_made_for_itself(self) -> None:
        for name in ("dropbear_ed25519_host_key", "dropbear_rsa_host_key"):
            self.assertTrue(install.is_private_key(f"kashkol/ssh/{name}"), name)
        for path in (
            "kashkol/ssh/authorized_keys",
            "kashkol/ssh/dropbear_rsa_host_key.pub",
            "kashkol/data/notes_host_key",
            "kashkol/ssh_host_key",
        ):
            self.assertFalse(install.is_private_key(path), path)

    def test_a_backup_never_holds_one(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            keys = {"kashkol/ssh/authorized_keys": b"made up"}
            fill(base / "kindle", {**keys, "kashkol/ssh/dropbear_rsa_host_key": b"made up"})
            saved = install.backup(base / "kindle", base / "backups")
            self.assertEqual(tree(saved / "files"), keys)


class RemoveData(Case):
    def test_only_what_is_backed_up_goes(self) -> None:
        self.install(yes=True)
        data = {"kashkol/data/store/done": b"mine", "kashkol/settings": b"night"}
        theirs = {
            "kashkol/screensavers/a.png": b"a picture",
            "kashkol/my-font.ttf": b"font",
            "extensions/kashkol/note.txt": b"note",
        }
        fill(
            self.root,
            {
                **data,
                **theirs,
                "kashkol/cache/c": b"c",
                "kashkol/pages/p": b"p",
                "kashkol/layout": b"l",
                "kashkol/kashkol.log": b"log",
            },
        )
        result = install.remove(yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, **theirs})
        for name in theirs:
            self.assertIn(name, result)
        self.assertEqual(tree(self.saved()[-1] / "files"), {**PROGRAM, **data})

    def test_others_are_named_and_reading_data_is_not(self) -> None:
        self.install(yes=True)
        fill(self.root, {"kashkol/data/note": b"mine", "kashkol/my-font.ttf": b"font"})
        result = install.remove(yes=True, backups=self.backups)
        self.assertIn("kashkol/my-font.ttf", result)
        self.assertNotIn("kashkol/data/note", result)


RELEASE = Path(__file__).resolve().parents[1] / "release.sh"


class Releases(Case):
    """release.sh, and a server here that stands in for GitHub."""

    def setUp(self) -> None:
        super().setUp()
        self.web = self.base / "web"
        self.web.mkdir()
        self.asked: list[tuple[str, dict[str, str]]] = []
        asked = self.asked

        class Handler(http.server.SimpleHTTPRequestHandler):
            def log_message(self, format: str, *args: object) -> None:  # noqa: A002
                pass

            def do_GET(self) -> None:
                asked.append((self.path, dict(self.headers)))
                super().do_GET()

        handler = functools.partial(Handler, directory=str(self.web))
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f"http://127.0.0.1:{server.server_address[1]}"
        for name, value in (("API", f"{self.url}/releases.json"), ("SCHEMES", ("http",))):
            patch = mock.patch.object(kashkol_package, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.releases: list[dict[str, object]] = []
        self.publish()

    def make(self, version: str, out: Path, *more: Path) -> subprocess.CompletedProcess[str]:
        if not (self.package / PACKAGE_NOTE).is_file():
            self.built_for("cortex-a9")
        return subprocess.run(
            ["sh", str(RELEASE), version, str(self.package), *map(str, more), "--out", str(out)],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )

    def add(self, version: str, *, prerelease: bool = False, day: int = 1) -> Path:
        folder = self.web / version
        done = self.make(version, folder)
        self.assertEqual(done.returncode, 0, done.stderr)
        name = f"kashkol-{version}-kindle-{A9.slug}.zip"
        self.list_release(version, [name, "SHA256SUMS"], prerelease=prerelease, day=day)
        return folder / name

    def list_release(
        self, version: str, names: list[str], *, prerelease: bool = False, day: int = 1
    ) -> None:
        assets = [{"name": n, "browser_download_url": f"{self.url}/{version}/{n}"} for n in names]
        self.releases.append(
            {
                "tag_name": f"v{version}",
                "prerelease": prerelease,
                "draft": False,
                "published_at": f"2030-01-{day:02}",
                "assets": assets,
            }
        )
        self.publish()

    def publish(self) -> None:
        (self.web / "releases.json").write_text(json.dumps(self.releases))

    def fetched(self, *, yes: bool = False, pre: bool = False, release: str | None = None) -> str:
        return install.install(yes=yes, pre=pre, release=release, backups=self.backups)

    def test_release_is_the_same_each_time(self) -> None:
        first = self.add("0.1.0")
        (self.package / "kashkol/bin/kashkol").touch()
        (self.package / "kashkol/._litter").write_bytes(b"x")
        self.assertEqual(self.make("0.1.0", self.base / "again").returncode, 0)
        self.assertEqual(first.read_bytes(), (self.base / "again" / first.name).read_bytes())
        with zipfile.ZipFile(first) as zipped:
            names = zipped.namelist()
            self.assertIn(b"tag v0.1.0", zipped.read("INSTALL.txt"))
        self.assertEqual(
            {n.split("/")[0] for n in names},
            {
                "INSTALL.txt",
                "1-copy-to-Kindle-root",
                "2-copy-into-extensions",
                "3-copy-into-documents",
            },
        )
        self.assertFalse([n for n in names if "._" in n])

    def test_release_refuses_a_home_path(self) -> None:
        fill(self.package, {"kashkol/bin/kashkol": str(Path.home()).encode() + b"/x"})
        done = self.make("0.1.0", self.base / "out")
        self.assertNotEqual(done.returncode, 0)
        self.assertFalse((self.base / "out").exists())

    def test_no_release_yet(self) -> None:
        with self.assertRaisesRegex(Problem, "no release of Kashkol for this Kindle yet"):
            self.fetched(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_download_plan_then_install(self) -> None:
        self.add("0.1.0", day=1)
        self.add("0.2.0", day=2)
        self.add("0.3.0-beta", prerelease=True, day=3)
        self.asked.clear()
        plan = self.fetched()
        self.assertIn("--yes --release v0.2.0", plan)
        self.assertEqual(tree(self.root), OTHERS)
        for _, headers in self.asked:
            self.assertEqual(headers["User-Agent"], "kashkol-installer")
            self.assertNotIn("Cookie", headers)
            self.assertNotIn("Authorization", headers)
        self.fetched(yes=True, release="v0.2.0")
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM, PACKAGE_NOTE: note_of(A9)})
        self.assertIn("v0.3.0-beta", self.fetched(pre=True))

    def test_zip_file(self) -> None:
        archive = self.add("0.1.0")
        install.install(str(archive), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM, PACKAGE_NOTE: note_of(A9)})

    def test_each_processor_has_its_zip(self) -> None:
        a53 = self.base / "a53"
        fill(a53, {**PROGRAM, PACKAGE_NOTE: b"processor=cortex-a53\n"})
        a53_program = {"kashkol/bin/kashkol": b"a53 program"}
        fill(a53, a53_program)
        folder = self.web / "0.1.0"
        done = self.make("0.1.0", folder, a53)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("no package for cortex-a7", done.stdout)
        zips = [f"kashkol-0.1.0-kindle-{g.slug}.zip" for g in (A9, A53)]
        self.list_release("0.1.0", [*zips, "SHA256SUMS"])
        self.kindle.model_code = "2BJ"
        install.install(yes=True, model="Paperwhite 5 (2021)", backups=self.backups)
        self.assertEqual((self.root / "kashkol/bin/kashkol").read_bytes(), b"a53 program")
        self.kindle.model_code = "11M"
        with self.assertRaisesRegex(Problem, "for this Kindle"):
            install.install(yes=True, model="Oasis 3 (2019)", backups=self.backups)

    def test_the_first_betas_zip_is_for_the_paperwhite_4_only(self) -> None:
        folder = self.web / "0.1.0"
        done = self.make("0.1.0", folder)
        self.assertEqual(done.returncode, 0, done.stderr)
        new = folder / f"kashkol-0.1.0-kindle-{A9.slug}.zip"
        old = "kashkol-kindle-0.1.0.zip"
        new.rename(folder / old)
        sums = (folder / "SHA256SUMS").read_text().replace(new.name, old)
        (folder / "SHA256SUMS").write_text(sums)
        self.list_release("0.1.0", [old, "SHA256SUMS"])
        self.assertIn(old, self.fetched())
        self.kindle.model_code = "0G1"
        with self.assertRaisesRegex(Problem, "no release"):
            self.fetched()

    def test_wrong_checksum(self) -> None:
        archive = self.add("0.1.0")
        archive.write_bytes(archive.read_bytes() + b"x")
        with self.assertRaisesRegex(Problem, "checksum"):
            self.fetched(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_too_large(self) -> None:
        self.add("0.1.0")
        with mock.patch.object(kashkol_package, "MAX_ZIP", 100):
            with self.assertRaisesRegex(Problem, "larger"):
                self.fetched(yes=True)

    def test_plain_http_is_refused(self) -> None:
        with mock.patch.object(kashkol_package, "SCHEMES", ("https",)):
            with self.assertRaisesRegex(Problem, "HTTPS"):
                self.fetched(yes=True)
        self.assertEqual(self.asked, [])

    def test_bad_zips(self) -> None:
        good = "1-copy-to-Kindle-root/kashkol/kashkol.sh"
        link = zipfile.ZipInfo("1-copy-to-Kindle-root/kashkol/bin/link")
        link.external_attr = 0o120777 << 16
        archive = self.base / "bad.zip"
        for entry in (
            "../x",
            "/etc/x",
            "documents/kashkol.sh",
            "1-copy-to-Kindle-root/koreader/x",
            "1-copy-to-Kindle-root/kashkol/../../x",
            "1-copy-to-Kindle-root/kashkol/data/x",
            "3-copy-into-documents/book.sh",
            link,
        ):
            with zipfile.ZipFile(archive, "w") as zipped:
                zipped.writestr(good, b"x")
                zipped.writestr(entry, b"x")
            with self.assertRaisesRegex(Problem, "refused", msg=str(entry)):
                install.install(str(archive), yes=True, backups=self.backups)
        for name, limit in (("MAX_FILES", 1), ("MAX_UNPACKED", 1)):
            with mock.patch.object(kashkol_package, name, limit):
                with self.assertRaisesRegex(Problem, "refused"):
                    install.install(str(archive), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)

    def test_damaged_zip(self) -> None:
        name = "1-copy-to-Kindle-root/kashkol/kashkol.sh"
        archive = self.base / "damaged.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zipped:
            zipped.writestr(name, b"x" * 1000)
        data = bytearray(archive.read_bytes())
        start = 30 + len(name)  # The compressed bytes follow the local header.
        data[start : start + 4] = b"\xff" * 4
        archive.write_bytes(bytes(data))
        with self.assertRaisesRegex(Problem, "refused"):
            install.install(str(archive), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)

    def test_download_that_breaks_off(self) -> None:
        broken = http.client.IncompleteRead(b"")
        with mock.patch.object(urllib.request, "urlopen", side_effect=broken):
            with self.assertRaisesRegex(Problem, "No connection"):
                self.fetched(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_mcp_downloads_without_a_package(self) -> None:
        self.add("0.1.0")
        result = ask("tools/call", {"name": "kindle_install", "arguments": {}})
        self.assertIn("release v0.1.0", text_of(result))
        self.assertEqual(tree(self.root), OTHERS)


class Mcp(Case):
    def call(self, name: str, **arguments: object) -> dict[str, object]:
        return ask("tools/call", {"name": name, "arguments": arguments})

    def test_install_needs_confirm(self) -> None:
        for confirm in (None, False, "true", 1):
            result = self.call("kindle_install", package=str(self.package), confirm=confirm)
            self.assertIn("Nothing was changed", text_of(result))
        self.assertEqual(tree(self.root), OTHERS)
        defaults = install.install.__kwdefaults__
        assert defaults is not None
        with mock.patch.object(
            install.install, "__kwdefaults__", {**defaults, "backups": self.backups}
        ):
            # Also for the tested model, the confirmed name must be given.
            for model in (None, "Paperwhite 3 (2015)"):
                result = self.call(
                    "kindle_install", package=str(self.package), confirm=True, model=model
                )
                self.assertTrue(result["isError"], result)
            self.assertEqual(tree(self.root), OTHERS)
            result = self.call(
                "kindle_install",
                package=str(self.package),
                confirm=True,
                model="Paperwhite 4 (2018)",
            )
        self.assertFalse(result["isError"], result)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_arguments_that_are_no_object(self) -> None:
        for params in ([1], {"name": "kindle_restore", "arguments": [1]}):
            self.assertTrue(ask("tools/call", params)["isError"])

    def test_over_a_pipe(self) -> None:
        lines = [
            '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}',
            '{"jsonrpc":"2.0","method":"notifications/initialized"}',
            '{"jsonrpc":"2.0","id":2,"method":"tools/list"}',
            "not json",
        ]
        out = subprocess.run(
            [sys.executable, install_mcp.__file__],
            input="\n".join(lines) + "\n",
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        ).stdout.splitlines()
        self.assertEqual(len(out), 3)
        self.assertIn("kindle_restore", out[1])


class Detection(unittest.TestCase):
    def test_macos_drivers_do_not_take_the_model_away(self) -> None:
        def node(**more: object) -> dict[str, object]:
            return {"idVendor": install.AMAZON, **more}

        driver = node(IORegistryEntryChildren=[{"BSD Name": "disk9"}])
        interface = node(kUSBSerialNumberString="x", IORegistryEntryChildren=[driver])
        registry = plistlib.dumps(
            [
                node(
                    **{
                        "USB Serial Number": "G000PP0000000000",
                        "IORegistryEntryChildren": [interface],
                    }
                )
            ]
        )
        mounts = "/dev/disk9 on /Volumes/Kindle (msdos, local, fskit)\n"

        def run(command: list[str], **_: object) -> subprocess.CompletedProcess[object]:
            out = registry if command[0] == "ioreg" else mounts
            return subprocess.CompletedProcess(command, 0, out)

        with mock.patch.object(subprocess, "run", run):
            found = install._find_macos()
        self.assertEqual(found, [install.Kindle(Path("/Volumes/Kindle"), "0PP")])

    def test_macos_takes_only_a_drive_of_amazons(self) -> None:
        def device(vendor: int, disk: str) -> dict[str, object]:
            return {
                "idVendor": vendor,
                "USB Serial Number": "G000T00000000000",
                "IORegistryEntryChildren": [{"BSD Name": disk}],
            }

        registry = plistlib.dumps([device(install.AMAZON, "disk9"), device(1, "disk8")])
        mounts = (
            "/dev/disk8 on /Volumes/Stick (msdos, local)\n"
            "/dev/disk9 on /Volumes/Kindle (msdos, local, fskit)\n"
        )

        def run(command: list[str], **_: object) -> subprocess.CompletedProcess[object]:
            out = registry if command[0] == "ioreg" else mounts
            return subprocess.CompletedProcess(command, 0, out)

        with mock.patch.object(subprocess, "run", run):
            found = install._find_macos()
        self.assertEqual(found, [install.Kindle(Path("/Volumes/Kindle"), "0T0")])


if __name__ == "__main__":
    unittest.main()
