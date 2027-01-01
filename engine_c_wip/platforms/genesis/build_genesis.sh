#!/bin/bash
# engine_c/platforms/genesis/build_genesis.sh
# Cross-build a Sega Mega Drive / Genesis ROM from the engine_c port on top of
# SGDK (the established Genesis C SDK, cloned under research/SGDK): SGDK
# supplies the boot code, canonical ROM header, VDP/font, joypad, VBlank clock,
# SRAM and MEM_alloc heap. genesis_main.c is a thin RbConsolePlatform adapter
# calling the shared console shell used by Saturn/Dreamcast/Amiga/CD-i.
set -e
W="$(cd "$(dirname "$0")/../.." && pwd)"
ROOT="$(cd "$W/.." && pwd)"
SGDK="$ROOT/research/SGDK"
OUT="$W/platforms/genesis/output"
mkdir -p "$OUT"
W_POSIX="$W"
# SGDK's MinGW gcc needs Windows-style paths (C:/...), not MSYS /c/... .
W="$(cygpath -m "$W")"
SGDK="$(cygpath -m "$SGDK")"
BIN="$SGDK/bin"

if [ ! -x "$BIN/gcc" ] || [ ! -f "$SGDK/lib/libmd.a" ]; then
    echo "SGDK not found at $SGDK (clone Stephane-D/SGDK there)." >&2
    exit 1
fi

CC="$BIN/gcc"
OBJCOPY="$BIN/objcopy"
TCINC="$W/toolchains/m68k-gcc/m68k-elf"
# Engine sources use standard <stdint.h>/<stdio.h>/<stdarg.h> etc.; SGDK's own
# gcc has no newlib, so borrow the headers from the m68k-elf toolchain. Link
# still uses SGDK's libmd.a for the actual runtime symbols.
CFLAGS="-DSGDK_GCC -m68000 -O2 -fno-builtin -ffunction-sections -fdata-sections -fomit-frame-pointer -fms-extensions -fstack-usage -B$BIN -I$W/include -I$W/src -I$W/src/core/generated -I$OUT -isystem $SGDK/inc -isystem $TCINC/m68k-elf/include -isystem $TCINC/lib/gcc/m68k-elf/13.2.0/include -DRB_ROM_STRINGS -DRB_PROFILE_TIGHT -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -DRB_FREED_EFFECT_RING=0"

# 1. NUL-terminated ROM string blobs + const u32 offset tables (engine data).
python3 "$W_POSIX/tools/gen_genesis_rom_data.py"
( cd "$OUT" && \
  for name in rom_card_strings rom_abstr_strings rom_card_recs; do \
    "$OBJCOPY" -I binary -O elf32-m68k --rename-section .data=.rodata \
        "$name.bin" "$name.o"; \
  done )

# 2. SGDK boot + canonical ROM header (compiler lays out the 0x100-byte header),
#    exactly as SGDK's makefile.gen does.
cp "$SGDK/project/template/src/rom_header.c" "$OUT/rom_header.c"
sed -i 's/SAMPLE PROGRAM                                  /RABUKA ENGINE                                   /g' "$OUT/rom_header.c"
"$CC" $CFLAGS -c -o "$OUT/rom_header.o" "$OUT/rom_header.c"
"$OBJCOPY" -O binary "$OUT/rom_header.o" "$OUT/rom_header.bin"
# sega.s does .incbin "out/rom_header.bin" relative to cwd, so stage it there.
mkdir -p "$OUT/out"
cp "$OUT/rom_header.bin" "$OUT/out/rom_header.bin"
cp "$SGDK/src/boot/sega.s" "$OUT/sega.s"
( cd "$OUT" && "$CC" -x assembler-with-cpp -Wa,--register-prefix-optional,--bitwise-or \
    -DSGDK_GCC -m68000 -B"$BIN" -isystem "$SGDK/inc" -c -o sega.o sega.s )

# 3. Engine sources (mirror host Makefile SRC minus src/main.c; console_shell.c
#    and match_runner.c are the shared console shell). gen_data_cdi.c is
#    deliberately excluded (same symbols as gen_data_rom.c).
SRC="src/ability/enums.c src/ability/types.c src/ability/vm.c src/ability/condition.c src/ability/condition/location.c src/ability/condition/comparison.c src/ability/condition/movement.c src/ability/condition/movement_evidence.c src/ability/condition/group_appearance.c src/ability/condition/state_compound.c src/ability/choice/choice_emit.c src/ability/choice/choice_misc.c src/ability/choice/choice_reveal.c src/ability/choice/choice_payment.c src/ability/choice/choice_select.c src/ability/choice/choice_discard.c src/ability/choice/choice_target.c src/ability/choice/choice_position.c src/ability/choice/choice_resume.c src/ability/ability_queue.c src/ability/dynamic_count.c src/ability/util.c src/ability/util_zone.c src/ability/per_unit.c src/ability/cost.c src/ability/compound.c src/ability/resolver.c src/ability/effects/executor.c src/ability/effects/ability_effects.c src/ability/effects/custom.c src/ability/effects/move.c src/ability/effects/move_stage.c src/ability/effects/rules.c src/ability/effects/look.c src/ability/effects/state.c src/ability/effects/ability.c src/ability/effects/misc.c src/ability/effects/misc_formation.c src/ability/effects/draw.c src/ability/effects/score.c src/ability/log.c src/ability/debug.c src/ability/abilities_gen.c src/ability/describe.c src/game/deck_parser.c src/game/deck_builder.c src/game/game_setup.c src/game/console_shell.c src/game/match_runner.c src/core/card.c src/core/data.c src/core/alloc.c src/core/debug.c src/core/game_state_core.c src/core/modifiers.c src/core/stats_pipeline.c src/core/game_state_abilities.c src/core/game_state_ability_process.c src/core/game_state_gained.c src/core/game_state_loop.c src/core/tracking.c src/core/zones.c src/bytecode_data.c src/core/generated/bytecode_blob.c src/core/generated/gen_data.c src/core/gen_data_rom.c src/turn/phase.c src/turn/live.c src/turn/triggers.c src/engine.c src/turn/live_success.c  src/core/game_state_queries.c  src/ability/effects/move_sources.c  src/ability/condition/field_lookup.c  src/ability/effects/misc_both.c  src/ability/effects/move_execute.c  src/ability/cost_reduction.c  src/ability/vm_condition_decode.c  src/ability/effects/move_prompt.c  src/ability/condition/routes.c "

OBJ=""
for f in $SRC; do
    o="$OUT/$(echo "$f" | tr '/' '_').o"
    "$CC" $CFLAGS -c -o "$o" "$W/$f"
    OBJ="$OBJ $o"
done

# 3b. Frame budget gate: post-diet every static m68k frame is < 900 B; fail
#     the build if a regression reintroduces a multi-KB stack frame.
FRAME_LIMIT=1024
MAX_FRAME=$(awk -F'\t' 'NR==1 || $2+0 > m { m = $2+0 } END { print m+0 }' "$OUT"/src_*.su)
echo "Stack frame audit: max=${MAX_FRAME} B, budget=${FRAME_LIMIT} B"
if [ "$MAX_FRAME" -gt "$FRAME_LIMIT" ]; then
    echo "ERROR: static frame exceeds ${FRAME_LIMIT} B:" >&2
    awk -F'\t' -v lim="$FRAME_LIMIT" '$2+0 > lim { print $0 }' "$OUT"/src_*.su >&2
    exit 1
fi

# 4. Platform glue + thin shared-shell driver + SGDK memory.c with 6 KB stack
#    (SGDK's prebuilt libmd.a bakes STACK_SIZE=0x0A00 = 2.5 KB, placing the
#    heap-end sentinel too close to SP for C engine call chains).
"$CC" $CFLAGS -c -o "$OUT/genesis_lib.o" "$W/platforms/genesis/genesis_lib.c"
"$CC" $CFLAGS -c -o "$OUT/genesis_main.o" "$W/platforms/genesis/genesis_main.c"
sed -e 's/#include "memory.h"/#include "memory.h"\n#undef STACK_SIZE\n#undef MEMORY_HIGH\n#define STACK_SIZE 0x1E00\n#define MEMORY_HIGH (0xE1000000 - STACK_SIZE - 0x0200)/' \
    -e 's/needPack = TRUE;/\/* needPack deferred until pack() on miss *\//' \
    "$SGDK/src/memory.c" > "$OUT/memory.c"
# Stack/heap guard band: 512 B canary between heapEnd (MEMORY_HIGH) and the
# stack ceiling (0xE1000000 - STACK_SIZE). Initialised at the start of main()
# and checked every yielded frame; any corruption is reported to VDP + SRAM.
cat >> "$OUT/memory.c" <<'EOF'

#define RB_CANARY_WORD 0xAA55AA55u
#define RB_STACK_CEIL  (0xE1000000u - STACK_SIZE)
static u32 s_rb_canary_min_sp = 0xFFFFFFFFu;
static u16 s_rb_canary_min_free = 0xFFFFu;
static u32 s_rb_canary_hits = 0u;

void rb_stack_canary_init(void) {
    u32 *p = (u32 *)MEMORY_HIGH;
    u32 *end = (u32 *)RB_STACK_CEIL;
    while (p < end) *p++ = RB_CANARY_WORD;
    s_rb_canary_min_sp = 0xFFFFFFFFu;
    s_rb_canary_min_free = 0xFFFFu;
    s_rb_canary_hits = 0u;
}

int rb_stack_canary_check(u32 sp, u16 free_bytes,
                          u32 *out_min_sp, u16 *out_min_free, u32 *out_hits) {
    if (sp < s_rb_canary_min_sp) s_rb_canary_min_sp = sp;
    if (free_bytes < s_rb_canary_min_free) s_rb_canary_min_free = free_bytes;
    const u32 *p = (const u32 *)MEMORY_HIGH;
    const u32 *end = (const u32 *)RB_STACK_CEIL;
    int bad = 0;
    while (p < end) {
        if (*p != RB_CANARY_WORD) { bad = 1; s_rb_canary_hits++; break; }
        p++;
    }
    if (out_min_sp) *out_min_sp = s_rb_canary_min_sp;
    if (out_min_free) *out_min_free = s_rb_canary_min_free;
    if (out_hits) *out_hits = s_rb_canary_hits;
    return bad;
}
EOF
"$CC" -DSGDK_GCC -m68000 -Os -fno-builtin -ffunction-sections -fdata-sections \
    -fomit-frame-pointer -fms-extensions -B"$BIN" -isystem "$SGDK/inc" -isystem "$SGDK/res" \
    -c -o "$OUT/memory.o" "$OUT/memory.c"

# 5. Link with SGDK's linker script and libmd.a (memory.o overrides libmd.a's).
"$CC" -m68000 -B$BIN -n -T"$SGDK/md.ld" -nostdlib \
    -o "$OUT/rabuka_genesis.elf" "$OUT/sega.o" $OBJ \
    "$OUT/genesis_lib.o" "$OUT/genesis_main.o" "$OUT/memory.o" \
    "$OUT/rom_card_strings.o" "$OUT/rom_abstr_strings.o" "$OUT/rom_card_recs.o" \
    "$SGDK/lib/libmd.a" "$SGDK/lib/libgcc.a" -Wl,--allow-multiple-definition,--gc-sections -flto -flto=auto

"$OBJCOPY" -O binary "$OUT/rabuka_genesis.elf" "$OUT/rabuka_genesis.bin"
python3 "$W_POSIX/platforms/genesis/pad_checksum.py" "$OUT/rabuka_genesis.bin" 0x400000
cp "$OUT/rabuka_genesis.bin" "$OUT/rabuka_genesis.md"
echo "Built: $OUT/rabuka_genesis.bin (.md)"
