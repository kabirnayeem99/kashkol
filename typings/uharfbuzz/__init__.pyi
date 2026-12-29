# Only what build-urdu uses of uharfbuzz.
from collections.abc import Mapping
from pathlib import Path

class Blob:
    @classmethod
    def from_file_path(cls, filename: Path) -> Blob: ...

class Face:
    def __init__(self, blob: Blob) -> None: ...

class Font:
    def __init__(self, face: Face) -> None: ...

class GlyphInfo:
    codepoint: int
    cluster: int

class Buffer:
    script: str
    language: str
    direction: str
    glyph_infos: list[GlyphInfo]
    def add_str(self, text: str) -> None: ...

def shape(font: Font, buffer: Buffer, features: Mapping[str, bool]) -> None: ...
