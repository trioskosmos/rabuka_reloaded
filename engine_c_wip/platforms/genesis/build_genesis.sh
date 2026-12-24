#!/bin/bash
# engine_c/platforms/genesis/build_genesis.sh
# Cross-build a Sega Mega Drive / Genesis ROM from the engine_c port.
# Requires the prebuilt m68k-elf toolchain under engine_c/toolchains/m68k-gcc.
set -e
W="$(cd "$(dirname "$0")/../.." && pwd)"
TC="$W/toolchains/m68k-gcc/m68k-elf/bin"
OUT="$W/platforms/genesis/output"
mkdir -p "$OUT"

if [ ! -x "$TC/m68k-elf-gcc" ]; then
    echo "m68k-elf toolchain not found at $TC" >&2
    echo "Download a Windows m68k-elf-gcc (e.g. iratahack/m68k-elf-gcc) and extract there." >&2
    exit 1
fi

# Generate NUL-terminated ROM string blobs + const u32 offset tables.
# These are compiled into ROM as read-only .romdata; data.c indexes them
# directly with zero RAM pointer tables (see src/core/generated/gen_rom_strings.h).
python3 "$W/tools/gen_genesis_rom_data.py"
( cd "$OUT" && \
  for name in rom_card_strings rom_abstr_strings rom_card_recs; do \
    "$TC/m68k-elf-objcopy" -I binary -O elf32-m68k --rename-section .data=.romdata \
        "$name.bin" "$name.o"; \
  done )

CFLAGS="-m68000 -std=gnu11 -Os -flto=auto -flto-partition=one -Wall -I$W/include -I$W/src -I$W/src/core/generated -ffreestanding -nostdlib -fno-builtin -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-exceptions -fmerge-all-constants -ffunction-sections -fdata-sections -DRB_ROM_STRINGS -DRB_PROFILE_TIGHT -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0"

# The engine source list. This MIRRORS the host Makefile's SRC list, minus
# src/main.c (the Genesis entry point is genesis_main.c). It used to be a stale
# hand-copied subset missing 14 files AND src/core/gen_data_rom.c, so the build
# had undefined references at link time for rb_load_gen_data and for all three
# g_* offset pointers (data.c:16-17, :249) on top of every symbol the 14 files
# define. generated/gen_data_cdi.c is deliberately NOT here: it defines the same
# rb_load_gen_data and the same g_* pointers, and compiling both is a
# multiple-definition link error (see gen_data_rom.c's PLATFORM VARIANT CONTRACT).
SRC="src/ability/enums.c src/ability/types.c src/ability/vm.c src/ability/condition.c src/ability/choice.c src/ability/ability_queue.c src/ability/dynamic_count.c src/ability/util.c src/ability/cost.c src/ability/compound.c src/ability/resolver.c src/ability/effects/executor.c src/ability/effects/ability_effects.c src/ability/effects/custom.c src/ability/effects/move.c src/ability/effects/move_missing.c src/ability/effects/rules.c src/ability/effects/look.c src/ability/effects/state.c src/ability/effects/ability.c src/ability/effects/misc.c src/ability/effects/draw.c src/ability/effects/score.c src/ability/log.c src/ability/debug.c src/ability/abilities_gen.c src/ability/describe.c src/game/deck_parser.c src/game/deck_builder.c src/game/game_setup.c src/core/card.c src/core/data.c src/core/alloc.c src/core/game_state_core.c src/core/modifiers.c src/core/stats_pipeline.c src/core/game_state_abilities.c src/core/tracking.c src/core/zones.c src/bytecode_data.c src/core/generated/bytecode_blob.c src/core/generated/gen_data.c src/core/gen_data_rom.c src/turn/phase.c src/turn/live.c src/turn/triggers.c src/engine.c"

OBJ=""
for f in $SRC; do
    o="$OUT/$(echo "$f" | tr '/' '_').o"
    "$TC/m68k-elf-gcc" $CFLAGS -c -o "$o" "$W/$f"
    OBJ="$OBJ $o"
done
# platform objects (genesis_lib.c is non-LTO so its byte-loop memcpy/memset
# are not optimized into self-recursive calls by GCC's loop-distribute pass)
"$TC/m68k-elf-gcc" $CFLAGS -c -o "$OUT/crt0.o"        "$W/platforms/genesis/crt0.S"
"$TC/m68k-elf-gcc" -m68000 -std=gnu11 -Os -fno-lto -fno-tree-loop-distribute-patterns \
    -I"$W/include" -I"$W/src" -I"$W/src/core/generated" -ffreestanding -nostdlib -fno-builtin \
    -DRB_ROM_STRINGS -DRB_PROFILE_TIGHT -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 \
    -c -o "$OUT/genesis_lib.o" "$W/platforms/genesis/genesis_lib.c"
"$TC/m68k-elf-gcc" $CFLAGS -c -o "$OUT/vdp.o"         "$W/platforms/genesis/vdp.c"
"$TC/m68k-elf-gcc" $CFLAGS -c -o "$OUT/genesis_main.o" "$W/platforms/genesis/genesis_main.c"

"$TC/m68k-elf-gcc" -m68000 -nostdlib -T"$W/platforms/genesis/genesis.ld" -Wl,--gc-sections -flto \
    -o "$OUT/rabuka_genesis.elf" "$OUT/crt0.o" $OBJ "$OUT/genesis_lib.o" \
    "$OUT/vdp.o" "$OUT/genesis_main.o" \
    "$OUT/rom_card_strings.o" "$OUT/rom_abstr_strings.o" "$OUT/rom_card_recs.o" -lgcc

"$TC/m68k-elf-objcopy" -O binary "$OUT/rabuka_genesis.elf" "$OUT/rabuka_genesis.bin"
ls -l "$OUT/rabuka_genesis.bin"

# Pad to 4 MB (32 Mbit) and write the Sega checksum (sum of 16-bit words from 0x200).
python3 "$W/platforms/genesis/pad_checksum.py" "$OUT/rabuka_genesis.bin" 0x400000
cp "$OUT/rabuka_genesis.bin" "$OUT/rabuka_genesis.md"
echo "Built: $OUT/rabuka_genesis.bin (.md)"
