#!/bin/sh
# Builds the program and lays out what is copied to the Kindle's storage.
#
#   kindle/package.sh OUT_FOLDER
set -eu
[ $# -eq 1 ] || { echo "usage: $0 OUT_FOLDER" >&2; exit 2; }
mkdir -p "$1"
out=$(CDPATH='' cd "$1" && pwd)
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
target=armv7-unknown-linux-musleabihf
version=1.101.0

# rustup's own cargo and compiler: another one may come first on the PATH.
PATH="${PATH}:/opt/homebrew/opt/rustup/bin:${HOME}/.cargo/bin"
cargo=$(rustup which --toolchain "${version}" cargo)
RUSTC=$(rustup which --toolchain "${version}" rustc)
export RUSTC

cd "${here}"
# This replaces the flags of .cargo/config.toml, so the first one repeats them.
# The others keep this machine's folder names out of the program.
RUSTFLAGS="-C link-self-contained=yes --remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=cargo --remap-path-prefix=$("${RUSTC}" --print sysroot)=rust --remap-path-prefix=${PWD}=." \
    "${cargo}" build --release --locked --target "${target}" -p kashkol

mkdir -p "${out}/kashkol/bin" "${out}/kashkol/fonts" "${out}/extensions/kashkol" "${out}/documents"
cp launcher/kashkol.sh "${out}/kashkol/"
cp "${CARGO_TARGET_DIR:-target}/${target}/release/kashkol" "${out}/kashkol/bin/"
cp fonts/KashkolSerif-Regular.ttf fonts/KashkolSerif-Bold.ttf \
    fonts/NotoNastaliqUrdu-Regular.ttf fonts/*OFL*.txt "${out}/kashkol/fonts/"
cp kual/extensions/kashkol/config.xml kual/extensions/kashkol/menu.json "${out}/extensions/kashkol/"
cp scriptlet/kashkol.sh "${out}/documents/"
cp scriptlet/icon.png "${out}/kashkol/"
