#!/bin/bash
# Fail if an ARM program has instructions the Cortex-A9 does not have: hardware
# division or fused multiply-add. Build it with CARGO_PROFILE_RELEASE_STRIP=false,
# the symbols tell ARM and Thumb code apart. Needs llvm-objdump
set -euo pipefail

program="${1:?usage: check-cpu.sh PROGRAM}"
objdump="${OBJDUMP:-$(command -v llvm-objdump || echo /opt/homebrew/opt/llvm/bin/llvm-objdump)}"
found=$("$objdump" --triple=armv7 --mattr=+neon,+vfp4,+hwdiv,+hwdiv-arm -d --no-show-raw-insn "$program" |
    awk '/^[0-9a-f]+ <.*>:$/ { name = $2 } /\t(sdiv|udiv|vfm[as]|vfnm[as])/ { print name " " $0 }')
if [[ -n $found ]]; then
    echo "$found"
    exit 1
fi
echo "No division or fused multiply-add instructions"
