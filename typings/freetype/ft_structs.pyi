import ctypes

class FT_Vector(ctypes.Structure):
    x: int
    y: int
    def __init__(self, x: int, y: int) -> None: ...

class FT_Outline(ctypes.Structure):
    def __init__(
        self,
        n_contours: int,
        n_points: int,
        points: ctypes.Array[FT_Vector],
        tags: ctypes.Array[ctypes.c_ubyte],
        contours: ctypes.Array[ctypes.c_short],
        flags: int,
    ) -> None: ...
