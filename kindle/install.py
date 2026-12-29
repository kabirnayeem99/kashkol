#!/usr/bin/env python3
"""Puts Kashkol on a jailbroken Kindle that is connected with USB.

    install.py check                 look, change nothing (the default)
    install.py install               download the newest release and copy it
    install.py install FILE          the same with a release zip, or a folder
                                     made by package.sh
    install.py restore BACKUP        put back what a backup holds
    install.py remove                take Kashkol off the Kindle

The model comes from the Kindle's serial number. Only the Paperwhite 4 is
tested: another one is written to only with --model and its exact name. The
program is built for each processor, and only the right build is installed.

install, restore and remove only show their plan until --yes is given. Each
first copies Kashkol's files and reading data to the computer. Only Kashkol's
own paths are written: nothing of KOReader, no books. The script never ejects
the Kindle, never starts anything and never jailbreaks. A download asks GitHub
for the releases of Kashkol and sends nothing about you or the Kindle.

macOS and Linux, Python 3.9 or later, no other modules. kashkol_package.py and
kashkol_models.py must be in the same folder.
"""

from __future__ import annotations

import argparse
import contextlib
import dataclasses
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import TYPE_CHECKING, Final, TypedDict

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator

try:
    from kashkol_models import (
        Model,
        Support,
        Verdict,
        choices,
        confirmed,
        group_of,
        judge,
        model_code,
        models_of,
    )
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
        digest,
        download,
        json_array,
        json_object,
        json_text,
        left_unread,
        names,
        processor_of,
        rank,
        read_backup,
        read_package,
        reading,
        safe_path,
        unpack,
        walk,
    )
except ModuleNotFoundError as missing:  # This file was downloaded alone.
    sys.exit(
        "install.py: it needs kashkol_package.py and kashkol_models.py beside it, "
        f"from the same place. ({missing})"
    )

PROG: Final = "install.py"
AMAZON: Final = 0x1949
SPARE: Final = 20 * 1024 * 1024
DEFAULT_BACKUPS: Final = Path.home() / "kashkol-backups"


@dataclasses.dataclass
class Kindle:
    """A Kindle that is mounted as a drive."""

    root: Path
    # Three characters of the serial number that name the model. The serial
    # number itself is not kept.
    model_code: str | None = None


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
    model: str | None
    processor: str | None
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


def verdict_of(kindle: Kindle) -> Verdict:
    """What is known of this Kindle."""
    return judge(kindle.model_code, firmware(kindle.root))


def check(path: str | None = None) -> Findings:
    """Looks at the Kindle and changes nothing."""
    kindle = the_kindle(path)
    root = kindle.root
    verdict = verdict_of(kindle)
    model = verdict.model
    documents = root / "documents"
    kual_file = any("kual" in p.name.lower() for p in documents.iterdir())
    problems: list[str] = []
    if not (root / "extensions").is_dir():
        problems.append(
            "No 'extensions' folder: KUAL is not there, or this Kindle is not jailbroken."
        )
    if not (root / "koreader" / "fbink").is_file():
        problems.append("KOReader is not there (koreader/fbink is missing).")
    if verdict.support == Support.NOT_SUPPORTED:
        problems.append(f"{verdict.support.value} {verdict.reason}")
    return {
        "kindle": str(root),
        "support": verdict.support,
        "reason": verdict.reason,
        "model": None if model is None else model.name,
        "processor": None if model is None else model.group.processor,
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
        f"Model found: {result['model'] or 'not known'}",
        f"Support: {result['support'].value}",
        f"  {result['reason']}",
        f"KUAL 'extensions' folder: {yes(result['kual_folder'])}",
        f"KUAL book in documents: {yes(result['kual_book_seen'])}",
        f"KOReader with fbink: {yes(result['koreader'])}",
        f"Free space: {result['free_bytes'] // (1024 * 1024)} MB",
        f"Kashkol already there: {yes(result['kashkol_installed'])}",
    ]
    if result["support"] == Support.UNKNOWN:
        lines.append(f"The models are:{choices()}")
    lines += [f"PROBLEM: {p}" for p in result["problems"]]
    lines.append("This check cannot prove that the jailbreak works. Nothing was changed.")
    return "\n".join(lines)


# Files.


def owners(relative: str) -> bool:
    """A font the owner put beside Kashkol's: never deleted."""
    return relative.startswith("kashkol/fonts/") and relative not in OUR_FONTS


def installed(root: Path, *, data: bool, unread: list[str] | None = None) -> list[str]:
    """Kashkol's files that are on the Kindle. `unread` as for walk()."""
    tops = PROGRAM_TREES + PROGRAM_FILES + (DATA_TREES + DATA_FILES if data else ())
    unread = [] if unread is None else unread
    return [f for top in tops for f in walk(root, top, unread)]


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


def backup(
    root: Path,
    folder: Path,
    *,
    tolerated: Callable[[str], bool] = lambda _: False,
    unread: list[str] | None = None,
) -> Path:
    """Kashkol's files and reading data, copied to a new folder here.

    What cannot be read is added to `unread`. It stops the command unless
    `tolerated` says for each that the command leaves it alone.
    """
    stamp = time.strftime("%Y%m%d-%H%M%S")
    target = folder / stamp
    number = 1
    while target.exists():
        number += 1
        target = folder / f"{stamp}-{number}"
    if Path(os.path.realpath(target)).is_relative_to(os.path.realpath(root)):
        raise Problem("The backup folder must not be on the Kindle.")
    unread = [] if unread is None else unread
    files = [f for f in installed(root, data=True, unread=unread) if not is_private_key(f)]
    target.mkdir(parents=True, mode=0o700)
    hashes: dict[str, str] = {}
    for relative in files:
        try:
            # Reads it all, so that what follows can only fail on this computer.
            hashes[relative] = digest(safe_path(root, relative))
        except OSError:
            unread.append(relative)
            continue
        copy(root / relative, target / "files" / relative)
    listed: dict[str, object] = {"files": hashes}
    if unread:
        note = f"The backup is INCOMPLETE. These could not be read:{names(unread)}"
        (target / "INCOMPLETE.txt").write_text(note + "\n", encoding="utf-8")
        # Without backup.json, restore does not take what the command stopped at.
        if not all(map(tolerated, unread)):
            raise Problem(f"{note}\nThe rest is in {target}. Nothing on the Kindle was changed.")
        listed["unread"] = sorted(unread)
    (target / "backup.json").write_text(json.dumps(listed, indent=1))
    return target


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


def ready(path: str | None, name: str | None, *, writes: bool) -> tuple[Path, Model]:
    """The Kindle's drive and model, if Kashkol may be written to it."""
    result = check(path)
    if result["problems"]:
        raise Problem(" ".join(result["problems"]) + " Nothing was changed.")
    verdict = verdict_of(the_kindle(path))
    return Path(result["kindle"]), confirmed(verdict, name, writes=writes)


def fits(source: Path, model: Model, *, old_allowed: bool) -> None:
    """Refuses a program that is built for another processor.

    A package that names no processor is from the first betas, which were for
    the Paperwhite 4. `old_allowed` lets a backup of such a one go back.
    """
    processor = processor_of(source)
    if processor is None:
        if old_allowed or model.tested:
            return
        raise Problem(
            "This package names no processor. It is an old one, for the Paperwhite 4 only. "
            "Nothing was changed."
        )
    if processor != model.group.processor:
        group = group_of(processor)
        made_for = ", ".join(m.name for m in models_of(group)) if group else "unknown models"
        raise Problem(
            f"This package is built for {processor} ({made_for}). {model.name} needs the "
            f"{model.group.processor} package. Nothing was changed."
        )


def install(
    package: str | None = None,
    *,
    yes: bool = False,
    model: str | None = None,
    path: str | None = None,
    backups: Path = DEFAULT_BACKUPS,
    pre: bool = False,
    release: str | None = None,
) -> str:
    """Installs `package`: a release zip, a folder of package.sh, or None to download."""
    with changes() as changed, tempfile.TemporaryDirectory(prefix="kashkol-") as temporary:
        source = None if package is None else Path(package)
        # Nothing is downloaded for a Kindle that would be refused.
        root, found = ready(path, model, writes=yes)
        what = f"the package {package}"
        again = "--yes"
        if source is None:
            tag, source = download(
                Path(temporary), found.group.slug, release, pre=pre, old=found.tested
            )
            what = f"release {tag}, file {source.name}"
            again = f"--yes --release {tag}"
        if not found.tested or model is not None:
            again += f' --model "{found.name}"'
        if source.is_file():
            unpacked = Path(temporary) / "unpacked"
            unpack(source, unpacked)
            source = unpacked
        files = read_package(str(source))
        fits(source, found, old_allowed=False)
        files = [f for f in files if f not in SLEEP_PICTURES or not safe_path(root, f).exists()]
        need_space(root, source, files)
        # Of the fonts an update takes away the old font's files and no other.
        old = [
            f
            for f in installed(root, data=False)
            if f not in files and (not f.startswith("kashkol/fonts/") or f in OLD_FONTS)
        ]
        tried = "tested" if found.tested else "EXPERIMENTAL: nobody has tried it on this model"
        plan = (
            f"Kindle: {root}\n"
            f"Model: {found.name} ({tried})\n"
            f"Kashkol: {what}\n"
            f"1. Back up Kashkol's present files and reading data to {backups}.\n"
            f"2. Write {len(files)} files: kashkol/, extensions/kashkol/, documents/kashkol*.sh.\n"
            f"3. Delete {len(old)} program files that the package no longer has.\n"
            "Reading data, books and KOReader are not changed."
        )
        if not yes:
            return (
                f"{plan}\nNothing was changed. Check that the Kindle is a {found.name}. "
                f"Add {again} to do this."
            )
        unread: list[str] = []
        # An update writes and deletes program files only, so reading data may be unread.
        saved = backup(root, backups, tolerated=reading, unread=unread)
        changed.saved, changed.total = saved, len(files) + len(old)
        write(root, source, files, changed)
        for relative in old:
            drop(root, relative)
            changed.done += 1
        os.sync()
        return (
            f"{plan}\nDone and compared. Backup: {saved}\n"
            "Now eject the Kindle yourself, then open 'Kashkol' in its library."
            + left_unread(unread)
        )


def restore(
    folder: str,
    *,
    yes: bool = False,
    data: bool = False,
    model: str | None = None,
    path: str | None = None,
    backups: Path = DEFAULT_BACKUPS,
) -> str:
    """Plans putting a backup back, and does it with `yes`."""
    held, lacking = read_backup(folder)
    root, found = ready(path, model, writes=yes)
    files = [f for f in held if data or allowed(f)]
    source = Path(folder) / "files"
    fits(source, found, old_allowed=True)
    need_space(root, source, files)
    extra = [f for f in installed(root, data=False) if f not in held and not owners(f)]
    plan = (
        f"Kindle: {root}\n"
        f"Model: {found.name}\n"
        f"1. Back up what is there now to {backups}.\n"
        f"2. Write {len(files)} files from {folder}.\n"
        f"3. Delete {len(extra)} program files that the backup does not have.\n"
        + (
            "Reading data and settings are replaced by the backup's."
            if data
            else "Reading data and settings are not changed (--data restores them too)."
        )
    )
    if lacking:
        plan += (
            "\nThis backup is INCOMPLETE. These are not in it, so they are not restored, "
            f"deleted or overwritten:{names(lacking)}"
        )
    if not yes:
        return f'{plan}\nNothing was changed. Add --yes --model "{found.name}" to do this.'

    def untouched(name: str) -> bool:
        within = name if name.endswith("/") else f"{name}/"
        return reading(name) and not any(f == name or f.startswith(within) for f in files)

    unread: list[str] = []
    saved = backup(root, backups, tolerated=untouched, unread=unread)
    with changes() as changed:
        changed.saved, changed.total, changed.data = saved, len(files) + len(extra), data
        write(root, source, sorted(files, key=lambda f: (rank(f), f)), changed)
        for relative in extra:
            drop(root, relative)
            changed.done += 1
        os.sync()
    return f"{plan}\nDone and compared. What was there before: {saved}" + left_unread(unread)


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
    unread: list[str] = []
    # With --data the reading data goes too, so then all of it must be in the backup.
    saved = backup(root, backups, tolerated=lambda f: not data and reading(f), unread=unread)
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
    return (
        f"{plan}\nDone. Backup: {saved}"
        + (f"\nLeft on the Kindle, not Kashkol's to delete:{kept}" if left else "")
        + left_unread(unread)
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
    model: str | None = None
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
            option("--model", metavar="NAME", help="the Kindle's exact name, if it is not tested")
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
            model=options.model,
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
            model=options.model,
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
