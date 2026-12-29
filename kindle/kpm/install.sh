#!/bin/sh
# Run by KPM, the Kindle package manager, in the folder it unpacked the package
# to: without arguments the first time, with "upgrade" after that. Copies the
# files that files.txt names from payload/ to the Kindle's storage. The program
# is built for one processor, so codes.txt names the models it may go on.
# docs/acknowledgements.md says where parts come from. KASHKOL_STORAGE and
# KASHKOL_USID exist for the tests.
set -eu

PATH="${PATH:-/bin}:/usr/sbin:/usr/bin:/sbin:/bin"
storage="${KASHKOL_STORAGE:-/mnt/us}"
package="$(CDPATH='' cd "$(dirname "$0")" && pwd)"

fail() {
    echo "kashkol: $*" >&2
    exit 1
}

if pidof kashkol >/dev/null 2>&1; then
    fail "Kashkol is running. Close it and try again."
fi
if [ ! -f "${package}/files.txt" ] || [ ! -f "${package}/codes.txt" ] ||
    [ ! -d "${package}/payload" ]; then
    fail "the package is not complete"
fi
# The serial number names the model. It is not shown or kept.
serial="$(cat "${KASHKOL_USID:-/proc/usid}" 2>/dev/null)" || serial=""
case "${serial}" in
    B* | 9*) code="$(printf '%s' "${serial}" | cut -c 3-4)" ;;
    *) code="$(printf '%s' "${serial}" | cut -c 4-6)" ;;
esac
if [ "${#serial}" -lt 6 ]; then
    fail "cannot read the model of this Kindle. Nothing was changed. Install with a computer."
fi
if ! grep -qx -e "${code}" "${package}/codes.txt"; then
    fail "this package is not for this Kindle (model code ${code}). Nothing was changed." \
        "Take the package with your model in its name."
fi
# Nothing is copied if a file is missing or is not Kashkol's to write.
while IFS= read -r name; do
    case "${name}" in
        *..*) fail "a bad path, ${name}" ;;
        kashkol/data/* | kashkol/ssh/* | kashkol/settings) fail "reading data in the package" ;;
        kashkol/* | extensions/kashkol/* | documents/kashkol*.sh) ;;
        *) fail "a file Kashkol does not own, ${name}" ;;
    esac
    [ -f "${package}/payload/${name}" ] || fail "${name} is missing"
done <"${package}/files.txt"

# files.txt has what starts Kashkol last, after all it needs.
while IFS= read -r name; do
    target="${storage}/${name}"
    case "${name}" in
        # The owner's folder of pictures: nothing in it is replaced.
        kashkol/sleep/*) [ ! -e "${target}" ] || continue ;;
        *) ;;
    esac
    mkdir -p "${target%/*}"
    # The library does not list a name that starts with a dot.
    part="${target%/*}/.${target##*/}.part"
    cp -f "${package}/payload/${name}" "${part}"
    mv -f "${part}" "${target}"
done <"${package}/files.txt"
sync

# KPM keeps this folder for the other two scripts. The files are in place now.
rm -rf "${package}/payload"
echo "Kashkol is installed."
