# C engine: remaining shit implementations

**Scope:** `engine_c_wip/src/` and `engine_c_wip/include/`, re-measured on
2027-01-02 at HEAD `6a5ce0d4` plus the dirty C working tree (the earlier
audit was at `480c0c5e` + `985a8e45`). Generated decoders/tables are cited as
evidence of the schema that produces them, not as hand-written code. For the
Rust oracle's own remaining critique, see `RUST_ENGINE_SHIT_IMPLEMENTATIONS.md`;
for sequencing and acceptance see `C_PORT_MASTER_PLAN.md` and
`ENGINE_COMPLEXITY_REMAINING.md`.

Every count below is reproducible from `engine_c_wip` (`.c`/`.h` files only):

```bash
grep -ro 'strcmp(' src --include=*.c | wc -l                  # 735
grep -ro 'strcmp(' include --include=*.h | wc -l              # 7
grep -ro 'strstr(' src --include=*.c | wc -l                  # 107
grep -ro 'strncmp(' src --include=*.c | wc -l                 # 32
grep -ro '\[RB_MAX_ZONE\]' src include --include=*.c --include=*.h | wc -l  # 144
grep -ro '\[RB_MAX_HAND\]' src include --include=*.c --include=*.h | wc -l  # 28
grep -ro 'fprintf(stderr' src --include=*.c | wc -l           # 344
find src -name '*.c' -print0 | xargs -0 wc -l | tail -1       # 104,481
make -B -j6 all 2>&1 | grep -c 'warning:'                     # 0
```

## TL;DR — what is still ugly

The big structural rot is gone (see Cleared / NOT-shit sections below). What
remains is seven patterns, and **every one of them is spread across dozens of
files**, not concentrated in a few spots:

1. **Mutable process-wide state** — the ability-log ring the original audit
   named, plus **31 file-scope statics in 12 files** and **12 function-scope
   statics** (shared scratch buffers that are non-reentrant).
2. **`strcmp(` at the leaves** — 733 in `src/` (67 files) + 7 in `include/`.
   `describe.c` and `web_server.c` are legitimate presentation; the other
   ~660 are runtime code, with closed-vocabulary literals re-compared at
   every consumer (`"true"` ×22, `"1"` ×11, `"success_live_zone"` ×10, …).
   `strstr` (108) and `strncmp` (34) carry the same pattern.
3. **Fixed-capacity stack scratch** — 139 `[RB_MAX_ZONE]` sites in 30 files
   (137 stack locals), 27 `[RB_MAX_HAND]` sites and ~245 literal-size
   `[64|128|256|512|1024]` arrays, despite `GameState`'s corpus-measured caps
   having been retired.
4. **Mega-files** — 17 hand-written source files are >2,000 lines (plus two
   generated blobs); 7 are >2,900. The largest hand-written file is 3,467
   lines. `include/rabuka.h` is 4,164 lines / 219 KB.
5. **2 compiler warnings on a clean build** (`make -B -j6 all`).
6. **1.29 MB of duplicated generated blobs** — platform packaging, lowest
   priority.
7. **Function-scope static scratch buffers** — 12 sites returning pointers
   into process-wide buffers.

---

## 1. Mutable state — **medium**

### 1a. Ability-log ring (the item the original audit named)

`src/ability/log.c:46-56`: `static RbAbilityLogItem g_log_buf[RB_LOG_BUF_MAX]`
(+ `g_log_n`, `g_log_enabled`, `g_log_dropped`, `g_log_overflow_reported`).
Shared across all `GameState`s; reset discipline lives outside the game
object. The entry points (`rb_log_push_verdict`, `rb_log_drain_verdicts`, …)
do not receive a `GameState`, so moving it into the game needs a signature
change at every call site: **`rb_log_*` is referenced at 135 sites across 19
files**, including `tests/test_audit_actions.c`, `tests/test_log_drain.c` and
`tests/test_target_selection.c`.

### 1b. Other file-scope mutable statics — 34 in 12 files

| File | Statics | What it is |
|---|---:|---|
| `src/ability/log.c` | 5 | ability-log ring (above) |
| `src/ability/debug.c` | 4 | `g_debug_buf[RB_DEBUG_BUF_MAX]` text ring + dropped counter |
| `src/core/debug.c` | 3 | `s_debug_tags[]`, `s_debug_tag_count`, cached `s_trace_card_id` |
| `src/engine.c` | 4 | `rng_state`, `s_deterministic_deck_order`, `s_exec_depth`, `s_peaks` |
| `src/game/match_runner.c` | 4 | `s_row_selected[]`, `s_options_without_labels`, `s_scratch_opts`/`s_scratch_cap` |
| `src/ability/effects/ability.c` | 2 | `g_ability_cache[]` (process-lifetime cache, probably intentional) |
| `src/turn/phase.c` | 3 | `perf_nhm` growable array + count/cap |
| `src/ability/condition.c` | 1 | `rb_cond_skip_phase_gate_depth` recursion depth |
| `src/ability/choice_renderer.c` | 1 | `g_rend_text_active` |
| `src/ability/vm.c` | 1 | `g_decode_fallback_count` |
| `src/game/console_shell.c` | 1 | `s_shell_decks[2][RB_CONSOLE_DECK_CAP]` |
| `src/test_game.c` | 5 | test-harness seen-list / name pool / failure count |

### 1c. Function-scope mutable statics — 12 sites

| Site | Buffer |
|---|---|
| `src/ability/cost.c:977` | `static int16_t stage_ids[RB_STAGE_SIZE]` (returned pointer) |
| `src/ability/effects/look.c:2076` | `static char value[64]` (returned pointer) |
| `src/ability/effects/state.c:1529` | `static char sbuf[16]` |
| `src/ability/effects/state.c:1577` | `static char first_heart[64]` |
| `src/ability/effects/state.c:1585` | `static char buf[16]` |
| `src/core/game_state_core.c:543` | `static char key_store[RB_GSC_ZONE_SNAPSHOT_KEYS][24]` (returned keys) |
| `src/core/game_state_queries.c:478-479` | `static char norm[16]`, `static char owner[16]` (returned pointers) |
| `src/game/match_runner.c:1066` | `static char prompt_buf[96]` |
| `src/turn/live_success.c:94` | `static char group_buf[64]` |
| `src/test_game.c:123` | `static char buf[4096]` |
| `src/core/alloc.c:66` | `static int enabled = -1` |

Some of these carry a comment justifying the static (e.g. `game_state_core.c`
says the returned keys must outlive the call because Rust returns owned
strings); they are still non-reentrant and shared across every `GameState`.
They need a decision each: keep with the comment tightened, or move into the
caller/`GameState`.

Deliberately NOT debt (already cleared): `src/core/data.c` (`s_copy_alias`,
`s_str_cache`, `s_rec_cache`, `s_bc_cache`) and `src/core/card.c`
(`g_pair_index_heap`, `g_card_ab_first`, `g_ab_flags`) are process-lifetime
caches keyed by the static card database, shaped for CD-i/Amiga ROM execution
(`gen_data_cdi.c` is live).

---

## 2. Stringly control flow still at the leaves — **medium**

733 `strcmp(` calls remain in `src/` (67 files) and 7 in `include/`.
`src/ability/describe.c` (49) and `src/web_server.c` (20) are presentation
boundaries — legitimate. The runtime concentrations:

| File | `strcmp` | File | `strcmp` |
|---|---:|---|---:|
| `src/ability/util.c` | 48 | `src/core/modifiers.c` | 13 |
| `src/core/game_state_abilities.c` | 41 | `src/ability/effects/look.c` | 12 |
| `src/ability/condition.c` | 41 | `src/ability/condition/location.c` | 12 |
| `src/ability/effects/misc.c` | 40 | `src/ability/condition/field_lookup.c` | 12 |
| `src/turn/triggers.c` | 27 | `src/ability/choice/choice_target.c` | 12 |
| `src/ability/vm.c` | 27 | `src/turn/phase.c` | 11 |
| `src/ability/effects/move.c` | 25 | `src/ability/condition/group_appearance.c` | 11 |
| `src/core/card.c` | 20 | `src/ability/resolver.c` | 10 |
| `src/ability/effects/score.c` | 15 | `src/ability/compound.c` | 10 |
| `src/ability/cost_reduction.c` | 15 | `src/ability/condition/movement.c` | 14 |

…plus ~40 more files in a long tail down to 1-9 each.

Repeated closed-vocabulary literals (the tell that a vocabulary is being
re-decoded per leaf):

| Literal | Sites | Literal | Sites |
|---|---:|---|---:|
| `"true"` | 22 | `"has_blade_heart"` | 6 |
| `"1"` | 11 | `"discard"` | 6 |
| `"success_live_zone"` | 10 | `"live"` | 6 |
| `"subtract"` | 10 | `"set"` | 6 |
| `"success_live_card_zone"` | 8 | `"total"` | 5 |
| `"success"` | 8 | `"previous_selected"` | 5 |
| `"blade"` | 8 | `"main_deck"` | 5 |
| `"no_ability"` | 7 | `"live_total"` | 5 |
| `"hand"` | 7 | `"turn_end"` | 4 |

Concrete sites:

- `src/ability/util.c:2192-2198` — zone-class ladder comparing `"live"`,
  `"success"`, `"success_live_zone"`, `"success_live_card_zone"` by hand even
  though `rb_core_zone_from_str` / `rb_per_unit_zone_from_str` exist
  (`include/rb_wire_schema_gen.h:103-128`). The removal path also re-lists
  which bag a zone maps to instead of reusing `zone_cards_bag` /
  `rb_remove_card_from_zone`.
- Boolean truthiness re-parsed as `"true"` / `"yes"` / `"1"` at each leaf:
  `src/core/game_state_abilities.c:303`, `src/ability/condition.c:1796`,
  `src/ability/effects/misc.c:490`.
- Per-ability filter spellings re-compared per leaf:
  `src/ability/condition.c:1749-1751`, `src/ability/util.c:1074-1079`.
- `strstr` (108 total in `src/`): `util.c` 22, `choice_payment.c` 12,
  `triggers.c` 11, `web_server.c` 11, `move.c`/`score.c`/`cost.c` and others.
  `src/turn/triggers.c:2549-2559` still sniffs Japanese trigger text with
  `strstr` (`RB_TSTR_DEBUT`, `RB_TSTR_LIVE_START`, …).
- `strncmp` (34 total in `src/`): `choice_position.c` 5, `zones.c` 5,
  `triggers.c` 5, `describe.c` 4, and one or two each in ~10 files.

The pattern is the same as the chains already converted: a closed vocabulary
spelled as strings should be decoded ONCE through a sorted `{wire, kind}`
table, not re-compared at every consumer.

---

## 3. Fixed-capacity stack scratch — **medium**

139 `[RB_MAX_ZONE]` sites in `src/` and `include/` across 30 files (`.c`/`.h`
only; down from 243 at the previous audit). 137 are stack arrays; the other
two are a function parameter (`src/turn/live.c:270`) and one comment.
Distribution:

| File | Sites | File | Sites |
|---|---:|---|---:|
| `src/ability/per_unit.c` | 19 | `src/ability/util.c` | 7 |
| `src/ability/effects/move.c` | 19 | `src/ability/condition/comparison.c` | 7 |
| `src/ability/effects/state.c` | 14 | `src/ability/effects/score.c` | 6 |
| `src/ability/effects/look.c` | 9 | `src/ability/condition/location.c` | 6 |
| `src/game/match_runner.c` | 7 | `src/ability/effects/move_sources.c` | 5 |
| `src/ability/effects/draw.c` | 5 | `src/turn/live.c` | 4 |
| `src/ability/condition/group_appearance.c` | 4 | 9 more files | 1-3 each |

Also still present:

- 27 `[RB_MAX_HAND]` sites (`cost.c` 4, `draw.c` 3, `choice_select.c` 2,
  `game/match_runner.c`/`game_setup.c`/`misc_formation.c`…).
- ~245 literal-size `[64|128|256|512|1024]` arrays (mostly char buffers for
  descriptions and logging, but they are still fixed caps).

**Design caveat, do not ignore:** `include/rabuka.h:327-339` documents
`RB_MAX_ZONE=128` as deliberately measured ("largest bag 55 … 128 is >2x the
largest measured value … truncates at the guard rather than overflowing"),
and the compact profile (`include/rb_features.h:106`) lowers it to 80 for
64 KB WRAM targets. So this is a bounded-scratch vs silent-truncation
tension, not a pure bug: each site needs a decision — true rules bound (stage
3, live 3, deck 60, energy 12), owned/growable storage on `GameState`, or keep
with the guard documented — rather than a blind `malloc`.

---

## 4. Mega-files and oversized headers — **medium**

Current line counts (`find src -name '*.c' | xargs wc -l`), hand-written files
>2,000 lines; the two generated blobs `core/generated/bytecode_blob.c` (7,200)
and `core/generated/gen_data.c` (2,524) are excluded. Few have shrunk since
the last audit — R3 splits did not keep the files below the 2,000-line mark.

| File | Lines |
|---|---:|
| `src/ability/cost.c` | 3,467 |
| `src/core/game_state_abilities.c` | 3,200 |
| `src/ability/effects/misc.c` | 3,158 |
| `src/core/modifiers.c` | 3,122 |
| `src/ability/effects/move.c` | 3,104 |
| `src/ability/condition.c` | 3,025 |
| `src/ability/effects/state.c` | 2,902 |
| `src/ability/util.c` | 2,881 |
| `src/turn/live.c` | 2,853 |
| `src/turn/phase.c` | 2,653 |
| `src/ability/effects/look.c` | 2,618 |
| `src/turn/triggers.c` | 2,588 |
| `src/ability/ability_queue.c` | 2,567 |
| `src/ability/choice/choice_resume.c` | 2,552 |
| `src/engine.c` | 2,187 |
| `src/ability/describe.c` | 2,138 |
| `src/ability/choice/choice_select.c` | 2,065 |

`include/rabuka.h` is 4,164 lines / 218,760 bytes; R2 moved src-only
prototypes to `rabuka_internal.h`, but the header is still oversized.

---

## 5. Compiler warnings on a clean build — **low**

`make -B -j6 all` (forced clean rebuild, devkitPro MSYS2 shell) emits
**2 warnings**:

- `src/ability/util.c:2528:47` — `-Wformat-truncation=`: `snprintf(names[n_names],
  64, "%s", opts[k])` where `names` is `char [RB_GD_MAX_NAMES][64]` and the
  source `%s` is reported as up to 1023 bytes.
- `src/ability/effects/move.c:1363:10` — `-Wnonnull`: `cards` passed where
  non-NULL is expected (`rb_get_selection_indices_filter(cards, ...)`); on the
  host profile `cards` is a fixed stack buffer while the analyzer follows the
  `RB_PROFILE_TIGHT` heap path.

Both are real diagnostics to clear (fix the buffer bound / the NULL path),
not suppressions.

---

## 6. Redundant generated blobs — **low**

The same ability corpus is compiled into four generated files totalling
**1,289,110 bytes**:

- `src/bytecode_data.c` — 591,625 B
- `src/core/generated/bytecode_blob.c` — 313,164 B
- `src/core/generated/gen_data.c` — 236,221 B
- `src/core/generated/gen_rom_strings.h` — 148,100 B

This is deliberate platform packaging (ROM vs host vs CD-i), not a single
duplicate, but it makes every extraction a ~1.3 MB generated diff. Lowest
priority of the list.

---

## 7. Over-wide types and avoidable 64-bit state — **low/medium**

126 `uint64_t` / `int64_t` / `long long` sites remain in `src/` + `include/`
(outside generated files). Most are not a rules requirement (full audit in
`docs/archive/ULTRA_LOW_RAM_LADDER.md` §7):

- `src/ability/vm.c` — reads every integer wire tag as `int64_t` because the
  Rust schema uses i64; the largest integer in `abilities.json` is 3,006, so
  i16/u16 suffices.
- `src/ability/util.c:2515` — `unsigned long long frontier[1024]`, a bitset over
  64 group names where the game has ~5 known groups.
- `include/rabuka.h:3338` — `RbLcg { uint64_t state; }`.
- `src/core/game_state_loop.c` and `src/core/card.c` — 64-bit FNV-1a state hash
  and pair fingerprint.
- `include/rabuka.h:2893` — `deployed_this_turn[2][(RB_MAX_CARD_IDS+63)/64]`
  (a 4,096-bit set; ids only run to 3,006).
- 1,026 `int32_t` + 1,011 `uint32_t` uses vs 214 `int16_t` + 152 `uint16_t`;
  counts are <= 60 and ids <= 3,006.

Plus ~400 `malloc`/`realloc`/`free` sites in ~70 files (growable vectors copied
from Rust `Vec`s; TIGHT-profile measured peaks fit a fixed arena) and a maximum
condition/effect nesting depth of 4 in the whole corpus. None of this blocks the
host build; it is the RAM/portability work orders (see the RAM ladder §7).

---

## Scope for the cleanup programme (file-disjoint lanes)

Items 1-5 overlap heavily in `util.c`, `move.c`, `condition.c`, `misc.c`,
`state.c` and `cost.c`, so the work must be split by file ownership, not by
doc item. Lanes 1-5 can run in parallel only if each owns its files; lane 6
starts after they land:

| Lane | Files owned | Work |
|---|---|---|
| 1 (dispatched) | `src/ability/util.c`, `src/ability/util_zone.c` | §2 util.c zone ladder → decoder tables, §5 warning 1, §3 util.c's 7 sites |
| 2 (dispatched) | `src/ability/condition.c`, `src/ability/condition/*.c` | §2 condition string tables, §1c `rb_cond_skip_phase_gate_depth`, §3 scratch |
| 3 (dispatched) | `src/ability/effects/move.c`, `move_sources.c`, `move_prompt.c`, `move_execute.c`, `move_stage.c` | §5 warning 2, §2 string tables, §3 stack scratch |
| 4 (dispatched) | `src/ability/effects/misc.c`, `misc_both.c`, `misc_formation.c`, `score.c`, `draw.c` | §2 string tables, §1c scratch statics, §3 stack scratch |
| 5 (dispatched) | `src/ability/effects/state.c`, `look.c`, `per_unit.c` | §2 string tables, §1c scratch statics, §3 stack scratch |
| 6 (dispatched) | `src/ability/cost.c`, `cost_reduction.c`, `compound.c`, `vm.c`, `ability_queue.c` | §2 string tables, §1c statics, §3 stack scratch |
| 7 (wave 2) | `src/core/modifiers.c`, `ability/resolver.c`, `turn/phase.c`, `turn/live.c`, `turn/live_success.c`, `ability/choice/*.c` | §2 string tables, §1c statics, §3 stack scratch |
| 8 (wave 2, serial) | `src/ability/log.c`, `ability/debug.c`, `core/debug.c`, `engine.c`, `game/match_runner.c`, `ability/choice_renderer.c`, `game/console_shell.c`, `test_game.c`, `core/game_state_core.c`, `core/game_state_queries.c`, `core/card.c` | §1 statics → `GameState`; includes the 135-site `rb_log_*` signature change and header edits |
| 9 (wave 3) | mega-files from §4 + `include/rabuka.h` | decomposition after lanes 1-8 |
| J (blocked) | `src/core/game_state_abilities.c`, `src/turn/triggers.c` | 自動 (jidou) event-bus C port — see the overlap section below |

### Overlap with the 自動 (jidou) event-bus redesign

`docs/JIDOU_EVENT_REDESIGN.md` plans a C port (its step 5) of the Rust event
bus that landed gates 1-4a on 2027-01-02: a fixed-size `RbEvent` + `RbEventLog`
ring, a generated `RbSubscriber` table (`gen_jidou_subs.py` →
`subscribers_gen.c/.h`), one generic `fires`/`claim`/drain dispatcher of
~400-600 lines, and deletion of the per-site `RB_MOVE_DEBUG` prints and
Rust-line-number comments. That C port rewrites the dispatch path inside
`src/core/game_state_abilities.c` (still 3,200 lines, with
`rb_trigger_auto_abilities_for_player_with_event` at :2105) and
`src/turn/triggers.c` (232 `RB_MOVE_DEBUG` sites in `src/`), the same two
files lane 4 would clean.

So do not run a generic §2/§3 cleanup over `game_state_abilities.c` or
`triggers.c` ahead of the C jidou port: sequence the jidou C port as its own
lane (owner of those two files) and fold the stringly/stack-scratch cleanup
for them into it. The C generated data (`src/bytecode_data.c`,
`src/ability/abilities_gen.c`, `include/rb_wire_schema_gen.h`, dated Dec 28-31)
also predates gate 4a's regenerated `cards/abilities.json` and
`cards/build/abilities.bin.z` (Jan 2), so the C side needs a regeneration pass
before it can replay the new parser output.

Build constraint for every lane: all C builds go through devkitPro's MSYS2
shell and share one `/tmp/rb_test_cache`; `run_all_parallel.sh` tops out at 4
workers on this host, so gate runs must be serialized between lanes, not run
concurrently.

Per-lane verification:

```bash
C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && make -j6 all && bash tools/run_all_parallel.sh 4"
```

plus `make regen-check --verify` and the full trace parity run
(`py -3 tools/run_rust_trace_parity.py`) before merge.

---

## Cleared (kept as the record of what is already ONE authority)

| Mechanism | Authority | Cleared |
|---|---|---|
| Rules continuation state (`choice_repeats_remaining`, `replacement_index`, …) | `GameState.rules` (`RbRulesState` inline); `rb_rules_state(g)` → `&g->rules`, no global list, no `rb_rules_forget` hook | R-series |
| Explicit-play arguments | `GameState.explicit_play` (`RbExplicitPlay`) | R-series |
| Generated play-action scratch matrix, `extra_format` ring, decode-fallback tripwire | deleted | R-series |
| Effect duration semantics | `rb_duration_is_temporary` / `rb_effect_duration_kind` / `rb_parse_duration` (`src/ability/util.c`) — mirrors `util.rs::is_temporary_duration`. The `s_duration_kind` wire table in `state.c` and the inline `strcmp(d, "permanent")` copies in `misc.c`, `misc_formation.c`, `score.c`, `ability.c` are deleted | 2027-01-01 |
| Card hearts total (`Card::total_hearts`) | `rb_card_total_hearts` (`src/ability/effects/state.c`); the hand-rolled copies in `condition.c` and `util.c` are deleted | 2027-01-01 |
| Place a card in a named destination zone | `rb_place_card_in_zone` (`src/ability/util_zone.c`); the `draw_place_in_zone_g` copy in `draw.c` and `look_place_stage` in `look.c` are deleted | 2027-01-01 |
| Dynamic-count reference spellings, state/condition/zone/cost-op ladders | sorted `{wire, kind}` tables in `dynamic_count.c`, `state_compound.c`, `state.c`, `cost.c`, `draw.c` | R-series |
| `RbFullChoice` cluster and its satellites (`rb_desc_apply_bilingual`, `rb_full_choice_set_*`) | deleted | R-series |
| `RbCardFilter`/`LocalCardFilter` `exclude_cards[RB_MAX_ZONE]` scratch | deleted (R7) | R-series |
| Fixed-capacity history arrays on `GameState` (`RB_MAX_RECENTLY_MOVED`, reveal/provenance ledgers) | owned `RbI16Vec` / `RbRevealVec` (R10) | R-series |
| Ungated tracing `fprintf(stderr)` | R5 audit: all 344 sites are gated or fatal/startup/overflow/test-harness diagnostics — no action | R-series |
| `RB_MAX_ZONE` on `GameState` itself | retired; remaining sites are stack scratch (see §3) | R10 |

## What is NOT shit code (do not re-propose)

- `RbZone` (8-value movement-side projection in `rabuka.h`) is a deliberate
  narrowing of `RbCoreZone` with load-bearing conversion edges pinned by
  `test_audit_zones.c` and `test_position_and_source.c`.
- CD-i / Amiga caches in `src/core/data.c` and `src/core/card.c`, and live
  `gen_data_cdi.c`, are platform-required; do not delete.
- The `RbEffectArena` ownership classes and delta `SYNC` import are the
  load-bearing lifetime/parity mechanisms; do not restore `detached_trees`,
  `SYNC` queue-import-for-PASS hacks, pointer-keyed side tables, per-card
  branches, compact-profile caps, or restored deleted code.
- `RB_MAX_ZONE`'s measured-cap comment and compact-profile value are load-bearing
  for 64 KB WRAM targets; a fix must not silently raise it.
- Rust-side critique and its remaining open items (§1.1 flat schema → typed
  AST, §4.1 coroutine collapse, §5.3 full constant-derive unification,
  §6.4 parser-shaped `GainResource`) live in
  `RUST_ENGINE_SHIT_IMPLEMENTATIONS.md`.
