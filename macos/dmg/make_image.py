#!/usr/bin/env python3
"""Makes the disk image of the Mac app, with its window laid out. build.sh starts this.

The layout goes straight into the image's .DS_Store. Finder is not asked, so no
window opens and macOS asks for no permission. Needs requirements.txt.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Final

from dmgbuild import build_dmg
from dmgbuild.core import DMGError

sys.path.insert(0, str(Path(__file__).resolve().parent))
import layout

PROG: Final = "make_image.py"
ART: Final = Path(__file__).resolve().parent / "art"
VOLUME: Final = "Kashkol"
APP: Final = "Kashkol.app"
APPLICATIONS: Final = "Applications"
# Where the window opens, from the lower left of the screen
WINDOW_AT: Final = (240, 220)


class Options(argparse.Namespace):
    """What the command line says."""

    app: str = ""
    image: str = ""


def make(app: str, image: str) -> None:
    """Writes the image with the app, the shortcut and the picture."""
    build_dmg(
        image,
        VOLUME,
        settings={
            "format": "ULFO",
            "files": [(app, APP)],
            "symlinks": {APPLICATIONS: "/Applications"},
            "icon": str(ART / "volume.icns"),
            "background": str(ART / "background.png"),
            "window_rect": (WINDOW_AT, layout.WINDOW),
            "icon_locations": {APP: layout.APP_AT, APPLICATIONS: layout.APPLICATIONS_AT},
            "icon_size": layout.ICON_SIZE,
            "text_size": layout.LABEL_SIZE,
        },
    )


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(prog=PROG, description="Make the disk image of the Mac app.")
    parser.add_argument("app", metavar="APP", help="Kashkol.app")
    parser.add_argument("image", metavar="IMAGE", help="the .dmg to write")
    options = parser.parse_args(argv, Options())
    try:
        make(options.app, options.image)
    except KeyboardInterrupt:
        return 130
    except (OSError, ValueError, DMGError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
