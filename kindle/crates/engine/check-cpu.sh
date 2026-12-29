#!/usr/bin/env bash
# Fail if an ARM program does not fit its processor. For the Cortex-A9: no
# hardware division or fused multiply-add, which it does not have. For the
# Cortex-A7 and A53: division is there, or the build fell back to the A9, and
# nothing is there that the processor lacks.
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
Usage: $SCRIPT_NAME [-h | --help] [--cpu NAME] [--] PROGRAM

Fail if the ARM program PROGRAM does not fit the processor, and print why:
  cortex-a9 (default)  no hardware division or fused multiply-add
  cortex-a7            hardware division, and nothing of ARMv8
  cortex-a53           hardware division, no encryption, nothing after ARMv8.0
Build it with CARGO_PROFILE_RELEASE_STRIP=false: the symbols tell ARM and Thumb
code apart. Needs llvm-objdump; OBJDUMP names another one.

Options:
      --cpu NAME  cortex-a9, cortex-a7 or cortex-a53
  -h, --help      show this help

Example:
  $SCRIPT_NAME target/armv7-unknown-linux-musleabihf/release/kashkol
EOF
}

PROGRAM=""
CPU=cortex-a9

parse_args() {
    local operands=() is_options=true
    while (($#)); do
        if [[ $is_options == true ]]; then
            case "$1" in
                -h | --help)
                    usage
                    exit 0
                    ;;
                --cpu)
                    (($# > 1)) || usage_error "--cpu needs a name"
                    CPU="$2"
                    shift 2
                    continue
                    ;;
                --cpu=*)
                    CPU="${1#*=}"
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
    case "$CPU" in
        cortex-a9 | cortex-a7 | cortex-a53) ;;
        *) usage_error "unknown processor: $CPU" ;;
    esac
    ((${#operands[@]} == 1)) || usage_error "one PROGRAM is needed"
    PROGRAM="${operands[0]}"
}

main() {
    parse_args "$@"
    [[ -f $PROGRAM ]] || die "no such program: $PROGRAM"
    local objdump="${OBJDUMP:-$(command -v llvm-objdump || echo /opt/homebrew/opt/llvm/bin/llvm-objdump)}"
    command -v "$objdump" >/dev/null 2>&1 ||
        die "$objdump not found (install: brew install llvm, or apt install llvm)"
    local code
    code="$("$objdump" --triple=armv7 --mattr=+v8,+neon,+vfp4,+fp-armv8,+crc,+crypto,+hwdiv,+hwdiv-arm \
        -d --no-show-raw-insn "$PROGRAM")"
    local division='\t(sdiv|udiv)' fused='\t(vfm[as]|vfnm[as])'
    if [[ $CPU == cortex-a9 ]]; then
        refuse "${division}|${fused}" "$code"
        echo "No division or fused multiply-add instructions"
        return 0
    fi
    # Encryption is optional on the A53, and what came after ARMv8.0 is not there.
    local lacks='\t(aes|sha1|sha256)|\tvmull\.p64|\t(vqrdml[as]h|vcadd|vcmla|v[su]dot|vjcvt|setpan)'
    if [[ $CPU == cortex-a7 ]]; then
        # All of ARMv8, which the A7 does not have.
        lacks+='|\t(lda|stl)(ex)?[bhd]?(eq|ne|cs|cc|mi|pl|vs|vc|hi|ls|ge|lt|gt|le)?\t'
        lacks+='|\t(vrint[a-z]*|vsel[a-z]*|vmaxnm|vminnm|vcvt[anpm]|crc32c?[bhw]|sevl|hlt)[.\t]'
        lacks+='|\tdmb[a-z]*\t(ld|ishld|nshld|oshld)'
    fi
    refuse "$lacks" "$code"
    local divisions fusions
    divisions="$(count "$division" "$code")"
    fusions="$(count "$fused" "$code")"
    ((divisions > 0)) || die "$PROGRAM has no hardware division: it was not built for $CPU"
    echo "Uses $divisions division and $fusions fused multiply-add instructions, as $CPU may"
}

# The lines of the disassembly $2 that match $1, each after its function's name
matches() {
    PATTERN="$1" awk '/^[0-9a-f]+ <.*>:$/ { name = $2 } $0 ~ ENVIRON["PATTERN"] { print name " " $0 }' <<<"$2"
}

count() {
    matches "$1" "$2" | awk 'END { print NR }'
}

refuse() {
    local found
    found="$(matches "$1" "$2")"
    if [[ -n $found ]]; then
        printf '%s\n' "$found"
        die "$PROGRAM has instructions the $CPU does not have"
    fi
}

main "$@"
