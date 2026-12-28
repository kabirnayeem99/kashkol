#!/usr/bin/env bash
# Fail if an ARM program has instructions the Cortex-A9 does not have: hardware
# division or fused multiply-add.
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
Usage: $SCRIPT_NAME [-h | --help] [--] PROGRAM

Fail if the ARM program PROGRAM has hardware division or fused multiply-add,
which the Cortex-A9 does not have, and print where. Build it with
CARGO_PROFILE_RELEASE_STRIP=false: the symbols tell ARM and Thumb code apart.
Needs llvm-objdump; OBJDUMP names another one.

Options:
  -h, --help  show this help

Example:
  $SCRIPT_NAME target/armv7-unknown-linux-musleabihf/release/kashkol
EOF
}

PROGRAM=""

parse_args() {
    local operands=() is_options=true
    while (($#)); do
        if [[ $is_options == true ]]; then
            case "$1" in
                -h | --help)
                    usage
                    exit 0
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
    ((${#operands[@]} == 1)) || usage_error "one PROGRAM is needed"
    PROGRAM="${operands[0]}"
}

main() {
    parse_args "$@"
    [[ -f $PROGRAM ]] || die "no such program: $PROGRAM"
    local objdump="${OBJDUMP:-$(command -v llvm-objdump || echo /opt/homebrew/opt/llvm/bin/llvm-objdump)}"
    command -v "$objdump" >/dev/null 2>&1 ||
        die "$objdump not found (install: brew install llvm, or apt install llvm)"
    local found
    found="$("$objdump" --triple=armv7 --mattr=+neon,+vfp4,+hwdiv,+hwdiv-arm -d --no-show-raw-insn "$PROGRAM" |
        awk '/^[0-9a-f]+ <.*>:$/ { name = $2 } /\t(sdiv|udiv|vfm[as]|vfnm[as])/ { print name " " $0 }')"
    if [[ -n $found ]]; then
        printf '%s\n' "$found"
        die "$PROGRAM has instructions the Cortex-A9 does not have"
    fi
    echo "No division or fused multiply-add instructions"
}

main "$@"
