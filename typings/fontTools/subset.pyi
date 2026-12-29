from collections.abc import Iterable
from pathlib import Path

from fontTools.ttLib import TTFont

class Options:
    layout_features: list[str]
    layout_scripts: list[str]
    hinting: bool
    glyph_names: bool
    notdef_outline: bool
    drop_tables: list[str]
    recalc_timestamp: bool
    name_IDs: list[str]
    legacy_kern: bool

def load_font(fontFile: Path, options: Options, *, lazy: bool = ...) -> TTFont: ...

class Subsetter:
    def __init__(self, options: Options) -> None: ...
    def populate(self, *, unicodes: Iterable[int]) -> None: ...
    def subset(self, font: TTFont) -> None: ...
