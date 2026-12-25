#!/bin/bash
# Build the Rust core and its Swift bindings for the app
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
export PATH="$PATH:/opt/homebrew/bin:$HOME/.cargo/bin"
export MACOSX_DEPLOYMENT_TARGET=15.0

cargo build --release --locked -p kashkol-ffi -p kashkol-core
cargo run --quiet --release --locked -p kashkol-ffi --features bindgen --bin uniffi-bindgen -- \
    generate --library target/release/libkashkol_ffi.a --language swift --no-format --out-dir target/swift

# Copy only what changed, so that Xcode does not compile it again
mkdir -p app/Generated
copy_if_changed() {
    cmp -s "$1" "$2" || cp "$1" "$2"
}
copy_if_changed target/swift/kashkol_ffi.swift app/Generated/kashkol_ffi.swift
copy_if_changed target/swift/kashkol_ffiFFI.h app/Generated/kashkol_ffiFFI.h
copy_if_changed target/swift/kashkol_ffiFFI.modulemap app/Generated/module.modulemap
