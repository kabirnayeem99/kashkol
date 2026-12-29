#!/usr/bin/env python3
"""Draws the bar charts of the readme into charts/, each for light and dark pages.

    python3 docs/charts.py

The figures are medians from the logs of Kashkol and KOReader on one
Paperwhite 4; the readme says how many of each. Change them here.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import TYPE_CHECKING, Final, NamedTuple

if TYPE_CHECKING:
    from collections.abc import Sequence

PROG: Final = "charts.py"
FOLDER: Final = Path(__file__).resolve().parent / "charts"
FONT: Final = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"

ICONS: Final = FOLDER.parents[1] / "kindle/crates/ui/icons"

# Pixels: a bar, the step to the next one, and what is above and below them.
BAR: Final = 20
STEP: Final = 32
HEADING: Final = 46
GAP: Final = 18
FOOT: Final = 34
ROUND: Final = 4
SIGN: Final = 22
# The grid the icons are drawn on.
GRID: Final = 256
# The room right of the longest bar, for its figure and how often it was measured.
FIGURE: Final = 150

# How the Kindle app's icons name their second, lighter tone.
SHADE: Final = 'style="fill:var(--t2,#ccc)"'

# Two icons that the Kindle app has no need for.
DRAWN: Final = {
    "bolt": f'<path d="M152 24L56 144H124L104 232L200 112H132Z" {SHADE}/>',
    "chip": f'<path d="M64 64H192V192H64Z" {SHADE}/><path d="M104 104H152V152H104ZM96 64V32'
    'M160 64V32M96 192V224M160 192V224M64 96H32M64 160H32M192 96H224M192 160H224"/>',
}


class Look(NamedTuple):
    """The colours on one kind of page."""

    text: str
    quiet: str
    axis: str
    ours: str
    other: str
    shade: str


class Row(NamedTuple):
    """One bar. `ours` is in Kashkol's colour; the others are grey."""

    icon: str
    name: str
    value: float
    figure: str
    times: str = ""
    ours: bool = True


class Group(NamedTuple):
    """Bars under one heading, with what they come to in a few words."""

    icon: str
    heading: str
    remark: str
    rows: tuple[Row, ...]


class Chart(NamedTuple):
    """A picture: its bars share one scale."""

    name: str
    title: str
    width: int
    names: int
    groups: tuple[Group, ...]
    foot: str


LOOKS: Final = {
    "light": Look("#191919", "#666666", "#d0d0d0", "#2da44e", "#b4b4b4", "#dcdcdc"),
    "dark": Look("#efefef", "#9c9c9c", "#444444", "#3fb950", "#6a6a6a", "#444444"),
}

CHARTS: Final = (
    Chart(
        "everyday",
        "How long Kashkol takes on a Paperwhite 4, in seconds",
        720,
        174,
        (
            Group(
                "clock",
                "Waiting",
                "typical time on a Paperwhite 4",
                (
                    Row("settings", "Quick settings", 0.22, "0.22 s", "6 times"),
                    Row("page", "Turn a page", 0.25, "0.25 s", "141 times"),
                    Row("books", "Scroll the library", 0.49, "0.49 s", "26 times"),
                    Row("light3", "Wake to your page", 0.5, "0.50 s", "17 times"),
                    Row("read", "Open a book", 0.69, "0.69 s", "6 times"),
                ),
            ),
        ),
        "Until the new picture goes to the screen. In grey: how often it was measured.",
    ),
    Chart(
        "memory",
        "Memory on a Paperwhite 4, in megabytes",
        720,
        174,
        (
            Group(
                "chip",
                "Memory",
                "never more than 32 MB so far",
                (
                    Row("chip", "Free on the Kindle", 207, "207 MB", ours=False),
                    Row("up", "Most ever used", 32, "32 MB"),
                    Row("read", "Reading a book", 20, "20 MB"),
                    Row("books", "Library with covers", 18, "18 MB"),
                ),
            ),
        ),
        "Free: before Kashkol starts. The rest: what Kashkol uses, with 231 books.",
    ),
)


def sign(name: str, left: int, top: int, look: Look, size: int = SIGN) -> str:
    """An icon in two greys."""
    lines = DRAWN.get(name)
    if lines is None:
        whole = (ICONS / f"{name}.svg").read_text("utf-8")
        lines = whole[whole.index(">") + 1 : whole.rindex("</svg>")]
    shade = f'fill="{look.shade}"'
    for old, new in (("#000", look.quiet), ("currentColor", look.quiet), (SHADE, shade)):
        lines = lines.replace(old, new)
    return (
        f'<g transform="translate({left} {top}) scale({size / GRID:.4f})" fill="none" '
        f'stroke="{look.quiet}" stroke-width="20" stroke-linejoin="round">{lines}</g>'
    )


def bar(left: int, top: int, length: float, colour: str) -> str:
    """A bar with its end rounded, and its start flat on the axis."""
    straight = max(length - ROUND, 0)
    side = BAR - 2 * ROUND
    return (
        f'<path d="M{left} {top}h{straight:.0f}a{ROUND} {ROUND} 0 0 1 {ROUND} {ROUND}v{side}'
        f'a{ROUND} {ROUND} 0 0 1 -{ROUND} {ROUND}h-{straight:.0f}z" fill="{colour}"/>'
    )


def group_lines(chart: Chart, group: Group, top: int, look: Look) -> list[str]:
    """The heading and the bars of a group that starts at `top`."""
    most = max(row.value for g in chart.groups for row in g.rows)
    room = chart.width - chart.names - FIGURE
    left = chart.names
    first = top + HEADING
    lines = [
        sign(group.icon, 4, top + 7, look, 26),
        f'<text x="38" y="{top + 27}" font-size="18" font-weight="600" fill="{look.text}">'
        f'{group.heading}<tspan dx="10" font-weight="400">{group.remark}'
        "</tspan></text>",
        f'<path d="M{left - 0.5} {first - 5}v{len(group.rows) * STEP - 2}" stroke="{look.axis}"/>',
    ]
    for i, row in enumerate(group.rows):
        y = first + i * STEP
        length = max(row.value / most * room, ROUND)
        words = f'y="{y + 15}" font-size="14"'
        weight = ' font-weight="600"' if row.ours else ""
        lines += [
            sign(row.icon, 6, y - 1, look),
            f'<text x="38" {words} fill="{look.text}"{weight}>{row.name}</text>',
            bar(left, y, length, look.ours if row.ours else look.other),
            f'<text x="{left + length + 10:.0f}" {words} fill="{look.text}"{weight}>'
            f'{row.figure}<tspan dx="8" font-size="12" font-weight="400" fill="{look.quiet}">'
            f"{row.times}</tspan></text>",
        ]
    return lines


def svg(chart: Chart, look: Look) -> str:
    """The whole picture, with its figures in words for those who hear it."""
    lines: list[str] = []
    top = 0
    for group in chart.groups:
        lines += group_lines(chart, group, top, look)
        top += HEADING + len(group.rows) * STEP + GAP
    height = top + FOOT - GAP
    told = " ".join(
        f"{g.heading}: " + ", ".join(f"{r.name} {r.figure}" for r in g.rows) + "."
        for g in chart.groups
    )
    return "\n".join(
        [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{chart.width}" height="{height}" '
            f'viewBox="0 0 {chart.width} {height}" role="img" font-family="{FONT}">',
            f"<title>{chart.title}</title>",
            f"<desc>{told}</desc>",
            *lines,
            f'<text x="38" y="{height - 12}" font-size="12" fill="{look.quiet}">'
            f"{chart.foot}</text></svg>\n",
        ]
    )


def main(argv: Sequence[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Draws the bar charts of the readme into docs/charts.",
        epilog="example: python3 docs/charts.py",
    )
    parser.parse_args(argv)
    try:
        for chart in CHARTS:
            for name, look in LOOKS.items():
                (FOLDER / f"{chart.name}-{name}.svg").write_text(svg(chart, look), "utf-8")
    except OSError as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
