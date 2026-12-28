#!/usr/bin/env python3
"""Draws hero-mac-kindle.png (1660 x 992) from hero.svg with Google Chrome, headless.

    python3 docs/hero.py

CHROME names another Chrome or Chromium. Needs Pillow, which makes the file
small: 256 colours, among them true greys for the e-reader and the strengths
of the shadow.
"""
import os
import pathlib
import subprocess
import tempfile

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent
CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")

with tempfile.TemporaryDirectory() as profile:
    subprocess.run(
        [CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars",
         "--user-data-dir=" + profile, "--force-device-scale-factor=2",
         "--default-background-color=00000000", "--window-size=830,496",
         "--screenshot=" + str(HERE / "hero-mac-kindle.png"), (HERE / "hero.svg").as_uri()],
        check=True, capture_output=True,
    )


def smaller(path):
    """A palette of 184 picture colours, 24 greys and 48 strengths of shadow."""
    image = Image.open(path).convert("RGBA")
    colour = image.convert("RGB")
    greys = [v for i in range(24) for v in [round(i * 255 / 23)] * 3]
    picked = colour.quantize(184, method=Image.Quantize.MEDIANCUT).getpalette()[: 184 * 3]
    strengths = [i * 3 for i in range(40)] + [130 + i * 15 for i in range(8)]

    def mapped(source, palette):
        model = Image.new("P", (1, 1))
        model.putpalette(palette)
        return source.quantize(palette=model, dither=Image.Dither.FLOYDSTEINBERG)

    out = mapped(colour, picked + greys)
    # The e-reader's screen gets greys only (its place in hero.svg, doubled).
    box = (1170, 266, 1582, 824)
    screen = mapped(colour.crop(box), greys * 10)
    out.paste(Image.frombytes("P", screen.size, bytes(184 + i % 24 for i in screen.tobytes())), box)
    pixels = bytearray(out.tobytes())
    for at, alpha in enumerate(image.getchannel("A").tobytes()):
        if alpha < 250:
            pixels[at] = 208 + min(range(48), key=lambda i: abs(strengths[i] - alpha))
    out = Image.frombytes("P", image.size, bytes(pixels))
    out.putpalette(picked + greys + [0] * 144)
    out.save(path, optimize=True, transparency=bytes([255] * 208 + strengths))


smaller(HERE / "hero-mac-kindle.png")
