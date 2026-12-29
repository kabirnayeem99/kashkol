#!/usr/bin/env python3
"""Draws the picture behind the window of the disk image, and the icon of the disk.

    macos/dmg/draw_art.py

Everything is a shape cut or torn from flat paper, in the colours of the logo.
Each random step has a fixed seed, so the same script gives the same pictures.
"""

from __future__ import annotations

import argparse
import math
import random
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import TYPE_CHECKING, Final

sys.path.insert(0, str(Path(__file__).resolve().parent))
import layout

if TYPE_CHECKING:
    from collections.abc import Sequence

PROG: Final = "draw_art.py"
HERE: Final = Path(__file__).resolve().parent
ART: Final = HERE / "art"
FONTS: Final = HERE.parent.parent / "kindle" / "fonts"

Point = tuple[float, float]

# Measured in the logo
BLUE: Final = "#3547E0"
RED: Final = "#F64C3B"
CREAM: Final = "#FFFAEF"
YELLOW: Final = "#FFB81D"
PINK: Final = "#FF83A8"
WHITE: Final = "#FFFFFF"
# The same blue, a little deeper and a little lighter, for paper on paper
DEEP_BLUE: Final = "#2A3AC8"
# Finder writes a label in black or in white. On these two, both can be read:
# each has a contrast of at least 4.5 to black and to white.
LABEL_BLUE: Final = "#566AEC"
LABEL_RED: Final = "#E0301E"

ICON_SIZES: Final = (16, 32, 128, 256, 512)
SHAMSA_PETALS: Final = 16
NAME: Final = "کشکول"
WHAT_TO_DO: Final = "Put Kashkol in the bowl to install it."
FIRST_START: Final = (
    "macOS blocks the first start. To allow it, open System Settings,",
    "then Privacy &amp; Security, and click Open Anyway.",
)

# The kaf of the logo, in the logo's own 1024 units
KAF: Final = (
    "M727 592 Q742 586 744 601 L739 631 L673 677 L682 738 Q684 768 660 790 "
    "Q622 826 584 827 Q548 824 542 786 Q541 764 558 733 Q568 721 578 731 "
    "Q582 738 570 768 Q580 780 596 779 Q622 776 650 760 L640 695 L653 667 L657 641 Z"
)


def near(value: float) -> str:
    """A coordinate, short."""
    return f"{value:.1f}".removesuffix(".0")


def path(points: Sequence[Point]) -> str:
    """A closed path through the points."""
    return "M" + " ".join(f"{near(x)} {near(y)}" for x, y in points) + "Z"


def shape(outline: str, colour: str, more: str = "") -> str:
    """One piece of paper. Smaller outlines in the same path are holes."""
    return f'<path d="{outline}" fill="{colour}" fill-rule="evenodd"{more}/>'


def turned(points: Sequence[Point], degrees: float, by: Point = (0, 0)) -> list[Point]:
    """The points turned about 0, 0 and then moved."""
    sin, cos = math.sin(math.radians(degrees)), math.cos(math.radians(degrees))
    return [(x * cos - y * sin + by[0], x * sin + y * cos + by[1]) for x, y in points]


def curve(start: Point, first: Point, second: Point, end: Point, steps: int = 24) -> list[Point]:
    """Points on a Bezier curve, without its end."""
    points: list[Point] = []
    for step in range(steps):
        t = step / steps
        u = 1 - t
        a, b, c, d = u**3, 3 * u * u * t, 3 * u * t * t, t**3
        points.append(
            (
                a * start[0] + b * first[0] + c * second[0] + d * end[0],
                a * start[1] + b * first[1] + c * second[1] + d * end[1],
            )
        )
    return points


def torn(points: Sequence[Point], seed: int, rough: float = 1.6) -> list[Point]:
    """The outline as a hand tears it: large bites, with fine fibres on them."""
    chance = random.Random(seed)  # noqa: S311  a picture, not a secret
    edge: list[Point] = []
    bite = 0.0
    for (x, y), (to_x, to_y) in zip(points, [*points[1:], points[0]]):
        length = math.hypot(to_x - x, to_y - y)
        if length == 0:
            continue
        steps = max(1, round(length / 2.2))
        out_x, out_y = (to_y - y) / length, (x - to_x) / length
        for step in range(steps):
            t = step / steps
            bite = 0.86 * bite + chance.gauss(0, 0.5) * rough
            off = bite + chance.gauss(0, 0.22) * rough
            edge.append((x + (to_x - x) * t + out_x * off, y + (to_y - y) * t + out_y * off))
    return edge


def torn_sheet(points: Sequence[Point], colour: str, seed: int, rough: float = 1.6) -> str:
    """A torn sheet: where the tear splits the paper, its white inside shows."""
    under = shape(path(torn(points, seed + 1000, rough * 1.15)), WHITE)
    return under + shape(path(torn(points, seed, rough)), colour)


# The shamsa, the sun that opens a manuscript, here behind the app


def petals(at: Point, inner: float, outer: float, seed: int, *, half: bool = False) -> str:
    """A ring of pointed petals cut in one piece, none quite like the next."""
    chance = random.Random(seed)  # noqa: S311  a picture, not a secret
    wide = 360 / SHAMSA_PETALS
    points: list[Point] = []
    for number in range(SHAMSA_PETALS):
        turn = (number + (0.5 if half else 0)) * wide + chance.gauss(0, 0.7)
        tip = outer + chance.gauss(0, 1.5)
        side = math.radians(wide / 2)
        low_x, low_y = inner * math.cos(side), inner * math.sin(side)
        belly = (inner + (tip - inner) * 0.55, low_y * 1.28)
        neck = (tip - (tip - inner) * 0.16, low_y * 0.16)
        one = curve((low_x, -low_y), (belly[0], -belly[1]), (neck[0], -neck[1]), (tip, 0), 9)
        one += curve((tip, 0), neck, belly, (low_x, low_y), 9)
        points += turned(one, turn, at)
    return path(points)


def drops(at: Point, inner: float, outer: float, wide: float, *, half: bool = False) -> str:
    """A ring of drops, as holes to be cut from petals."""
    chance = random.Random(round(outer))  # noqa: S311  a picture, not a secret
    holes: list[str] = []
    for number in range(SHAMSA_PETALS):
        turn = (number + (0.5 if half else 0)) * 360 / SHAMSA_PETALS + chance.gauss(0, 1.2)
        far = outer + chance.gauss(0, 0.8)
        one = curve((inner, 0), (inner, -wide), (far - 5, -wide * 0.7), (far, 0), 7)
        one += curve((far, 0), (far - 5, wide * 0.7), (inner, wide), (inner, 0), 7)
        holes.append(path(turned(one, turn, at)))
    return " ".join(holes)


def rays(at: Point, inner: float, outer: float, colour: str) -> str:
    """The fine rays about a shamsa, long and short in turn, each with its bead."""
    chance = random.Random(5)  # noqa: S311  a picture, not a secret
    parts: list[str] = []
    for number in range(SHAMSA_PETALS * 2):
        turn = number * 180 / SHAMSA_PETALS + chance.gauss(0, 0.5)
        far = (outer if number % 2 == 0 else outer - 9) + chance.gauss(0, 1)
        cut = [(inner, -1.3), (far, -0.6), (far, 0.6), (inner, 1.3)]
        bead = [
            (far + 4 + 3.4 * math.cos(step), 2.6 * math.sin(step))
            for step in (0, 0.9, 1.7, 2.5, 3.2, 4, 4.8, 5.6)
        ]
        parts += [path(turned(cut, turn, at)), path(turned(bead, turn, at))]
    return f'<path d="{" ".join(parts)}" fill="{colour}"/>'


def shamsa(at: Point) -> str:
    """The medallion, from its rays to the sheet in the middle."""
    middle = [
        (at[0] + 82 * math.cos(math.radians(a)), at[1] + 82 * math.sin(math.radians(a)))
        for a in range(0, 360, 6)
    ]
    return "".join(
        [
            rays(at, 126, 152, CREAM),
            shape(petals(at, 104, 134, 1) + drops(at, 112, 125, 3.4), YELLOW),
            shape(petals(at, 86, 113, 2, half=True) + drops(at, 93, 105, 3, half=True), RED),
            torn_sheet(middle, CREAM, 3, 1.3),
        ]
    )


def corner(at: Point, degrees: float) -> str:
    """A corner piece of a Persian book cover, blue paper on blue."""
    side = 118.0
    points: list[Point] = [(-40, -40), (side, -40), (side, 0)]
    points += curve((side, 0), (side - 4, 16), (side - 26, 10), (side - 34, 24), 10)
    points += curve((side - 34, 24), (side - 40, 40), (62, 34), (56, 56), 10)
    points += curve((56, 56), (34, 62), (40, side - 40), (24, side - 34), 10)
    points += curve((24, side - 34), (10, side - 26), (16, side - 4), (0, side), 10)
    points += [(0, side), (-40, side)]
    holes = [
        curve((14, 14), (30, 12), (42, 24), (43, 43), 9)
        + curve((43, 43), (24, 42), (12, 30), (14, 14), 9),
        curve((54, 12), (64, 6), (78, 8), (86, 12), 8)
        + curve((86, 12), (74, 20), (60, 20), (54, 12), 8),
        curve((12, 54), (6, 64), (8, 78), (12, 86), 8)
        + curve((12, 86), (20, 74), (20, 60), (12, 54), 8),
    ]
    outline = " ".join(path(turned(part, degrees, at)) for part in [points, *holes])
    return shape(outline, DEEP_BLUE)


def cartouche(at: Point, half_width: float, half_height: float, colour: str) -> str:
    """The plate for a label, with the pointed ends of a manuscript's titles."""
    end, high = half_width, half_height
    neck = end - 9
    right: list[Point] = [(neck - 7, -high)]
    right += curve((neck, -high), (neck, -high * 0.5), (neck + 5, -high * 0.45), (end + 6, 0), 8)
    right += curve((end + 6, 0), (neck + 5, high * 0.45), (neck, high * 0.5), (neck, high), 8)
    right += [(neck - 7, high)]
    left = [(-x, -y) for x, y in right]
    # A little out of level, as laid by hand
    return shape(path(turned([*right, *left], -0.8, at)), colour)


# The bowl, and what is in it


def bowl_outline(at: Point, wide: float, deep: float) -> list[Point]:
    """The half moon of the logo, its rim cut by hand. `at` is the middle of the rim."""
    x, y = at
    left, right = (x - wide, y - 3), (x + wide, y - 11)
    rim = curve(left, (x - wide * 0.55, y + 9), (x - wide * 0.1, y - 1), (x + wide * 0.1, y))
    rim += curve((x + wide * 0.1, y), (x + wide * 0.4, y + 6), (x + wide * 0.7, y + 3), right)
    low = y + deep
    foot = (x + wide * 0.04, low)
    body = curve(right, (x + wide * 1.02, y + deep * 0.55), (x + wide * 0.6, low), foot)
    body += curve(foot, (x - wide * 0.55, low), (x - wide, y + deep * 0.6), left)
    return rim + body


def kaf(at: Point, size: float) -> str:
    """The kaf cut out of the bowl, so that the blue below shows."""
    place = f"translate({at[0]} {at[1]}) scale({size}) translate(-643 -708)"
    return f'<path d="{KAF}" fill="{BLUE}" transform="{place}"/>'


def lines(
    at: Point,
    degrees: float,
    widths: Sequence[float],
    colour: str,
    gap: float = 13,
    pen: float = 4,
) -> str:
    """Writing on a page: a few strokes, a little bent."""
    strokes = "".join(
        f'<path d="M0 {near(row * gap)} q{near(width / 2)} -3 {near(width)} 1"/>'
        for row, width in enumerate(widths)
    )
    return (
        f'<g transform="translate({at[0]} {at[1]}) rotate({degrees})" fill="none" '
        f'stroke="{colour}" stroke-width="{pen}" stroke-linecap="round">{strokes}</g>'
    )


def bowl(at: Point) -> str:
    """The bowl with torn pages in it, open where the Applications folder stands."""
    x, y = at
    page = [
        *curve((x - 122, y - 122), (x - 92, y - 136), (x - 42, y - 124), (x - 6, y - 60)),
        (x - 2, y + 24),
        (x - 112, y + 24),
    ]
    leaf = [
        *curve((x + 4, y - 58), (x + 26, y - 118), (x + 66, y - 146), (x + 112, y - 150)),
        *curve((x + 112, y - 150), (x + 118, y - 120), (x + 98, y - 104), (x + 108, y - 78)),
        (x + 104, y + 24),
        (x + 4, y + 24),
    ]
    slip = [(x + 84, y - 118), (x + 146, y - 106), (x + 130, y + 20), (x + 70, y + 20)]
    return "".join(
        [
            shape(path(slip), PINK),
            torn_sheet(page, CREAM, 11, 1.7),
            torn_sheet(leaf, YELLOW, 12, 2.0),
            lines((x - 100, y - 96), 8, (30, 26), BLUE),
            shape(path(bowl_outline(at, 168, 146)), RED),
        ]
    )


def chain(start: Point, end: Point, sag: float, links: int, colour: str) -> str:
    """The chain a dervish carries the bowl by, one link flat and the next on edge."""
    parts: list[str] = []
    (x0, y0), (x1, y1) = start, end
    for number in range(links):
        t = (number + 0.5) / links
        px = x0 + (x1 - x0) * t + sag * math.sin(math.pi * t)
        py = y0 + (y1 - y0) * t
        slope = math.degrees(math.atan2(y1 - y0, x1 - x0 + sag * math.pi * math.cos(math.pi * t)))
        long = math.hypot(x1 - x0, y1 - y0) / links * 0.72
        thin = 5.2 if number % 2 == 0 else 1.8
        around = [
            (long * math.cos(math.radians(a)), thin * math.sin(math.radians(a)))
            for a in range(0, 360, 15)
        ]
        hole = [(px_ * 0.62, py_ * 0.42) for px_, py_ in around] if number % 2 == 0 else []
        outline = path(turned(around, slope, (px, py)))
        if hole:
            outline += " " + path(turned(hole, slope, (px, py)))
        parts.append(outline)
    return shape(" ".join(parts), colour)


def flying(pages: Sequence[tuple[float, float, float, float, str]]) -> str:
    """Torn scraps on their way into the bowl: x, y, turn, size and colour of each."""
    parts: list[str] = []
    for number, (x, y, turn, size, colour) in enumerate(pages):
        sheet = [(-0.62, -0.8), (0.5, -0.92), (0.66, 0.74), (-0.5, 0.86)]
        points = turned([(px * size, py * size) for px, py in sheet], turn, (x, y))
        parts.append(torn_sheet(points, colour, 40 + number, 0.9 + size / 40))
    return "".join(parts)


PAPER: Final = """
<filter id="{name}" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
<feTurbulence type="fractalNoise" baseFrequency="0.05 0.11" numOctaves="3" seed="{seed}"/>
<feColorMatrix values="0.9 0.5 0 0 -0.2  0.9 0.5 0 0 -0.2  0.9 0.5 0 0 -0.2  0 0 0 0 1"/>
<feComposite in="SourceGraphic" operator="arithmetic" k1="{much}" k2="{rest}" k3="0" k4="0"/>
</filter>"""


def paper(name: str, seed: int, much: float) -> str:
    """The mottled fibres of the paper, as in the logo."""
    return PAPER.format(name=name, seed=seed, much=much, rest=round(1 - much / 2 + 0.01, 3))


def words(at: Point, text: str, size: float, more: str = "") -> str:
    """A line of text about its middle."""
    return (
        f'<text x="{at[0]}" y="{at[1]}" font-size="{size}" text-anchor="middle" '
        f'fill="{CREAM}"{more}>{text}</text>'
    )


def picture() -> str:
    """The picture behind the window."""
    wide, high = layout.PICTURE
    window_wide, window_high = layout.WINDOW
    app, folder = layout.APP_AT, layout.APPLICATIONS_AT
    middle = window_wide / 2
    # The title bar takes some of the height, not the same in each macOS
    low = window_high - 16
    rim = (folder[0], folder[1] + 54)
    ground = "".join(
        [
            f'<rect width="{wide}" height="{high}" fill="{BLUE}"/>',
            corner((0, 0), 0),
            corner((window_wide, 0), 90),
            corner((window_wide, low), 180),
            corner((0, low), 270),
        ]
    )
    label = layout.LABEL_BELOW
    pieces = "".join(
        [
            shamsa(app),
            chain((rim[0] - 160, rim[1] - 4), (rim[0] - 128, -14), -14, 15, YELLOW),
            chain((rim[0] + 160, rim[1] - 12), (rim[0] + 128, -14), 14, 15, YELLOW),
            bowl(rim),
            kaf((rim[0] + 56, rim[1] + 82), 0.33),
            flying(
                [
                    (348, 92, -28, 11, PINK),
                    (384, 62, 16, 15, CREAM),
                    (432, 46, -10, 19, YELLOW),
                    (492, 66, 22, 23, PINK),
                ]
            ),
            lines((378, 57), 16, (13, 9), BLUE, 9, 2.4),
            lines((424, 40), -10, (17, 14), RED, 11, 2.8),
        ]
    )
    # Without the mottle of the paper, which would take from the contrast
    text = "".join(
        [
            cartouche((app[0], app[1] + label), 62, 15, LABEL_BLUE),
            cartouche((folder[0], folder[1] + label), 66, 15, LABEL_RED),
            words((middle - 44, 394), NAME, 32, ' font-family="Mutala Nastaliq"'),
            words((middle, 446), WHAT_TO_DO, 19, ' font-weight="bold"'),
            words((middle, 470), FIRST_START[0], 12.5),
            words((middle, 486), FIRST_START[1], 12.5),
        ]
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" '
        f'viewBox="0 0 {wide} {high}" font-family="Mutala">'
        f"<defs>{paper('ground', 7, 0.24)}{paper('pieces', 21, 0.16)}</defs>"
        f'<g filter="url(#ground)">{ground}</g><g filter="url(#pieces)">{pieces}</g>{text}</svg>'
    )


def cover() -> str:
    """The icon of the disk: a closed book with the flap of a Persian binding."""
    pages = [(214, 118), (846, 96), (872, 902), (222, 922)]
    board = [(176, 92), (806, 92), (806, 896), (176, 896)]
    spine = [(152, 86), (262, 90), (258, 900), (148, 902)]
    flap = [(806, 128), (806, 860), (846, 850), (918, 494), (846, 138)]
    inner = (274, 104, 794, 884)
    corners = "".join(
        f'<g transform="translate({x} {y}) scale(1.35)">{corner((0, 0), degrees)}</g>'
        for x, y, degrees in (
            (inner[0], inner[1], 0),
            (inner[2], inner[1], 90),
            (inner[2], inner[3], 180),
            (inner[0], inner[3], 270),
        )
    )
    window = path([(262, 92), (806, 92), (806, 896), (262, 896)])
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" '
        'viewBox="0 0 1024 1024">'
        f"<defs>{paper('pieces', 21, 0.2)}"
        f'<clipPath id="board"><path d="{window}"/></clipPath></defs>'
        '<g filter="url(#pieces)"><g transform="rotate(-3 512 512)">'
        f"{torn_sheet(pages, CREAM, 61, 4)}{shape(path(flap), PINK)}"
        f"{shape(path(board), BLUE)}"
        f'<g clip-path="url(#board)">{corners}</g>{torn_sheet(spine, YELLOW, 62, 3)}'
        f'<g transform="translate(534 500) scale(1.42)">{bowl((0, 0))}'
        f"{kaf((56, 66), 0.36)}</g></g></g></svg>"
    )


def render(svg: str, target: Path, wide: int) -> None:
    """The drawing as a PNG so wide, with the fonts of the repository only."""
    with tempfile.TemporaryDirectory() as folder:
        source = Path(folder) / "drawing.svg"
        source.write_text(svg, encoding="utf-8")
        fonts = [f"--use-fonts-dir={FONTS}", "--skip-system-fonts"]
        subprocess.run(["resvg", *fonts, "--width", str(wide), source, target], check=True)


def draw_icon(target: Path) -> None:
    """The icon of the disk, in every size that macOS asks for."""
    with tempfile.TemporaryDirectory() as folder:
        sizes = Path(folder) / "volume.iconset"
        sizes.mkdir()
        for size in ICON_SIZES:
            render(cover(), sizes / f"icon_{size}x{size}.png", size)
            render(cover(), sizes / f"icon_{size}x{size}@2x.png", size * 2)
        subprocess.run(["iconutil", "-c", "icns", "-o", target, sizes], check=True)


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description=(
            "Draw macos/dmg/art: the picture behind the window of the disk image, "
            "and the icon of the disk. Needs resvg (brew install resvg)."
        ),
        epilog=f"example: macos/dmg/{PROG}",
    )
    parser.parse_args(argv)
    try:
        ART.mkdir(exist_ok=True)
        wide = layout.PICTURE[0]
        render(picture(), ART / "background.png", wide)
        render(picture(), ART / "background@2x.png", wide * 2)
        draw_icon(ART / "volume.icns")
    except KeyboardInterrupt:
        return 130
    except (OSError, subprocess.SubprocessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
