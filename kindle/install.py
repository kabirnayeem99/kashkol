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

macOS and Linux, Python 3.9 or later, no other modules.
"""

from __future__ import annotations

import argparse
import dataclasses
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
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

AMAZON = 0x1949
TARGET_FIRMWARE = "5.18.1"
# Model codes from the serial number, as in KOReader's device/kindle/device.lua.
PAPERWHITE_4 = frozenset(
    "0PP 0T1 0T2 0T3 0T4 0T5 0T6 0T7 0TJ 0TK 0TL 0TM 0TN 102 103 "
    "16Q 16R 16S 16T 16U 16V".split()
)
COLOUR = frozenset(
    "3H2 3H4 3H6 3H7 3H9 3JT 3J6 455 456 4EP 34X 3HB "
    "4VX 4PF 4PH 4F9 4FB 46P".split()
)

MAIN = "Main device"
NOT_TESTED = "Not tested. Kashkol says so at the start and lets you continue or exit."
NOT_SUPPORTED = "Not supported. Kashkol does not start and changes nothing."

# What a package may hold, as package.sh lays it out. Nothing else is written.
PROGRAM_TREES = ("kashkol/bin", "kashkol/fonts", "kashkol/licences", "kashkol/hyph")
PROGRAM_FILES = (
    "kashkol/kashkol.sh",
    "kashkol/icon-line.png",
    # The cover of older versions: removed by an install, kept in backups.
    "kashkol/icon.png",
    "extensions/kashkol/config.xml",
    "extensions/kashkol/menu.json",
    "documents/kashkol.sh",
    "documents/kashkol-no-framework.sh",
)
# Kashkol's own sleep pictures go into the owner's folder of pictures. One is
# written only where no file has its name, and none there is ever overwritten,
# moved or deleted: they are not among the installed files.
SLEEP_PICTURES = tuple(f"kashkol/sleep/kashkol-{name}.png"
                       for name in ("cup", "frame", "lantern", "melon", "moon"))
# Not the second entry: older packages have none and can be restored.
REQUIRED = (
    "kashkol/bin/kashkol",
    "kashkol/kashkol.sh",
    "extensions/kashkol/menu.json",
    "documents/kashkol.sh",
)
# In kashkol/fonts the owner may keep fonts too: only these names are Kashkol's.
# The old ones are those of the font before Mutala and the licence text of its
# Bangla, which an update takes away.
OLD_FONTS = tuple(f"kashkol/fonts/KashkolSerif-{style}.ttf"
                  for style in ("Regular", "Bold", "Italic", "BoldItalic")
                  ) + ("kashkol/fonts/OFL-NotoSerifBengali.txt",)
OUR_FONTS = OLD_FONTS + tuple(f"kashkol/fonts/{name}" for name in (
    "Mutala-Regular.ttf", "Mutala-Bold.ttf", "Mutala-Italic.ttf", "Mutala-BoldItalic.ttf",
    "NotoNastaliqUrdu-Regular.ttf", "NotoNastaliqUrdu-OFL.txt",
    "OFL-Literata.txt", "OFL-TiroBangla.txt",
))
# The user's own: reading data and settings. Backed up, never part of a package.
DATA_TREES = ("kashkol/data",)
DATA_FILES = ("kashkol/settings",)
# Order of copying: what starts Kashkol comes after what it needs.
LAST = ("kashkol/bin/kashkol", "kashkol/kashkol.sh", "extensions/kashkol/config.xml",
        "extensions/kashkol/menu.json", "documents/kashkol.sh",
        "documents/kashkol-no-framework.sh")
SPARE = 20 * 1024 * 1024
CHUNK = 1024 * 1024
DEFAULT_BACKUPS = Path.home() / "kashkol-backups"

REPOSITORY = "kabirnayeem99/kashkol"
API = f"https://api.github.com/repos/{REPOSITORY}/releases?per_page=30"
SCHEMES = ("https",)
AGENT = "kashkol-installer"
ASSET = re.compile(r"kashkol-kindle-[0-9][0-9A-Za-z.+-]*\.zip")
MAX_ZIP = 150 * 1024 * 1024
MAX_UNPACKED = 300 * 1024 * 1024
MAX_FILES = 500
# Where the parts of a release zip go. No folder in it has the name of a folder
# of the Kindle's, so none can be dragged over the Kindle's by mistake.
ZIP_PARTS = {
    "1-copy-to-Kindle-root/kashkol/": "kashkol/",
    "2-copy-into-extensions/kashkol/": "extensions/kashkol/",
    "3-copy-into-documents/kashkol.sh": "documents/kashkol.sh",
    "3-copy-into-documents/kashkol-no-framework.sh": "documents/kashkol-no-framework.sh",
}
ZIP_NOTE = "INSTALL.txt"


class Problem(Exception):
    """Why nothing, or not everything, was done."""


@dataclasses.dataclass
class Kindle:
    root: Path
    # Three characters of the serial number that name the model. The serial
    # number itself is not kept.
    model_code: str | None = None


def model_code(serial: str) -> str | None:
    serial = serial.strip().upper()
    if len(serial) < 6:
        return None
    return serial[2:4] if serial[0] in "B9" else serial[3:6]


# Finding the Kindle. Only a USB drive of Amazon's counts.


def _walk(node):
    yield node
    for child in node.get("IORegistryEntryChildren", []):
        yield from _walk(child)


def _find_macos() -> list[Kindle]:
    out = subprocess.run(
        ["ioreg", "-a", "-r", "-l", "-c", "IOUSBHostDevice"], capture_output=True, check=True
    ).stdout
    disks = {}
    for top in plistlib.loads(out) if out.strip() else []:
        for device in _walk(top):
            if device.get("idVendor") != AMAZON:
                continue
            serial = device.get("USB Serial Number") or device.get("kUSBSerialNumberString") or ""
            for node in _walk(device):
                if "BSD Name" in node:
                    # The drivers below the device carry Amazon's number too, some
                    # without a serial: they must not take the model away.
                    name = "/dev/" + node["BSD Name"]
                    disks[name] = disks.get(name) or model_code(serial)
    mounts = subprocess.run(["mount"], capture_output=True, check=True, text=True).stdout
    found = []
    for line in mounts.splitlines():
        match = re.match(r"(/dev/\S+) on (.+) \((.*)\)$", line)
        if match and match[1] in disks:
            found.append(Kindle(Path(match[2]), disks[match[1]]))
    return found


def _find_linux() -> list[Kindle]:
    found = []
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
    if sys.platform == "darwin":
        found = _find_macos()
    elif sys.platform.startswith("linux"):
        found = _find_linux()
    else:
        raise Problem("This script runs on macOS and Linux only.")
    return [k for k in found if (k.root / "documents").is_dir()]


def the_kindle(path: str | None = None) -> Kindle:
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


def firmware(root: Path) -> str | None:
    try:
        text = (root / "system" / "version.txt").read_text(errors="replace")[:4096]
    except OSError:
        return None
    match = re.search(r"\b\d+\.\d+\.\d+(?:\.\d+)*\b", text)
    return match[0] if match else None


def support(kindle: Kindle) -> tuple[str, str]:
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


def check(path: str | None = None) -> dict:
    kindle = the_kindle(path)
    root = kindle.root
    state, reason = support(kindle)
    documents = root / "documents"
    kual_file = any("kual" in p.name.lower() for p in documents.iterdir())
    problems = []
    if not (root / "extensions").is_dir():
        problems.append(
            "No 'extensions' folder: KUAL is not there, or this Kindle is not jailbroken."
        )
    if not (root / "koreader" / "fbink").is_file():
        problems.append("KOReader is not there (koreader/fbink is missing).")
    if state == NOT_SUPPORTED:
        problems.append(NOT_SUPPORTED)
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


def report(result: dict) -> str:
    yes = lambda b: "yes" if b else "no"
    lines = [
        f"Kindle: {result['kindle']}",
        f"Support: {result['support']}",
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


def allowed(relative: str, data: bool = False) -> bool:
    parts = relative.split("/")
    if relative.startswith("/") or any(p in ("", ".", "..") or "\\" in p for p in parts):
        return False
    trees = PROGRAM_TREES + (DATA_TREES if data else ())
    files = PROGRAM_FILES + (DATA_FILES if data else ())
    files += SLEEP_PICTURES
    return relative in files or any(relative.startswith(t + "/") for t in trees)


def owners(relative: str) -> bool:
    """A font the owner put beside Kashkol's: never deleted."""
    return relative.startswith("kashkol/fonts/") and relative not in OUR_FONTS


def litter(name: str) -> bool:
    return name == ".DS_Store" or name.startswith("._") or name.endswith(".part")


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
    found = []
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


def installed(root: Path, data: bool) -> list[str]:
    tops = PROGRAM_TREES + PROGRAM_FILES + (DATA_TREES + DATA_FILES if data else ())
    return [f for top in tops for f in walk(root, top)]


def digest(path: Path) -> str:
    total = hashlib.sha256()
    with open(path, "rb") as file:
        while block := file.read(CHUNK):
            total.update(block)
    return total.hexdigest()


def sidecar(path: Path) -> None:
    """macOS keeps a file's attributes in "._name" beside it on a Kindle."""
    try:
        path.with_name("._" + path.name).unlink()
    except OSError:
        pass


def copy(source: Path, target: Path) -> None:
    """To a temporary name, to the disk, read back, then renamed."""
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    if part.is_symlink():
        raise Problem(f"{part.name}: a symbolic link is in the way.")
    try:
        with open(source, "rb") as read, open(part, "wb") as write:
            shutil.copyfileobj(read, write, CHUNK)
            write.flush()
            os.fsync(write.fileno())
        if digest(part) != digest(source):
            raise Problem(f"{target.name} was not copied correctly.")
        os.replace(part, target)
    finally:
        try:
            part.unlink()
        except OSError:
            pass
        sidecar(part)
        sidecar(target)


def read_package(package: str) -> list[str]:
    base = Path(package)
    if not base.is_dir():
        raise Problem(f"{package} is not a folder. Make it with kindle/package.sh.")
    found = []
    for folder, folders, files in os.walk(base):
        for name in folders + files:
            path = Path(folder) / name
            relative = path.relative_to(base).as_posix()
            if path.is_symlink():
                raise Problem(f"The package holds a symbolic link: {relative}. Refused.")
            if name in files and not litter(name):
                if not allowed(relative):
                    raise Problem(f"The package holds a file Kashkol does not own: {relative}.")
                found.append(relative)
    missing = [name for name in REQUIRED if name not in found]
    if missing:
        raise Problem(f"The package is not complete, it has no {', '.join(missing)}.")
    return sorted(found, key=lambda f: (LAST.index(f) + 1 if f in LAST else 0, f))


# Releases.


def fetch(url: str, limit: int) -> bytes:
    """Only the address and a general name of this program are sent."""
    secure = lambda address: address.split(":", 1)[0] in SCHEMES
    if not secure(url):
        raise Problem("A download address is not HTTPS. Nothing was changed.")
    request = urllib.request.Request(
        url, headers={"User-Agent": AGENT, "Accept": "application/vnd.github+json, */*"}
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            if not secure(response.geturl()):
                raise Problem("A download left HTTPS. Nothing was changed.")
            data = response.read(limit + 1)
    except urllib.error.HTTPError as error:
        raise Problem(
            f"GitHub answered {error.code}. Try again later. Nothing was changed."
        ) from error
    except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
        raise Problem(f"No connection to GitHub: {error}. Nothing was changed.") from error
    if len(data) > limit:
        raise Problem("A download is larger than it may be. Nothing was changed.")
    return data


def newest_release(pre: bool = False, tag: str | None = None) -> tuple[str, str, str, str]:
    """Tag, zip name, zip address and checksums address."""
    try:
        releases = json.loads(fetch(API, 4 * 1024 * 1024))
        releases = sorted(releases, key=lambda r: r.get("published_at") or "", reverse=True)
        for release in releases:
            if release.get("draft"):
                continue
            if tag is not None and release.get("tag_name") != tag:
                continue
            if tag is None and release.get("prerelease") and not pre:
                continue
            assets = {a["name"]: a["browser_download_url"] for a in release.get("assets", [])}
            names = [n for n in assets if ASSET.fullmatch(n)]
            if len(names) == 1 and "SHA256SUMS" in assets:
                return release["tag_name"], names[0], assets[names[0]], assets["SHA256SUMS"]
    except (ValueError, TypeError, KeyError, AttributeError) as error:
        raise Problem("GitHub's answer was not understood. Nothing was changed.") from error
    if tag is not None:
        raise Problem(f"There is no release {tag}. Nothing was changed.")
    raise Problem(
        "There is no release of Kashkol yet, so there is nothing to download. "
        "Nothing was changed. You can build the package, see docs/build.md."
    )


def download(folder: Path, pre: bool, tag: str | None) -> tuple[str, Path]:
    tag, name, address, sums = newest_release(pre, tag)
    wanted = None
    for line in fetch(sums, 64 * 1024).decode("ascii", "replace").splitlines():
        words = line.split()
        if len(words) == 2 and words[1].lstrip("*") == name:
            wanted = words[0].lower()
    data = fetch(address, MAX_ZIP)
    if wanted != hashlib.sha256(data).hexdigest():
        raise Problem("The download does not match its checksum. Nothing was changed.")
    target = folder / name
    target.write_bytes(data)
    return tag, target


def place(name: str) -> str | None:
    """Where a file of a release zip goes on the Kindle."""
    for start, target in ZIP_PARTS.items():
        if name == start:
            return target
        if start.endswith("/") and name.startswith(start):
            return target + name[len(start):]
    return None


def unpack(archive: Path, folder: Path) -> None:
    """A release zip, laid out as on the Kindle. Anything unknown refuses it all."""
    refused = lambda why: Problem(f"The zip is refused: {why}. Nothing was changed.")
    try:
        with zipfile.ZipFile(archive) as zipped:
            entries = zipped.infolist()
            if len(entries) > MAX_FILES:
                raise refused("too many files")
            if sum(e.file_size for e in entries) > MAX_UNPACKED:
                raise refused("too large when unpacked")
            seen = set()
            for entry in entries:
                name = entry.filename
                parts = name.rstrip("/").split("/")
                if name.startswith("/") or "\\" in name or any(p in ("", ".", "..") for p in parts):
                    raise refused(f"a bad path, {name!r}")
                if stat.S_ISLNK(entry.external_attr >> 16):
                    raise refused(f"a symbolic link, {name}")
                if name.endswith("/") or name == ZIP_NOTE:
                    continue
                relative = place(name)
                if relative is None or not allowed(relative) or relative.lower() in seen:
                    raise refused(f"a file Kashkol does not own, {name}")
                seen.add(relative.lower())
                target = folder / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                with zipped.open(entry) as read, open(target, "xb") as write:
                    shutil.copyfileobj(read, write, CHUNK)
    except (zipfile.BadZipFile, RuntimeError, NotImplementedError) as error:
        raise refused(str(error)) from error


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
    files = installed(root, data=True)
    target.mkdir(parents=True, mode=0o700)
    hashes = {}
    for relative in files:
        source = safe_path(root, relative)
        copy(source, target / "files" / relative)
        hashes[relative] = digest(source)
    (target / "backup.json").write_text(json.dumps({"files": hashes}, indent=1))
    return target


def read_backup(folder: str) -> list[str]:
    base = Path(folder)
    try:
        hashes = json.loads((base / "backup.json").read_text())["files"]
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


def write(root: Path, source: Path, files: list[str]) -> None:
    done = 0
    try:
        for relative in files:
            copy(source / relative, safe_path(root, relative))
            done += 1
        os.sync()
        for relative in files:
            if digest(safe_path(root, relative)) != digest(source / relative):
                raise Problem(f"{relative} differs after copying.")
    except OSError as error:
        raise Problem(
            f"Copying stopped after {done} of {len(files)} files: {error.strerror}. "
            "Connect the Kindle again and repeat the command, or restore the backup. "
            "Books and KOReader were not touched."
        ) from error


# The commands.


def ready(path: str | None, untested_model: bool) -> Path:
    result = check(path)
    if result["problems"]:
        raise Problem(" ".join(result["problems"]) + " Nothing was changed.")
    if result["support"] != MAIN and not untested_model:
        raise Problem(
            f"{result['support']} {result['reason']} "
            "Use --untested-model to install anyway. Nothing was changed."
        )
    return Path(result["kindle"])


def install(package: str | None = None, *, yes: bool = False, untested_model: bool = False,
            path: str | None = None, backups: Path = DEFAULT_BACKUPS, pre: bool = False,
            release: str | None = None) -> str:
    """`package`: a release zip, a folder of package.sh, or None to download."""
    with tempfile.TemporaryDirectory(prefix="kashkol-") as temporary:
        source = None if package is None else Path(package)
        # Nothing is downloaded for a Kindle that would be refused.
        root = ready(path, untested_model)
        what = f"the package {package}"
        again = "--yes"
        if source is None:
            tag, source = download(Path(temporary), pre, release)
            what = f"release {tag}"
            again = f"--yes --release {tag}"
        if source.is_file():
            unpacked = Path(temporary) / "unpacked"
            unpack(source, unpacked)
            source = unpacked
        files = read_package(str(source))
        files = [f for f in files
                 if f not in SLEEP_PICTURES or not safe_path(root, f).exists()]
        need_space(root, source, files)
        # Of the fonts an update takes away the old font's files and no other.
        old = [f for f in installed(root, data=False) if f not in files
               and (not f.startswith("kashkol/fonts/") or f in OLD_FONTS)]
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
        write(root, source, files)
        for relative in old:
            drop(root, relative)
        os.sync()
        return (
            f"{plan}\nDone and compared. Backup: {saved}\n"
            "Now eject the Kindle yourself, then open 'Kashkol' in its library."
        )


def restore(folder: str, *, yes: bool = False, data: bool = False, untested_model: bool = False,
            path: str | None = None, backups: Path = DEFAULT_BACKUPS) -> str:
    held = read_backup(folder)
    root = ready(path, untested_model)
    files = [f for f in held if data or allowed(f)]
    source = Path(folder) / "files"
    need_space(root, source, files)
    extra = [f for f in installed(root, data=False) if f not in held and not owners(f)]
    plan = (
        f"Kindle: {root}\n"
        f"1. Back up what is there now to {backups}.\n"
        f"2. Write {len(files)} files from {folder}.\n"
        f"3. Delete {len(extra)} program files that the backup does not have.\n"
        + ("Reading data and settings are replaced by the backup's."
           if data else "Reading data and settings are not changed (--data restores them too).")
    )
    if not yes:
        return plan + "\nNothing was changed. Add --yes to do this."
    saved = backup(root, backups)
    write(root, source, sorted(files, key=lambda f: (LAST.index(f) + 1 if f in LAST else 0, f)))
    for relative in extra:
        drop(root, relative)
    os.sync()
    return f"{plan}\nDone and compared. What was there before: {saved}"


def remove(*, yes: bool = False, data: bool = False, path: str | None = None,
           backups: Path = DEFAULT_BACKUPS) -> str:
    root = the_kindle(path).root
    files = [f for f in installed(root, data=data) if not owners(f)]
    plan = (
        f"Kindle: {root}\n"
        f"1. Back up Kashkol's files and reading data to {backups}.\n"
        f"2. Delete {len(files)} backed-up files, and Kashkol's caches and logs.\n"
        + ("Reading data and settings are among them."
           if data else "Reading data and settings stay (--data deletes them too).")
        + "\nFiles that Kashkol does not own stay."
    )
    if not yes:
        return plan + "\nNothing was changed. Add --yes to do this."
    saved = backup(root, backups)
    # What starts Kashkol goes first. Every file here is in the backup.
    for relative in sorted(files, key=lambda f: -(LAST.index(f) + 1 if f in LAST else 0)):
        drop(root, relative)
    for name in ("cache", "pages"):
        folder = safe_path(root, f"kashkol/{name}")
        if folder.is_dir():
            shutil.rmtree(folder)
    for name in ("layout", "kashkol.log", "kashkol.log.old"):
        if (root / "kashkol").is_dir():
            drop(root, f"kashkol/{name}")
    left = leftovers(root, data)
    os.sync()
    kept = "".join(f"\n  {name}" for name in left)
    return (f"{plan}\nDone. Backup: {saved}"
            + (f"\nLeft on the Kindle, not Kashkol's to delete:{kept}" if left else ""))


def leftovers(root: Path, data: bool) -> list[str]:
    """What is still in Kashkol's folders, apart from reading data that was to
    stay. Empty folders go."""
    left = []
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
            try:
                base.rmdir()
            except OSError:
                pass
    return sorted(left)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", nargs="?", default="check",
                        choices=["check", "install", "restore", "remove"])
    parser.add_argument("source", nargs="?", help="a release zip or package folder, or the backup")
    parser.add_argument("--kindle", help="the drive, if more than one Kindle is connected")
    parser.add_argument("--yes", action="store_true", help="do it, not only show the plan")
    parser.add_argument("--untested-model", action="store_true")
    parser.add_argument("--data", action="store_true",
                        help="with restore or remove: reading data and settings too")
    parser.add_argument("--pre", action="store_true", help="take pre-releases too")
    parser.add_argument("--release", help="download this release, for example v0.1.0")
    parser.add_argument("--backups", type=Path, default=DEFAULT_BACKUPS)
    args = parser.parse_args(argv)
    if args.command == "restore" and args.source is None:
        parser.error("restore needs BACKUP")
    if args.command in ("check", "remove") and args.source is not None:
        parser.error(f"{args.command} takes no file or folder")
    common = {"yes": args.yes, "path": args.kindle, "backups": args.backups}
    try:
        if args.command == "check":
            result = check(args.kindle)
            print(report(result))
            return 1 if result["problems"] else 0
        if args.command == "install":
            print(install(args.source, untested_model=args.untested_model,
                          pre=args.pre, release=args.release, **common))
        elif args.command == "restore":
            print(restore(args.source, data=args.data,
                          untested_model=args.untested_model, **common))
        else:
            print(remove(data=args.data, **common))
    except Problem as problem:
        print(problem, file=sys.stderr)
        return 1
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"Stopped: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
