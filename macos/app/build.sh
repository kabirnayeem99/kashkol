#!/usr/bin/env bash
# Build dist/Kashkol.app. Docs: docs/build.md.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"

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

Build the Mac app into macos/dist/Kashkol.app.
Needs Xcode, Rust and xcodegen.

Options:
  -h, --help  show this help

Example:
  macos/app/$SCRIPT_NAME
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

# Keeps the names of this machine's folders out of the programs
hide_folders() {
    local repo sysroot cargo_home="${CARGO_HOME:-$HOME/.cargo}"
    repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
    sysroot="$(cd "$repo/macos" && rustc --print sysroot)"
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$cargo_home=cargo --remap-path-prefix=$sysroot=rust --remap-path-prefix=$repo=."
    export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$repo=."
    export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$repo=."
}

main() {
    parse_args "$@"
    export PATH="$PATH:/opt/homebrew/bin:$HOME/.cargo/bin"
    require_command xcodegen "brew install xcodegen"
    require_command xcodebuild "Xcode from the App Store"
    require_command ditto "part of macOS: the app is built only there"
    require_command rustc "https://rustup.rs, or brew install rustup"
    hide_folders
    CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")"

    ./build-core.sh
    xcodegen generate -q
    xcodebuild -quiet -project Kashkol.xcodeproj -scheme Kashkol -configuration Release \
        -derivedDataPath build/derived \
        DEPLOYMENT_POSTPROCESSING=YES STRIP_STYLE=non-global build
    rm -rf ../dist/Kashkol.app
    mkdir -p ../dist
    ditto build/derived/Build/Products/Release/Kashkol.app ../dist/Kashkol.app
    echo "Built dist/Kashkol.app"
}

main "$@"
