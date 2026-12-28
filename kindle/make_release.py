#!/usr/bin/env python3
"""Makes the files of a release from a package of package.sh.

It publishes nothing: it prints the command that would. release.sh starts this.
Docs: docs/build.md.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
import zipfile
from collections.abc import Mapping
from pathlib import Path
from typing import Final

# release.sh starts Python isolated, which leaves this folder off the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import install
import kashkol_package as contents
from kashkol_package import Problem

PROG: Final = "release.sh"
KINDLE: Final = Path(__file__).resolve().parent
REPO: Final = KINDLE.parent
VERSION: Final = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?")

# INSTALL.txt of the zip. {repository} and {version} are filled in.
NOTE: Final = """Kashkol for Kindle {version}

Your Kindle must be jailbroken. You also need KUAL and KOReader.
Use Kashkol at your own risk.

INSTALL WITH THE SCRIPT (safe, also for updates)

Get these two files into one folder:
https://raw.githubusercontent.com/{repository}/main/kindle/install.py
https://raw.githubusercontent.com/{repository}/main/kindle/kashkol_package.py
Connect the Kindle. Then run:
    python3 install.py check
    python3 install.py install

INSTALL BY HAND (first installation only)

Do not choose "Replace" at any step. Replace deletes what is in the folder.

1. Connect the Kindle.
2. Look on the Kindle. If it has a folder "kashkol", stop. Use the script.
   That folder holds your reading data.
3. Open "1-copy-to-Kindle-root". Copy the folder "kashkol" to the Kindle.
4. Open "2-copy-into-extensions". Copy the folder "kashkol" into the
   Kindle's "extensions" folder.
5. Open "3-copy-into-documents". Copy the two files into the Kindle's
   "documents" folder.
6. Eject the Kindle.

START AND EXIT

Close KOReader. Turn off the device passcode. Open "Kashkol" in the library.
"Kashkol (no framework)" stops the Kindle interface until you exit. It uses
less memory and takes longer to start and to exit.
To leave Kashkol, open the library. Tap the three dots at the top right.
Tap "Exit Kashkol". Then tap "Exit to Kindle".
If the screen hangs, wait 3 minutes. If nothing happens, hold the power button
for about 40 seconds.

LICENCES AND SOURCE

Kashkol is AGPL v3. The licence texts are in
kashkol/licences. The source of this version is the tag v{version}:
https://github.com/{repository}/tree/v{version}
kindle/crates/mupdf/fetch.sh in the tag names and gets the source of MuPDF.
"""


class Options(argparse.Namespace):
    """What the command line says."""

    version: str = ""
    package: str = ""
    out: str = "."


def note(version: str) -> str:
    """The text of INSTALL.txt."""
    return NOTE.format(repository=contents.REPOSITORY, version=version)


def place_in_zip(relative: str) -> str:
    """Where a file of the package goes in the zip."""
    for start, place in contents.ZIP_PARTS.items():
        if relative == place:
            return start
        if place.endswith("/") and relative.startswith(place):
            return start + relative[len(place) :]
    raise Problem(f"{relative} has no place in the zip")


def read_entries(version: str, package: str) -> dict[str, bytes]:
    """What the zip holds, by name. Refuses a file that names a folder of this machine."""
    entries = {contents.ZIP_NOTE: note(version).encode()}
    for relative in contents.read_package(package):
        data = (Path(package) / relative).read_bytes()
        for private in (str(Path.home()), str(REPO)):
            if private.encode() in data:
                raise Problem(f"{relative} names a folder of this machine.")
        entries[place_in_zip(relative)] = data
    return entries


def write_zip(target: Path, entries: Mapping[str, bytes]) -> None:
    """Writes the zip, with nothing in it that differs from one run to the next."""
    part = target.with_name(target.name + ".part")
    try:
        with zipfile.ZipFile(part, "w") as zipped:
            for entry in sorted(entries):
                info = zipfile.ZipInfo(entry, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 3
                program = entry.endswith(".sh") or "/bin/" in entry
                info.external_attr = (0o100755 if program else 0o100644) << 16
                info.compress_type = zipfile.ZIP_DEFLATED
                zipped.writestr(info, entries[entry])
        part.replace(target)
    finally:
        part.unlink(missing_ok=True)


def git(*arguments: str) -> str:
    """What git says about the repository, empty if it cannot."""
    done = subprocess.run(
        ["git", "-C", str(REPO), *arguments], capture_output=True, text=True, check=False
    )
    return done.stdout.strip()


def publish_command(version: str, archive: Path, checksums: Path) -> str:
    """The command that would publish the release."""
    pre = " --prerelease" if "-" in version else ""
    return (
        f"gh release create v{version} '{archive}' '{checksums}' "
        f"--repo {contents.REPOSITORY} --target {git('rev-parse', 'HEAD') or 'COMMIT'} "
        f"--title 'Kashkol for Kindle {version}' "
        f"--notes 'INSTALL.txt in the zip says how to install.'{pre}"
    )


def make_release(version: str, package: str, out: str) -> str:
    """Writes the zip and SHA256SUMS into `out`, and says what was made."""
    if not VERSION.fullmatch(version):
        raise Problem(f"{version} is not a version such as 0.1.0 or 0.1.0-beta.1")
    entries = read_entries(version, package)
    folder = Path(out)
    folder.mkdir(parents=True, exist_ok=True)
    name = f"kashkol-kindle-{version}.zip"
    archive, checksums = folder / name, folder / "SHA256SUMS"
    write_zip(archive, entries)
    checksums.write_text(f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {name}\n")
    return (
        # INSTALL.txt is not a file of the package.
        f"Made {archive} ({len(entries) - 1} files) and {checksums}.\n"
        "\nCheck that the package was built from this commit and that it is pushed. "
        f"Then run:\n\n{publish_command(version, archive, checksums)}"
    )


def command_line() -> argparse.ArgumentParser:
    """The parser. Options holds the default."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description=(
            "Make a release from PACKAGE, a folder made by package.sh. OUT_FOLDER gets\n"
            "kashkol-kindle-VERSION.zip and SHA256SUMS. The same package gives the same zip.\n"
            "Nothing is published: the command that would is printed."
        ),
        epilog=f"example: kindle/{PROG} 0.1.0 dist release",
    )
    parser.add_argument("version", metavar="VERSION", help="for example 0.1.0 or 0.1.0-beta.1")
    parser.add_argument("package", metavar="PACKAGE", help="a folder made by package.sh")
    parser.add_argument(
        "out", metavar="OUT_FOLDER", nargs="?", help="where to put them (default: here)"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    options = command_line().parse_args(argv, Options())
    try:
        done = make_release(options.version, options.package, options.out or ".")
    except KeyboardInterrupt:
        return 130
    except (Problem, OSError) as error:
        print(f"{PROG}: {error}\n{PROG}: no release was made", file=sys.stderr)
        return 1
    if git("status", "--porcelain", "--untracked-files=no"):
        print(
            "WARNING: the repository has changes. The tag must be the source of the package.",
            file=sys.stderr,
        )
    install.emit(done)
    return 0


if __name__ == "__main__":
    sys.exit(main())
