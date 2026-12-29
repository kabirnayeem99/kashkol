#!/usr/bin/env python3
"""Draws kashkol-mac-kindle.webp (1660 x 992) from hero.svg with Google Chrome, headless.

    python3 docs/hero.py

CHROME names another Chrome or Chromium. Needs Pillow, which makes the file small.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Final

from PIL import Image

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


def smaller(source: Path, target: Path) -> None:
    """The picture as WebP, with its see-through edges."""
    with Image.open(source) as image:
        image.save(target, quality=90, method=6)


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Draws docs/kashkol-mac-kindle.webp from docs/hero.svg.",
        epilog="example: python3 docs/hero.py",
    )
    try:
        parser.parse_args(argv)
        with tempfile.TemporaryDirectory() as folder:
            drawn = Path(folder) / "hero.png"
            draw(drawn)
            smaller(drawn, HERE / "kashkol-mac-kindle.webp")
    except KeyboardInterrupt:
        return 130
    except (OSError, subprocess.SubprocessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
