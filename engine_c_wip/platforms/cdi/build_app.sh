#!/bin/bash
# engine_c_wip/platforms/cdi/build_app.sh
# Build the full C engine + Microware xcc bridge into ONE OS-9/68000 .APP
# module for Philips CD-i (Mono-I), using the documented toolchaincdi recipe.
#
#   - Engine + cdi_app_main.c : m68k-os9-gcc.exe (newlib, C11, stack ABI)
#   - cdi_bridge.c            : m68k-os9-xcc.exe (Microware C, -mos9call ABI)
#   - Official Microware .o   : libcdi/libclib members + oskfuncs.o (equates)
#   - Link                    : m68k-elfos9-gcc -specs=os9.specs + elf2mod
#
# Usage:  build_app.sh [autoplay]
#         pass "autoplay" for -DCDI_AUTOPLAY (unattended AI-vs-AI verification).
set -e
W="${ENGINE_C_ROOT:-$(cd "$(dirname "$0")/../.." && pwd)}"
TC="C:/Emulators/CDi/toolchaincdi-v1.0.1-win64/bin"
SDK="$W/research/games/cdi/cdi-sdk/OS9"
SHIM="C:/Users/trios/AppData/Local/Temp/cdi_gnu_shim"
OUT="$W/platforms/cdi/output"
BUILD="$OUT/app_build"
mkdir -p "$BUILD"

AUTOPLAY=""
if [ "$1" = "autoplay" ]; then AUTOPLAY="-DCDI_AUTOPLAY"; fi

# Low-RAM console profile: RB_PROFILE_EMBEDDED with English ability descriptions
# (RB_FEAT_DESC_TEXT=1, RB_FEAT_DESC_JA=0) and compact rule log (RB_FEAT_RULE_LOG=1)
# enabled so ability text and match log show just like Saturn, while staying
# under the 495 KB per-bank OS-9 F$Load ceiling.
PROFILE="-DRB_PROFILE_EMBEDDED -DRB_FEAT_DESC_TEXT=1 -DRB_FEAT_RULE_LOG=1 -DCDI_DISC_DATA -DRB_REMOTE=__attribute__((remote)) $AUTOPLAY"
CFLAGS="-std=gnu11 -Os -flto=auto -m68000 -fomit-frame-pointer \
 -ffunction-sections -fdata-sections \
 -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-merge-constants \
 -I$W/include -I$W/src -I$W/src/core/generated -I$W/platforms/cdi -I$W/platforms/saturn \
 -Wno-unused-parameter -Wno-unused-variable -Wno-unused-but-set-variable \
 -Wno-sign-compare -Wno-missing-field-initializers $PROFILE"

# Engine source list: under CDI_DISC_DATA, bytecode.bin and gen_data.bin are
# loaded from /cd into DVC SYSRAM at boot (keeping rabuka.app under the 512 KB
# per-bank OS-9 F$Load ceiling), so bytecode_blob.c / gen_data.c / gen_data_rom.c
# / bytecode_data.c / abilities_gen.c are omitted and gen_data_cdi.c is linked.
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
 platforms/cdi/cdi_app_main.c src/turn/live_success.c  src/core/game_state_queries.c  src/ability/effects/move_sources.c  src/ability/condition/field_lookup.c  src/ability/effects/misc_both.c  src/ability/effects/move_execute.c  src/ability/cost_reduction.c  src/ability/vm_condition_decode.c  src/ability/effects/move_prompt.c  src/ability/condition/routes.c "

OBJS=""
cd "$W"
for f in $SRCS; do
    o="$BUILD/$(echo "$f" | tr '/' '_').o"
    extra=""
    if [ "$f" = "platforms/cdi/cdi_app_main.c" ]; then extra="-fno-lto"; fi
    "$TC/m68k-os9-gcc.exe" $CFLAGS $extra -c -o "$o" "$f"
    OBJS="$OBJS $o"
done

# Microware xcc bridge (official CD-i C libraries, -mos9call ABI)
export CDEF="$SDK/CDI/DEFS" CLIB="$SDK/CDI/LIB" M68K_OS9_GNU_PREFIX="$SHIM"
mkdir -p "$BUILD/xcc"
(cd "$BUILD/xcc" && "$TC/m68k-os9-xcc.exe" -O=2 -s -TO=osk -TP=68k \
    -R=. -T=. "$W/platforms/cdi/cdi_bridge.c")
cp "$BUILD/xcc/cdi_bridge.r" "$BUILD/cdi_bridge_mw.o"

# Extract only the needed Microware archive members + oskfuncs.o (equates).
MW="$BUILD/mw"
mkdir -p "$MW"
(cd "$MW" && "$TC/m68k-elfos9-ar.exe" x "$SDK/CDI/LIB/libcdi.a" \
    creat_a.o dcmisc_a.o rdwr_a.o del_a.o pcoord_a.o ptpos_a.o gcursor_a.o \
 && "$TC/m68k-elfos9-ar.exe" x "$SDK/CDI/LIB/libclib.a" \
    color_a.o syscommon_a.o events_a.o \
 && "$TC/m68k-elfos9-ar.exe" x "$SDK/CDI/LIB/libsys.a" oskfuncs.o)
MW_OBJS=$(ls "$MW"/*.o)

# Link via m68k-os9-gcc (auto-detects >32 KB .text and retries with an
# elf2mod far-call jump table), producing the OS-9 .APP module directly.
"$TC/m68k-os9-gcc.exe" -std=gnu11 -Os -flto=auto --param lto-partitions=64 --param lto-min-partition=500 --param lto-max-partition=3000 -m68000 \
    -Wl,--gc-sections -Wl,--defsym,__os9_stack=0x4000 \
    -Wl,--defsym,__os9_heap=0x8000 -Wm,-n,CDI_RABUKA \
    -o "$OUT/rabuka" $OBJS "$BUILD/cdi_bridge_mw.o" $MW_OBJS
cp "$OUT/rabuka" "$OUT/rabuka.app"

echo "=== built $OUT/rabuka.app ==="
ls -la "$OUT/rabuka.app"
"$TC/m68k-elfos9-size.exe" "$OUT/rabuka.elf"
