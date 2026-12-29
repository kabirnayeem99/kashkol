#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Draws Kashkol's own sleep pictures that lie over the page: the sticker and the frame.

    python3 kindle/crates/kashkol/pictures/draw.py

Writes sticker.png (built into the app: the line drawing with a white edge) and
sleep/kashkol-*.png (copied to kashkol/sleep on the Kindle). Each is grey with
alpha; where alpha is 0 the page stays in view. Needs Pillow.
"""

from __future__ import annotations

import argparse
import math
import os
import sys
from pathlib import Path
from typing import TYPE_CHECKING, Final

from PIL import Image, ImageChops, ImageDraw, ImageFilter

if TYPE_CHECKING:
    from collections.abc import Callable, Sequence

Point = tuple[float, float]

PROG: Final = "draw.py"
HERE: Final = Path(__file__).resolve().parent
KINDLE: Final = HERE.parents[2]
SCREEN: Final = (1072, 1448)
FINE: Final = 3  # Drawn this much larger, then shrunk: smooth edges.
EDGE: Final = 22  # The white edge of a sticker.
INK: Final = 0
DARK: Final = 85
PALE: Final = 204
PAPER: Final = 255


def star(cx: float, cy: float, r: float, inner: float = 0.62) -> list[Point]:
    """The eight-pointed star of two squares."""
    return [
        (
            cx + (r if i % 2 == 0 else r * inner) * math.cos(math.pi * i / 8),
            cy + (r if i % 2 == 0 else r * inner) * math.sin(math.pi * i / 8),
        )
        for i in range(16)
    ]


def hull(points: Sequence[Point]) -> list[Point]:
    """The convex outline of the points: one calm shape round a group."""
    ordered = sorted(set(points))

    def half(run: list[Point]) -> list[Point]:
        kept: list[Point] = []
        for p in run:
            while len(kept) > 1 and (
                (kept[-1][0] - kept[-2][0]) * (p[1] - kept[-2][1])
                <= (kept[-1][1] - kept[-2][1]) * (p[0] - kept[-2][0])
            ):
                kept.pop()
            kept.append(p)
        return kept[:-1]

    return half(ordered) + half(ordered[::-1])


def filled(alpha: Image.Image) -> Image.Image:
    """What the drawing and its edge enclose is white too.

    No scrap of the page shows through from inside.
    """
    # The slits a wide line leaves at its joints are closed first.
    closed = alpha.filter(ImageFilter.MaxFilter(7)).filter(ImageFilter.MinFilter(7))
    alpha = ImageChops.lighter(alpha, closed)
    outside = alpha.point(lambda a: 255 if a > 0 else 0)
    # A clear frame round it, so that one fill reaches all that is outside.
    room = Image.new("L", (alpha.width + 2, alpha.height + 2), 0)
    room.paste(outside, (1, 1))
    ImageDraw.floodfill(room, (0, 0), 128, thresh=0)
    holes = room.crop((1, 1, alpha.width + 1, alpha.height + 1))
    return ImageChops.lighter(alpha, holes.point(lambda v: 255 if v == 0 else 0))


def finished(grey: Image.Image, alpha: Image.Image, size: tuple[int, int]) -> Image.Image:
    """Shrunk, in the display's 16 greys, and the same grey wherever nothing shows."""
    grey = grey.resize(size, Image.LANCZOS).point(lambda v: (v + 8) // 17 * 17)
    alpha = alpha.resize(size, Image.LANCZOS).point(lambda v: (v + 8) // 17 * 17)
    clear = alpha.point(lambda a: 255 if a == 0 else 0)
    grey.paste(PAPER, mask=clear)
    return Image.merge("LA", (grey, alpha))


def enlarged(points: Sequence[Point]) -> list[Point]:
    """The points on the larger canvas."""
    return [(x * FINE, y * FINE) for x, y in points]


def box(inset: int) -> tuple[int, int, int, int]:
    """The screen's rectangle, `inset` from its edges, on the larger canvas."""
    width, height = SCREEN
    return (inset * FINE, inset * FINE, (width - inset) * FINE - 1, (height - inset) * FINE - 1)


def strand(pen: ImageDraw.ImageDraw, points: Sequence[Point]) -> None:
    """One strand of the knot: white between two black lines."""
    pen.line(enlarged(points), fill=INK, width=13 * FINE, joint="curve")
    pen.line(enlarged(points), fill=PAPER, width=5 * FINE, joint="curve")


def side(
    pen: ImageDraw.ImageDraw,
    length: int,
    band: tuple[float, float],
    at: Callable[[float, float], Point],
) -> None:
    """The knot along one side; `at` places a point given along and across it."""
    margin, mid = band
    start, end = margin, length - margin
    eyes = round((end - start) / 76)  # Whole repeats.
    eye = (end - start) / eyes

    def wave(t: float, sign: int) -> Point:
        return at(start + t * eye, mid + sign * 13 * math.sin(math.pi * t))

    def part(i: int, sign: int) -> list[Point]:
        return [wave(i + k / 24, sign) for k in range(25)]

    for i in range(eyes):
        strand(pen, part(i, 1))
        strand(pen, part(i, -1))
        # Over and under by turns: one strand again where they cross.
        sign = 1 if i % 2 else -1
        if i:
            strand(pen, [wave(i - 0.22 + 0.44 * k / 12, sign) for k in range(13)])
        pen.polygon(enlarged(star(*at(start + (i + 0.5) * eye, mid), 8)), fill=INK)


def frame() -> Image.Image:
    """A two-strand knot band in the strapwork of the app's patterns.

    An eight-pointed star is in every eye and at each corner. Each side holds
    whole repeats; the middle is free, within a page's margin.
    """
    width, height = SCREEN
    out, band = 12, 52  # A white edge outside, and the knot inside it.
    mid = out + band / 2
    size = (width * FINE, height * FINE)
    grey, alpha = Image.new("L", size, PAPER), Image.new("L", size, 0)
    pen = ImageDraw.Draw(grey)

    def border(inset: int, thick: int, value: int, on: Image.Image) -> None:
        ImageDraw.Draw(on).rectangle(box(inset), outline=value, width=thick * FINE)

    border(0, out + band + 4, 255, alpha)  # No wider: the words begin at about 70.
    border(out, band, 221, grey)
    border(out, 6, INK, grey)
    border(out + band - 4, 4, INK, grey)

    knot = (out + band, mid)
    side(pen, width, knot, lambda along, across: (along, across))
    side(pen, width, knot, lambda along, across: (along, height - across))
    side(pen, height, knot, lambda along, across: (across, along))
    side(pen, height, knot, lambda along, across: (width - across, along))
    corner = out + band / 2
    for x in (corner, width - corner):
        for y in (corner, height - corner):
            square = (x - 30, y - 30, x + 30, y + 30)
            pen.rectangle([v * FINE for v in square], fill=PAPER, outline=INK, width=5 * FINE)
            pen.polygon(enlarged(star(x, y, 23)), fill=DARK)
            ImageDraw.Draw(alpha).rectangle(
                [v * FINE for v in (x - 34, y - 34, x + 34, y + 34)], fill=255
            )
    return finished(grey, alpha, SCREEN)


def grown(image: Image.Image, by: int) -> Image.Image:
    """The white of a mask grown by `by` pixels."""
    for _ in range(by // 4):
        image = image.filter(ImageFilter.MaxFilter(9))
    return image


def shrunk(image: Image.Image, by: int) -> Image.Image:
    """The white of a mask taken back by `by` pixels."""
    for _ in range(by // 4):
        image = image.filter(ImageFilter.MinFilter(9))
    return image


def sticker() -> Image.Image:
    """The line drawing of the app, with its white edge."""
    art = Image.open(KINDLE / "crates/ui/assets/drawing.png").convert("LA")
    ink, shown = art.split()
    flat = Image.new("L", art.size, PAPER)
    flat.paste(ink, mask=shown)
    side_length, room = 520, 60
    size = side_length + 2 * room
    big = Image.new("L", (size * 2, size * 2), PAPER)
    enlargement = flat.resize((side_length * 2, side_length * 2), Image.BICUBIC)
    big.paste(enlargement, (room * 2, room * 2))
    # Sharp again after the enlargement, then shrunk for a smooth edge.
    big = big.point(lambda v: min(255, max(0, (v - 128) * 3 + 128)))
    mask = big.point(lambda v: 255 if v < 160 else 0)

    # Grown further and taken back, so that the parts make one sticker; what is
    # enclosed is white too.
    close = 40
    # The word stands under the shelf: its dots and letters get one outline.
    under = round(side_length * 2 * 0.775) + room * 2
    word = mask.crop((0, under, mask.width, mask.height))
    pixels = word.load()
    found: list[Point] = [
        (x, y + under)
        for y in range(0, word.height, 2)
        for x in range(0, word.width, 2)
        if pixels[x, y]
    ]
    ImageDraw.Draw(mask).polygon(hull(found), fill=255)
    around = shrunk(grown(mask, 2 * EDGE + close), close)
    alpha = filled(around)
    whole = finished(big, alpha, (size, size))
    return whole.crop(whole.getchannel("A").getbbox())


def keep(image: Image.Image, file: Path) -> str:
    """Saves as a palette of the image's pairs of grey and alpha.

    The alphas are in a tRNS chunk: nothing lost, and smaller and quicker to
    decode than both. Returns a line that tells what was written.
    """
    file.parent.mkdir(exist_ok=True)
    pairs = list(zip(image.getchannel(0).tobytes(), image.getchannel(1).tobytes()))
    table = sorted(set(pairs))
    index = {pair: number for number, pair in enumerate(table)}
    small = Image.frombytes("P", image.size, bytes(map(index.__getitem__, pairs)))
    small.putpalette([v for grey, _ in table for v in (grey,) * 3])
    small.save(file, optimize=True, transparency=bytes(alpha for _, alpha in table))
    return f"{file}: {image.size[0]}x{image.size[1]}, {file.stat().st_size} bytes"


def emit(text: str) -> None:
    """Prints to stdout. A reader that has gone, as `head` does, is no error."""
    try:
        print(text, flush=True)
    except BrokenPipeError:
        # So that the interpreter's own flush at the end says nothing either.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Draws Kashkol's sleep pictures into this script's folder.",
        epilog="example: python3 kindle/crates/kashkol/pictures/draw.py",
    )
    try:
        parser.parse_args(argv)
        emit(keep(sticker(), HERE / "sticker.png"))
        emit(keep(frame(), HERE / "sleep" / "kashkol-frame.png"))
    except KeyboardInterrupt:
        return 130
    except OSError as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
