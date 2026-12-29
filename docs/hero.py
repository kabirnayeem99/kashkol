#!/usr/bin/env python3
"""Draws hero-mac-kindle.png (1660 x 992) from hero.svg with Google Chrome, headless.

    python3 docs/hero.py

CHROME names another Chrome or Chromium. Needs Pillow, which makes the file
small: 256 colours, among them true greys for the e-reader and the strengths
of the shadow.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import TYPE_CHECKING, Final

from PIL import Image

if TYPE_CHECKING:
    from collections.abc import Sequence

PROG: Final = "hero.py"
HERE: Final = Path(__file__).resolve().parent
CHROME: Final = os.environ.get(
    "CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
)


def draw(target: Path) -> None:
    """Chrome's picture of hero.svg, at twice its size."""
    with tempfile.TemporaryDirectory() as profile:
        subprocess.run(
            [
                CHROME,
                "--headless=new",
                "--disable-gpu",
                "--hide-scrollbars",
                "--user-data-dir=" + profile,
                "--force-device-scale-factor=2",
                "--default-background-color=00000000",
                "--window-size=830,496",
                "--screenshot=" + str(target),
                (HERE / "hero.svg").as_uri(),
            ],
            check=True,
            capture_output=True,
        )


def mapped(source: Image.Image, palette: Sequence[int]) -> Image.Image:
    """The picture in the colours of the palette, dithered."""
    model = Image.new("P", (1, 1))
    model.putpalette(palette)
    return source.quantize(palette=model, dither=Image.Dither.FLOYDSTEINBERG)


def smaller(path: Path) -> None:
    """A palette of 184 picture colours, 24 greys and 48 strengths of shadow."""
    image = Image.open(path).convert("RGBA")
    colour = image.convert("RGB")
    greys = [v for i in range(24) for v in [round(i * 255 / 23)] * 3]
    reduced = colour.quantize(184, method=Image.Quantize.MEDIANCUT).getpalette()
    picked = (reduced or [])[: 184 * 3]
    strengths = [i * 3 for i in range(40)] + [130 + i * 15 for i in range(8)]

    out = mapped(colour, picked + greys)
    # The e-reader's screen gets greys only (its place in hero.svg, doubled).
    box = (1170, 266, 1582, 824)
    screen = mapped(colour.crop(box), greys * 10)
    out.paste(Image.frombytes("P", screen.size, bytes(184 + i % 24 for i in screen.tobytes())), box)
    pixels = bytearray(out.tobytes())
    for at, alpha in enumerate(image.getchannel("A").tobytes()):
        if alpha < 250:
            gaps = [abs(strength - alpha) for strength in strengths]
            pixels[at] = 208 + gaps.index(min(gaps))
    out = Image.frombytes("P", image.size, bytes(pixels))
    out.putpalette(picked + greys + [0] * 144)
    out.save(path, optimize=True, transparency=bytes([255] * 208 + strengths))


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Draws docs/hero-mac-kindle.png from docs/hero.svg.",
        epilog="example: python3 docs/hero.py",
    )
    try:
        parser.parse_args(argv)
        target = HERE / "hero-mac-kindle.png"
        draw(target)
        smaller(target)
    except KeyboardInterrupt:
        return 130
    except (OSError, subprocess.SubprocessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
