#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Draws Kashkol's own sleep pictures that lie over the page: the sticker and the frame.

    python3 kindle/crates/kashkol/pictures/draw.py

Writes sticker.png (built into the app: the line drawing with a white edge) and
sleep/kashkol-*.png (copied to kashkol/sleep on the Kindle). Each is grey with
alpha; where alpha is 0 the page stays in view. Needs Pillow.
"""

import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
KINDLE = HERE.parents[2]
SCREEN = (1072, 1448)
FINE = 3  # Drawn this much larger, then shrunk: smooth edges.
EDGE = 22  # The white edge of a sticker.
INK, DARK, PALE, PAPER = 0, 85, 204, 255


def star(cx, cy, r, inner=0.62):
    """The eight-pointed star of two squares."""
    return [(cx + (r if i % 2 == 0 else r * inner) * math.cos(math.pi * i / 8),
             cy + (r if i % 2 == 0 else r * inner) * math.sin(math.pi * i / 8))
            for i in range(16)]


def hull(points):
    """The convex outline of the points: one calm shape round a group."""
    points = sorted(set(points))

    def half(run):
        kept = []
        for p in run:
            while len(kept) > 1 and ((kept[-1][0] - kept[-2][0]) * (p[1] - kept[-2][1])
                                     <= (kept[-1][1] - kept[-2][1]) * (p[0] - kept[-2][0])):
                kept.pop()
            kept.append(p)
        return kept[:-1]

    return half(points) + half(points[::-1])


def filled(alpha):
    """What the drawing and its edge enclose is white too: no scrap of the page
    shows through from inside."""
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


def finished(grey, alpha, size):
    """Shrunk, in the panel's 16 greys, and the same grey wherever nothing shows."""
    grey = grey.resize(size, Image.LANCZOS).point(lambda v: (v + 8) // 17 * 17)
    alpha = alpha.resize(size, Image.LANCZOS).point(lambda v: (v + 8) // 17 * 17)
    clear = alpha.point(lambda a: 255 if a == 0 else 0)
    grey.paste(PAPER, mask=clear)
    return Image.merge("LA", (grey, alpha))


def frame():
    """A two-strand knot band in the strapwork of the app's patterns, with an
    eight-pointed star in every eye and at each corner. Each side holds whole
    repeats; the middle is free, within a page's margin."""
    width, height = SCREEN
    out, band = 12, 52  # A white edge outside, and the knot inside it.
    mid = out + band / 2
    size = (width * FINE, height * FINE)
    grey, alpha = Image.new("L", size, PAPER), Image.new("L", size, 0)
    pen = ImageDraw.Draw(grey)
    fine = lambda points: [(x * FINE, y * FINE) for x, y in points]

    def border(inset, thick, value, on):
        ImageDraw.Draw(on).rectangle(
            (inset * FINE, inset * FINE, (width - inset) * FINE - 1, (height - inset) * FINE - 1),
            outline=value, width=thick * FINE)

    border(0, out + band + 4, 255, alpha)  # No wider: the words begin at about 70.
    border(out, band, 221, grey)
    border(out, 6, INK, grey)
    border(out + band - 4, 4, INK, grey)

    def strand(points):
        pen.line(fine(points), fill=INK, width=13 * FINE, joint="curve")
        pen.line(fine(points), fill=PAPER, width=5 * FINE, joint="curve")

    def side(length, at):
        start, end = out + band, length - out - band
        eyes = round((end - start) / 76)  # Whole repeats.
        eye = (end - start) / eyes
        wave = lambda t, sign: at(start + t * eye, mid + sign * 13 * math.sin(math.pi * t))
        for i in range(eyes):
            part = lambda sign, a, b: [wave(i + a + (b - a) * k / 24, sign) for k in range(25)]
            strand(part(1, 0, 1))
            strand(part(-1, 0, 1))
            # Over and under by turns: one strand again where they cross.
            sign = 1 if i % 2 else -1
            if i:
                strand([wave(i - 0.22 + 0.44 * k / 12, sign) for k in range(13)])
            pen.polygon(fine(star(*at(start + (i + 0.5) * eye, mid), 8)), fill=INK)

    side(width, lambda along, across: (along, across))
    side(width, lambda along, across: (along, height - across))
    side(height, lambda along, across: (across, along))
    side(height, lambda along, across: (width - across, along))
    corner = out + band / 2
    for x in (corner, width - corner):
        for y in (corner, height - corner):
            box = (x - 30, y - 30, x + 30, y + 30)
            pen.rectangle([v * FINE for v in box], fill=PAPER, outline=INK, width=5 * FINE)
            pen.polygon(fine(star(x, y, 23)), fill=DARK)
            ImageDraw.Draw(alpha).rectangle([v * FINE for v in (x - 34, y - 34, x + 34, y + 34)],
                                            fill=255)
    return finished(grey, alpha, SCREEN)


def sticker():
    """The line drawing of the app, with its white edge."""
    art = Image.open(KINDLE / "crates/ui/assets/drawing.png").convert("LA")
    ink, shown = art.split()
    flat = Image.new("L", art.size, PAPER)
    flat.paste(ink, mask=shown)
    side, room = 520, 60
    size = side + 2 * room
    big = Image.new("L", (size * 2, size * 2), PAPER)
    big.paste(flat.resize((side * 2, side * 2), Image.BICUBIC), (room * 2, room * 2))
    # Sharp again after the enlargement, then shrunk for a smooth edge.
    big = big.point(lambda v: min(255, max(0, (v - 128) * 3 + 128)))
    mask = big.point(lambda v: 255 if v < 160 else 0)

    def grown(image, by):
        for _ in range(by // 4):
            image = image.filter(ImageFilter.MaxFilter(9))
        return image

    def shrunk(image, by):
        for _ in range(by // 4):
            image = image.filter(ImageFilter.MinFilter(9))
        return image

    # Grown further and taken back, so that the parts make one sticker; what is
    # enclosed is white too.
    close = 40
    # The word stands under the shelf: its dots and letters get one outline.
    under = round(side * 2 * 0.775) + room * 2
    word = mask.crop((0, under, mask.width, mask.height))
    ink = word.load()
    found = [(x, y + under) for y in range(0, word.height, 2)
             for x in range(0, word.width, 2) if ink[x, y]]
    ImageDraw.Draw(mask).polygon(hull(found), fill=255)
    around = shrunk(grown(mask, 2 * EDGE + close), close)
    alpha = filled(around)
    whole = finished(big, alpha, (size, size))
    return whole.crop(whole.getchannel("A").getbbox())


def keep(image, file):
    """Saved as a palette of its pairs of grey and alpha, with the alphas in a
    tRNS chunk: nothing lost, and smaller and quicker to decode than both."""
    file.parent.mkdir(exist_ok=True)
    pairs = list(zip(image.getchannel(0).tobytes(), image.getchannel(1).tobytes()))
    table = sorted(set(pairs))
    index = {pair: number for number, pair in enumerate(table)}
    small = Image.frombytes("P", image.size, bytes(map(index.__getitem__, pairs)))
    small.putpalette([v for grey, _ in table for v in (grey,) * 3])
    small.save(file, optimize=True, transparency=bytes(alpha for _, alpha in table))
    print(f"{file}: {image.size[0]}x{image.size[1]}, {file.stat().st_size} bytes")


if __name__ == "__main__":
    keep(sticker(), HERE / "sticker.png")
    keep(frame(), HERE / "sleep" / "kashkol-frame.png")
