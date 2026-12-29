#!/usr/bin/env python3
"""Puts Kashkol on a jailbroken Kindle that is connected with USB.

    install.py check                 look, change nothing (the default)
    install.py install               download the newest release and copy it
    install.py install FILE          the same with a release zip, or a folder
                                     made by package.sh
    install.py restore BACKUP        put back what a backup holds
    install.py remove                take Kashkol off the Kindle

install, restore and remove only show their plan until --yes is given. Each
first copies Kashkol's files and reading data to the computer. Only Kashkol's
own paths are written: nothing of KOReader, no books. The script never ejects
the Kindle, never starts anything and never jailbreaks. A download asks GitHub
for the releases of Kashkol and sends nothing about you or the Kindle.

macOS and Linux, Python 3.9 or later, no other modules. kashkol_package.py
must be in the same folder.
"""

from __future__ import annotations

import argparse
import contextlib
import dataclasses
import enum
import hashlib
import json
import os
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import TYPE_CHECKING, Final, TypedDict

if TYPE_CHECKING:
    from collections.abc import Iterator

try:
    from kashkol_package import (
        CHUNK,
        DATA_FILES,
        DATA_TREES,
        OLD_FONTS,
        OUR_FONTS,
        PROGRAM_FILES,
        PROGRAM_TREES,
        SLEEP_PICTURES,
        Changes,
        Problem,
        allowed,
        changes,
        download,
        json_array,
        json_object,
        json_text,
        litter,
        rank,
        read_package,
        unpack,
    )
except ModuleNotFoundError as missing:  # This file was downloaded alone.
    sys.exit(f"install.py: it needs kashkol_package.py beside it, from the same place. ({missing})")

PROG: Final = "install.py"
AMAZON: Final = 0x1949
TARGET_FIRMWARE: Final = "5.18.1"
# Model codes from the serial number, as in KOReader's device/kindle/device.lua.
PAPERWHITE_4: Final = frozenset(
    "0PP 0T1 0T2 0T3 0T4 0T5 0T6 0T7 0TJ 0TK 0TL 0TM 0TN 102 103 16Q 16R 16S 16T 16U 16V".split()
)
COLOUR: Final = frozenset(
    "3H2 3H4 3H6 3H7 3H9 3JT 3J6 455 456 4EP 34X 3HB 4VX 4PF 4PH 4F9 4FB 46P".split()
)


class Support(enum.Enum):
    """How well a Kindle is supported, in the words shown."""

    MAIN = "Main device"
    NOT_TESTED = "Not tested. Kashkol says so at the start and lets you continue or exit."
    NOT_SUPPORTED = "Not supported. Kashkol does not start and changes nothing."


MAIN: Final = Support.MAIN
NOT_TESTED: Final = Support.NOT_TESTED
NOT_SUPPORTED: Final = Support.NOT_SUPPORTED

SPARE: Final = 20 * 1024 * 1024
DEFAULT_BACKUPS: Final = Path.home() / "kashkol-backups"


@dataclasses.dataclass
class Kindle:
    """A Kindle that is mounted as a drive."""

    root: Path
    # Three characters of the serial number that name the model. The serial
    # number itself is not kept.
    model_code: str | None = None


def model_code(serial: str) -> str | None:
    """The characters of a serial number that name the model."""
    serial = serial.strip().upper()
    if len(serial) < 6:
        return None
    return serial[2:4] if serial[0] in "B9" else serial[3:6]


# Finding the Kindle. Only a USB drive of Amazon's counts.


def _walk(node: object) -> Iterator[dict[str, object]]:
    entry = json_object(node)
    yield entry
    for child in json_array(entry.get("IORegistryEntryChildren", [])):
        yield from _walk(child)


def _find_macos() -> list[Kindle]:
    out = subprocess.run(
        ["ioreg", "-a", "-r", "-l", "-c", "IOUSBHostDevice"], capture_output=True, check=True
    ).stdout
    disks: dict[str, str | None] = {}
    for top in json_array(plistlib.loads(out)) if out.strip() else []:
        for device in _walk(top):
            if device.get("idVendor") != AMAZON:
                continue
            serial = device.get("USB Serial Number") or device.get("kUSBSerialNumberString") or ""
            code = model_code(json_text(serial))
            for node in _walk(device):
                if "BSD Name" in node:
                    # The drivers below the device carry Amazon's number too, some
                    # without a serial: they must not take the model away.
                    name = "/dev/" + json_text(node["BSD Name"])
                    disks[name] = disks.get(name) or code
    mounts = subprocess.run(["mount"], capture_output=True, check=True, text=True).stdout
    found: list[Kindle] = []
    for line in mounts.splitlines():
        match = re.match(r"(/dev/\S+) on (.+) \((.*)\)$", line)
        if match and match[1] in disks:
            found.append(Kindle(Path(match[2]), disks[match[1]]))
    return found


def _find_linux() -> list[Kindle]:
    found: list[Kindle] = []
    for line in Path("/proc/mounts").read_text().splitlines():
        device, point = line.split()[:2]
        if not device.startswith("/dev/"):
            continue
        node = Path("/sys/class/block") / Path(os.path.realpath(device)).name
        if not node.exists():
            continue
        for parent in [node.resolve(), *node.resolve().parents]:
            vendor = parent / "idVendor"
            if vendor.is_file():
                if int(vendor.read_text(), 16) == AMAZON:
                    serial = parent / "serial"
                    text = serial.read_text() if serial.is_file() else ""
                    point = re.sub(r"\\([0-7]{3})", lambda m: chr(int(m[1], 8)), point)
                    found.append(Kindle(Path(point), model_code(text)))
                break
    return found


def find_kindles() -> list[Kindle]:
    """The Kindles that are connected."""
    if sys.platform == "darwin":
        found = _find_macos()
    elif sys.platform.startswith("linux"):
        found = _find_linux()
    else:
        raise Problem("This script runs on macOS and Linux only.")
    return [k for k in found if (k.root / "documents").is_dir()]


def the_kindle(path: str | None = None) -> Kindle:
    """The one Kindle, or the one mounted at `path`."""
    found = find_kindles()
    if path is not None:
        found = [k for k in found if os.path.realpath(k.root) == os.path.realpath(path)]
    if not found:
        raise Problem(
            "No Kindle found as a mounted USB drive. Connect it with a data cable. "
            "Nothing was changed."
        )
    if len(found) > 1:
        raise Problem("More than one Kindle is connected. Name one with --kindle.")
    return found[0]


# What is on it.


class Findings(TypedDict):
    """What check() sees."""

    kindle: str
    support: Support
    reason: str
    firmware: str | None
    kual_folder: bool
    kual_book_seen: bool
    koreader: bool
    free_bytes: int
    kashkol_installed: bool
    problems: list[str]


def firmware(root: Path) -> str | None:
    """The firmware version the Kindle names."""
    try:
        text = (root / "system" / "version.txt").read_text(errors="replace")[:4096]
    except OSError:
        return None
    match = re.search(r"\b\d+\.\d+\.\d+(?:\.\d+)*\b", text)
    return match[0] if match else None


def support(kindle: Kindle) -> tuple[Support, str]:
    """The state, and why."""
    version = firmware(kindle.root)
    code = kindle.model_code
    if code in COLOUR:
        return NOT_SUPPORTED, "This is a colour Kindle."
    if code in PAPERWHITE_4:
        if version and version.split(".")[:3] == TARGET_FIRMWARE.split("."):
            return MAIN, f"Paperwhite 4, firmware {version}."
        return NOT_TESTED, (
            f"Paperwhite 4, firmware {version or 'unknown'}, not {TARGET_FIRMWARE}. "
            "On this model Kashkol shows no warning of its own."
        )
    if code is None:
        return NOT_TESTED, "The model could not be read."
    return NOT_TESTED, f"Model code {code}, not a Paperwhite 4."


def check(path: str | None = None) -> Findings:
    """Looks at the Kindle and changes nothing."""
    kindle = the_kindle(path)
    root = kindle.root
    state, reason = support(kindle)
    documents = root / "documents"
    kual_file = any("kual" in p.name.lower() for p in documents.iterdir())
    problems: list[str] = []
    if not (root / "extensions").is_dir():
        problems.append(
            "No 'extensions' folder: KUAL is not there, or this Kindle is not jailbroken."
        )
    if not (root / "koreader" / "fbink").is_file():
        problems.append("KOReader is not there (koreader/fbink is missing).")
    if state == NOT_SUPPORTED:
        problems.append(NOT_SUPPORTED.value)
    return {
        "kindle": str(root),
        "support": state,
        "reason": reason,
        "firmware": firmware(root),
        "kual_folder": (root / "extensions").is_dir(),
        "kual_book_seen": kual_file,
        "koreader": (root / "koreader" / "fbink").is_file(),
        "free_bytes": shutil.disk_usage(root).free,
        "kashkol_installed": (root / "kashkol" / "kashkol.sh").is_file(),
        "problems": problems,
    }


def report(result: Findings) -> str:
    """The findings, as text."""

    def yes(found: object) -> str:
        return "yes" if found else "no"

    lines = [
        f"Kindle: {result['kindle']}",
        f"Support: {result['support'].value}",
        f"  {result['reason']}",
        f"KUAL 'extensions' folder: {yes(result['kual_folder'])}",
        f"KUAL book in documents: {yes(result['kual_book_seen'])}",
        f"KOReader with fbink: {yes(result['koreader'])}",
        f"Free space: {result['free_bytes'] // (1024 * 1024)} MB",
        f"Kashkol already there: {yes(result['kashkol_installed'])}",
    ]
    lines += [f"PROBLEM: {p}" for p in result["problems"]]
    lines.append("This check cannot prove that the jailbreak works. Nothing was changed.")
    return "\n".join(lines)


# Files.


def owners(relative: str) -> bool:
    """A font the owner put beside Kashkol's: never deleted."""
    return relative.startswith("kashkol/fonts/") and relative not in OUR_FONTS


def safe_path(root: Path, relative: str) -> Path:
    """The place on the Kindle, refused if any part of it is a link."""
    path = root
    for part in relative.split("/"):
        path = path / part
        if path.is_symlink():
            raise Problem(f"{relative}: a symbolic link is in the way. Nothing was written there.")
    return path


def walk(base: Path, top: str) -> list[str]:
    """The files under base/top, as paths from base. Links are refused."""
    start = safe_path(base, top)
    if not start.exists():
        return []
    if start.is_file():
        return [top]
    found: list[str] = []
    for entry in sorted(os.scandir(start), key=lambda e: e.name):
        relative = f"{top}/{entry.name}"
        if entry.is_symlink():
            raise Problem(f"{relative} is a symbolic link. Refused.")
        if entry.is_dir():
            found += walk(base, relative)
        elif not litter(entry.name):
            if not stat.S_ISREG(entry.stat().st_mode):
                raise Problem(f"{relative} is not a plain file. Refused.")
            found.append(relative)
    return found


def installed(root: Path, *, data: bool) -> list[str]:
    """Kashkol's files that are on the Kindle."""
    tops = PROGRAM_TREES + PROGRAM_FILES + (DATA_TREES + DATA_FILES if data else ())
    return [f for top in tops for f in walk(root, top)]


def digest(path: Path) -> str:
    """The SHA-256 of the file."""
    total = hashlib.sha256()
    with path.open("rb") as file:
        while block := file.read(CHUNK):
            total.update(block)
    return total.hexdigest()


def sidecar(path: Path) -> None:
    """Removes the "._name" in which macOS keeps a file's attributes on a Kindle."""
    with contextlib.suppress(OSError):
        path.with_name("._" + path.name).unlink()


def copy(source: Path, target: Path) -> None:
    """To a temporary name, to the disk, read back, then renamed."""
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    if part.is_symlink():
        raise Problem(f"{part.name}: a symbolic link is in the way.")
    try:
        with source.open("rb") as read, part.open("wb") as write:
            shutil.copyfileobj(read, write, CHUNK)
            write.flush()
            os.fsync(write.fileno())
        if digest(part) != digest(source):
            raise Problem(f"{target.name} was not copied correctly.")
        part.replace(target)
    finally:
        with contextlib.suppress(OSError):
            part.unlink()
        sidecar(part)
        sidecar(target)


def is_private_key(relative: str) -> bool:
    """A key the Kindle's SSH server made for itself. It stays on the Kindle."""
    return relative.startswith("kashkol/ssh/") and relative.endswith("_host_key")


def backup(root: Path, folder: Path) -> Path:
    """Kashkol's files and reading data, copied to a new folder here."""
    stamp = time.strftime("%Y%m%d-%H%M%S")
    target = folder / stamp
    number = 1
    while target.exists():
        number += 1
        target = folder / f"{stamp}-{number}"
    if Path(os.path.realpath(target)).is_relative_to(os.path.realpath(root)):
        raise Problem("The backup folder must not be on the Kindle.")
    files = [f for f in installed(root, data=True) if not is_private_key(f)]
    target.mkdir(parents=True, mode=0o700)
    hashes: dict[str, str] = {}
    for relative in files:
        source = safe_path(root, relative)
        copy(source, target / "files" / relative)
        hashes[relative] = digest(source)
    (target / "backup.json").write_text(json.dumps({"files": hashes}, indent=1))
    return target


def read_backup(folder: str) -> list[str]:
    """The files a backup holds, each checked."""
    base = Path(folder)
    try:
        listed: object = json.loads((base / "backup.json").read_text())
        hashes = json_object(json_object(listed)["files"])
    except (OSError, ValueError, KeyError) as error:
        raise Problem(f"{folder} is not a backup made by this script.") from error
    for relative, wanted in hashes.items():
        if not allowed(relative, data=True):
            raise Problem(f"The backup names a file Kashkol does not own: {relative}.")
        source = safe_path(base / "files", relative)
        if not source.is_file() or digest(source) != wanted:
            raise Problem(f"The backup is damaged: {relative}.")
    return list(hashes)


def need_space(root: Path, source: Path, files: list[str]) -> None:
    """Refuses if the files do not fit."""
    sizes = [(source / f).stat().st_size for f in files]
    # Old files stay until the new one beside them is whole.
    needed = sum(sizes) + SPARE
    free = shutil.disk_usage(root).free
    if free < needed:
        raise Problem(
            f"Not enough space on the Kindle: {needed // 2**20 + 1} MB needed, "
            f"{free // 2**20} MB free. Nothing was changed."
        )


def drop(root: Path, relative: str) -> None:
    """Deletes a file, and Kashkol's folders that this leaves empty."""
    path = safe_path(root, relative)
    path.unlink(missing_ok=True)
    sidecar(path)
    folder = (root / relative).parent
    # Only Kashkol's own folders are removed, and only when empty.
    while folder != root and folder.relative_to(root).parts[0:1] != ("documents",):
        if folder.relative_to(root).as_posix() == "extensions":
            break
        try:
            folder.rmdir()
        except OSError:
            break
        folder = folder.parent


def write(root: Path, source: Path, files: list[str], changed: Changes) -> None:
    """Copies the files to the Kindle and compares them."""
    try:
        for relative in files:
            copy(source / relative, safe_path(root, relative))
            changed.done += 1
        os.sync()
        for relative in files:
            if digest(safe_path(root, relative)) != digest(source / relative):
                raise Problem(f"{relative} differs after copying.")
    except OSError as error:
        raise Problem(
            f"Copying stopped after {changed.done} of {len(files)} files: {error.strerror}. "
            "Connect the Kindle again and repeat the command, or restore the backup. "
            "Books and KOReader were not touched."
        ) from error


# The commands.


def ready(path: str | None, *, untested_model: bool) -> Path:
    """The Kindle's drive, if Kashkol may be written to it."""
    result = check(path)
    if result["problems"]:
        raise Problem(" ".join(result["problems"]) + " Nothing was changed.")
    if result["support"] != MAIN and not untested_model:
        raise Problem(
            f"{result['support'].value} {result['reason']} "
            "Use --untested-model to install anyway. Nothing was changed."
        )
    return Path(result["kindle"])


def install(
    package: str | None = None,
    *,
    yes: bool = False,
    untested_model: bool = False,
    path: str | None = None,
    backups: Path = DEFAULT_BACKUPS,
    pre: bool = False,
    release: str | None = None,
) -> str:
    """Installs `package`: a release zip, a folder of package.sh, or None to download."""
    with changes() as changed, tempfile.TemporaryDirectory(prefix="kashkol-") as temporary:
        source = None if package is None else Path(package)
        # Nothing is downloaded for a Kindle that would be refused.
        root = ready(path, untested_model=untested_model)
        what = f"the package {package}"
        again = "--yes"
        if source is None:
            tag, source = download(Path(temporary), release, pre=pre)
            what = f"release {tag}"
            again = f"--yes --release {tag}"
        if source.is_file():
            unpacked = Path(temporary) / "unpacked"
            unpack(source, unpacked)
            source = unpacked
        files = read_package(str(source))
        files = [f for f in files if f not in SLEEP_PICTURES or not safe_path(root, f).exists()]
        need_space(root, source, files)
        # Of the fonts an update takes away the old font's files and no other.
        old = [
            f
            for f in installed(root, data=False)
            if f not in files and (not f.startswith("kashkol/fonts/") or f in OLD_FONTS)
        ]
        plan = (
            f"Kindle: {root}\n"
            f"Kashkol: {what}\n"
            f"1. Back up Kashkol's present files and reading data to {backups}.\n"
            f"2. Write {len(files)} files: kashkol/, extensions/kashkol/, documents/kashkol*.sh.\n"
            f"3. Delete {len(old)} program files that the package no longer has.\n"
            "Reading data, books and KOReader are not changed."
        )
        if not yes:
            return f"{plan}\nNothing was changed. Add {again} to do this."
        saved = backup(root, backups)
        changed.saved, changed.total = saved, len(files) + len(old)
        write(root, source, files, changed)
        for relative in old:
            drop(root, relative)
            changed.done += 1
        os.sync()
        return (
            f"{plan}\nDone and compared. Backup: {saved}\n"
            "Now eject the Kindle yourself, then open 'Kashkol' in its library."
        )


def restore(
    folder: str,
    *,
    yes: bool = False,
    data: bool = False,
    untested_model: bool = False,
    path: str | None = None,
    backups: Path = DEFAULT_BACKUPS,
) -> str:
    """Plans putting a backup back, and does it with `yes`."""
    held = read_backup(folder)
    root = ready(path, untested_model=untested_model)
    files = [f for f in held if data or allowed(f)]
    source = Path(folder) / "files"
    need_space(root, source, files)
    extra = [f for f in installed(root, data=False) if f not in held and not owners(f)]
    plan = (
        f"Kindle: {root}\n"
        f"1. Back up what is there now to {backups}.\n"
        f"2. Write {len(files)} files from {folder}.\n"
        f"3. Delete {len(extra)} program files that the backup does not have.\n"
        + (
            "Reading data and settings are replaced by the backup's."
            if data
            else "Reading data and settings are not changed (--data restores them too)."
        )
    )
    if not yes:
        return plan + "\nNothing was changed. Add --yes to do this."
    saved = backup(root, backups)
    with changes() as changed:
        changed.saved, changed.total, changed.data = saved, len(files) + len(extra), data
        write(root, source, sorted(files, key=lambda f: (rank(f), f)), changed)
        for relative in extra:
            drop(root, relative)
            changed.done += 1
        os.sync()
    return f"{plan}\nDone and compared. What was there before: {saved}"


def remove(
    *,
    yes: bool = False,
    data: bool = False,
    path: str | None = None,
    backups: Path = DEFAULT_BACKUPS,
) -> str:
    """Plans taking Kashkol off the Kindle, and does it with `yes`."""
    root = the_kindle(path).root
    files = [f for f in installed(root, data=data) if not owners(f)]
    plan = (
        f"Kindle: {root}\n"
        f"1. Back up Kashkol's files and reading data to {backups}.\n"
        f"2. Delete {len(files)} backed-up files, and Kashkol's caches and logs.\n"
        + (
            "Reading data and settings are among them."
            if data
            else "Reading data and settings stay (--data deletes them too)."
        )
        + "\nFiles that Kashkol does not own stay."
    )
    if not yes:
        return plan + "\nNothing was changed. Add --yes to do this."
    saved = backup(root, backups)
    with changes() as changed:
        changed.saved, changed.total, changed.data = saved, len(files), data
        # What starts Kashkol goes first. Every file here is in the backup.
        for relative in sorted(files, key=lambda f: -rank(f)):
            drop(root, relative)
            changed.done += 1
        for name in ("cache", "pages"):
            folder = safe_path(root, f"kashkol/{name}")
            if folder.is_dir():
                shutil.rmtree(folder)
        for name in ("layout", "kashkol.log", "kashkol.log.old"):
            if (root / "kashkol").is_dir():
                drop(root, f"kashkol/{name}")
        left = leftovers(root, data=data)
        os.sync()
    kept = "".join(f"\n  {name}" for name in left)
    return f"{plan}\nDone. Backup: {saved}" + (
        f"\nLeft on the Kindle, not Kashkol's to delete:{kept}" if left else ""
    )


def leftovers(root: Path, *, data: bool) -> list[str]:
    """What is still in Kashkol's folders, and empty folders go.

    Reading data that was to stay is not among what is returned.
    """
    left: list[str] = []
    for top in ("kashkol", "extensions/kashkol"):
        start = safe_path(root, top)
        for folder, folders, names in os.walk(start, topdown=False):
            base = Path(folder)
            links = [n for n in folders if (base / n).is_symlink()]
            for name in names + links:
                relative = (base / name).relative_to(root).as_posix()
                kept = not data and allowed(relative, data=True) and not allowed(relative)
                if not kept and name != ".DS_Store" and not name.startswith("._"):
                    left.append(relative)
            with contextlib.suppress(OSError):
                base.rmdir()
    return sorted(left)


# The command line.


class Options(argparse.Namespace):
    """What the command line says. These are the values of what it leaves out."""

    command: str = "check"
    source: str | None = None
    kindle: str | None = None
    yes: bool = False
    untested_model: bool = False
    data: bool = False
    pre: bool = False
    release: str | None = None
    backups: Path = DEFAULT_BACKUPS


DESCRIPTION: Final = "Puts Kashkol on a jailbroken Kindle that is connected with USB."
# Each command: what it does, and an example.
COMMANDS: Final = {
    "check": ("look at the Kindle, change nothing (the default)", "check"),
    "install": ("copy Kashkol to the Kindle", "install dist --yes"),
    "restore": ("put back what a backup holds", "restore ~/kashkol-backups/FOLDER --yes"),
    "remove": ("take Kashkol off the Kindle", "remove --yes"),
}


def command_line() -> argparse.ArgumentParser:
    """The parser. Options.* hold the defaults, so the parsers set none."""
    kindle = argparse.ArgumentParser(add_help=False, argument_default=argparse.SUPPRESS)
    kindle.add_argument("--kindle", metavar="DRIVE", help="if more than one Kindle is connected")
    parser = argparse.ArgumentParser(
        prog=PROG,
        parents=[kindle],
        argument_default=argparse.SUPPRESS,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description=f"{DESCRIPTION}\ninstall, restore and remove only show a plan without --yes.",
        epilog=f"example: {PROG} install dist --yes",
    )
    commands = parser.add_subparsers(dest="command", metavar="COMMAND")
    for name, (text, example) in COMMANDS.items():
        command = commands.add_parser(
            name,
            help=text,
            description=f"{text[0].upper()}{text[1:]}.",
            epilog=f"example: {PROG} {example}",
            parents=[kindle],
            argument_default=argparse.SUPPRESS,
        )
        option = command.add_argument
        if name == "install":
            found = "a release zip or package folder; without it, download"
            option("source", metavar="FILE", nargs="?", help=found)
            option("--pre", action="store_true", help="take pre-releases too")
            option("--release", metavar="TAG", help="download this release, for example v0.1.0")
        if name == "restore":
            option("source", metavar="BACKUP", help="the backup folder")
        if name != "check":
            option("--yes", action="store_true", help="do it, not only show the plan")
            option("--backups", metavar="FOLDER", type=Path, help="where backups go")
        if name in ("install", "restore"):
            option("--untested-model", action="store_true", help="a Kindle that is not tested")
        if name in ("restore", "remove"):
            option("--data", action="store_true", help="reading data and settings too")
    return parser


def run(options: Options) -> int:
    """Does what the options say. The result goes to stdout."""
    if options.command == "check":
        result = check(options.kindle)
        emit(report(result))
        return 1 if result["problems"] else 0
    if options.command == "install":
        done = install(
            options.source,
            yes=options.yes,
            untested_model=options.untested_model,
            path=options.kindle,
            backups=options.backups,
            pre=options.pre,
            release=options.release,
        )
    elif options.command == "restore":
        done = restore(
            options.source or "",
            yes=options.yes,
            data=options.data,
            untested_model=options.untested_model,
            path=options.kindle,
            backups=options.backups,
        )
    else:
        done = remove(
            yes=options.yes, data=options.data, path=options.kindle, backups=options.backups
        )
    try:
        emit(done)
    except KeyboardInterrupt:  # The work is done: there is nothing to warn of.
        return 130
    return 0


def emit(text: str | None = None) -> bool:
    """Prints to stdout. False if the reader has gone, as `head` does: no error."""
    try:
        if text is not None:
            print(text)
        sys.stdout.flush()
    except BrokenPipeError:
        # So that the interpreter's own flush at the end says nothing either.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        return False
    return True


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    status = 1
    try:
        return run(command_line().parse_args(argv, Options()))
    except KeyboardInterrupt as stop:
        message = str(stop) or "Stopped. Nothing was changed on the Kindle."
        status = 130
    except Problem as problem:
        message = str(problem)
    except (OSError, subprocess.CalledProcessError) as error:
        message = f"Stopped: {error}"
    finally:
        emit()
    print(f"{PROG}: {message}", file=sys.stderr)
    return status


if __name__ == "__main__":
    sys.exit(main())
