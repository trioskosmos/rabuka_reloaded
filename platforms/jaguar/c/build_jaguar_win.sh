#!/bin/bash
# Build the engine_c -> Atari Jaguar cartridge (native m68k C, WINDOWS host).
#
# Windows adaptation of build_c.sh (which targets WSL + m68k-linux-gnu-gcc):
#   - toolchain: engine_c_wip/toolchains/m68k-elf-pkg (criminally simple
#     i686-w64-mingw32 m68k-elf-gcc 14.2.0 from iratahack/m68k-elf-gcc);
#     -ffreestanding -nostdinc against the local libc/ headers makes the
#     *-elf target a drop-in for *-linux-gnu here (all output is our own
#     crt0/sys -- nothing links against a hosted libc).
#   - paths derived from this script's location; converted with cygpath -w
#     because the compiler is a native Windows exe.
#
#   m68k-elf-gcc -> elf -> raw -> Univ.bin header + raw + $FF pad -> .j64
#   Run with:  bash build_jaguar_win.sh        (Git Bash, from this dir)
set -e
cd "$(dirname "$0")"

ROOT="$(pwd)/../../.."
ROOT_W="$(cygpath -w "$ROOT")"
E="$ROOT/engine_c_wip"
E_W="$(cygpath -w "$E")"
TCBIN="$E_W\\toolchains\\m68k-elf-pkg\\m68k-elf\\bin"
GCC="$TCBIN\\m68k-elf-gcc.exe"
OBJCOPY="$TCBIN\\m68k-elf-objcopy.exe"
SIZE="$TCBIN\\m68k-elf-size.exe"
WASM_DIR=../wasm
OUTDIR=output
EMU=/c/Emulators/BigPEmu

mkdir -p obj "$OUTDIR"

echo "== pack ROM data (NUL-terminated blobs + ROM pointer tables) =="
ENGINE_C_ROOT="$E_W" python3 pack.py

echo "== copy proven Jaguar shell assets =="
cp -f "$WASM_DIR/gpu_blob.bin" "$WASM_DIR/font.S" "$WASM_DIR/light8x8.fnt" . 2>/dev/null || true

# Full engine library: mirrors engine_c_wip/Makefile OBJ_LIB minus the
# host-only files (web_server.c, main.c, test_game.c, choice_renderer.c --
# the last has no PlatformUi consumer on any console target).
ENG_SRC="ability/enums.c ability/types.c ability/vm.c ability/condition.c ability/condition/location.c ability/condition/comparison.c ability/condition/movement.c ability/condition/movement_evidence.c ability/condition/group_appearance.c ability/condition/state_compound.c \
 ability/choice.c ability/choice/choice_emit.c ability/choice/choice_misc.c ability/choice/choice_reveal.c ability/choice/choice_payment.c ability/choice/choice_select.c ability/choice/choice_discard.c ability/choice/choice_target.c ability/choice/choice_position.c ability/choice/choice_resume.c ability/ability_queue.c ability/dynamic_count.c \
 ability/util.c ability/per_unit.c \
 ability/util.c ability/util_zone.c ability/cost.c ability/compound.c ability/resolver.c \
 ability/effects/executor.c ability/effects/ability_effects.c \
 ability/effects/custom.c ability/effects/move.c ability/effects/move_stage.c ability/effects/move_missing.c \
 ability/effects/rules.c ability/effects/look.c ability/effects/state.c \
 ability/effects/ability.c ability/effects/misc.c ability/effects/misc_formation.c ability/effects/draw.c \
 ability/effects/score.c ability/log.c ability/debug.c \
 ability/abilities_gen.c ability/describe.c \
 game/deck_parser.c game/deck_builder.c game/game_setup.c \
 core/card.c core/data.c core/alloc.c core/game_state_core.c \
 core/modifiers.c core/stats_pipeline.c core/game_state_abilities.c core/game_state_ability_process.c core/game_state_gained.c core/game_state_loop.c \
 core/tracking.c core/zones.c bytecode_data.c \
 core/generated/bytecode_blob.c core/generated/gen_data.c core/gen_data_rom.c \
 turn/phase.c turn/live.c turn/triggers.c engine.c turn/live_success.c  core/game_state_queries.c  ability/effects/move_sources.c  ability/condition/field_lookup.c  ability/effects/misc_both.c  ability/effects/move_execute.c  ability/cost_reduction.c  ability/vm_condition_decode.c  ability/effects/move_prompt.c  ability/condition/routes.c "

CFLAGS="-m68000 -O2 -std=c11 -ffreestanding -nostdinc -fno-builtin -Wall \
  -Ilibc -I$E_W/include -I$E_W/src -I$E_W/src/core/generated -DRB_ROM_STRINGS \
  -DRB_PROBE_DROPPED_CAP=256 -DRB_PROBE_KEYS_CAP=128 $EXTRA_CFLAGS"

OBJS=""
for s in $ENG_SRC; do
  o="obj/$(basename "$s" .c).o"
  echo "  CC $s"
  "$GCC" $CFLAGS -c "$E_W/src/$s" -o "$(cygpath -w "$o")" || { echo "COMPILE FAILED: $s" >&2; exit 1; }
  OBJS="$OBJS $o"
done

for s in boot_native.S romdata.s sys.c console.c jag_native_main.c font.S; do
  base=$(basename "$s")
  o="obj/${base%.*}.o"
  echo "  CC $s"
  "$GCC" $CFLAGS -c "$(cygpath -w "$s")" -o "$(cygpath -w "$o")" || { echo "COMPILE FAILED: $s" >&2; exit 1; }
  OBJS="$OBJS $o"
done

echo "== linking =="
"$GCC" -m68000 -nostdlib -nostartfiles -no-pie -Wl,-T,"$(cygpath -w link_jag_native.ld)" \
  -o "$(cygpath -w "$OUTDIR/rabuka_jag_native.elf")" $OBJS -lgcc \
  || { echo "LINK FAILED (undefined references above are the whole story)" >&2; exit 1; }
"$OBJCOPY" -O binary "$(cygpath -w "$OUTDIR/rabuka_jag_native.elf")" "$(cygpath -w "$OUTDIR/rabuka_jag_native.raw")"
"$SIZE" "$(cygpath -w "$OUTDIR/rabuka_jag_native.elf")" || true

echo "== cart (.j64: Univ header + code + \$FF pad to 4 MB) =="
python3 - "$OUTDIR" <<'PYEOF'
import sys
out = sys.argv[1]
raw = open(out + "/rabuka_jag_native.raw", "rb").read()
img = open("Univ.bin", "rb").read() + raw
if len(img) > 4 * 1024 * 1024:
    sys.exit("image too big for a 4 MB cart: %d bytes" % len(img))
img += b"\xff" * (4 * 1024 * 1024 - len(img))
open(out + "/rabuka_jag_native.j64", "wb").write(img)
print("j64: %d bytes (raw %d)" % (len(img), len(raw)))
PYEOF

cp -f "$OUTDIR/rabuka_jag_native.j64" "$EMU/" 2>/dev/null || true
cp -f "$OUTDIR/rabuka_jag_native.j64" "$OUTDIR/rabuka_jag_native.elf" ../output/ 2>/dev/null || true
echo "DONE: $OUTDIR/rabuka_jag_native.j64"
