#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Download MuPDF and libwebp in the versions KOReader v2026.07.1 uses, check
# them and put what is compiled into source/, with KOReader's patches applied.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"
readonly MUPDF=mupdf-1.27.2-source
readonly LIBWEBP=libwebp-1.6.0
# Filled here first, so that source/ is there only when it is complete
readonly STAGE=download/source.part

TEMP_PATHS=()
cleanup() {
    ((${#TEMP_PATHS[@]} == 0)) || rm -rf "${TEMP_PATHS[@]}"
}
trap cleanup EXIT

die() {
    printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2
    exit 1
}

usage_error() {
    printf '%s: %s\nTry '\''%s --help'\''.\n' "$SCRIPT_NAME" "$1" "$SCRIPT_NAME" >&2
    exit 2
}

trap 'die "a command failed, see above"' ERR
trap 'exit 130' INT
trap 'exit 143' TERM

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [-h | --help]

Download MuPDF and libwebp into download/, check them, and unpack what is
compiled into source/ with the patches applied. Both folders are beside this
script, and a download that is there is used again.
Needs curl, shasum, tar and patch.

Options:
  -h, --help  show this help

Example:
  kindle/crates/mupdf/$SCRIPT_NAME
EOF
}

parse_args() {
    while (($#)); do
        case "$1" in
            -h | --help)
                usage
                exit 0
                ;;
            --)
                shift
                break
                ;;
            -?*) usage_error "unknown option: $1" ;;
            *) break ;;
        esac
        shift
    done
    (($# == 0)) || usage_error "no arguments are taken"
}

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "$1 not found (install: $2)"
}

fetch() {
    local file="download/$1" url="$2" sum="$3"
    if [[ ! -f $file ]]; then
        require_command curl "brew install curl, or apt install curl"
        TEMP_PATHS+=("$file.part")
        curl --fail --location --silent --show-error --output "$file.part" "$url"
        mv "$file.part" "$file"
    fi
    echo "$sum  $file" | shasum -a 256 -c - >/dev/null ||
        die "$file has the wrong checksum, delete it and try again"
}

unpack_mupdf() {
    local paths=() path
    for path in COPYING README include source/fitz source/pdf thirdparty/jbig2dec \
        thirdparty/openjpeg thirdparty/libjpeg thirdparty/mujs scripts/libjpeg \
        generated/resources/fonts/urw; do
        paths+=("$MUPDF/$path")
    done
    tar -xzf download/mupdf.tar.gz -C "$STAGE/mupdf" --strip-components=1 "${paths[@]}"
    mv "$STAGE/mupdf/scripts/libjpeg" "$STAGE/mupdf/libjpeg-config"
    rm -rf "$STAGE/mupdf/scripts"
}

unpack_libwebp() {
    tar -xzf download/libwebp.tar.gz -C "$STAGE/libwebp" --strip-components=1 \
        "$LIBWEBP/COPYING" "$LIBWEBP/PATENTS" "$LIBWEBP/src"
}

apply_patches() {
    local patch_file
    for patch_file in patches/*.patch; do
        patch -p1 --forward --fuzz=0 --no-backup-if-mismatch -d "$STAGE/mupdf" \
            -i "$PWD/$patch_file" >/dev/null ||
            die "$patch_file no longer applies"
    done
}

main() {
    parse_args "$@"
    require_command shasum "apt install perl"
    require_command tar "apt install tar"
    require_command patch "apt install patch"
    CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")"

    mkdir -p download
    fetch mupdf.tar.gz "https://mupdf.com/downloads/archive/$MUPDF.tar.gz" \
        553867b135303dc4c25ab67c5f234d8e900a0e36e66e8484d99adc05fe1e8737
    fetch libwebp.tar.gz "https://storage.googleapis.com/downloads.webmproject.org/releases/webp/$LIBWEBP.tar.gz" \
        e4ab7009bf0629fd11982d4c2aa83964cf244cffba7347ecd39019a9e38c4564

    TEMP_PATHS+=("$STAGE")
    rm -rf source "$STAGE"
    mkdir -p "$STAGE/mupdf" "$STAGE/libwebp"
    unpack_mupdf
    unpack_libwebp
    apply_patches
    mv "$STAGE" source
    echo "MuPDF 1.27.2 and libwebp 1.6.0 are in $PWD/source"
}

main "$@"
