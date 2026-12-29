#!/bin/sh
# Run by KPM, the Kindle package manager: without arguments to take Kashkol
# off, with "upgrade" before a new version is installed over the old one.
# Reading data, settings, SSH keys, sleep pictures and the owner's own fonts
# stay. After Verso's hook (AGPL, github.com/ShaderCompilation/Verso).
# KASHKOL_STORAGE exists for the tests.
set -eu

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
storage="${KASHKOL_STORAGE:-/mnt/us}"
package="$(CDPATH='' cd "$(dirname "$0")" && pwd)"

if pidof kashkol >/dev/null 2>&1; then
    echo "kashkol: Kashkol is running. Close it and try again." >&2
    exit 1
fi
# Nothing goes before an update: the new version replaces each file. KPM also
# runs this, without "upgrade", after an install that failed, which is told by
# the payload still being there. The version from before must then stay.
if [ "${1:-}" = "upgrade" ] || [ -d "${package}/payload" ]; then
    exit 0
fi

while IFS= read -r name; do
    case "${name}" in
        *..* | kashkol/sleep/* | kashkol/data/* | kashkol/ssh/* | kashkol/settings) ;;
        kashkol/* | extensions/kashkol/* | documents/kashkol*.sh) rm -f "${storage}/${name}" ;;
        *) ;;
    esac
done <"${package}/files.txt"
# What Kashkol makes again by itself.
rm -rf "${storage}/kashkol/cache" "${storage}/kashkol/pages"
rm -f "${storage}/kashkol/layout" "${storage}/kashkol/INSTALL.txt" "${storage}/kashkol/kashkol.log" "${storage}/kashkol/kashkol.log.old"
# Only the folders that are empty now.
for folder in bin fonts licences hyph; do
    rmdir "${storage}/kashkol/${folder}" 2>/dev/null || true
done
rmdir "${storage}/extensions/kashkol" "${storage}/kashkol" 2>/dev/null || true
sync
if [ -d "${storage}/kashkol" ]; then
    echo "Kashkol is removed. Your reading data stays in the folder kashkol."
else
    echo "Kashkol is removed."
fi
