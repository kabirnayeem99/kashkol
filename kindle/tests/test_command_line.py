"""Tests of the command lines of install.py and install_mcp.py.

python3 -m unittest discover -s kindle/tests
"""

from __future__ import annotations

import contextlib
import hashlib
import io
import os
import shlex
import shutil
import subprocess
import sys
import unittest
import zipfile
from typing import IO, TYPE_CHECKING
from unittest import mock

import test_install
from test_install import OTHERS, PROGRAM, fill, tree

import install
import install_mcp
import make_release

if TYPE_CHECKING:
    from collections.abc import Callable
    from pathlib import Path


def command(*argv: str, main: Callable[[list[str]], int] = install.main) -> tuple[int, str, str]:
    """The exit status, stdout and stderr of a command line, run here."""
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        try:
            status = main(list(argv))
        except SystemExit as stop:
            status = stop.code if isinstance(stop.code, int) else 1
    return status, out.getvalue(), err.getvalue()


class CommandLine(test_install.Case):
    def test_help(self) -> None:
        for argv in ([], ["check"], ["install"], ["restore"], ["remove"]):
            for flag in ("-h", "--help"):
                status, out, err = command(*argv, flag)
                self.assertEqual((status, err), (0, ""), argv)
                self.assertIn("usage: install.py", out)
                self.assertIn("example: install.py", out)
        self.assertEqual(tree(self.root), OTHERS)

    def test_wrong_usage(self) -> None:
        for argv in (
            ["bogus"],
            ["restore"],
            ["check", "folder"],
            ["remove", "folder"],
            ["check", "--yes"],
            ["install", "--data"],
            ["remove", "--model", "Voyage (2014)"],
            ["--yes", "remove"],
        ):
            status, out, err = command(*argv)
            self.assertEqual((status, out), (2, ""), argv)
            self.assertIn("usage: install.py", err)
            self.assertIn("install.py", err.splitlines()[-1])
        self.assertEqual(tree(self.root), OTHERS)

    def test_results_on_stdout(self) -> None:
        for argv in ([], ["check"], ["--kindle", str(self.root)]):
            status, out, err = command(*argv)
            self.assertEqual((status, err), (0, ""), argv)
            self.assertIn("Kashkol already there: no", out)
        where = ["--backups", str(self.backups)]
        for argv in (
            ["install", str(self.package), *where],
            ["--kindle", str(self.root), "install", *where, "--", str(self.package)],
        ):
            status, out, err = command(*argv)
            self.assertEqual((status, err), (0, ""), argv)
            self.assertIn("Nothing was changed", out)
        self.assertEqual(tree(self.root), OTHERS)
        status, out, err = command("install", str(self.package), *where, "--yes")
        self.assertEqual((status, err), (0, ""))
        self.assertEqual(tree(self.root), {**OTHERS, **PROGRAM})

    def test_failure_on_stderr(self) -> None:
        status, out, err = command("restore", str(self.base), "--backups", str(self.backups))
        self.assertEqual((status, out), (1, ""))
        self.assertTrue(err.startswith("install.py: "), err)
        shutil.rmtree(self.root / "koreader")
        status, out, err = command("check")
        self.assertEqual((status, err), (1, ""))
        self.assertIn("PROBLEM", out)

    def test_ctrl_c_while_copying(self) -> None:
        old = {name: b"old" for name in PROGRAM}
        fill(self.root, old)
        real = shutil.copyfileobj
        count: list[int] = []

        def interrupt(read: IO[bytes], write: IO[bytes], length: int = 0) -> None:
            if str(self.root) in write.name:
                count.append(1)
                if len(count) == 3:
                    write.write(b"ha")
                    raise KeyboardInterrupt
            real(read, write, length)

        argv = ["install", str(self.package), "--backups", str(self.backups), "--yes"]
        with mock.patch.object(shutil, "copyfileobj", interrupt):
            status, out, err = command(*argv)
        self.assertEqual((status, out), (130, ""))
        self.assertStopped(err, 2, len(PROGRAM))
        now = tree(self.root)
        for name in PROGRAM:
            self.assertIn(now[name], (b"old", PROGRAM[name]))
        self.assertFalse([n for n in now if n.endswith(".part")])
        self.assertOthersUntouched()

    def assertStopped(self, err: str, done: int, total: int, data: str = "") -> None:  # noqa: N802
        saved = shlex.quote(str(self.saved()[-1]))
        self.assertEqual(
            err,
            f"install.py: Stopped after {done} of {total} files on the Kindle. Repeat the "
            f"command, or restore the backup (install.py restore {saved} --yes{data}), "
            "to put it right.\n",
        )

    def test_ctrl_c_while_deleting(self) -> None:
        self.install(yes=True)
        real = install.drop
        count: list[str] = []

        def interrupt(root: Path, relative: str) -> None:
            count.append(relative)
            if len(count) == 2:
                raise KeyboardInterrupt
            real(root, relative)

        with mock.patch.object(install, "drop", interrupt):
            status, out, err = command("remove", "--data", "--yes", "--backups", str(self.backups))
        self.assertEqual((status, out), (130, ""))
        self.assertStopped(err, 1, len(PROGRAM), " --data")
        self.assertOthersUntouched()

    def test_ctrl_c_while_restoring(self) -> None:
        fill(self.root, {"kashkol/bin/kashkol": b"old"})
        self.install(yes=True)
        backup = str(self.saved()[0])
        argv = ["restore", backup, "--backups", str(self.backups), "--yes"]
        with mock.patch.object(install, "drop", side_effect=KeyboardInterrupt):
            status, out, err = command(*argv)
        self.assertEqual((status, out), (130, ""))
        self.assertStopped(err, 1, len(PROGRAM))

    def test_ctrl_c_before_writing(self) -> None:
        fill(self.root, {"kashkol/bin/kashkol": b"old"})
        before = tree(self.root)
        where = ["--backups", str(self.backups), "--yes"]
        nothing = "install.py: Stopped. Nothing was changed on the Kindle.\n"
        for name, argv in (
            ("read_package", ["install", str(self.package), *where]),
            ("backup", ["install", str(self.package), *where]),
            ("backup", ["remove", *where]),
        ):
            with mock.patch.object(install, name, side_effect=KeyboardInterrupt):
                self.assertEqual(command(*argv), (130, "", nothing), argv)
        self.assertEqual(tree(self.root), before)

    def test_release(self) -> None:
        main = make_release.main
        status, out, err = command("--help", main=main)
        self.assertEqual((status, err), (0, ""))
        self.assertIn("usage: release.sh", out)
        out_folder = str(self.base / "out")
        for argv in ([], ["0.1.0"], ["0.1.0", str(self.package), "--out"], ["--bogus"]):
            status, out, err = command(*argv, main=main)
            self.assertEqual((status, out), (2, ""), argv)
        self.built_for("cortex-a9")
        status, out, err = command("one", str(self.package), "--out", out_folder, main=main)
        self.assertEqual((status, out), (1, ""))
        self.assertIn("release.sh: no release was made", err)
        with mock.patch.object(zipfile.ZipFile, "writestr", side_effect=KeyboardInterrupt):
            argv = ["0.1.0", str(self.package), "--out", out_folder]
            self.assertEqual(command(*argv, main=main), (130, "", ""))
        self.assertEqual(tree(self.base / "out"), {})

    def test_release_with_the_mac_app(self) -> None:
        main = make_release.main
        out_folder = self.base / "out"
        image = self.base / "Kashkol-0.1.0-mac-apple-silicon.dmg"
        argv = ["--mac", str(image), "0.1.0", str(self.package), "--out", str(out_folder)]
        self.built_for("cortex-a9")
        trailer = make_release.IMAGE_TRAILER.ljust(make_release.IMAGE_TRAILER_SIZE, b"\0")

        self.assertEqual(command(*argv, main=main)[0], 1, "there is no such file")
        image.write_bytes(b"not an image")
        status, _, err = command(*argv, main=main)
        self.assertEqual(status, 1)
        self.assertIn("is not a disk image", err)
        image.write_bytes(b"app" + trailer)
        status, _, err = command(*argv[:2], "0.2.0", *argv[3:], main=main)
        self.assertEqual(status, 1)
        self.assertIn("must be named Kashkol-0.2.0-mac-apple-silicon.dmg", err)
        self.assertFalse(out_folder.exists(), "nothing is written for a wrong image")

        status, out, _ = command(*argv, main=main)
        self.assertEqual(status, 0)
        self.assertEqual((out_folder / image.name).read_bytes(), b"app" + trailer)
        checksum = hashlib.sha256(b"app" + trailer).hexdigest()
        self.assertIn(f"{checksum}  {image.name}\n", (out_folder / "SHA256SUMS").read_text())
        self.assertIn(f"'{out_folder / image.name}'", out)
        self.assertIn("docs/install.md#mac", out)

        # An image that already lies in the folder stays as it is
        argv[1] = str(out_folder / image.name)
        self.assertEqual(command(*argv, main=main)[0], 0)
        self.assertEqual((out_folder / image.name).read_bytes(), b"app" + trailer)

    def test_closed_pipe(self) -> None:
        read, write = os.pipe()
        os.close(read)
        err = io.StringIO()
        with os.fdopen(write, "w") as closed:
            with contextlib.redirect_stdout(closed), contextlib.redirect_stderr(err):
                self.assertEqual(install.main(["check"]), 0)
        self.assertEqual(err.getvalue(), "")
        # The same for a process of its own, with what it prints by itself.
        for script, flag in ((install.__file__, "--help"), (install_mcp.__file__, "--version")):
            read, write = os.pipe()
            os.close(read)
            done = subprocess.run(
                [sys.executable, script, flag],
                stdout=write,
                stderr=subprocess.PIPE,
                timeout=30,
                check=False,
            )
            os.close(write)
            self.assertNotIn(b"Traceback", done.stderr)
            self.assertNotIn(b"BrokenPipe", done.stderr)

    def test_downloaded_alone(self) -> None:
        alone = self.base / "alone"
        alone.mkdir()
        shutil.copy(install.__file__, alone)
        done = subprocess.run(
            [sys.executable, "-I", str(alone / "install.py"), "--help"],
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertTrue(done.stderr.startswith("install.py: it needs kashkol_package.py"))

    def test_mcp_server(self) -> None:
        main = install_mcp.main
        status, out, err = command("--help", main=main)
        self.assertEqual((status, err), (0, ""))
        self.assertIn("example:", out)
        status, out, err = command("--version", main=main)
        self.assertEqual((status, out, err), (0, "install_mcp.py 0.1.0\n", ""))
        status, out, err = command("--bogus", main=main)
        self.assertEqual((status, out), (2, ""))
        self.assertIn("usage: install_mcp.py", err)
        with mock.patch.object(
            sys, "stdin", mock.Mock(__iter__=mock.Mock(side_effect=KeyboardInterrupt))
        ):
            self.assertEqual(command(main=main), (130, "", ""))


if __name__ == "__main__":
    unittest.main()
