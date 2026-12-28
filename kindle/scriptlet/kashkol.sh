#!/bin/sh
# Name: Kashkol
# Author: Kashkol
# Icon: /mnt/us/kashkol/icon-line.png
# DontUseFBInk
#
# The shortcut in the Kindle's library: installed as documents/kashkol.sh.
# KASHKOL_DIR and KASHKOL_FBINK exist for the tests.

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
app="${KASHKOL_DIR:-/mnt/us/kashkol}/kashkol.sh"
if [ -f "${app}" ]; then
    exec /bin/sh "${app}"
fi

# The library redraws after a tap: a message shown at once would be painted over.
usleep 1500000
text="Kashkol is not installed."
fbink="${KASHKOL_FBINK:-/mnt/us/koreader/fbink}"
if [ ! -x "${fbink}" ] || ! "${fbink}" -q -m -y -6 "${text}"; then
    eips 2 36 "${text}"
fi
exit 0
