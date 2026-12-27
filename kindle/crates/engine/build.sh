#!/bin/bash
# Build for the Kindle: a static ARMv7-A program for the Cortex-A9 of the
# Paperwhite 4 (VFPv3 and NEON, no hardware division), which newer ones run too.
# Needs zig, cargo-zigbuild and rustup; builds pagepng, or what is asked for
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
[[ -d crates/mupdf/source ]] || crates/mupdf/fetch.sh

export RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=+crt-static,+neon"
export CFLAGS_armv7_unknown_linux_musleabihf="-mcpu=cortex_a9"
export CXXFLAGS_armv7_unknown_linux_musleabihf="-mcpu=cortex_a9"
export CXXSTDLIB=c++
# Homebrew's cargo does not read rust-toolchain.toml
PATH="$(dirname "$(rustup which cargo)"):$PATH"
(($#)) || set -- -p pagepng
cargo zigbuild --release --locked --target armv7-unknown-linux-musleabihf "$@"
