"""What the font builders beside this file share."""

from __future__ import annotations

import ctypes
import importlib.metadata
import os
import sys
from typing import TYPE_CHECKING, Final

import freetype
from fontTools.ttLib import TTFont, TTLibError
from freetype.ft_structs import FT_Outline, FT_Vector

if TYPE_CHECKING:
    from collections.abc import Callable, Mapping, Sequence
    from pathlib import Path

    from fontTools.ttLib.tables import otTables
    from fontTools.ttLib.tables._g_l_y_f import Glyph

Point = tuple[float, float]

# The licence records of the name table, the same for every font built here.
LICENCE_NAMES: Final = {
    13: "This Font Software is licensed under the SIL Open Font License, "
    "Version 1.1. This license is available with a FAQ at: "
    "https://openfontlicense.org",
    14: "https://openfontlicense.org",
}


class BuildError(Exception):
    """Why the fonts were not built."""


def load(path: Path) -> TTFont:
    """The font of a file, with its own time stamps kept."""
    return TTFont(path, recalcTimestamp=False)


def check_versions(wanted: Sequence[tuple[str, str]]) -> None:
    """Other tools would give other bytes: better to stop.

    Each pair is a package and how its version has to begin.
    """
    for name, version in wanted:
        have = importlib.metadata.version(name)
        if not have.startswith(version):
            raise BuildError(f"it needs {name} {version.rstrip('.')}, not {have}")


def unwrapped(kind: int, sub: otTables.SubTable, extension: int) -> tuple[int, otTables.SubTable]:
    """The lookup type and subtable, from inside an extension."""
    if kind == extension:
        return sub.ExtensionLookupType, sub.ExtSubTable
    return kind, sub


def embolden_glyph(glyph: Glyph, across: int, up: int) -> list[Point]:
    """FreeType's emboldening of one simple glyph, in 1/64 of a unit.

    It grows to the right and upwards from where the outline was.
    """
    points = glyph.coordinates
    n, contours = len(points), len(glyph.endPtsOfContours)
    vectors = (FT_Vector * n)(*[FT_Vector(int(x * 64), int(y * 64)) for x, y in points])
    tags = (ctypes.c_ubyte * n)(*[flag & 1 for flag in glyph.flags])
    ends = (ctypes.c_short * contours)(*glyph.endPtsOfContours)
    outline = FT_Outline(contours, n, vectors, tags, ends, 0)
    # freetype-py wraps no emboldening: its own handle of the C library.
    library = freetype.raw._lib  # noqa: SLF001  # pyright: ignore[reportPrivateUsage]
    error = library.FT_Outline_EmboldenXY(
        ctypes.byref(outline), ctypes.c_long(across * 64), ctypes.c_long(up * 64)
    )
    if error:
        raise BuildError(f"emboldening failed: {error}")
    return [(v.x / 64, v.y / 64) for v in vectors]


def set_left_bearings(font: TTFont) -> None:
    """Sets every left side bearing to where the outline now begins."""
    glyf, hmtx = font["glyf"], font["hmtx"]
    for name in font.getGlyphOrder():
        glyph = glyf[name]
        glyph.recalcBounds(glyf)
        if hasattr(glyph, "xMin"):
            hmtx[name] = (hmtx[name][0], glyph.xMin)


def set_names(font: TTFont, names: Mapping[int, str]) -> None:
    """Replaces the name table."""
    table = font["name"]
    table.names = []
    for name_id, value in names.items():
        table.setName(value, name_id, 3, 1, 0x409)


def copyright_notice(font: TTFont, path: Path) -> str:
    """The copyright record of a source font."""
    notice = font["name"].getDebugName(0)
    if notice is None:
        raise BuildError(f"{path} has no copyright notice")
    return notice


def run(prog: str, command: Callable[[], None]) -> int:
    """Runs a builder's command line and returns the exit status."""
    try:
        command()
    except KeyboardInterrupt:
        return 130
    except BrokenPipeError:
        # So that the interpreter's own flush at the end says nothing either.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        return 1
    except (BuildError, TTLibError, OSError) as error:
        print(f"{prog}: {error}", file=sys.stderr)
        return 1
    return 0
