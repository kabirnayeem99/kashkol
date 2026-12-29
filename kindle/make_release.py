#!/usr/bin/env python3
"""Makes the files of a release from packages of package.sh.

For each processor's package: zips and a KPM package, with the models in their names.

It publishes nothing: it prints the command that would. release.sh starts this.
Docs: docs/build.md.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path
from typing import TYPE_CHECKING, Final

# release.sh starts Python isolated, which leaves this folder off the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import install
import kashkol_models as models
import kashkol_package as contents
from kashkol_package import Problem

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

PROG: Final = "release.sh"
KINDLE: Final = Path(__file__).resolve().parent
REPO: Final = KINDLE.parent
VERSION: Final = re.compile(r"(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.]+)?")
PROGRAM_MODE: Final = 0o755
FILE_MODE: Final = 0o644

# KPM, the Kindle package manager: its manifests are of version 2.
KPM_FORMAT: Final = 2
KPM_ID: Final = "kashkol"
KPM_ABOUT: Final = {
    "name": "Kashkol",
    "author": "Kashkol",
    "description": "A reader for books in English, Bangla and Urdu",
}
# Kindles whose programs use the processor's own floating point: 5.16.3 and later.
KPM_NEEDS: Final[Mapping[str, list[str]]] = {
    "dependencies": [],
    "supported_platforms": ["kindlehf"],
}
KPM_SCRIPTS: Final = ("install.sh", "launch.sh", "uninstall.sh")
# The list `kpm add-repo` reads. KPM cannot tell processors apart, so there is one each.
KPM_REPOSITORY: Final = "kpm-{processor}.json"

# The last bytes of a disk image are its trailer, which starts with these.
IMAGE_TRAILER: Final = b"koly"
IMAGE_TRAILER_SIZE: Final = 512
MAC_GUIDE: Final = "docs/install.md#mac"

# In the zip that is unpacked onto the Kindle. {version} is filled in.
UNPACK_NOTE: Final = """Kashkol for Kindle {version}

This zip is for these Kindles only:
{models}

Unpack this zip onto the Kindle's drive, so that its folders join the ones that
are there. On a Mac or Linux, in a terminal:

    unzip -o {archive} -d /Volumes/Kindle

On Windows: right-click the zip, "Extract All", and choose the Kindle's drive.

DO NOT drag the folders "documents" or "extensions" to the Kindle on a Mac.
Finder then replaces the whole folder, and "documents" holds your books.

Your reading data is not in the zip, so a newer version leaves it as it is.
Then eject the Kindle and open "Kashkol" in the library or in KUAL.
"""

# INSTALL.txt of the zip. {repository} and {version} are filled in.
NOTE: Final = """Kashkol for Kindle {version}

This zip is for these Kindles only:
{models}
To find your model, open Settings, Device Options, Device Info.

Only the Paperwhite 4 is tested. The other models are experimental: nobody has
tried Kashkol on them. If it does not start, hold the power button for about
40 seconds. The Kindle restarts. Nothing permanent is changed.

Your Kindle must be jailbroken. You also need KUAL and KOReader.
Use Kashkol at your own risk.

INSTALL WITH THE SCRIPT (safe, also for updates)

Get these three files into one folder:
https://raw.githubusercontent.com/{repository}/main/kindle/install.py
https://raw.githubusercontent.com/{repository}/main/kindle/kashkol_package.py
https://raw.githubusercontent.com/{repository}/main/kindle/kashkol_models.py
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
    packages: list[str]
    out: str = "."
    mac: str | None = None


def model_lines(group: models.Group) -> str:
    """The models of a build, one on a line."""
    return "\n".join(f"  {m.name}" for m in models.models_of(group))


def note(version: str, group: models.Group) -> str:
    """The text of INSTALL.txt."""
    return NOTE.format(repository=contents.REPOSITORY, version=version, models=model_lines(group))


def group_of_package(package: str) -> models.Group:
    """The build that package.sh says it made."""
    processor = contents.processor_of(Path(package))
    group = None if processor is None else models.group_of(processor)
    if group is None:
        raise Problem(
            f"{package}: {contents.PACKAGE_NOTE} names no known processor. "
            "Make the package with kindle/package.sh."
        )
    return group


def manifest_note(group: models.Group) -> bytes:
    """The package's own note: its processor and the models it is for."""
    names = "".join(f"models={m.name}\n" for m in models.models_of(group))
    return f"processor={group.processor}\n{names}".encode()


def place_in_zip(relative: str) -> str:
    """Where a file of the package goes in the zip."""
    for start, place in contents.ZIP_PARTS.items():
        if relative == place:
            return start
        if place.endswith("/") and relative.startswith(place):
            return start + relative[len(place) :]
    raise Problem(f"{relative} has no place in the zip")


def is_program(name: str) -> bool:
    """Whether a file of the package is run."""
    return name.endswith(".sh") or "/bin/" in name


def read_files(package: str) -> dict[str, bytes]:
    """The package's files in the order to copy them.

    Refuses a file that names a folder of this machine.
    """
    files: dict[str, bytes] = {}
    for relative in contents.read_package(package):
        data = (Path(package) / relative).read_bytes()
        for private in (str(Path.home()), str(REPO)):
            if private.encode() in data:
                raise Problem(f"{relative} names a folder of this machine.")
        files[relative] = data
    return files


def write_zip(target: Path, entries: Mapping[str, bytes]) -> None:
    """Writes the zip, with nothing in it that differs from one run to the next."""
    part = target.with_name(target.name + ".part")
    try:
        with zipfile.ZipFile(part, "w") as zipped:
            for entry in sorted(entries):
                info = zipfile.ZipInfo(entry, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 3
                mode = PROGRAM_MODE if is_program(entry) else FILE_MODE
                info.external_attr = (stat.S_IFREG | mode) << 16
                info.compress_type = zipfile.ZIP_DEFLATED
                zipped.writestr(info, entries[entry])
        part.replace(target)
    finally:
        part.unlink(missing_ok=True)


def kpm_version(version: str) -> list[int]:
    """The three numbers KPM knows a version by. It has no pre-releases."""
    found = VERSION.fullmatch(version)
    if not found:
        raise Problem(f"{version} is not a version such as 0.1.0 or 0.1.0-beta.1")
    return [int(number) for number in found.groups()[:3]]


def as_json(value: Mapping[str, object]) -> bytes:
    """A manifest, as it is written to a file."""
    return (json.dumps(value, indent=2) + "\n").encode()


def about(group: models.Group) -> dict[str, str]:
    """What KPM shows of the package, with the models it is for."""
    names = ", ".join(m.name for m in models.models_of(group))
    return {**KPM_ABOUT, "description": f"{KPM_ABOUT['description']}. For {names}."}


def serial_codes(group: models.Group) -> bytes:
    """The codes of the serial numbers that install.sh lets in, one on a line."""
    codes = (models.serial_code(i) for m in models.models_of(group) for i in m.ids)
    return "".join(f"{code}\n" for code in codes).encode()


def write_kpm_package(
    target: Path, version: str, group: models.Group, files: Mapping[str, bytes]
) -> None:
    """Writes the KPM package, a tar.gz that is the same from one run to the next."""
    manifest = {
        "manifest_version": KPM_FORMAT,
        "id": KPM_ID,
        **about(group),
        "version": kpm_version(version),
        **KPM_NEEDS,
    }
    # The manifest first: KPM then reads it without unpacking the rest.
    entries = {
        "manifest.json": as_json(manifest),
        "files.txt": "".join(f"{name}\n" for name in files).encode(),
        "codes.txt": serial_codes(group),
        **{name: (KINDLE / "kpm" / name).read_bytes() for name in KPM_SCRIPTS},
        **{f"payload/{name}": data for name, data in files.items()},
    }
    part = target.with_name(target.name + ".part")
    try:
        with (
            part.open("wb") as raw,
            gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as zipped,
            tarfile.open(fileobj=zipped, mode="w", format=tarfile.GNU_FORMAT) as archive,
        ):
            for name, data in entries.items():
                info = tarfile.TarInfo(name)
                info.size = len(data)
                info.mode = PROGRAM_MODE if is_program(name) else FILE_MODE
                archive.addfile(info, io.BytesIO(data))
        part.replace(target)
    finally:
        part.unlink(missing_ok=True)


def kpm_repository(version: str, group: models.Group, package: str) -> bytes:
    """The list of packages that `kpm add-repo` reads, with this release's only."""
    address = f"https://github.com/{contents.REPOSITORY}/releases/download/v{version}/{package}"
    release = {"url": address, "version": kpm_version(version), **KPM_NEEDS}
    return as_json(
        {
            "manifest_version": KPM_FORMAT,
            "id": KPM_ID,
            "name": KPM_ABOUT["name"],
            "description": "Releases of Kashkol",
            "packages": {KPM_ID: {**about(group), "artifacts": [release]}},
        }
    )


def check_mac_image(image: Path, version: str) -> None:
    """Refuses a file that is not the disk image of macos/dmg/build.sh for this version."""
    name = f"Kashkol-{version}-mac-apple-silicon.dmg"
    if image.name != name:
        raise Problem(f"{image} must be named {name}")
    if image.read_bytes()[-IMAGE_TRAILER_SIZE:][: len(IMAGE_TRAILER)] != IMAGE_TRAILER:
        raise Problem(f"{image} is not a disk image")


def git(*arguments: str) -> str:
    """What git says about the repository, empty if it cannot."""
    done = subprocess.run(
        ["git", "-C", str(REPO), *arguments], capture_output=True, text=True, check=False
    )
    return done.stdout.strip()


def publish_command(version: str, made: Sequence[Path], *, mac: bool) -> str:
    """The command that would publish the release."""
    title = f"Kashkol {version}" if mac else f"Kashkol for Kindle {version}"
    notes = (
        "Take the zip with your Kindle model in its name. INSTALL.txt in it says how. "
        "Only the Paperwhite 4 is tested."
    )
    if mac:
        guide = f"https://github.com/{contents.REPOSITORY}/blob/v{version}/{MAC_GUIDE}"
        notes += f" For a Mac, take the .dmg. macOS blocks the first start: {guide}"
    pre = " --prerelease" if "-" in version else ""
    attached = " ".join(f"'{path}'" for path in made)
    return (
        f"gh release create v{version} {attached} "
        f"--repo {contents.REPOSITORY} --target {git('rev-parse', 'HEAD') or 'COMMIT'} "
        f"--title '{title}' --notes '{notes}'{pre}"
    )


def make_group(
    version: str, group: models.Group, files: Mapping[str, bytes], folder: Path
) -> list[Path]:
    """Writes the zips and the KPM files of one build."""
    stem = f"{version}-kindle-{group.slug}"
    files = {**files, contents.PACKAGE_NOTE: manifest_note(group)}
    archive = folder / f"kashkol-{stem}.zip"
    write_zip(
        archive,
        {
            contents.ZIP_NOTE: note(version, group).encode(),
            **{place_in_zip(name): data for name, data in files.items()},
        },
    )
    # Not named as the first zip: install.py must never take this one.
    unpack = folder / f"kashkol-unpack-{stem}.zip"
    text = UNPACK_NOTE.format(version=version, models=model_lines(group), archive=unpack.name)
    write_zip(unpack, {"kashkol/INSTALL.txt": text.encode(), **files})
    kpm = folder / f"kashkol-{stem}.kpkg"
    write_kpm_package(kpm, version, group, files)
    made = [archive, unpack, kpm]
    repository = folder / KPM_REPOSITORY.format(processor=group.processor)
    if "-" in version:
        # One of an earlier release would be published with this one.
        repository.unlink(missing_ok=True)
    else:
        repository.write_bytes(kpm_repository(version, group, kpm.name))
        made.append(repository)
    return made


def make_release(version: str, packages: Sequence[str], out: str, mac: str | None = None) -> str:
    """Writes the release into `out`, and says what was made."""
    # Refuses a wrong version or package before anything is written.
    kpm_version(version)
    if mac:
        check_mac_image(Path(mac), version)
    builds: dict[models.Group, dict[str, bytes]] = {}
    for package in packages:
        files = read_files(package)
        group = group_of_package(package)
        if group in builds:
            raise Problem(f"Two packages are for {group.processor}.")
        builds[group] = files
    folder = Path(out)
    folder.mkdir(parents=True, exist_ok=True)
    made: list[Path] = []
    for group in models.GROUPS:
        if group in builds:
            made += make_group(version, group, builds[group], folder)
    if mac:
        image = folder / Path(mac).name
        if not (image.exists() and image.samefile(mac)):
            shutil.copyfile(mac, image)
        made.append(image)
    checksums = folder / "SHA256SUMS"
    checksums.write_text(
        "".join(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n" for path in made)
    )
    made.append(checksums)
    listed = "".join(f"\n  {path}" for path in made)
    missing = [g.processor for g in models.GROUPS if g not in builds]
    warning = f"\nWARNING: there is no package for {', '.join(missing)}." if missing else ""
    return (
        f"Made from {len(builds)} packages:{listed}{warning}\n"
        "\nCheck that the packages were built from this commit and that it is pushed. "
        f"Then run:\n\n{publish_command(version, made, mac=bool(mac))}"
    )


def command_line() -> argparse.ArgumentParser:
    """The parser. Options holds the default."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description=(
            "Make a release from PACKAGEs, folders made by package.sh, one for each processor.\n"
            "For each, OUT_FOLDER gets a zip for install.py, a zip to unpack onto the Kindle,\n"
            "a .kpkg for KPM and kpm-PROCESSOR.json (not for a pre-release). The names say the\n"
            "models. Also SHA256SUMS. The same packages give the same files.\n"
            "Nothing is published: the command that would is printed."
        ),
        epilog=f"example: kindle/{PROG} 0.1.0 dist-a9 dist-a7 dist-a53 --out release",
    )
    parser.add_argument(
        "--mac",
        metavar="FILE",
        help="also take this disk image of the Mac app, made by macos/dmg/build.sh",
    )
    parser.add_argument("version", metavar="VERSION", help="for example 0.1.0 or 0.1.0-beta.1")
    parser.add_argument("packages", metavar="PACKAGE", nargs="+", help="folders made by package.sh")
    parser.add_argument(
        "--out", "-o", metavar="OUT_FOLDER", help="where to put them (default: here)"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    options = command_line().parse_args(argv, Options())
    try:
        done = make_release(options.version, options.packages, options.out or ".", options.mac)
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
