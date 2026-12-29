#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Turns an SVG drawing into a sleep picture that lies over the page.

    python3 svg.py DRAWING.svg PICTURE.png

DRAWING may be - for standard input. The drawing is fitted into the screen,
1072x1448, keeping its shape: draw on a viewBox of that size to place things
yourself. It gets the white edge of a sticker, what it encloses is white, and
the rest is clear. Needs Pillow and Google Chrome (or the program named in
CHROME).

The SVG is not trusted. It is shown to the browser as an image, where it can run
no script and load nothing outside itself; the page around it allows nothing
else, the browser's profile is new and thrown away, and its network is cut off.
"""

from __future__ import annotations

import argparse
import base64
import math
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Final

from PIL import Image, ImageChops

from draw import EDGE, PAPER, SCREEN, emit, filled, finished, keep

PROG: Final = "svg.py"
CHROME: Final = os.environ.get(
    "CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
)
LARGEST: Final = 4 << 20
FINE: Final = 2  # Drawn this much larger, then shrunk: a smooth outer edge.
# Edges nearer than twice this run into one white shape: no slivers of page.
CLOSE: Final = 18


class DrawingError(Exception):
    """Why no picture was made."""


def render(svg: bytes) -> Image.Image:
    """The drawing as the browser shows it, FINE times the screen."""
    width, height = SCREEN
    page = (
        '<!DOCTYPE html><meta http-equiv="Content-Security-Policy" '
        "content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">"
        "<style>html,body{margin:0;background:transparent}"
        f"img{{display:block;width:{width}px;height:{height}px;object-fit:contain}}</style>"
        f'<img src="data:image/svg+xml;base64,{base64.b64encode(svg).decode()}">'
    )
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        (folder / "page.html").write_text(page)
        shot = folder / "shot.png"
        subprocess.run(
            [
                CHROME,
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                f"--user-data-dir={folder / 'profile'}",
                "--no-first-run",
                "--disable-extensions",
                "--disable-background-networking",
                "--proxy-server=127.0.0.1:9",
                "--proxy-bypass-list=<-loopback>",
                "--default-background-color=00000000",
                f"--force-device-scale-factor={FINE}",
                f"--window-size={width},{height}",
                f"--screenshot={shot}",
                (folder / "page.html").as_uri(),
            ],
            check=True,
            timeout=60,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        with Image.open(shot) as image:
            if image.size != (width * FINE, height * FINE):
                raise DrawingError(f"the browser drew {image.size}, not {FINE} times {SCREEN}")
            return image.convert("RGBA")


def outside(svg: bytes) -> list[str]:
    """What the drawing asks for from elsewhere: the browser would only mark its place."""
    try:
        # Safe to parse: load() has refused document types and entities.
        root = ET.fromstring(svg)  # noqa: S314
    except ET.ParseError as error:
        raise DrawingError(f"not an SVG: {error}") from error
    return [
        value
        for element in root.iter()
        for name, value in element.attrib.items()
        if name.rsplit("}", 1)[-1] in ("href", "src")
        and not value.strip().startswith(("#", "data:"))
    ]


def widened(mask: Image.Image, by: int) -> Image.Image:
    """Grown by `by` pixels, round at the corners."""
    grown = mask
    for radius in range(by, 0, -max(1, by // 3)):
        for step in range(48):
            angle = 2 * math.pi * step / 48
            moved = Image.new("L", mask.size, 0)
            moved.paste(mask, (round(radius * math.cos(angle)), round(radius * math.sin(angle))))
            grown = ImageChops.lighter(grown, moved)
    return grown


def picture(drawing: Image.Image) -> Image.Image:
    """The sleep picture of a rendered drawing."""
    alpha = drawing.getchannel("A")
    if not alpha.getbbox():
        raise DrawingError("the drawing shows nothing")
    # Over white, as it lies on the edge.
    white = Image.new("RGBA", drawing.size, (255,) * 4)
    grey = Image.alpha_composite(white, drawing).convert("L")
    mask = alpha.point(lambda a: 255 if a > 96 else 0)
    wide = widened(mask, (EDGE + CLOSE) * FINE)
    around = filled(ImageChops.invert(widened(ImageChops.invert(wide), CLOSE * FINE)))
    around = ImageChops.lighter(around, alpha)
    grey = Image.composite(grey, Image.new("L", drawing.size, PAPER), around)
    return finished(grey, around, SCREEN)


def load(source: str) -> bytes:
    """The SVG of a file, or of standard input for -, if it may be rendered."""
    if source == "-":
        svg = sys.stdin.buffer.read(LARGEST + 1)
    else:
        with Path(source).open("rb") as file:
            svg = file.read(LARGEST + 1)
    if len(svg) > LARGEST:
        raise DrawingError("the drawing is larger than 4 MB")
    # The usual line naming the SVG standard goes. A drawing needs no other
    # declaration, and entities can be made to grow without end.
    svg = re.sub(rb"<!DOCTYPE[^>\[]*>", b"", svg)
    if b"<!DOCTYPE" in svg or b"<!ENTITY" in svg:
        raise DrawingError("the drawing declares a document type or entities: refused")
    if links := outside(svg):
        raise DrawingError(
            f"the drawing links outside itself: {links[0]!r}. Embed it, or take it out."
        )
    return svg


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Turns an SVG drawing into a sleep picture that lies over the page.",
        epilog=f"example: python3 {PROG} moon.svg sleep/moon.png",
    )
    parser.add_argument("drawing", metavar="DRAWING.svg", help="the drawing, or - for stdin")
    parser.add_argument("picture", metavar="PICTURE.png", type=Path, help="the file to write")
    try:
        args = parser.parse_args(argv)
        source: str = args.drawing
        target: Path = args.picture
        emit(keep(picture(render(load(source))), target.resolve()))
    except KeyboardInterrupt:
        return 130
    except (DrawingError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
