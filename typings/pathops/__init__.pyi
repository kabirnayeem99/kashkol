# Only what build-fonts uses of skia-pathops.
from enum import Enum

from fontTools.pens.basePen import AbstractPen

class PathOp(Enum):
    INTERSECTION = 1
    UNION = 2

class Path:
    def __init__(self) -> None: ...
    def getPen(self) -> AbstractPen: ...
    def draw(self, pen: AbstractPen) -> None: ...

def op(one: Path, two: Path, operator: PathOp) -> Path: ...
