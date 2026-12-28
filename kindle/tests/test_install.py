"""Tests of install.py. The Kindle is a temporary folder; no drive is touched.

    python3 -m unittest discover -s kindle/tests
"""

import errno
import hashlib
import http.server
import json
import plistlib
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import install  # noqa: E402
import install_mcp  # noqa: E402

PROGRAM = {
    "kashkol/bin/kashkol": b"new program",
    "kashkol/kashkol.sh": b"new launcher",
    "kashkol/fonts/Mutala-Regular.ttf": b"font",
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


def fill(base, files):
    for name, data in files.items():
        (base / name).parent.mkdir(parents=True, exist_ok=True)
        (base / name).write_bytes(data)


def tree(base):
    return {p.relative_to(base).as_posix(): p.read_bytes()
            for p in sorted(base.rglob("*")) if p.is_file()}


class Case(unittest.TestCase):
    def setUp(self):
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

    def install(self, **options):
        return install.install(str(self.package), backups=self.backups, **options)

    def saved(self):
        return sorted(self.backups.iterdir())

    def assertOthersUntouched(self):
        now = tree(self.root)
        self.assertEqual({k: now.get(k) for k in OTHERS}, OTHERS)


class Check(Case):
    def test_target_kindle(self):
        before = tree(self.root)
        result = install.check()
        self.assertEqual(result["support"], install.MAIN)
        self.assertEqual(result["problems"], [])
        self.assertFalse(result["kashkol_installed"])
        self.assertEqual(tree(self.root), before)

    def test_states(self):
        self.kindle.model_code = "2BJ"
        self.assertEqual(install.check()["support"], install.NOT_TESTED)
        self.kindle.model_code = None
        self.assertEqual(install.check()["support"], install.NOT_TESTED)
        self.kindle.model_code = "3H2"
        self.assertEqual(install.check()["support"], install.NOT_SUPPORTED)
        self.kindle.model_code = "0PP"
        (self.root / "system/version.txt").write_text("Kindle 5.16.2.1.1")
        self.assertEqual(install.check()["support"], install.NOT_TESTED)

    def test_model_code_is_all_that_is_kept_of_a_serial(self):
        self.assertEqual(install.model_code("G000PP0000000000"), "0PP")
        self.assertEqual(install.model_code("B0D4000000000000"), "D4")

    def test_without_kual_or_koreader(self):
        shutil.rmtree(self.root / "extensions")
        shutil.rmtree(self.root / "koreader")
        self.assertEqual(len(install.check()["problems"]), 2)
        with self.assertRaises(install.Problem):
            self.install(yes=True)
        self.assertFalse((self.root / "kashkol").exists())

    def test_no_kindle(self):
        with mock.patch.object(install, "find_kindles", lambda: []):
            with self.assertRaises(install.Problem):
                install.check()
        with self.assertRaises(install.Problem):
            install.check(str(self.base))


class Install(Case):
    def test_only_a_plan_without_yes(self):
        before = tree(self.root)
        self.assertIn("Nothing was changed", self.install())
        self.assertEqual(tree(self.root), before)
        self.assertFalse(self.backups.exists())

    def test_fresh(self):
        self.install(yes=True)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_the_old_cover_goes_and_only_it(self):
        fill(self.root, {"kashkol/icon.png": b"shaded", "kashkol/mine.png": b"mine"})
        self.install(yes=True)
        self.assertFalse((self.root / "kashkol/icon.png").exists())
        self.assertEqual((self.root / "kashkol/mine.png").read_bytes(), b"mine")
        self.assertIn("kashkol/icon.png", tree(self.saved()[0] / "files"))

    def test_update_keeps_and_backs_up_reading_data(self):
        mine = {"kashkol/bin/kashkol": b"old program", "kashkol/bin/dropped": b"x",
                "kashkol/data/store/done": b"mine", "kashkol/settings": b"night"}
        fill(self.root, mine)
        self.install(yes=True)
        self.assertEqual(tree(self.saved()[0] / "files"), mine)
        now = tree(self.root)
        self.assertEqual(now["kashkol/data/store/done"], b"mine")
        self.assertEqual(now["kashkol/settings"], b"night")
        self.assertNotIn("kashkol/bin/dropped", now)
        self.assertOthersUntouched()

    def test_a_sleep_picture_is_added_and_no_picture_is_ever_touched(self):
        fill(self.package, {other: b"ours" for other in install.SLEEP_PICTURES})
        name = "kashkol/sleep/kashkol-frame.png"
        mine = {"kashkol/sleep/mine.png": b"the owner's own"}
        fill(self.root, mine)
        folder = lambda: {k: v for k, v in tree(self.root).items() if "/sleep/" in k}
        self.install(yes=True)
        ours = {other: b"ours" for other in install.SLEEP_PICTURES}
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

    def test_update_takes_away_the_old_fonts_and_nothing_else(self):
        old = {name: b"old font" for name in install.OLD_FONTS}
        kept = {"kashkol/data/store/done": b"mine", "kashkol/settings": b"night",
                "kashkol/kashkol.log": b"log", "kashkol/layout": b"layout",
                "kashkol/fonts/Mine.ttf": b"the owner's own",
                "kashkol/fonts/KashkolSerif-Light.ttf": b"the owner's own",
                "fonts/KashkolSerif-Regular.ttf": b"the owner's own",
                "koreader/fonts/KashkolSerif-Regular.ttf": b"koreader's"}
        fill(self.root, {**PROGRAM, **old, **kept})
        self.assertIn("Delete 5 program files", self.install())
        self.install(yes=True)
        saved = tree(self.saved()[0] / "files")
        self.assertEqual({name: saved[name] for name in old}, old)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM, **kept})

    def test_old_fonts_stay_if_the_new_ones_do_not_arrive(self):
        old = {name: b"old font" for name in install.OLD_FONTS}
        fill(self.root, old)
        with mock.patch.object(install, "digest", side_effect=["a", "b"] * 99):
            with self.assertRaises(install.Problem):
                self.install(yes=True)
        for name in old:
            self.assertEqual((self.root / name).read_bytes(), b"old font")

    def test_restore_and_remove_leave_the_owners_fonts(self):
        self.install(yes=True)
        self.install(yes=True)
        mine = {"kashkol/fonts/Mine.ttf": b"the owner's own"}
        fill(self.root, mine)
        install.restore(str(self.saved()[-1]), yes=True, backups=self.backups)
        self.assertEqual((self.root / "kashkol/fonts/Mine.ttf").read_bytes(), b"the owner's own")
        self.assertIn("kashkol/fonts/Mine.ttf", install.remove(yes=True, backups=self.backups))
        self.assertEqual(tree(self.root), {**OTHERS, **mine})

    def test_other_model_needs_the_word(self):
        self.kindle.model_code = "2BJ"
        with self.assertRaises(install.Problem):
            self.install(yes=True)
        self.install(yes=True, untested_model=True)
        self.assertIn("kashkol/bin/kashkol", tree(self.root))

    def test_colour_is_refused_even_with_the_word(self):
        self.kindle.model_code = "3H2"
        with self.assertRaises(install.Problem):
            self.install(yes=True, untested_model=True)
        self.assertFalse((self.root / "kashkol").exists())

    def test_package_with_a_foreign_file(self):
        for name in ("koreader/fbink", "documents/book.sh", "kashkol/settings",
                     "kashkol/data/x", "extensions/other/x"):
            fill(self.package, {name: b"no"})
            with self.assertRaises(install.Problem, msg=name):
                self.install(yes=True)
            (self.package / name).unlink()
        self.assertEqual(tree(self.root), OTHERS)

    def test_links(self):
        (self.package / "kashkol/fonts/B.ttf").symlink_to("/etc/hosts")
        with self.assertRaises(install.Problem):
            self.install(yes=True)
        (self.package / "kashkol/fonts/B.ttf").unlink()
        (self.root / "kashkol").symlink_to(self.root / "koreader")
        with self.assertRaises(install.Problem):
            self.install(yes=True)
        self.assertOthersUntouched()

    def test_too_little_space(self):
        usage = shutil.disk_usage(self.root)._replace(free=1024)
        with mock.patch.object(install.shutil, "disk_usage", lambda _: usage):
            with self.assertRaises(install.Problem):
                self.install(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_cable_pulled_in_the_middle(self):
        old = {name: b"old" for name in PROGRAM}
        fill(self.root, old)
        real = shutil.copyfileobj
        count = []

        def fail(read, write, *rest):
            if str(self.root) in write.name:
                count.append(1)
                if len(count) == 3:
                    write.write(b"ha")
                    raise OSError(errno.EIO, "Input/output error")
            real(read, write, *rest)

        with mock.patch.object(install.shutil, "copyfileobj", fail):
            with self.assertRaisesRegex(install.Problem, "after 2 of 6"):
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
    def test_restore(self):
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

    def test_damaged_or_foreign_backup(self):
        fill(self.root, {"kashkol/bin/kashkol": b"old"})
        self.install(yes=True)
        backup = self.saved()[0]
        (backup / "files/kashkol/bin/kashkol").write_bytes(b"bad")
        with self.assertRaises(install.Problem):
            install.restore(str(backup), yes=True, backups=self.backups)
        (backup / "backup.json").write_text('{"files": {"koreader/fbink": "0"}}')
        with self.assertRaises(install.Problem):
            install.restore(str(backup), yes=True, backups=self.backups)

    def test_remove(self):
        self.install(yes=True)
        fill(self.root, {"kashkol/data/note": b"mine", "kashkol/cache/c": b"c",
                         "kashkol/kashkol.log": b"log"})
        install.remove(yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, "kashkol/data/note": b"mine"})
        install.remove(yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)
        self.assertFalse((self.root / "kashkol").exists())


class RemoveData(Case):
    def test_only_what_is_backed_up_goes(self):
        self.install(yes=True)
        data = {"kashkol/data/store/done": b"mine", "kashkol/settings": b"night"}
        theirs = {"kashkol/screensavers/a.png": b"a picture", "kashkol/my-font.ttf": b"font",
                  "extensions/kashkol/note.txt": b"note"}
        fill(self.root, {**data, **theirs, "kashkol/cache/c": b"c", "kashkol/pages/p": b"p",
                         "kashkol/layout": b"l", "kashkol/kashkol.log": b"log"})
        result = install.remove(yes=True, data=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, **theirs})
        for name in theirs:
            self.assertIn(name, result)
        self.assertEqual(tree(self.saved()[-1] / "files"), {**PROGRAM, **data})

    def test_others_are_named_and_reading_data_is_not(self):
        self.install(yes=True)
        fill(self.root, {"kashkol/data/note": b"mine", "kashkol/my-font.ttf": b"font"})
        result = install.remove(yes=True, backups=self.backups)
        self.assertIn("kashkol/my-font.ttf", result)
        self.assertNotIn("kashkol/data/note", result)


RELEASE = Path(__file__).resolve().parents[1] / "release.sh"


class Releases(Case):
    """release.sh, and a server here that stands in for GitHub."""

    def setUp(self):
        super().setUp()
        self.web = self.base / "web"
        self.web.mkdir()
        self.asked = []
        case = self

        class Handler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *args):
                super().__init__(*args, directory=str(case.web))

            def log_message(self, *args):
                pass

            def do_GET(self):
                case.asked.append((self.path, dict(self.headers)))
                super().do_GET()

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f"http://127.0.0.1:{server.server_address[1]}"
        for name, value in (("API", f"{self.url}/releases.json"), ("SCHEMES", ("http",))):
            patch = mock.patch.object(install, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.releases = []
        self.publish()

    def make(self, version, out):
        return subprocess.run(
            ["sh", str(RELEASE), version, str(self.package), str(out)],
            capture_output=True, text=True, timeout=60,
        )

    def add(self, version, prerelease=False, day=1):
        folder = self.web / version
        done = self.make(version, folder)
        self.assertEqual(done.returncode, 0, done.stderr)
        assets = [{"name": n, "browser_download_url": f"{self.url}/{version}/{n}"}
                  for n in (f"kashkol-kindle-{version}.zip", "SHA256SUMS")]
        self.releases.append({"tag_name": f"v{version}", "prerelease": prerelease,
                              "draft": False, "published_at": f"2030-01-{day:02}",
                              "assets": assets})
        self.publish()
        return folder / f"kashkol-kindle-{version}.zip"

    def publish(self):
        (self.web / "releases.json").write_text(json.dumps(self.releases))

    def fetched(self, **options):
        return install.install(backups=self.backups, **options)

    def test_release_is_the_same_each_time(self):
        first = self.add("0.1.0")
        (self.package / "kashkol/bin/kashkol").touch()
        (self.package / "kashkol/._litter").write_bytes(b"x")
        self.assertEqual(self.make("0.1.0", self.base / "again").returncode, 0)
        self.assertEqual(first.read_bytes(), (self.base / "again" / first.name).read_bytes())
        with zipfile.ZipFile(first) as zipped:
            names = zipped.namelist()
            self.assertIn(b"tag v0.1.0", zipped.read("INSTALL.txt"))
        self.assertEqual({n.split("/")[0] for n in names},
                         {"INSTALL.txt", "1-copy-to-Kindle-root",
                          "2-copy-into-extensions", "3-copy-into-documents"})
        self.assertFalse([n for n in names if "._" in n])

    def test_release_refuses_a_home_path(self):
        fill(self.package, {"kashkol/bin/kashkol": str(Path.home()).encode() + b"/x"})
        done = self.make("0.1.0", self.base / "out")
        self.assertNotEqual(done.returncode, 0)
        self.assertFalse((self.base / "out").exists())

    def test_no_release_yet(self):
        with self.assertRaisesRegex(install.Problem, "no release of Kashkol yet"):
            self.fetched(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_download_plan_then_install(self):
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
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})
        self.assertIn("v0.3.0-beta", self.fetched(pre=True))

    def test_zip_file(self):
        archive = self.add("0.1.0")
        install.install(str(archive), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_wrong_checksum(self):
        archive = self.add("0.1.0")
        archive.write_bytes(archive.read_bytes() + b"x")
        with self.assertRaisesRegex(install.Problem, "checksum"):
            self.fetched(yes=True)
        self.assertEqual(tree(self.root), OTHERS)

    def test_too_large(self):
        self.add("0.1.0")
        with mock.patch.object(install, "MAX_ZIP", 100):
            with self.assertRaisesRegex(install.Problem, "larger"):
                self.fetched(yes=True)

    def test_plain_http_is_refused(self):
        with mock.patch.object(install, "SCHEMES", ("https",)):
            with self.assertRaisesRegex(install.Problem, "HTTPS"):
                self.fetched(yes=True)
        self.assertEqual(self.asked, [])

    def test_bad_zips(self):
        good = "1-copy-to-Kindle-root/kashkol/kashkol.sh"
        link = zipfile.ZipInfo("1-copy-to-Kindle-root/kashkol/bin/link")
        link.external_attr = 0o120777 << 16
        for entry in ("../x", "/etc/x", "documents/kashkol.sh", "1-copy-to-Kindle-root/koreader/x",
                      "1-copy-to-Kindle-root/kashkol/../../x", "1-copy-to-Kindle-root/kashkol/data/x",
                      "3-copy-into-documents/book.sh", link):
            archive = self.base / "bad.zip"
            with zipfile.ZipFile(archive, "w") as zipped:
                zipped.writestr(good, b"x")
                zipped.writestr(entry, b"x")
            with self.assertRaisesRegex(install.Problem, "refused", msg=str(entry)):
                install.install(str(archive), yes=True, backups=self.backups)
        for name, limit in (("MAX_FILES", 1), ("MAX_UNPACKED", 1)):
            with mock.patch.object(install, name, limit):
                with self.assertRaisesRegex(install.Problem, "refused"):
                    install.install(str(archive), yes=True, backups=self.backups)
        self.assertEqual(tree(self.root), OTHERS)

    def test_mcp_downloads_without_a_package(self):
        self.add("0.1.0")
        reply = install_mcp.answer({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                    "params": {"name": "kindle_install", "arguments": {}}})
        self.assertIn("release v0.1.0", reply["result"]["content"][0]["text"])
        self.assertEqual(tree(self.root), OTHERS)


class Mcp(Case):
    def call(self, name, **arguments):
        reply = install_mcp.answer({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                    "params": {"name": name, "arguments": arguments}})
        return reply["result"]

    def test_install_needs_confirm(self):
        for confirm in (None, False, "true", 1):
            result = self.call("kindle_install", package=str(self.package), confirm=confirm)
            self.assertIn("Nothing was changed", result["content"][0]["text"])
        self.assertEqual(tree(self.root), OTHERS)
        with mock.patch.object(install.install, "__kwdefaults__",
                               {**install.install.__kwdefaults__, "backups": self.backups}):
            result = self.call("kindle_install", package=str(self.package), confirm=True)
        self.assertFalse(result["isError"], result)
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_over_a_pipe(self):
        lines = [
            '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}',
            '{"jsonrpc":"2.0","method":"notifications/initialized"}',
            '{"jsonrpc":"2.0","id":2,"method":"tools/list"}',
            "not json",
        ]
        out = subprocess.run(
            [sys.executable, install_mcp.__file__], input="\n".join(lines) + "\n",
            capture_output=True, text=True, check=True, timeout=30,
        ).stdout.splitlines()
        self.assertEqual(len(out), 3)
        self.assertIn("kindle_restore", out[1])


class Detection(unittest.TestCase):
    def test_macos_drivers_do_not_take_the_model_away(self):
        node = lambda **more: {"idVendor": install.AMAZON, **more}
        driver = node(IORegistryEntryChildren=[{"BSD Name": "disk9"}])
        interface = node(kUSBSerialNumberString="x", IORegistryEntryChildren=[driver])
        registry = plistlib.dumps([node(**{
            "USB Serial Number": "G000PP0000000000",
            "IORegistryEntryChildren": [interface],
        })])
        mounts = "/dev/disk9 on /Volumes/Kindle (msdos, local, fskit)\n"

        def run(command, **_):
            out = registry if command[0] == "ioreg" else mounts
            return subprocess.CompletedProcess(command, 0, out)

        with mock.patch.object(install.subprocess, "run", run):
            found = install._find_macos()
        self.assertEqual(found, [install.Kindle(Path("/Volumes/Kindle"), "0PP")])

    def test_macos_takes_only_a_drive_of_amazons(self):
        def device(vendor, disk):
            return {"idVendor": vendor, "USB Serial Number": "G000T00000000000",
                    "IORegistryEntryChildren": [{"BSD Name": disk}]}

        registry = plistlib.dumps([device(install.AMAZON, "disk9"), device(1, "disk8")])
        mounts = ("/dev/disk8 on /Volumes/Stick (msdos, local)\n"
                  "/dev/disk9 on /Volumes/Kindle (msdos, local, fskit)\n")

        def run(command, **_):
            out = registry if command[0] == "ioreg" else mounts
            return subprocess.CompletedProcess(command, 0, out)

        with mock.patch.object(install.subprocess, "run", run):
            found = install._find_macos()
        self.assertEqual(found, [install.Kindle(Path("/Volumes/Kindle"), "0T0")])


if __name__ == "__main__":
    unittest.main()
