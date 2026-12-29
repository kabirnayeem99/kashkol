#!/usr/bin/env bash
# Builds the program and lays out what is copied to the Kindle's storage.
# Docs: docs/build.md.
set -Eeuo pipefail

readonly SCRIPT_NAME="${0##*/}"
readonly TARGET=armv7-unknown-linux-musleabihf
readonly TOOLCHAIN=1.101.0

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
Usage: $SCRIPT_NAME [-h | --help] [--processor NAME] [--] OUT_FOLDER

Build the program for the Kindle and lay out in OUT_FOLDER what is copied to
the Kindle's storage. Each processor has its own build, for these models:
  cortex-a9   Paperwhite 2, 3 and 4, Voyage, Oasis 1, Basic 1, 2 and 3 (default)
  cortex-a7   Oasis 2 and 3
  cortex-a53  Paperwhite 5, 6 and 7, Basic 4 and 5, all Scribes and Colorsofts
Needs rustup, zig, cargo-zigbuild and llvm (llvm-objdump and llvm-strip).

Options:
      --processor NAME  cortex-a9, cortex-a7 or cortex-a53
  -h, --help            show this help

Example:
  kindle/$SCRIPT_NAME --processor cortex-a53 dist-a53
EOF
}

OUT_ARG=""
PROCESSOR=cortex-a9

parse_args() {
    local operands=() is_options=true
    while (($#)); do
        if [[ $is_options == true ]]; then
            case "$1" in
                -h | --help)
                    usage
                    exit 0
                    ;;
                --processor)
                    (($# > 1)) || usage_error "--processor needs a name"
                    PROCESSOR="$2"
                    shift 2
                    continue
                    ;;
                --processor=*)
                    PROCESSOR="${1#*=}"
                    shift
                    continue
                    ;;
                --)
                    is_options=false
                    shift
                    continue
                    ;;
                -?*) usage_error "unknown option: $1" ;;
                *) ;;
            esac
        fi
        operands+=("$1")
        shift
    done
    case "$PROCESSOR" in
        cortex-a9 | cortex-a7 | cortex-a53) ;;
        *) usage_error "unknown processor: $PROCESSOR" ;;
    esac
    ((${#operands[@]} == 1)) || usage_error "one OUT_FOLDER is needed"
    OUT_ARG="${operands[0]}"
}

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "$1 not found (install: $2)"
}

# Fails before the build, not after it
require_tools() {
    local cargo_bin="${CARGO_HOME:-${HOME}/.cargo}/bin"
    local llvm="brew install llvm, or apt install llvm"
    require_command rustup "https://rustup.rs, or brew install rustup"
    command -v cargo-zigbuild >/dev/null 2>&1 || [[ -x $cargo_bin/cargo-zigbuild ]] ||
        die "cargo-zigbuild not found (install: cargo install --locked cargo-zigbuild)"
    # cargo-zigbuild also takes zig from a variable or from Python's ziglang
    [[ -n ${CARGO_ZIGBUILD_ZIG_PATH:-} ]] || command -v zig >/dev/null 2>&1 ||
        python3 -c 'import ziglang' >/dev/null 2>&1 ||
        die "zig not found (install: brew install zig, or pip install ziglang)"
    require_command "$LLVM_STRIP" "$llvm"
    require_command "${OBJDUMP:-$(command -v llvm-objdump || echo /opt/homebrew/opt/llvm/bin/llvm-objdump)}" "$llvm"
}

# Sets BUILT to the program. kindle/ is the current folder
build() {
    local repo="$1" cargo sysroot cargo_home="${CARGO_HOME:-${HOME}/.cargo}"
    # rustup's own cargo and compiler: another one may come first on the PATH.
    cargo="$(rustup which --toolchain "$TOOLCHAIN" cargo)"
    RUSTC="$(rustup which --toolchain "$TOOLCHAIN" rustc)"
    export RUSTC
    sysroot="$("$RUSTC" --print sysroot)"
    # target-cpu alone switches on what the processor has: division and fused
    # multiply-add on the A7 and A53. The A53's encryption instructions are
    # optional in that processor, so they stay off.
    local features="+crt-static,+neon" cpu_flags=("-mcpu=${PROCESSOR/-/_}")
    if [[ $PROCESSOR == cortex-a53 ]]; then
        features+=",-aes,-sha2"
        cpu_flags+=(-Xclang -target-feature -Xclang -aes -Xclang -target-feature -Xclang -sha2)
    fi
    # A folder for each processor, so that one build does not undo another. The
    # first stays where it always was.
    if [[ $PROCESSOR != cortex-a9 ]]; then
        export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/${PROCESSOR}"
    fi
    # This machine's folder names are kept out of the program.
    local rust_flags=(-C "target-cpu=${PROCESSOR}" -C "target-feature=${features}"
        "--remap-path-prefix=${cargo_home}=cargo"
        "--remap-path-prefix=${sysroot}=rust"
        "--remap-path-prefix=${repo}=.")
    local c_flags=("${cpu_flags[@]}" "-ffile-prefix-map=${repo}=."
        "-ffile-prefix-map=${cargo_home}=cargo")
    export RUSTFLAGS="${rust_flags[*]}"
    export CFLAGS_armv7_unknown_linux_musleabihf="${c_flags[*]}"
    export CXXFLAGS_armv7_unknown_linux_musleabihf="${c_flags[*]}"
    export CXXSTDLIB=c++
    # The symbols stay for the check of the instructions, and are taken off after.
    CARGO_PROFILE_RELEASE_STRIP=false "$cargo" zigbuild --release --locked --target "$TARGET" -p kashkol
    BUILT="${CARGO_TARGET_DIR:-target}/${TARGET}/release/kashkol"
    crates/engine/check-cpu.sh --cpu "$PROCESSOR" "$BUILT"
}

# The app's licence, and those of the libraries built into it
copy_licences() {
    local licences="$1"
    cp crates/ui/licences/gpl-3.0.txt "$licences/GPL-3.0.txt"
    cp ../LICENSE "$licences/AGPL-3.0.txt"
    cp ../vendor/freetype/FTL.TXT "$licences/freetype.txt"
    cp ../vendor/fribidi/COPYING "$licences/fribidi.txt"
    cp ../vendor/harfbuzz/COPYING "$licences/harfbuzz.txt"
    cp ../vendor/libunibreak/LICENCE "$licences/libunibreak.txt"
    cp ../vendor/nanosvg/LICENSE.txt "$licences/nanosvg.txt"
    cp ../vendor/srell/license.txt "$licences/srell.txt"
    cp ../vendor/utf8proc/LICENSE.md "$licences/utf8proc.md"
    cp ../vendor/xxhash/LICENSE "$licences/xxhash.txt"
}

lay_out() {
    local out="$1" repo="$2"
    mkdir -p "$out/kashkol/bin" "$out/kashkol/fonts" "$out/kashkol/licences" \
        "$out/kashkol/hyph" "$out/kashkol/sleep" \
        "$out/extensions/kashkol" "$out/documents"
    "$LLVM_STRIP" -o "$out/kashkol/bin/kashkol" "$BUILT"
    if grep -q -e "$HOME" -e "$repo" "$out/kashkol/bin/kashkol"; then
        die "the program names a folder of this machine"
    fi
    cp launcher/kashkol.sh "$out/kashkol/"
    # The installers refuse a package on a Kindle with another processor.
    printf 'processor=%s\n' "$PROCESSOR" >"$out/kashkol/package.txt"
    cp fonts/Mutala-Regular.ttf fonts/Mutala-Bold.ttf \
        fonts/Mutala-Italic.ttf fonts/Mutala-BoldItalic.ttf \
        fonts/MutalaNastaliq-Regular.ttf fonts/MutalaNastaliq-Bold.ttf \
        fonts/NotoNastaliqUrdu-Regular.ttf fonts/*OFL*.txt "$out/kashkol/fonts/"
    # Kashkol's own sleep pictures, beside any of the owner's.
    cp crates/kashkol/pictures/sleep/kashkol-*.png "$out/kashkol/sleep/"
    cp crates/engine/hyph/*.pattern "$out/kashkol/hyph/"
    cp crates/engine/hyph/readme.md "$out/kashkol/hyph/README.md"
    copy_licences "$out/kashkol/licences"
    cp kual/extensions/kashkol/config.xml kual/extensions/kashkol/menu.json "$out/extensions/kashkol/"
    cp scriptlet/kashkol.sh scriptlet/kashkol-no-framework.sh "$out/documents/"
    cp scriptlet/icon-line.png "$out/kashkol/"
}

main() {
    parse_args "$@"
    PATH="${PATH}:/opt/homebrew/opt/rustup/bin:${HOME}/.cargo/bin"
    LLVM_STRIP="$(command -v llvm-strip || echo /opt/homebrew/opt/llvm/bin/llvm-strip)"
    readonly LLVM_STRIP
    require_tools

    local out here repo
    mkdir -p -- "$OUT_ARG"
    out="$(CDPATH='' cd -- "$OUT_ARG" && pwd)"
    here="$(CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    cd "$here"
    [[ -d crates/mupdf/source ]] || crates/mupdf/fetch.sh
    repo="$(CDPATH='' cd .. && pwd -P)"
    build "$repo"
    lay_out "$out" "$repo"
}

main "$@"
