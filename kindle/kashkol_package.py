"""What a Kashkol package holds, and how a release is downloaded and unpacked.

Also what Ctrl-C says about a Kindle that was being changed. Part of
install.py, which needs this file beside it. Nothing here touches a Kindle.
"""

from __future__ import annotations

import contextlib
import dataclasses
import hashlib
import http.client
import json
import os
import re
import shlex
import shutil
import stat
import urllib.error
import urllib.request
import zipfile
import zlib
from pathlib import Path
from typing import TYPE_CHECKING, Final, NamedTuple, cast

if TYPE_CHECKING:
    from collections.abc import Generator

CHUNK: Final = 1024 * 1024
REPOSITORY: Final = "kabirnayeem99/kashkol"
API: Final = f"https://api.github.com/repos/{REPOSITORY}/releases?per_page=30"
SCHEMES: Final = ("https",)
AGENT: Final = "kashkol-installer"
# A release has a zip for each processor, with the models in its name. The first
# betas had one zip with no model in its name, for the Paperwhite 4 only.
VERSION_PART: Final = r"[0-9][0-9A-Za-z.+-]*"
OLD_ASSET: Final = re.compile(rf"kashkol-kindle-{VERSION_PART}\.zip")
# Names, in the package, the processor the program in it is built for.
PACKAGE_NOTE: Final = "kashkol/package.txt"
MAX_ZIP: Final = 150 * 1024 * 1024
MAX_UNPACKED: Final = 300 * 1024 * 1024
MAX_FILES: Final = 500
# Where the parts of a release zip go. No folder in it has the name of a folder
# of the Kindle's, so none can be dragged over the Kindle's by mistake.
ZIP_PARTS: Final = {
    "1-copy-to-Kindle-root/kashkol/": "kashkol/",
    "2-copy-into-extensions/kashkol/": "extensions/kashkol/",
    "3-copy-into-documents/kashkol.sh": "documents/kashkol.sh",
    "3-copy-into-documents/kashkol-no-framework.sh": "documents/kashkol-no-framework.sh",
}
ZIP_NOTE: Final = "INSTALL.txt"

# What a package may hold, as package.sh lays it out. Nothing else is written.
PROGRAM_TREES: Final = ("kashkol/bin", "kashkol/fonts", "kashkol/licences", "kashkol/hyph")
PROGRAM_FILES: Final = (
    "kashkol/kashkol.sh",
    PACKAGE_NOTE,
    "kashkol/icon-line.png",
    # The cover of older versions: removed by an install, kept in backups.
    "kashkol/icon.png",
    # The note of the zip that is unpacked onto the Kindle.
    "kashkol/INSTALL.txt",
    "extensions/kashkol/config.xml",
    "extensions/kashkol/menu.json",
    "documents/kashkol.sh",
    "documents/kashkol-no-framework.sh",
)
# Kashkol's own sleep pictures go into the owner's folder of pictures. One is
# written only where no file has its name, and none there is ever overwritten,
# moved or deleted: they are not among the installed files.
SLEEP_PICTURES: Final = tuple(
    f"kashkol/sleep/kashkol-{name}.png" for name in "cup frame lantern melon moon".split()
)
# Not the second entry: older packages have none and can be restored.
REQUIRED: Final = (
    "kashkol/bin/kashkol",
    "kashkol/kashkol.sh",
    "extensions/kashkol/menu.json",
    "documents/kashkol.sh",
)
# In kashkol/fonts the owner may keep fonts too: only these names are Kashkol's.
# The old ones are those of the font before Mutala and the licence text of its
# Bangla, which an update takes away.
OLD_FONTS: Final = (
    *(
        f"kashkol/fonts/KashkolSerif-{style}.ttf"
        for style in "Regular Bold Italic BoldItalic".split()
    ),
    "kashkol/fonts/OFL-NotoSerifBengali.txt",
)
OUR_FONTS: Final = (
    *OLD_FONTS,
    *(
        f"kashkol/fonts/{name}"
        for name in (
            "Mutala-Regular.ttf Mutala-Bold.ttf Mutala-Italic.ttf Mutala-BoldItalic.ttf "
            "MutalaNastaliq-Regular.ttf MutalaNastaliq-Bold.ttf "
            "NotoNastaliqUrdu-Regular.ttf NotoNastaliqUrdu-OFL.txt "
            "OFL-Literata.txt OFL-TiroBangla.txt OFL-Gulzar.txt"
        ).split()
    ),
)
# The user's own: reading data and settings. Backed up, never part of a package.
# The SSH folder holds the keys that may log in and the Kindle's own.
DATA_TREES: Final = ("kashkol/data", "kashkol/ssh")
DATA_FILES: Final = ("kashkol/settings",)
# Order of copying: what starts Kashkol comes after what it needs.
LAST: Final = (
    "kashkol/bin/kashkol",
    "kashkol/kashkol.sh",
    "extensions/kashkol/config.xml",
    "extensions/kashkol/menu.json",
    "documents/kashkol.sh",
    "documents/kashkol-no-framework.sh",
)


class Problem(Exception):  # noqa: N818 - release.sh and others know this name
    """Why nothing, or not everything, was done."""


# Ctrl-C while the Kindle is changed.


@dataclasses.dataclass
class Changes:
    """How far a command has got in changing the Kindle."""

    # The backup made before the first change. None: nothing is changed yet.
    saved: Path | None = None
    total: int = 0
    done: int = 0
    data: bool = False


class Stopped(KeyboardInterrupt):
    """Ctrl-C after the Kindle was being changed, with what puts it right."""


@contextlib.contextmanager
def changes() -> Generator[Changes, None, None]:
    """Around a command that changes the Kindle, so that Ctrl-C says how far it got."""
    changed = Changes()
    try:
        yield changed
    except KeyboardInterrupt:
        if changed.saved is None:
            raise
        restore_it = f"install.py restore {shlex.quote(str(changed.saved))} --yes"
        restore_it += " --data" if changed.data else ""
        raise Stopped(
            f"Stopped after {changed.done} of {changed.total} files on the Kindle. "
            f"Repeat the command, or restore the backup ({restore_it}), to put it right."
        ) from None


# JSON and property lists from outside. Raises ValueError for the wrong shape.


def json_object(value: object) -> dict[str, object]:
    """`value` as an object."""
    if not isinstance(value, dict):
        raise ValueError("not an object")  # noqa: TRY004 - all wrong JSON is one error
    # isinstance says nothing about the keys; those of JSON and plists are strings.
    return cast("dict[str, object]", value)


def json_array(value: object) -> list[object]:
    """`value` as an array."""
    if not isinstance(value, list):
        raise ValueError("not a list")  # noqa: TRY004 - all wrong JSON is one error
    # isinstance says nothing about the items, which may be anything.
    return cast("list[object]", value)


def json_text(value: object) -> str:
    """`value` as a string."""
    if not isinstance(value, str):
        raise ValueError("not a string")  # noqa: TRY004 - all wrong JSON is one error
    return value


def allowed(relative: str, *, data: bool = False) -> bool:
    """Whether Kashkol may write this path; with `data`, reading data too."""
    parts = relative.split("/")
    if relative.startswith("/") or any(p in ("", ".", "..") or "\\" in p for p in parts):
        return False
    trees = PROGRAM_TREES + (DATA_TREES if data else ())
    files = PROGRAM_FILES + (DATA_FILES if data else ())
    files += SLEEP_PICTURES
    return relative in files or any(relative.startswith(t + "/") for t in trees)


def litter(name: str) -> bool:
    """A file that macOS or a broken copy leaves behind."""
    return name == ".DS_Store" or name.startswith("._") or name.endswith(".part")


def safe_path(root: Path, relative: str) -> Path:
    """The place on the Kindle, refused if any part of it is a link."""
    path = root
    for part in relative.split("/"):
        path = path / part
        if path.is_symlink():
            raise Problem(f"{relative}: a symbolic link is in the way. Nothing was written there.")
    return path


def walk(base: Path, top: str, unread: list[str]) -> list[str]:
    """The files under base/top, as paths from base. Links are refused.

    What cannot be opened goes to `unread`, a folder with "/" after it.
    """
    start = safe_path(base, top)
    try:
        mode = start.stat().st_mode
    except FileNotFoundError:
        return []
    return [top] if stat.S_ISREG(mode) else listing(base, top, unread)


def listing(base: Path, folder: str, unread: list[str]) -> list[str]:
    """walk() for a folder that is there: not finding it now is a fault."""
    try:
        with os.scandir(base / folder) as entries:
            listed = sorted(entries, key=lambda e: e.name)
    except OSError:
        unread.append(f"{folder}/")
        return []
    found: list[str] = []
    for entry in listed:
        relative = f"{folder}/{entry.name}"
        try:
            if entry.is_symlink():
                raise Problem(f"{relative} is a symbolic link. Refused.")
            if entry.is_dir():
                found += listing(base, relative, unread)
            elif not litter(entry.name):
                if not stat.S_ISREG((base / relative).stat().st_mode):
                    raise Problem(f"{relative} is not a plain file. Refused.")
                found.append(relative)
        except OSError:
            unread.append(relative)
    return found


def digest(path: Path) -> str:
    """The SHA-256 of the file."""
    total = hashlib.sha256()
    with path.open("rb") as file:
        while block := file.read(CHUNK):
            total.update(block)
    return total.hexdigest()


def reading(name: str) -> bool:
    """Reading data: an update neither writes nor deletes it."""
    return name.startswith("kashkol/data/")


def names(listed: list[str]) -> str:
    """The names, one on a line. One that is not text here is still shown."""
    return "".join(
        "\n  " + name.encode("utf-8", "backslashreplace").decode("utf-8") for name in sorted(listed)
    )


def left_unread(unread: list[str]) -> str:
    """The warning after a command that left unread files alone."""
    if not unread:
        return ""
    return (
        "\nWARNING: these could not be read. They stay untouched on the Kindle, "
        f"but are NOT in the backup:{names(unread)}"
    )


def read_backup(folder: str) -> tuple[list[str], list[str]]:
    """The files a backup holds, each checked, and the names it lacks."""
    base = Path(folder)
    try:
        listed = json_object(json.loads((base / "backup.json").read_text()))
        hashes = json_object(listed["files"])
        lacking = [json_text(name) for name in json_array(listed.get("unread", []))]
    except (OSError, ValueError, KeyError) as error:
        raise Problem(f"{folder} is not a backup made by this script.") from error
    for relative, wanted in hashes.items():
        if not allowed(relative, data=True):
            raise Problem(f"The backup names a file Kashkol does not own: {relative}.")
        source = safe_path(base / "files", relative)
        if not source.is_file() or digest(source) != wanted:
            raise Problem(f"The backup is damaged: {relative}.")
    return list(hashes), lacking


def read_package(package: str) -> list[str]:
    """The files of a package folder, in the order to copy them."""
    base = Path(package)
    if not base.is_dir():
        raise Problem(f"{package} is not a folder. Make it with kindle/package.sh.")
    found: list[str] = []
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
    return sorted(found, key=lambda f: (rank(f), f))


def rank(relative: str) -> int:
    """Where a file comes in the order of copying: 0 for what nothing waits for."""
    return LAST.index(relative) + 1 if relative in LAST else 0


# Releases.


def fetch(url: str, limit: int) -> bytes:
    """Only the address and a general name of this program are sent."""

    def secure(address: str) -> bool:
        return address.split(":", 1)[0] in SCHEMES

    if not secure(url):
        raise Problem("A download address is not HTTPS. Nothing was changed.")
    request = urllib.request.Request(  # noqa: S310 - the scheme is checked above
        url, headers={"User-Agent": AGENT, "Accept": "application/vnd.github+json, */*"}
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:  # noqa: S310 - as above
            if not secure(response.geturl()):
                raise Problem("A download left HTTPS. Nothing was changed.")
            data: bytes = response.read(limit + 1)
    except urllib.error.HTTPError as error:
        raise Problem(
            f"GitHub answered {error.code}. Try again later. Nothing was changed."
        ) from error
    except (
        urllib.error.URLError,
        http.client.HTTPException,
        TimeoutError,
        ConnectionError,
    ) as error:
        raise Problem(f"No connection to GitHub: {error}. Nothing was changed.") from error
    if len(data) > limit:
        raise Problem("A download is larger than it may be. Nothing was changed.")
    return data


class Release(NamedTuple):
    """A release on GitHub that has the zip and its checksums."""

    tag: str
    name: str
    address: str
    sums: str


def _published(release: dict[str, object]) -> str:
    return json_text(release.get("published_at") or "")


def processor_of(source: Path) -> str | None:
    """The processor a package is for. None: a package from before they said."""
    note = source / PACKAGE_NOTE
    if not note.is_file():
        return None
    for line in note.read_text(encoding="utf-8", errors="replace").splitlines():
        key, _, value = line.partition("=")
        if key == "processor":
            return value.strip()
    raise Problem(f"{PACKAGE_NOTE} names no processor. Nothing was changed.")


def asset_of(listed: list[str], slug: str, *, old: bool) -> str | None:
    """The zip for these models. With `old`, the one of the first betas too."""
    wanted = re.compile(rf"kashkol-{VERSION_PART}-kindle-{re.escape(slug)}\.zip")
    found = [n for n in listed if wanted.fullmatch(n)]
    if not found and old:
        found = [n for n in listed if OLD_ASSET.fullmatch(n)]
    return found[0] if len(found) == 1 else None


def newest_release(slug: str, tag: str | None = None, *, pre: bool, old: bool) -> Release:
    """The release of `tag`, or the newest one, that has the zip for these models."""
    try:
        answer: object = json.loads(fetch(API, 4 * 1024 * 1024))
        releases = [json_object(r) for r in json_array(answer)]
        for release in sorted(releases, key=_published, reverse=True):
            if release.get("draft"):
                continue
            if tag is not None and release.get("tag_name") != tag:
                continue
            if tag is None and release.get("prerelease") and not pre:
                continue
            assets = {
                json_text(a["name"]): json_text(a["browser_download_url"])
                for a in map(json_object, json_array(release.get("assets", [])))
            }
            name = asset_of(list(assets), slug, old=old)
            if name is not None and "SHA256SUMS" in assets:
                found = json_text(release["tag_name"])
                return Release(found, name, assets[name], assets["SHA256SUMS"])
    except (ValueError, KeyError) as error:
        raise Problem("GitHub's answer was not understood. Nothing was changed.") from error
    if tag is not None:
        raise Problem(f"There is no release {tag} for this Kindle. Nothing was changed.")
    raise Problem(
        "There is no release of Kashkol for this Kindle yet, so there is nothing to download. "
        "Nothing was changed. You can build the package, see docs/build.md."
    )


def download(folder: Path, slug: str, tag: str | None, *, pre: bool, old: bool) -> tuple[str, Path]:
    """The tag and the zip of a release, checked against its checksum."""
    found, name, address, sums = newest_release(slug, tag, pre=pre, old=old)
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
    return found, target


def place(name: str) -> str | None:
    """Where a file of a release zip goes on the Kindle."""
    for start, target in ZIP_PARTS.items():
        if name == start:
            return target
        if start.endswith("/") and name.startswith(start):
            return target + name[len(start) :]
    return None


def unpack(archive: Path, folder: Path) -> None:
    """A release zip, laid out as on the Kindle. Anything unknown refuses it all."""

    def refused(why: str) -> Problem:
        return Problem(f"The zip is refused: {why}. Nothing was changed.")

    try:
        with zipfile.ZipFile(archive) as zipped:
            entries = zipped.infolist()
            if len(entries) > MAX_FILES:
                raise refused("too many files")
            if sum(e.file_size for e in entries) > MAX_UNPACKED:
                raise refused("too large when unpacked")
            seen: set[str] = set()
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
                with zipped.open(entry) as read, target.open("xb") as write:
                    shutil.copyfileobj(read, write, CHUNK)
    except (zipfile.BadZipFile, zlib.error, EOFError, RuntimeError, NotImplementedError) as error:
        raise refused(str(error)) from error
