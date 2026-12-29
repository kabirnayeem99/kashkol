"""Where things stand in the window of the disk image, in points from its top left.

draw_art.py draws the picture for these places, and settings.py puts the icons there.
"""

from __future__ import annotations

from typing import Final

# The window with its title bar. The picture reaches further on every side, so
# that no bare edge shows however high the title bar is.
WINDOW: Final = (820, 540)
PICTURE: Final = (860, 570)

ICON_SIZE: Final = 128
LABEL_SIZE: Final = 14
# The middle of each icon
APP_AT: Final = (212, 208)
APPLICATIONS_AT: Final = (606, 208)
# From the middle of an icon to the middle of its label
LABEL_BELOW: Final = 80
