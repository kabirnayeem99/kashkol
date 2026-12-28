import ctypes

class _Library:
    # `outline` is ctypes.byref of an FT_Outline; the result is FreeType's error.
    def FT_Outline_EmboldenXY(
        self, outline: object, xstrength: ctypes.c_long, ystrength: ctypes.c_long
    ) -> int: ...

_lib: _Library
