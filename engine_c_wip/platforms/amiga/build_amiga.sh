#!/bin/bash
# engine_c_wip/platforms/amiga/build_amiga.sh
# Build the C engine + shared console_shell into an Amiga 500 Hunk executable
# (rabuka.exe) using Bartman's m68k-amiga-elf-gcc + elf2hunk, and stage DH0:
# with cards.bin / abilities_strings.bin / bytecode.bin / gen_data.bin.
#
# Usage:  build_amiga.sh [autoplay]
set -e
W="${ENGINE_C_ROOT:-$(cd "$(dirname "$0")/../.." && pwd)}"
BART="$W/research/games/amiga/vscode-amiga-debug"
BIN="$BART/bin/win32"
TC="$BIN/opt/bin"
OUT="$W/platforms/amiga/output"
BUILD="$OUT/obj"
DH0="$OUT/dh0"
mkdir -p "$BUILD" "$DH0/s" "$DH0/c"

AUTOPLAY=""
if [ "$1" = "autoplay" ]; then AUTOPLAY="-DAMIGA_AUTOPLAY"; fi

# Low-RAM headless RAM profile: EMBEDDED implies HEADLESS/TIGHT (stdio/getenv debug
# folded out, RULE_LOG=0, RULES_STATE_POOL=1, DESC_JA=0). Keep DESC_TEXT=0 / RULE_LOG=0
# explicit so a stale cache never re-enables the 768 B prompt text or rule log.
PROFILE="-DRB_PROFILE_EMBEDDED -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -DCDI_DISC_DATA $AUTOPLAY"
CFLAGS="-std=gnu11 -Os -flto=auto -flto-partition=one -m68000 -ffreestanding -nostdlib -fomit-frame-pointer \
 -ffunction-sections -fdata-sections \
 -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-exceptions \
 -I$W/platforms/amiga/libc_inc -I$W/include -I$W/src -I$W/src/core/generated -I$W/platforms/cdi -I$W/platforms/saturn -I$W/platforms/amiga \
 -Wno-unused-parameter -Wno-unused-variable -Wno-unused-but-set-variable \
 -Wno-sign-compare -Wno-missing-field-initializers $PROFILE"

SRCS="src/ability/enums.c src/ability/types.c src/ability/vm.c \
 src/ability/condition.c src/ability/condition/location.c src/ability/condition/comparison.c src/ability/condition/movement.c src/ability/condition/movement_evidence.c src/ability/condition/group_appearance.c src/ability/condition/state_compound.c src/ability/choice/choice_emit.c src/ability/choice/choice_misc.c src/ability/choice/choice_reveal.c src/ability/choice/choice_payment.c src/ability/choice/choice_select.c src/ability/choice/choice_discard.c src/ability/choice/choice_target.c src/ability/choice/choice_position.c src/ability/choice/choice_resume.c src/ability/ability_queue.c \
 src/ability/dynamic_count.c src/ability/util.c src/ability/util_zone.c src/ability/per_unit.c src/ability/cost.c \
 src/ability/compound.c src/ability/resolver.c src/ability/effects/executor.c \
 src/ability/effects/ability_effects.c src/ability/effects/custom.c \
 src/ability/effects/move.c src/ability/effects/move_stage.c \
 src/ability/effects/rules.c src/ability/effects/look.c \
 src/ability/effects/state.c src/ability/effects/ability.c \
 src/ability/effects/misc.c src/ability/effects/misc_formation.c src/ability/effects/draw.c \
 src/ability/effects/score.c src/ability/log.c src/ability/debug.c \
 src/ability/describe.c \
 src/game/deck_parser.c src/game/deck_builder.c src/game/game_setup.c \
 src/game/match_runner.c src/game/console_shell.c \
 src/core/card.c src/core/data.c src/core/alloc.c src/core/debug.c src/core/game_state_core.c \
 src/core/modifiers.c src/core/stats_pipeline.c src/core/game_state_abilities.c src/core/game_state_ability_process.c src/core/game_state_gained.c src/core/game_state_loop.c \
 src/core/tracking.c src/core/zones.c \
 src/core/generated/gen_data_cdi.c src/turn/phase.c src/turn/live.c \
 src/turn/triggers.c src/engine.c \
 platforms/amiga/amiga_libc.c platforms/amiga/amiga_main.c src/turn/live_success.c  src/core/game_state_queries.c  src/ability/effects/move_sources.c  src/ability/condition/field_lookup.c  src/ability/effects/misc_both.c  src/ability/effects/move_execute.c  src/ability/cost_reduction.c  src/ability/vm_condition_decode.c  src/ability/effects/move_prompt.c  src/ability/condition/routes.c "

OBJS=""
cd "$W"
for f in $SRCS; do
    o="$BUILD/$(echo "$f" | tr '/' '_').o"
    if [ ! -f "$o" ] || [ "$f" -nt "$o" ]; then
        "$TC/m68k-amiga-elf-gcc.exe" $CFLAGS -c -o "$o" "$f"
    fi
    OBJS="$OBJS $o"
done

# Entry startup: _start calls main() (from Bartman's minimal AmigaOS startup).
cat > "$BUILD/amiga_crt0.s" <<'EOF'
    .text
    .global _start
_start:
    move.l  4.w,%a6
    jsr     main
    rts
EOF
"$TC/m68k-amiga-elf-as.exe" -mcpu=68000 -o "$BUILD/amiga_crt0.o" "$BUILD/amiga_crt0.s"

# Link ELF with --emit-relocs so elf2hunk produces a clean Amiga Hunk binary.
LIBGCC="$W/toolchains/m68k-gcc/m68k-elf/lib/gcc/m68k-elf/13.2.0/libgcc.a"
"$TC/m68k-amiga-elf-gcc.exe" -std=gnu11 -Os -flto=auto -flto-partition=one -m68000 -nostdlib \
    -Wl,--emit-relocs,--gc-sections,-Ttext=0,-e,_start,-Map="$OUT/rabuka.map" \
    -o "$OUT/rabuka.elf" "$BUILD/amiga_crt0.o" $OBJS "$LIBGCC"

"$BIN/elf2hunk.exe" "$OUT/rabuka.elf" "$DH0/rabuka.exe"

# Stage DH0: data blobs + startup-sequence
cp -f "$W/src/cards.bin" "$DH0/cards.bin"
cp -f "$W/src/abilities_strings.bin" "$DH0/abilities_strings.bin"
cp -f "$W/src/bytecode.bin" "$DH0/bytecode.bin"
cp -f "$W/src/gen_data.bin" "$DH0/gen_data.bin"

cp -f "$BART/bin/dh0/c/"* "$DH0/c/" 2>/dev/null || true
cat > "$DH0/s/startup-sequence" <<'EOF'
stack 32768
rabuka.exe
EOF

echo "=== Amiga 500 ELF sections ==="
"$TC/m68k-amiga-elf-size.exe" -A "$OUT/rabuka.elf"
echo "=== Amiga 500 Hunk executable ==="
ls -la "$DH0/rabuka.exe"
