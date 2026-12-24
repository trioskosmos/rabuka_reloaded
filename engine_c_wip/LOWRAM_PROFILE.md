# Low-RAM profile: what limits the C port and the changes needed

> **ROLE (updated 2026-12-24):** historical low-RAM census and knob reference.
> Forward feature-gating design (`include/rb_features.h`, named profiles) and the
> ordered plan are in **`../docs/C_PORT_MASTER_PLAN.md` Part 1 and Part 7**.
> Stale claims in this file, corrected: `RB_TINY_STATE` is **already implemented**
> (`include/rabuka.h:2180`); PS1 and CD-i platform dirs were **deleted 2026-12-16**;
> `m68k-elf-gcc` 13.2.0 **is installed** at `toolchains/m68k-gcc/m68k-elf/bin/` and
> Saturn's Jo Engine provides 32-bit `sh-elf-gcc`.

Status: plan / census. Nothing here changes the host build. The host profile stays
byte-for-byte what the parity corpus is certified against.

> **Status at `2f0c49ad` (2026-12-23, latest).** Items A, B, C and D are DONE,
> along with the field shrinkers F3-F8 (`docs/RAM_AUDIT_2026-12-23.md`), the
> snapshot heap vector, prohibition dedupe and the trace-text compile-out.
> Current host sizes: `sizeof(GameState)` = **48 696 B** (pin
> `tests/test_harness_self.c`), `RbMods` 8 928, `RbAbilityQueue` 8 592,
> `RbQueueEntry` 472, `RbChoice` 2 096, `RbPlayer` 2 900 (x2), `RbBag` 260,
> `Ability` 64, `RbLiveSnapshot` 130, `RbTempEffect` 100.
> Measured FULL, do not shrink by constant: queue depth 12/12,
> `trigger_appeared_cards` 16/16; bags reach 55-60 against `RB_MAX_ZONE` 128.
>
> **The binding RAM is no longer `GameState`.** The host engine image's own
> `.bss` is now **378 624 B** (measured 2026-12-24; was 487 600 at the audit) --
> seven times `GameState` -- and the decode-audit probe tables are 245 760 B of
> it on the host, compiling to 0 in the `tight` profile. Shrunk this session
> (**-108 976 B** total, gate re-run 232/232 green after each step):
> the decode-fallback counters became a bitset (16 384 -> 512 B),
> `g_card_alias_plus_one` / `s_score_current` became int16 (16 384 -> 8 192 B
> each), `g_pair_index` moved to ROM as a generated const table (39 360 -> 0 B,
> with an on-demand heap rebuild for a non-canonical string table), `g_ident`
> is heap-on-demand (its 4 096-entry pointer table no longer exists until an
> identity override fires), and the ability cache's redundant `valid[]` array
> is gone (validity is the non-NULL slot, 4 576 -> 0 B). The `tight` profile
> additionally drops the probe tables and sizes the rules pool to one game.
> The next RAM work is therefore:
> measure heap peak + a 32-bit image, then profile-gate the static tables, and
> only then GameState layout. The order and the reasons are in
> `docs/ENGINE_STRATEGY.md` §8.3; this file keeps the knobs and the history.
>
> Profile knobs available today (host defaults unchanged, so the parity corpus
> is unaffected): `-DRB_COMPACT_STATE` (rule log 60 x 128 instead of 500 x 256),
> `-DRB_FREED_EFFECT_RING=N` (0 compiles the UAF ledger out),
> `-DRB_MODS_TRACE_CAP=N` (host 32, measured peak 14),
> `-DRB_MODS_TRACE_TEXT=N` (0 drops the label text: entry 136 -> 8 B),
> `-DRB_SNAPSHOT_CAP_MAX=N`, and
> `-DRB_PROBE_DROPPED_CAP` / `-DRB_PROBE_KEYS_CAP` -- the decode-audit probe
> tables. A capacity of 0 is now a supported value (the arrays and their
> writers compile out) and the `tight` profile uses it: measured 2026-12-24,
> `vm.o` `.bss` **270 432 -> 16 448 B** (-253 984 B). `profile_smoke.sh`
> covers it (`harness_self`, `parity_char2`, `parity_small_clusters` all
> PASSED in the tight profile). `-DRB_RULES_STATE_POOL=N` sizes the per-
> GameState rules side-table pool (host default 4, for test files holding
> several games at once; a console match owns one): the tight profile uses 1,
> measured on `rules.o` `.bss` **27 808 -> 7 040 B** (-20 768 B), smoke green.
> `tools/profile_smoke.sh` builds a temp-tree profile and runs
> `harness_self` + `parity_char2` + `parity_small_clusters`.
> The numbers in §2 below are the original 2026-12-22 baseline, kept for the
> before/after record.

The C port today is a single memory profile: full state, full rule log, full
ledger. The Rust engine is not - it has feature-gated "compact" profiles for
exactly these targets. This document records the measured gap and the concrete
work to close it, so a future low-RAM effort starts from numbers, not guesses.

## 1. Target RAM budgets (from the repo, not from memory)

| target   | RAM budget | source in this repo |
|----------|-----------:|---------------------|
| Genesis  |     64 KB | `platforms/genesis/genesis.ld` (`ram : LENGTH = 0x010000`) |
| CD-i     |      1 MB | `engine/Cargo.toml` (cdi feature comment: "1MB RAM") |
| PS1      |      2 MB | `engine/Cargo.toml` (ps1: "2MB RAM") |
| Jaguar   |      2 MB | `engine/Cargo.toml` (jaguar: "2MB main RAM") |
| Dreamcast|     16 MB | KOS toolchain image / `platforms/dreamcast` build |

## 2. Measured C footprint (2026-12-22)

`sizeof(GameState)` = **1,109,896 B** (pin: `tests/test_harness_self.c:169`).

Genesis link, summed over the object files with the m68k toolchain's `size`:

```
text  =   978,500
data  = 1,587,048
bss   = 2,101,986
RAM needed (data + bss) = 3,689,034 B   vs   65,536 B available  (56x over)
```

Largest `.bss` consumers (same measurement):

| object | .bss | what it is |
|--------|-----:|------------|
| `src_core_alloc.c.o` | 1,572,876 | freed-effect ledger ring: `RbFreedEffectRec[65536]` x 24 B (`src/core/alloc.c:21-30`) |
| `src_ability_vm.c.o` | 270,360 | VM decode buffers |
| `genesis_lib.o` | 49,181 | platform libc/font |
| `src_ability_effects_rules.c.o` | 38,404 | |
| `src_ability_util.c.o` | 32,768 | |
| `src_core_modifiers.c.o` | 32,768 | |
| `src_core_card.c.o` | 29,596 | |

Inside `GameState`, the big fixed arrays:

- `rule_log[500][256]` = **128,000 B**, plus `rule_log_len[500]`.
- `RbChoice` embedded **17 times** (`queue.pending` + 16 queue entries). Each copy
  carries three 512-byte description buffers, `filtered_indices[512]`,
  `characters[16][32]`, etc.
- Per-player bags: 7+ zones of `RB_MAX_ZONE` (512) `int`s each, twice.
- `cards_activated_this_turn[RB_MAX_CARD_IDS]` (4096 ints = 16 KB) and similar sets.

Note where the weight is: on Genesis, GameState is only ~30% of the RAM need. The
debug ledger ring alone is 43% of it.

ROM is not the problem: `cards.bin` (728,998 B) and `abilities_strings.bin`
(857,966 B) already live in cart ROM on Genesis (`.romdata`, `RB_ROM_STRINGS`).

## 3. What Rust does (the knobs the C port lacks)

`engine/src/core/runtime_flags.rs`:
- `action_display_enabled()` / `logging_enabled()` are **compile-time false**
  under `headless` (`:58-86`); `set_logging_enabled` is the runtime switch.
- `set_training_mode(true)` turns both off.

`engine/src/core/game_state/mod.rs:42-63`:
- `LOG_BOUND_RULE` = 500 desktop, **60** under `compact_state`, **0** on GBA.
- `LOG_BOUND_STRUCTURED` follows the same table.

`engine/Cargo.toml` features:
- `headless` (`:160-164`): compiles out UI-only bookkeeping.
- `compact_state` / `compact_cards` / `compact_card_data` /
  `external_card_data` / `compact_all` (`:142-218`).
- Per-target sets, e.g. `genesis = ["no_std","bytecode_abilities","compact_all"]`,
  `cdi` and `gba` the same shape, `dc = [... "compact_card_data"]`.

The C port has exactly **one** profile macro today: `RB_ROM_STRINGS`
(`rabuka.h:404`, `src/core/data.c:19/85/134/152`). No log bound, no compact
state, no headless switch.

## 4. Changes needed, in ROI order

### A. Rule log bound as a profile constant (saves ~128 KB) -- DONE (heap-on-demand)
Rust: `LOG_BOUND_RULE` (mod.rs:42-63). C: `RB_GSC_RULE_LOG_MAX`/`_LINE_MAX`
(`rabuka.h:1734-1736`), always 500 x 256.
Implemented as a heap-on-demand `char (*rule_log)[256]` allocated on first push
(`gsc_rule_log_push`, `src/core/game_state_core.c`), with the same inline
lengths: `sizeof(GameState)` dropped 127 992 B host / 1 004 B 32-bit. The
compile-time `RB_COMPACT_STATE` variant (60 x 128) is DONE (audit addendum 2);
`RB_TINY_STATE` (0 x 1) is still TODO.
- Host/CI: unchanged (500 x 256).
- `RB_COMPACT_STATE`: 60 x 128 (Rust keeps 60).
- Tiny targets (`RB_TINY_STATE`): 0 x 1; `gsc_rule_log_push` compiles to nothing.
  **[DONE]** `RB_TINY_STATE` is already implemented in `include/rabuka.h:2180`
  (with `rule_log` heap-on-demand, inline RAM was already 0). Note still true:
  debug blocks behind runtime `rb_ability_debug_enabled()` still compile their
  strings in unless feature-gated per `C_PORT_MASTER_PLAN.md` Part 1.
- A console that shows a log panel must then generate its own lines; the
  Dreamcast profile keeps the full log.

### B. Gate the freed-effect ledger ring (saves ~1.5 MB) -- DONE (heap-on-demand)
`RB_FREED_EFFECT_RING` (65536 entries, `src/core/alloc.c:29-30`) exists for
use-after-free diagnosis (`RB_TRACE_UAF`). It is debug tooling, but it is always
present. Make the capacity a macro:
- host debug: 65536 (today),
- host release / locked-down CI: keep (cheap on a PC),
- console targets: 0 or 256; `rb_ledger_*` becomes no-ops.
The ring is not needed to run the engine; it is needed to prove a UAF.
Implemented: `RbFreedEffectRec *s_freed_ring` is now a pointer allocated on
first use (only when `RB_TRACE_UAF` is set); 0 B in `.bss` otherwise. The
compile-time `RB_FREED_EFFECT_RING = 0/256` profile knob is DONE (addendum 2).

### C. Choice storage: stop paying for 17 full copies (tens of KB) -- DONE
`RB_QUEUE_DEPTH` is 12 (was 16; lowered on a measured corpus high-water of 8
live entries, 4 in the match runner). The per-entry `RbChoice pending_choice`
copy was dead (0W/0R) and removed: `RbQueueEntry` 4 448 -> 816 B,
`RbAbilityQueue` 60 064 -> 16 480 B, `GameState` -43 584 B. Only the single
active `RbAbilityQueue.pending` remains; splitting its display buffers would
save at most ~1.5 KB and is not worth a second struct. See audit addendum 3.

### D. 16-bit card ids and zone entries (roughly halves the bags)
Rust's card id is `i16` in the hot structures. The C uses `int` everywhere
(`RbBag.cards`, stage slots, selections, `cards_activated_this_turn`). Converting
the hot arrays to `int16_t`/`uint16_t` halves the per-player bags and the
card-id sets. This touches a lot of code, so it wants the parity corpus as its
gate.

### E. Compact-state field census
Rust's `compact_state` is mostly about log bounds plus capping modifier traces
(`core/game_modifiers.rs:970-976`, `:1077-1083`), but a field census of
`GameState` against its readers should find more display/debug-only members
(`PORT_STATUS.md` has the tombstone convention for these).

### F. Keep the ROM/external data path
Already done for Genesis (`RB_ROM_STRINGS`); CD-i has `gen_data_cdi.c`. No work
needed here, just preserve it.

## 5. Feasibility, honestly

> **Update at `2f0c49ad`.** `GameState` is 48 696 B, but the engine image's
> static `.bss` is 487 600 B host (audit addendum 5), and the heap peak has
> never been measured. With the probe tables compiled out (-245 KB) and the
> cheap table fixes (`g_pair_index` to ROM, per-id tables to int16/bitset),
> the 1-2 MB class below looks reachable -- an inference until a 32-bit image
> + heap peak is measured (`docs/ENGINE_STRATEGY.md` §8.3 item 4). Genesis
> is now the **named C stretch target** (decided 2026-12-23): `GameState`
> alone is 76% of 64 KB, so it needs the representation change in
> `docs/ENGINE_STRATEGY.md` §8.5 (match-local `uint8_t` instance ids, no
> strings in RAM, abilities read in place from ROM), not a diet. The
> original 2026-12-22 assessment follows.

- Dreamcast (16 MB): fine today. No profile work needed.
- PS1 / Jaguar / CD-i (1-2 MB): plausible after A + B + C + D. Current Genesis
  numbers suggest ~3.69 MB - 1.57 MB (ledger) - 0.13 MB (log) - choice/id savings
  lands near 1.6-1.8 MB; another diet pass on vm/modifiers/bags is needed to
  reach 1 MB.
- Genesis (64 KB): not reachable by dieting this design. Even `GameState` alone
  is 17x the RAM; a Genesis build needs a fundamentally different state
  representation (banked/streamed state, a small match subset), which is a
  rewrite-scale project, not a profile.

## 6. Guardrails

- The host profile is frozen: every change is `#if`-gated and the host build
  keeps its current constants, so the certified parity corpus is unaffected.
- Each profile gets its own `sizeof(GameState)` pin plus a smoke test, like the
  host pin in `tests/test_harness_self.c`.
- Compile-time asserts on the bounds, so a profile cannot silently overflow a
  ring or a bag.
- Measure with the same commands used above (m68k `size` over the Genesis
  objects; the host pin for GameState).

## 7. Relation to the memory-safety work

These profiles and the safety changes do not conflict:
- The ledger ring (B) is debug tooling: gating it is exactly what a low-RAM
  target needs, while the host keeps it for UAF diagnosis.
- Refcounting (if added) must be debug-only (`RB_DEBUG_RC`) so it is free here.
- An arena for activation trees is a bounded pool that a profile sizes; it can
  replace the keepalive hack and reduce allocator overhead.
- Handles instead of pointers are neutral-to-smaller on 32-bit targets.
