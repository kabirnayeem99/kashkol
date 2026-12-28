#!/bin/sh
# Makes the files of a release from a package of package.sh: it starts
# make_release.py. "release.sh --help" says how. Docs: docs/build.md.
set -eu

script_name=${0##*/}
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)

command -v python3 >/dev/null 2>&1 || {
    printf '%s: python3 not found (install: xcode-select --install, or apt install python3)\n' \
        "${script_name}" >&2
    exit 1
}
exec python3 -I -B "${here}/make_release.py" "$@"
