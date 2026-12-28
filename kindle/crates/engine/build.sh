#!/usr/bin/env bash
# Build for the Kindle: a static ARMv7-A program for the Cortex-A9 of the
# Paperwhite 4 (VFPv3 and NEON, no hardware division), which newer ones run too.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"
readonly TARGET=armv7-unknown-linux-musleabihf

die() {
    printf '%s: %s\n' "$SCRIPT_NAME" "$*" >&2
    exit 1
}

trap 'die "a command failed, see above"' ERR
trap 'exit 130' INT
trap 'exit 143' TERM

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [-h | --help] [--] [CARGO_OPTION...]

Build for the Kindle with cargo zigbuild. Without CARGO_OPTION it builds pagepng.
Needs rustup, zig and cargo-zigbuild.

Options:
  -h, --help  show this help (as the first argument)
  --          what follows is for cargo, also -h and --help

Example:
  $SCRIPT_NAME -p kashkol
EOF
}

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "$1 not found (install: $2)"
}

require_zig() {
    local cargo_bin="${CARGO_HOME:-${HOME}/.cargo}/bin"
    command -v cargo-zigbuild >/dev/null 2>&1 || [[ -x $cargo_bin/cargo-zigbuild ]] ||
        die "cargo-zigbuild not found (install: cargo install --locked cargo-zigbuild)"
    # cargo-zigbuild also takes zig from a variable or from Python's ziglang
    [[ -n ${CARGO_ZIGBUILD_ZIG_PATH:-} ]] || command -v zig >/dev/null 2>&1 ||
        python3 -c 'import ziglang' >/dev/null 2>&1 ||
        die "zig not found (install: brew install zig, or pip install ziglang)"
}

main() {
    # Only a first argument is for this script: the rest is for cargo
    case "${1:-}" in
        -h | --help)
            usage
            return 0
            ;;
        --) shift ;;
        *) ;;
    esac
    (($#)) || set -- -p pagepng
    require_command rustup "https://rustup.rs, or brew install rustup"
    require_zig

    CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")/../.."
    [[ -d crates/mupdf/source ]] || crates/mupdf/fetch.sh

    export RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=+crt-static,+neon"
    export CFLAGS_armv7_unknown_linux_musleabihf="-mcpu=cortex_a9"
    export CXXFLAGS_armv7_unknown_linux_musleabihf="-mcpu=cortex_a9"
    export CXXSTDLIB=c++
    # Homebrew's cargo does not read rust-toolchain.toml
    local cargo
    cargo="$(rustup which cargo)"
    PATH="$(dirname "$cargo"):$PATH"
    cargo zigbuild --release --locked --target "$TARGET" "$@"
}

main "$@"
