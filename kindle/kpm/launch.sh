#!/bin/sh
# Run by KPM, the Kindle package manager, for "kpm launch kashkol".
# From the search bar the library's script starter is still on the screen: it
# goes home and ends what it started. So Kashkol starts in a session of its
# own, once the starter is gone, or after five seconds.
# After Verso's hook (AGPL, github.com/ShaderCompilation/Verso).
# KASHKOL_STORAGE exists for the tests.

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
export PATH
app="${KASHKOL_STORAGE:-/mnt/us}/kashkol/kashkol.sh"
if [ ! -f "${app}" ]; then
    echo "kashkol: Kashkol is not installed." >&2
    exit 1
fi

# The inner shell expands these, not this one.
# shellcheck disable=SC2016
setsid /bin/sh -c '
    tenths=0
    while [ "${tenths}" -lt 50 ]; do
        shown="$(lipc-get-prop com.lab126.appmgrd activeApp 2>/dev/null)"
        if ! pidof sh_integration_launcher >/dev/null 2>&1 &&
            [ "${shown}" != "com.notmarek.shell_integration.launcher" ]; then
            break
        fi
        usleep 100000
        tenths=$((tenths + 1))
    done
    [ "${tenths}" -eq 0 ] || usleep 200000
    exec /bin/sh "$1"
' kashkol-launch "${app}" </dev/null >/dev/null 2>&1 &
exit 0
