#!/bin/sh
# stack_usage.sh -- per-function stack frames of the engine, for the RAM audit.
#
# The Dreamcast runs the engine on KOS's 32 KiB main-thread stack, and the SH-4
# toolchain is not installed on this host, so the closest measurable proxy is
# the ARM cross-compiler that IS here: compile every engine TU with
# -fstack-usage and rank the frames. Different ABI, same C -- an ESTIMATE of the
# depth, exact about which functions are the heavy ones.
#
# Usage: tools/stack_usage.sh [outdir]
set -u
OUT=${1:-stack_usage}
CC=${CC:-/c/devkitPro/devkitARM/bin/arm-none-eabi-gcc.exe}
rm -rf "$OUT"
mkdir -p "$OUT"
FILES=$(ls src/ability/*.c src/ability/effects/*.c src/core/*.c src/core/generated/*.c \
           src/game/*.c src/turn/*.c src/*.c 2>/dev/null | grep -v '^src/main\.c$')
for f in $FILES; do
    o="$OUT/$(echo "$f" | tr / _).o"
    "$CC" -std=c11 -O2 -fstack-usage -Iinclude -Isrc -Isrc/core/generated \
        -c -o "$o" "$f" 2>>"$OUT/err.txt"
done
cat "$OUT"/*.su > "$OUT/all.su" 2>/dev/null || true
wc -l < "$OUT/all.su"
