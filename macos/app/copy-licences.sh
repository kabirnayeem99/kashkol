#!/usr/bin/env bash
# Copy the licences of the app and of the libraries in it. Xcode runs this for
# each build (project.yml), before it signs the app.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"

usage() {
    cat <<EOT
Usage: $SCRIPT_NAME [-h | --help] FOLDER

Copy the licence texts into FOLDER, which is made if it is not there.

Example:
  macos/app/$SCRIPT_NAME Kashkol.app/Contents/Resources/Licences
EOT
}

main() {
    case "${1:-}" in
        -h | --help)
            usage
            exit 0
            ;;
        "" | -*)
            usage >&2
            exit 2
            ;;
        *) ;;
    esac
    local out="$1" root
    root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
    mkdir -p "$out"
    cp "$root/LICENSE" "$out/AGPL-3.0.txt"
    cp "$root/kindle/crates/ui/licences/gpl-3.0.txt" "$out/GPL-3.0.txt"
    cp "$root/kindle/crates/ui/licences/crengine.txt" "$out/crengine.txt"
    cp "$root/vendor/freetype/FTL.TXT" "$out/freetype.txt"
    cp "$root/vendor/fribidi/COPYING" "$out/fribidi.txt"
    cp "$root/vendor/harfbuzz/COPYING" "$out/harfbuzz.txt"
    cp "$root/vendor/libunibreak/LICENCE" "$out/libunibreak.txt"
    cp "$root/vendor/nanosvg/LICENSE.txt" "$out/nanosvg.txt"
    cp "$root/vendor/srell/license.txt" "$out/srell.txt"
    cp "$root/vendor/utf8proc/LICENSE.md" "$out/utf8proc.md"
    cp "$root/vendor/xxhash/LICENSE" "$out/xxhash.txt"
    # build-core.sh collects these
    cp "$root/macos/target/rust-libraries.txt" "$out/rust-libraries.txt"
}

main "$@"
