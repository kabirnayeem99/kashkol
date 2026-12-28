#!/usr/bin/env bash
# Build the Rust core and its Swift bindings for the app.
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

Build the Rust core and put its Swift bindings into macos/app/Generated.
build.sh runs this. Needs Rust.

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

# Copy only what changed, so that Xcode does not compile it again
copy_if_changed() {
    cmp -s "$1" "$2" || cp "$1" "$2"
}

main() {
    parse_args "$@"
    export PATH="$PATH:/opt/homebrew/bin:$HOME/.cargo/bin"
    export MACOSX_DEPLOYMENT_TARGET=15.0
    command -v cargo >/dev/null 2>&1 ||
        die "cargo not found (install: https://rustup.rs, or brew install rustup)"
    CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")/.."

    cargo build --release --locked -p kashkol-ffi -p kashkol-core
    cargo run --quiet --release --locked -p kashkol-ffi --features bindgen --bin uniffi-bindgen -- \
        generate --library target/release/libkashkol_ffi.a --language swift --no-format --out-dir target/swift

    mkdir -p app/Generated
    copy_if_changed target/swift/kashkol_ffi.swift app/Generated/kashkol_ffi.swift
    copy_if_changed target/swift/kashkol_ffiFFI.h app/Generated/kashkol_ffiFFI.h
    copy_if_changed target/swift/kashkol_ffiFFI.modulemap app/Generated/module.modulemap
}

main "$@"
