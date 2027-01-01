# Rabuka Reloaded - Sega Saturn, C engine (engine_c_wip) + Jo Engine.
#
# The C engine sources are synced into this project by
# platforms/saturn_c/build_saturn.ps1 (src/, include/), with the card and
# ability-string blobs in cd/ (read from the CD at boot).

JO_DEBUG = 0
JO_COMPILE_WITH_PRINTF_MODULE = 1
JO_COMPILE_WITH_FS_MODULE = 1
# The pool is a static arena in the program image; jo_malloc() also gets the
# free work RAM at runtime, so a small pool costs nothing and saves ~1 MB.
JO_GLOBAL_MEMORY_SIZE_FOR_MALLOC = 65536
JO_LOW_WORK_RAM_FOR_MALLOC = 1
# 4 MB DRAM cartridge: jo_malloc() uses it for the card/ability data
JO_COMPILE_WITH_RAM_CARD_MODULE = 1
# text-only UI: almost no VDP1 commands or sprites
JO_VDP1_MAX_COMMANDS = 64
JO_MAX_SPRITE = 32

JO_GAME_TITLE = RABUKA SATURN
JO_GAME_VERSION = V0.100
JO_GAME_MAKER_ID = RABUKA

# Low-RAM profile (engine_c_wip/LOWRAM_PROFILE.md): compact rule log, no
# decode-audit probe tables, one rules pool, no modifier trace text, no UAF
# ledger ring. These are the console-profile knobs, not behavior changes.
RB_PROFILE = -DRB_COMPACT_STATE -DRB_PROBE_DROPPED_CAP=0 \
	-DRB_PROBE_KEYS_CAP=0 -DRB_RULES_STATE_POOL=1 -DRB_MODS_TRACE_TEXT=0 \
	-DRB_FREED_EFFECT_RING=0 -DRB_SMALL_STACK -DSATURN_JA_NAMES -DSATURN_TRACE

CCFLAGS = -Iinclude -Isrc -Isrc/core/generated -std=gnu11 $(RB_PROFILE) -Wno-unused-parameter -Wno-unused-variable -Wno-unused-but-set-variable -Wno-sign-compare -Wno-missing-field-initializers
# appended after the engine's -O2: the game sources are size-bound, not speed
_CCFLAGS = -Os

# make SATURN_AUTOPLAY=1: AI drives both seats, progress traced to backup RAM
# (unattended verification in the emulator)
ifeq (1,${SATURN_AUTOPLAY})
	CCFLAGS += -DSATURN_AUTOPLAY -DSATURN_TRACE
endif

SRCS = saturn_main.c \
	saturn_font.c \
	src/ability/enums.c \
	src/ability/types.c \
	src/ability/vm.c \
	src/ability/condition.c \
	src/ability/choice.c \
	src/ability/choice/choice_emit.c \
	src/ability/choice/choice_misc.c \
	src/ability/choice/choice_reveal.c \
	src/ability/choice/choice_payment.c \
	src/ability/choice/choice_select.c \
	src/ability/choice/choice_discard.c \
	src/ability/choice/choice_target.c \
	src/ability/choice/choice_position.c \
	src/ability/choice/choice_resume.c \
	src/ability/ability_queue.c \
	src/ability/dynamic_count.c \
	src/ability/util.c \
	src/ability/util_zone.c \
	src/ability/per_unit.c \
	src/ability/cost.c \
	src/ability/compound.c \
	src/ability/resolver.c \
	src/ability/effects/executor.c \
	src/ability/effects/ability_effects.c \
	src/ability/effects/custom.c \
	src/ability/effects/move.c \
	src/ability/effects/move_stage.c \
	src/ability/effects/rules.c \
	src/ability/effects/look.c \
	src/ability/effects/state.c \
	src/ability/effects/ability.c \
	src/ability/effects/misc.c \
	src/ability/effects/misc_formation.c \
	src/ability/effects/draw.c \
	src/ability/effects/score.c \
	src/ability/log.c \
	src/ability/debug.c \
	src/ability/abilities_gen.c \
	src/ability/describe.c \
	src/game/deck_parser.c \
	src/game/deck_builder.c \
	src/game/game_setup.c \
	src/game/match_runner.c \
	src/game/console_shell.c \
	src/core/card.c \
	src/core/data.c \
	src/core/alloc.c \
	src/core/game_state_core.c \
	src/core/modifiers.c \
	src/core/stats_pipeline.c \
	src/core/game_state_abilities.c \
	src/core/game_state_ability_process.c \
	src/core/game_state_gained.c \
	src/core/game_state_loop.c \
	src/core/tracking.c \
	src/core/zones.c \
	src/bytecode_data.c \
	src/core/generated/bytecode_blob.c \
	src/core/generated/gen_data.c \
	src/core/gen_data_rom.c \
	src/turn/phase.c \
	src/turn/live.c \
	src/turn/triggers.c \
	src/engine.c src/turn/live_success.c src/core/game_state_queries.c src/ability/effects/move_sources.c src/ability/condition/field_lookup.c src/ability/effects/misc_both.c src/ability/effects/move_execute.c src/ability/cost_reduction.c src/ability/vm_condition_decode.c src/ability/effects/move_prompt.c src/ability/condition/routes.c

JO_ENGINE_SRC_DIR = ../../jo_engine
COMPILER_DIR = ../../Compiler
include $(COMPILER_DIR)/COMMON/jo_engine_makefile
