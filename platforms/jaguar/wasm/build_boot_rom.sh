#!/bin/bash
# Minimal boot test -> .rom (raw cart image, no Univ stub needed if BigPEmu
# loads .rom at $800000... but keep Univ+code layout so offset 0x2000=$802000).
set -e
GCC="m68k-unknown-linux-gnu-gcc"
OBJCOPY="m68k-unknown-linux-gnu-objcopy"
DIR="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$DIR/../../.." && pwd)"
OUT="${JAG_OUT:-/mnt/c/Emulators/BigPEmu}"
BJL="$REPO/platforms/jaguar"
WORK=/root/dcbuild/jagtest
mkdir -p "$WORK"; cd "$WORK"
cp -f "$DIR"/boot_test.c "$DIR"/boot_jw.S "$DIR"/font.S "$DIR"/link_jagwasm.ld .
CFLAGS="-m68000 -ffreestanding -fno-builtin -nostdlib -fno-pic -fno-pie -DNDEBUG -Os"
$GCC $CFLAGS -c boot_test.c -o boot_test.o
$GCC $CFLAGS -c boot_jw.S  -o boot_jw.o
$GCC $CFLAGS -c font.S     -o font.o
$GCC -m68000 -nostdlib -nostartfiles -no-pie -Wl,-T,link_jagwasm.ld \
  -o boot_test.elf boot_jw.o boot_test.o font.o || { echo LINK FAIL; exit 1; }
$OBJCOPY -O binary boot_test.elf boot_test.raw
bzcat "$BJL/output/allff.bin.bz2" > allff.bin 2>/dev/null || cp -f "$BJL/output/allff.bin" allff.bin
cat "$BJL/c/Univ.bin" boot_test.raw allff.bin > "$OUT/boot_test.rom"
truncate -s 1M "$OUT/boot_test.rom"
echo "DONE: $OUT/boot_test.rom ($(stat -c %s "$OUT/boot_test.rom") bytes)"
