#!/bin/sh
# engine_c_wip/platforms/dreamcast/build_dreamcast.sh -- cross-build the Sega
# Dreamcast ELF (+ self-bootable .cdi) from the engine_c_wip C port.
#
# The SH-4 toolchain and KallistiOS are not installed on the host; this script
# runs INSIDE the official KOS toolchain container:
#
#   docker run --rm -v "<repo>:/work" \
#       kallistios/dc-kos-toolchain:14.2-stable \
#       sh /work/engine_c_wip/platforms/dreamcast/build_dreamcast.sh
#
# (The container ships sh-elf-gcc 14.2 + KOS at /opt/toolchains/dc/kos and
# mkdcdisc at /opt/toolchains/dc/bin/mkdcdisc.) Set -w from the host only if
# your Docker accepts a Windows working directory; the script cds itself.
set -e
# The KOS toolchain container exports the whole KOS environment as Docker ENV
# (KOS_CC, KOS_CFLAGS, KOS_LDFLAGS, KOS_LIBS, KOS_GENROMFS, KOS_LIB_PATHS, ...);
# there is no environ.sh to source in it. Refuse to run without it rather than
# silently building with the wrong compiler.
: "${KOS_BASE:?run this inside the kallistios/dc-kos-toolchain container (KOS environment not set)}"
W="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$W/platforms/dreamcast/output"
mkdir -p "$OUT" "$OUT/romdisk"

# ── data: card/ability blobs on a KOS romdisk, mounted at /rd ────────────
# rb_load("/rd") reads /rd/cards.bin and /rd/abilities_strings.bin; the ability
# bytecode is compiled in (src/core/generated/bytecode_blob.c).
cp -f "$W/src/cards.bin" "$OUT/romdisk/cards.bin"
cp -f "$W/src/abilities_strings.bin" "$OUT/romdisk/abilities_strings.bin"
# The KOS Makefile.rules romdisk recipe, spelled out so this script needs no
# Makefile of its own (KOS Makefile.rules:84-92).
( cd "$OUT" && \
  "$KOS_GENROMFS" -f romdisk.img -d romdisk -v && \
  "$KOS_BASE/utils/bin2c/bin2c" romdisk.img romdisk_tmp.c romdisk && \
  "$KOS_CC" $KOS_CFLAGS -o romdisk_tmp.o -c romdisk_tmp.c && \
  "$KOS_CC" -o romdisk.o -r romdisk_tmp.o $KOS_LIB_PATHS \
      -Wl,--whole-archive -lromdiskbase && \
  rm -f romdisk_tmp.c romdisk_tmp.o )

# Dreamcast has 16 MB RAM + a 2x CD-ROM: keep the playable profile (English
# ability descriptions + compact in-match rule log), not the 64 KB WRAM diet.
# The single native AST engine only (CD-i / Genesis / Dreamcast).
CFLAGS="-std=gnu11 -O2 -Wall -I$W/include -I$W/src -I$W/src/core/generated $KOS_CFLAGS $KOS_INCLUDES -DRB_FEAT_DESC_JA=0 -DRB_FREED_EFFECT_RING=0"

# The engine source list: the host library set (Makefile OBJ_LIB) minus the
# interactive entry points a console shell replaces (main.c) and the test
# harness / web server, which are not part of a game build.
SRC="src/ability/enums.c src/ability/types.c src/ability/vm.c src/ability/condition.c src/ability/condition/location.c src/ability/condition/comparison.c src/ability/condition/movement.c src/ability/condition/movement_evidence.c src/ability/condition/group_appearance.c src/ability/condition/state_compound.c src/ability/choice/choice_emit.c src/ability/choice/choice_misc.c src/ability/choice/choice_reveal.c src/ability/choice/choice_payment.c src/ability/choice/choice_select.c src/ability/choice/choice_discard.c src/ability/choice/choice_target.c src/ability/choice/choice_position.c src/ability/choice/choice_resume.c src/ability/ability_queue.c src/ability/dynamic_count.c src/ability/util.c src/ability/util_zone.c src/ability/per_unit.c src/ability/cost.c src/ability/compound.c src/ability/resolver.c src/ability/effects/executor.c src/ability/effects/ability_effects.c src/ability/effects/custom.c src/ability/effects/move.c src/ability/effects/move_stage.c src/ability/effects/rules.c src/ability/effects/look.c src/ability/effects/state.c src/ability/effects/ability.c src/ability/effects/misc.c src/ability/effects/misc_formation.c src/ability/effects/draw.c src/ability/effects/score.c src/ability/log.c src/ability/debug.c src/ability/abilities_gen.c src/ability/describe.c src/ability/choice_renderer.c src/game/deck_parser.c src/game/deck_builder.c src/game/game_setup.c src/game/match_runner.c src/game/console_shell.c src/core/card.c src/core/data.c src/core/alloc.c src/core/debug.c src/core/game_state_core.c src/core/modifiers.c src/core/stats_pipeline.c src/core/game_state_abilities.c src/core/game_state_ability_process.c src/core/game_state_gained.c src/core/game_state_loop.c src/core/tracking.c src/core/zones.c src/bytecode_data.c src/core/generated/bytecode_blob.c src/core/generated/gen_data.c src/core/gen_data_rom.c src/turn/phase.c src/turn/live.c src/turn/triggers.c src/engine.c src/turn/live_success.c  src/core/game_state_queries.c  src/ability/effects/move_sources.c  src/ability/condition/field_lookup.c  src/ability/effects/misc_both.c  src/ability/effects/move_execute.c  src/ability/cost_reduction.c  src/ability/vm_condition_decode.c  src/ability/effects/move_prompt.c  src/ability/condition/routes.c "

OBJ=""
for f in $SRC; do
    o="$OUT/$(echo "$f" | tr '/' '_').o"
    "$KOS_CC" $CFLAGS -c -o "$o" "$W/$f"
    OBJ="$OBJ $o"
done
"$KOS_CC" $CFLAGS -c -o "$OUT/dreamcast_main.o" "$W/platforms/dreamcast/dreamcast_main.c"

"$KOS_CC" -o "$OUT/rabuka_dreamcast.elf" \
    $OBJ "$OUT/dreamcast_main.o" "$OUT/romdisk.o" \
    $KOS_LDFLAGS $KOS_LIBS
"$KOS_OBJCOPY" -O binary "$OUT/rabuka_dreamcast.elf" "$OUT/rabuka_dreamcast.bin"
"$KOS_SIZE" "$OUT/rabuka_dreamcast.elf"

# ── self-bootable DiscJuggler image (1ST_READ.BIN + boot loader) ──────────
# mkdcdisc turns the KOS ELF into a .cdi that boots in Flycast / on hardware
# without a BIOS. The romdisk is embedded in the ELF, so the ELF is the only
# payload. -N skips the default 700+ MB data-track padding (a ~5 MB disc).
if [ -x "${KOS_MKDCDISC:-/opt/toolchains/dc/bin/mkdcdisc}" ]; then
    "$KOS_MKDCDISC" -q -N -e "$OUT/rabuka_dreamcast.elf" \
        -n "RABUKA DREAMCAST" -a "rabuka_reloaded" \
        -o "$OUT/rabuka_dreamcast.cdi"
    ls -l "$OUT/rabuka_dreamcast.cdi"
fi
ls -l "$OUT/rabuka_dreamcast.elf" "$OUT/rabuka_dreamcast.bin"
