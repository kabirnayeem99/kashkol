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

# Needs rustup, zig, cargo-zigbuild and llvm (for llvm-objdump and llvm-strip).
# rustup's own cargo and compiler: another one may come first on the PATH.
PATH="${PATH}:/opt/homebrew/opt/rustup/bin:${HOME}/.cargo/bin"
cargo=$(rustup which --toolchain "${version}" cargo)
RUSTC=$(rustup which --toolchain "${version}" rustc)
export RUSTC
llvm_strip=$(command -v llvm-strip || echo /opt/homebrew/opt/llvm/bin/llvm-strip)

cd "${here}"
[ -d crates/mupdf/source ] || crates/mupdf/fetch.sh
repo=$(CDPATH='' cd .. && pwd -P)
cargo_home="${CARGO_HOME:-${HOME}/.cargo}"
# Built for the Paperwhite 4's processor, as crates/engine/build.sh does, with
# this machine's folder names kept out of the program.
RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=+crt-static,+neon --remap-path-prefix=${cargo_home}=cargo --remap-path-prefix=$("${RUSTC}" --print sysroot)=rust --remap-path-prefix=${repo}=."
export RUSTFLAGS
flags="-mcpu=cortex_a9 -ffile-prefix-map=${repo}=. -ffile-prefix-map=${cargo_home}=cargo"
export CFLAGS_armv7_unknown_linux_musleabihf="${flags}"
export CXXFLAGS_armv7_unknown_linux_musleabihf="${flags}"
export CXXSTDLIB=c++
# The symbols stay for the check of the instructions, and are taken off after.
CARGO_PROFILE_RELEASE_STRIP=false "${cargo}" zigbuild --release --locked --target "${target}" -p kashkol
built="${CARGO_TARGET_DIR:-target}/${target}/release/kashkol"
crates/engine/check-cpu.sh "${built}"

mkdir -p "${out}/kashkol/bin" "${out}/kashkol/fonts" "${out}/kashkol/licences" \
    "${out}/kashkol/hyph" "${out}/kashkol/sleep" \
    "${out}/extensions/kashkol" "${out}/documents"
"${llvm_strip}" -o "${out}/kashkol/bin/kashkol" "${built}"
if grep -q -e "${HOME}" -e "${repo}" "${out}/kashkol/bin/kashkol"; then
    echo "the program names a folder of this machine" >&2
    exit 1
fi
cp launcher/kashkol.sh "${out}/kashkol/"
cp fonts/Mutala-Regular.ttf fonts/Mutala-Bold.ttf \
    fonts/Mutala-Italic.ttf fonts/Mutala-BoldItalic.ttf \
    fonts/NotoNastaliqUrdu-Regular.ttf fonts/*OFL*.txt "${out}/kashkol/fonts/"
# Kashkol's own sleep pictures, beside any of the owner's.
cp crates/kashkol/pictures/sleep/kashkol-*.png "${out}/kashkol/sleep/"
cp crates/engine/hyph/*.pattern "${out}/kashkol/hyph/"
cp crates/engine/hyph/readme.md "${out}/kashkol/hyph/README.md"
# The app's licence, and those of the libraries built into it.
licences="${out}/kashkol/licences"
cp crates/ui/licences/gpl-3.0.txt "${licences}/GPL-3.0.txt"
cp ../LICENSE "${licences}/AGPL-3.0.txt"
cp ../vendor/freetype/FTL.TXT "${licences}/freetype.txt"
cp ../vendor/fribidi/COPYING "${licences}/fribidi.txt"
cp ../vendor/harfbuzz/COPYING "${licences}/harfbuzz.txt"
cp ../vendor/libunibreak/LICENCE "${licences}/libunibreak.txt"
cp ../vendor/nanosvg/LICENSE.txt "${licences}/nanosvg.txt"
cp ../vendor/srell/license.txt "${licences}/srell.txt"
cp ../vendor/utf8proc/LICENSE.md "${licences}/utf8proc.md"
cp ../vendor/xxhash/LICENSE "${licences}/xxhash.txt"
cp kual/extensions/kashkol/config.xml kual/extensions/kashkol/menu.json "${out}/extensions/kashkol/"
cp scriptlet/kashkol.sh scriptlet/kashkol-no-framework.sh "${out}/documents/"
cp scriptlet/icon-line.png "${out}/kashkol/"
