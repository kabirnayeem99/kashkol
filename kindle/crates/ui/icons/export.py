#!/usr/bin/env python3
"""Writes this folder's SVG files from the design page (a development tool).

usage: export.py path/to/design/index.html

The page's own script builds the icons, so headless Chrome runs it. Set CHROME
if Chrome is elsewhere. The build step reads only the SVG files.
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.parse
from pathlib import Path
from typing import Final, cast

PROG: Final = "export.py"
HERE: Final = Path(__file__).resolve().parent
CHROME: Final = os.environ.get(
    "CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
)
# Drawn for this crate: the design has no keyboard signs.
OWN: Final = frozenset(
    "warmth0 warmth1 warmth2 shift shift-locked backspace globe folder up "
    "star star-full star-half trash restart exit check note plug plug-off chart calendar "
    "hourglass read width download flame".split()
)
HOOK: Final = """<script>
(function(){
  var out={};
  I.forEach(function(x){ out[x.id]={box:256,body:x.svg}; });
  function t(b){ return {box:24,body:'<g fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">'+b+'</g>'}; }
  out['tiny-clock']=t(T_CLOCK); out['tiny-page']=t(T_PAGE); out['tiny-book']=t(T_BOOK);
  for(var p=10;p<=100;p+=10){ var d=document.createElement('div'); d.innerHTML=tinyBatt(p); out['tiny-batt'+p]=t(d.firstChild.innerHTML); }
  document.body.innerHTML='<pre>ICONS'+encodeURIComponent(JSON.stringify(out))+'END</pre>';
})();
</script></body>"""  # noqa: E501 - lines of the page's script


class ExportError(Exception):
    """Why no icon was written."""


@dataclasses.dataclass(frozen=True)
class Icon:
    """An icon of the design: the side of its square and what is drawn in it."""

    box: int
    body: str

    def svg(self) -> str:
        """The text of its SVG file."""
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {self.box} {self.box}" '
            f'fill="currentColor">{self.body}</svg>\n'
        )


def icon(value: object) -> Icon:
    """One icon of the page's JSON."""
    if isinstance(value, dict):
        # isinstance says nothing about the keys; those of JSON are strings.
        fields = cast("dict[str, object]", value)
        box, body = fields.get("box"), fields.get("body")
        if isinstance(box, int) and isinstance(body, str):
            return Icon(box, body)
    raise ExportError("an icon of the page has no box or body")


def parse(dom: str) -> dict[str, Icon]:
    """The icons that the hook left in the page, by name."""
    found = re.search(r"ICONS(.*?)END</pre>", dom, re.DOTALL)
    if not found:
        raise ExportError("the page built no icons")
    listed: object = json.loads(urllib.parse.unquote(found[1]))
    if not isinstance(listed, dict):
        raise ExportError("the page's icons are not a list by name")
    # isinstance says nothing about the keys; those of JSON are strings.
    return {name: icon(value) for name, value in cast("dict[str, object]", listed).items()}


def built(page: Path) -> dict[str, Icon]:
    """Runs the design page in Chrome and returns its icons."""
    text = page.read_text()
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp, "page.html")
        copy.write_text(text.replace("</body>", HOOK))
        dom = subprocess.run(
            [CHROME, "--headless=new", "--disable-gpu", "--dump-dom", copy.as_uri()],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    return parse(dom)


def write(icons: dict[str, Icon], folder: Path) -> None:
    """Puts the icons in place of the folder's SVG files, but for this crate's own."""
    for old in folder.glob("*.svg"):
        if old.stem not in OWN:
            old.unlink()
    for name, drawn in icons.items():
        (folder / f"{name}.svg").write_text(drawn.svg())


def main(argv: list[str] | None = None) -> int:
    """Runs the command line and returns the exit status."""
    parser = argparse.ArgumentParser(
        prog=PROG,
        description="Writes this folder's SVG files from the design page. It replaces "
        "the SVG files that are there, but for those drawn for this crate.",
        epilog=f"example: python3 kindle/crates/ui/icons/{PROG} kindle/design/index.html",
    )
    parser.add_argument("page", type=Path, metavar="INDEX.html", help="the design page")
    try:
        args = parser.parse_args(argv)
        page: Path = args.page
        icons = built(page)
        write(icons, HERE)
        print(len(icons), "icons", flush=True)
    except KeyboardInterrupt:
        return 130
    except BrokenPipeError:
        # So that the interpreter's own flush at the end says nothing either.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
    except (ExportError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"{PROG}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
