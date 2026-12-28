from collections.abc import Sequence

from PIL.Image import Image

class ImageDraw:
    def line(
        self,
        xy: Sequence[tuple[float, float]],
        fill: int | None = ...,
        width: int = ...,
        joint: str | None = ...,
    ) -> None: ...
    def polygon(self, xy: Sequence[tuple[float, float]], fill: int | None = ...) -> None: ...
    def rectangle(
        self,
        xy: Sequence[float],
        fill: int | None = ...,
        outline: int | None = ...,
        width: int = ...,
    ) -> None: ...

def Draw(im: Image) -> ImageDraw: ...
def floodfill(image: Image, xy: tuple[int, int], value: int, *, thresh: float = ...) -> None: ...
