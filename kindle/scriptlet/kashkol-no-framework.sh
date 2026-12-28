#!/bin/sh
# Name: Kashkol (no framework)
# Author: Kashkol
# Icon: /mnt/us/kashkol/icon-line.png
# DontUseFBInk
#
# The second shortcut in the Kindle's library: installed as
# documents/kashkol-no-framework.sh. The program that runs this file belongs to
# the Kindle's interface, which Kashkol stops. So Kashkol is started in a
# session of its own, with nothing shared with that program, and this file ends
# at once. KASHKOL_DIR and KASHKOL_FBINK exist for the tests.

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
app="${KASHKOL_DIR:-/mnt/us/kashkol}/kashkol.sh"
if [ -f "${app}" ]; then
    if command -v setsid >/dev/null 2>&1; then
        # The wait is for the library to finish drawing itself again.
        # shellcheck disable=SC2016
        setsid /bin/sh -c 'trap "" HUP; usleep 1500000; exec /bin/sh "$1" --no-framework' \
            sh "${app}" </dev/null >/dev/null 2>&1 &
        # Not ended before the new session exists: until then, what ends
        # this file's process group would end Kashkol too.
        sleep 1
        exit 0
    fi
    exec /bin/sh "${app}" --no-framework
fi

# The library redraws after a tap: a message shown at once would be painted over.
usleep 1500000
text="Kashkol is not installed."
fbink="${KASHKOL_FBINK:-/mnt/us/koreader/fbink}"
if [ ! -x "${fbink}" ] || ! "${fbink}" -q -m -y -6 "${text}"; then
    eips 2 36 "${text}"
fi
exit 0
