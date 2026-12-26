# Trace-v2: direct-recompute verification & C-suite pruning

Status (2026-12-25): **implemented and committed** (`d3cb4ff0` for the
`R recalc` op; prune of 173 redundant C suites committed next). Owner decision:
**Rust is the oracle; make Trace-v2 the behavioral gate; keep only C-specific
tests in the C sweep.**

Result (v26b, 5,999 traces): `4,243 PASS / 753 DIVERGED / 409 PARTIAL /
594 SETUP_ONLY`, `ops_skipped = 0`, `actions_ok = 28,630`. The `R recalc` op
converted 722 previously-unverified traces into genuine C engine checks:
`687 SETUP_ONLY -> PASS`, `33 SETUP_ONLY -> DIVERGED`, and `19 PASS -> DIVERGED`
(newly-exposed constant-recompute bugs). The 173 redundant C suites were pruned,
leaving 62 C-only suites.

## 1. Why the C sweep is being pruned

Census of `engine_c_wip/tests/test_*.c` (234 suites in the GATE tier):

| Family | Suites | Redundant with Rust? |
|---|---:|---|
| `test_parity_*` + `test_ability_coverage_*` | 173 | **Yes** — hand-ported copies of Rust test assertions; 159 cite a "Rust oracle/twin", 140 cite `engine/tests/`. These rot whenever Rust fixes a bug. |
| C-only invariants / harness / platform | ~60 | **No** — Rust has no equivalent: `match_soak`, `multi_match_soak`, `coverage_gate`, `audit_*`, `decode_*`, `vm_decode`, `web_server_mods_init`, `console_shell`, `harness_self`, `live_allocator`, `log_drain`, `artifacts_consistent`, `deck_parser`, `performance_phase_rules`, etc. |

Concrete evidence of rot (2026-12-25): `parity_wave1b` C4/C7 assert
`rb_mods_get_cost(kotori) == -2` for `PL!-pb2-012-P＋` when two Printemps members
are staged. Rust fixed this on 2026-10-30 (`is_play_time_cost` / `docs/FINDINGS.md`
**PLT**): the −2 is a play-time payment, NOT a passive aura, so
`get_cost_modifier` must stay 0 on every board. The C engine already matches Rust
(`modifiers.c:2200` skips `プレイする際`). The C test is stale and actively
misleading — a false red that costs cycles to chase.

Trace-v2 is immune to this class of rot by construction: it replays Rust's own
current tests, so its oracle can never drift from the engine.

## 2. Trace-v2's blind spot: `SETUP_ONLY`

v23 baseline across 5,999 Rust traces:
`3,569 PASS / 706 DIVERGED / 408 PARTIAL / 1,316 SETUP_ONLY`, `ops_skipped = 0`.

Of the 1,316 `SETUP_ONLY` traces, ~800 call `game.state.recalculate_constants()`
**directly** on `GameState` (863 call sites in 202 test files), poking state and
asserting derived modifiers (`get_blade_modifier`, `get_heart_modifier`,
`get_cost_modifier`, `get_score_modifier`). Because no `TestGame` helper emits an
`A` op, `TestGame::new` emits only `SYNC` + `S <initial state>` and the C runner
imports Rust's state without ever running C's own recompute. Result:
`actions_ok = 0` → `SETUP_ONLY`, zero verified C engine transitions.

These are *not* throwaway tests — they test constant-ability computation, which
is exactly the C behavior we need to verify. The fix is to emit a verifiable
recompute op from the direct `recalculate_constants()` call.

## 3. Mechanism: the `R recalc` op

### Rust side (oracle, env-gated)

- `engine/src/core/runtime_flags.rs`: new thread-local
  `TRACE_RECOMPUTE_HOOK: RefCell<Option<fn(&GameState, &'static str)>>` and
  `trace_recompute(state, phase)`; no-op outside trace mode (one `Cell` read).
- `engine/src/core/game_state/modifiers.rs::recalculate_constants()`: fire
  `trace_recompute(self, "recalc_enter")` at entry and `"recalc_exit"` at exit
  (single exit path, confirmed).
- `engine/tests/helpers/trace.rs`:
  - `canonical_lines(game)` factored into `canonical_lines_of(db, state)` so the
    hook can build the canonical block from `&GameState` alone.
  - `Trace::new()` returns `Rc<Trace>`, stores it in thread-local `ACTIVE_TRACE`,
    and installs `recompute_hook` when `RABUKA_TRACE_DIR` is set.
  - `TestGame::drop` calls `clear_recompute_hook()` before `flush()`.
  - `recompute_hook(state, phase)`:
    - suppressed when a traced `A` action is in flight (`since_action`) — those
      recomputes belong to action resolution and are already covered by the
      action's post `S` block; nested calls collapsed by `recalc_depth`.
    - on `recalc_enter`: emit `SYNC` + `S <pre>` (if dirty), then `R recalc`,
      set `since_action = true`.
    - on `recalc_exit`: emit `S <post>`, update `last_fp`, set `since_action = false`.

### C side (`engine_c_wip/tools/trace_replay.c`)

- `R recalc` op: run C's own `rb_recalc_constants(&tg.state)` on its live state;
  increment `ops`, set `expect_block = 1`. The following `S` block is compared
  (NOT imported) against C's live dump → `actions_ok` / `actions_fail`.
- `seed_constant_ledgers_from_committed(GameState *g)`: `load_block()` imports
  absolute canonical `M` totals into committed mods while leaving `constant_*`
  withdraw ledgers empty; `rb_recalc_constants()` is withdraw-then-reapply over
  `constant_*`. Seed those ledgers from the committed M values before the pass so
  the old constants are withdrawn exactly once and the fresh scan applied —
  making the pass idempotent on a `SYNC`-imported state.

### Effect

~800 `SETUP_ONLY` traces become `PASS` (or `DIVERGED`, exposing real C constant
recompute bugs) with genuine verified engine transitions. No Rust test file is
edited; the hook is a single env-gated pair of calls.

## 4. Follow-on work

1. ~~Verify Rust gate (`cargo test --tests`, 6,529 passed) and full Trace-v2 pass~~
   — done: Rust `6,532 passed, 0 failed`; Trace-v2 `v26b` above (protocol bugs
   in `v24`/`v24b` and an FA-inversion regression in `v25` were fixed en route).
2. Burn down the 753 `DIVERGED` (real C rules bugs) via Trace-v2, starting with
   the 52 newly-exposed `R recalc` constant-recompute bugs, then the `Z deck`,
   `PD`, `E`, and `M blade` clusters.
3. Consider `R ppaa` for direct `process_pending_auto_abilities()` calls (411
   sites) — more complex because it can resolve abilities / open prompts; only
   if the `R recalc` win justifies it.
4. ~~Prune the 173 redundant `test_parity_*` / `test_ability_coverage_*` C suites~~
   — done: 62 C-only suites remain; `profile_smoke.sh`, `TESTING.md`,
   `LOWRAM_PROFILE.md`, and `C_PORT_MASTER_PLAN.md` repointed to them.

## 4b. Diagnostic: `MV`/`PC` canonical lines (trialed, reverted 2026-12-25)

The 57 `R recalc` divergences were hypothesized to come from hidden turn-scoped
`GameState` fields (`cards_moved_this_turn`, `position_change_occurred_this_turn`)
that Rust tests poke directly and that `SYNC` cannot import. Trial (`v27_mv_pc`)
added `MV <sorted rust_ids>` and `PC 0|1` lines to `canonical_lines_of` (Rust)
and `dump`/`load_block` (C), so `R recalc` ran on C state with matching movement
bookkeeping.

Result: **0 of the 57 `R recalc` divergences resolved** (all 56 still have the
same `M` modifier mismatch), while **1,413 `PASS → DIVERGED`** appeared (848
purely `MV`-line diffs). Root cause: C's `rb_record_card_movement` folds Rust's
`push_movement_event_inner` (which pushes `moved_card_id` to
`cards_moved_this_turn` at `modifiers.rs:3293`) *and* `record_card_movement`, so
C and Rust disagree on the exact membership of `cards_moved_this_turn` on
1,413 traces even when visible state agrees. Aligning that bitmask with Rust's
7 write sites is a C engine project, not a trace harness fix, and does not help
the `R recalc` cluster. Reverted; the `M` mismatches in the `R recalc` cluster
are genuine C constant-recompute bugs to burn down directly.

## 5. Protocol reference

`R recalc` in a `.trace` file:
```
# test <name>
V 2
SYNC
S
<canonical lines: pre-recalc state>
R recalc
S
<canonical lines: post-recalc state>
```
C imports the `SYNC` block (round-trip `sync_ok`), executes `R recalc` on its
live state, then verifies its own dump against the post `S` block
(`actions_ok` / `actions_fail`). Status becomes `PASS` when `actions_ok > 0` and
no diffs/skips/blocks.

---

## 6. Burn-down wrap-up (2026-12-25 afternoon, HEAD `08648356`)

Canonical corpus: `traces_20261225_033515_38484` (5,999 no-MV Rust traces).
Run with `--skip-cargo --build-c` from `engine_c_wip` via `py -3
tools/run_rust_trace_parity.py`; full sweep takes ~45 s. Every commit below
passed `tools/run_all_parallel.sh 4` (`60 PASSED, 0 RED/INCONCLUSIVE`) before
committing. Gate: `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target
cargo test --tests` (6,529 passed, 0 failed; never `cargo check`/`cargo build`).

### 6.1 Progress ledger (v28b baseline → v43)

| Ver | Commit | PASS | DIVERGED | Δ PASS | Root cause / fix |
|---|---|---:|---:|---:|---|
| v28b | `cfe94292` | 4,243 | 753 | — | baseline (console choice fixes landed here) |
| v31 | `6efe6f79` | 4,257 | 739 | +14 | `under_member` deck-order prompt + standalone `not_moved` per-card gate (`activating_card_id` + `!has_card_moved_this_turn`) |
| v32 | — | 4,262 | 734 | +5 | `gain_ability` immediate score only from structured `gained_effect`/`+N` text (not `e->count`) |
| v33→v36 | `a574bf75` | 4,272 | 724 | +10 | `copy_cost_card_ability` / `self_gained` / `cost_waived` + `CountSource::WaivedZero` (Q341–Q346); fixed Q343 draw fall-through |
| v37 | `e9b1e289` | 4,273 | 723 | +1 | preserve `ability_invalidations` across fixture `SYNC` import in `trace_replay.c` (`load_block`) |
| v38 | — | 4,277 | 719 | +4 | optional all-move prompt (`can_skip` even when `is_all`) |
| v40 | `afdac50e` | 4,278 | 718 | +1 | moved-pool `group_names` filter + single writer for movement records (`rb_move_finalize_card_movement`) |
| v41b | `2330f6e4` | 4,279 | 717 | +1 | per-card choice repeats (`PL!-pb2-016-P＋/R`); fixed UAF/SIGABRT from freeing `selected` while still in `choice_options[]` |
| v42 | `65a32c84` | 4,283 | 713 | +4 | `member_with_energy_under` draw multiplier (group filter + ≥1 energy under) |
| v43 | `08648356` | **4,298** | **698** | **+15** | second-attacker live-zone hand refill on `Pass` (`refill_live_zone_hand("SA")`) |

Current: `4,298 PASS / 698 DIVERGED / 409 PARTIAL / 594 SETUP_ONLY`,
`CRASH 0`, `actions_ok ~28.8k`, `resyncs ~2.4k`. Net **+55 PASS / −55 DIVERGED**
since v28b.

### 6.2 Pattern that worked (reuse this)

Every fix is a direct Rust-oracle → C-twin port. Read the exact Rust function,
find the C twin, port the missing arm/guard, verify with a full 5,999-trace
sweep + `git diff` transition check (gains vs regressions), then the host sweep,
then commit. Reusable helpers already in C: `rb_card_matches_any_group`,
`rb_card_is_energy`, `rb_card_matches_group_str`, `rb_draw`, `rb_resolve_target_player_mut`.

Key Rust→C mappings established:
- `ability/choice/target.rs:91-106` ↔ `src/ability/choice.c::rb_resolver_handle_select_target`
- `ability/effects/choice.rs:231-239` + `effects/rules.c` `choice_repeats_remaining` ↔ `choice.c::h_choice` + `rules.c::rb_rules_set_choice_repeats` / `rb_rules_consume_choice_repeat`
- `ability/util/per_unit.rs::CountSource::MemberWithEnergyUnder` ↔ `src/ability/effects/draw.c::draw_per_unit_multiplier`
- `turn/actions/mod.rs:216-224::refill_live_zone_hand` ↔ `src/game/game_setup.c::RB_SETUP_ACT_PASS`
- `core/game_state_abilities.c::ability_invalidations` preserved in `tools/trace_replay.c::load_block`

### 6.3 Next steps (in priority order)

1. **Continue the burn-down (2026-12-26 update: `4,619 PASS / 375 DIVERGED /
   411 PARTIAL / 594 SETUP_ONLY`, `CRASH 0`).** Canonical corpus is now
   `traces_20261226_ah` (regenerated with the current Rust harness, which emits
   `CL` hidden constant-ownership ledgers since `f4693b19` plus hidden
   `AH`/`AP`/`PC` lines for per-turn `cards_activated_this_turn`,
   `cards_appeared_this_turn` and `cards_paid_cost_this_turn`; Rust `6,532 passed,
   0 failed`, `actions_fail=627`, `resyncs=1420`, `ar_mismatch=26`,
   `checks_ok=107`, `checks_fail=17`). Six green milestone commits since
   `1783415f` (`+29 PASS, 0 losses`; `+55` from `d20cd6a4`'s `4,564`):
   - `55d7ee96`: port Q359 deck distinct-name choice pool (`+6`).
   - `985bd7d1`: capped optional `pay_energy` prompt + `paid_energy`
     `gain_resource` per-unit (`+7`).
   - `a6c20c88`: mirror Rust draw per-unit `energy`/`discard` reservoir scaling
     via typed `e->per_unit_count` (`+5`).
   - `c87e80c5`: recompute any-number hand reprompt `filtered_indices` from
     the post-move hand (`+5`; q241 hand discard batch cluster).
   - `bbfce1ce`: clear choice state BEFORE resuming any-number skip
     continuation (`+1`; kanan discard/recover).
   - `f757967b`: inherit parent `group_names` onto per-unit `DrawCard` steps
     in `src/ability/compound.c` so `draw.c`'s `GroupedStageMembers` arm fires
     (`+5`; all 5 Chika `PL!S-pb2-010` traces).
   Earlier `2cc1c1aa` (`+2`), `9d86a445` (`+8`), `a4093944` (`+7`),
   `1e2e16c0` (`+9`), `ae0cc09c`, `af352d95` (`+5`), `30665bdd` (`+2`) and
   regenerating with `CL` lines (`4,415 -> 4,564 PASS`) completed the prior
   burn-down. Top current divergence field-pair clusters on this corpus:
   - 23× `exp_lines=22 got_lines=21 | first field: PD SelectCard:N`; 22×
     `exp_lines=21 got_lines=22 | first field: PD none`; 17×
     `exp_lines=21 got_lines=21 | first field: PD none`.
   - 12× `PD SelectAutoAbility:N`, 12× `E N N`, 11× `Z N deck ...`,
     7× `M score N N`, 7× `ST N - PL!-bpN-N-R＋ -`, 6× `PD SelectTarget:N`.
2. **Genesis ROM rebuild is DONE (2026-12-26).** `platforms/genesis/output/
   rabuka_genesis.bin` (4,194,304 B, checksum `0x0C12` after the RAM-ladder
   fixes), stack frame audit `max=968 B, budget=1024 B`. Fixed two Genesis
   `RB_PROFILE_TIGHT` stack exceeders introduced since `2330f6e4` by wrapping
   oversized locals in `RB_TIGHT_HEAP_*`: `choice_discard_move_card`
   (2,988 B → under budget; two stack `RbChoice` copies + `int[RB_MAX_ZONE]`)
   and `rb_move_take_cards_from_standard_zone` (1,032 B; `sorted_f` array).
   Optionally re-run interactive/Mednafen PvP Toujou vs Kidou confirmation on
   this ROM.
3. **RAM-ladder Task 1 is DONE (`3db16540`, `2b12bdbe`); the rest remain**
   (see `NEXT_WORK_HANDOFF.md` + `C_PORT_MASTER_PLAN.md`, owner-set 2026-12-25):
   - `rb_game_destroy()` + full-match soak: `RbModMap` 16 -> 32 slots (fixes
     `FATAL: RbModMap full (cap 16, key 25062)` from `PL!SP-sd2-023-P`),
     `RB_GAMESTATE_BYTES_PINNED` = `49472`, and detached debut ability trees
     retired at match boundary (`rb_play_member_ex` -> `rb_game_destroy`),
     cutting inter-match heap growth ~90% (+195 KB over 31 matches, flat from
     M30 onward; was +1,850 KB). `--only-soak` 2/2 PASS, host C gate
     `60 PASSED, 0 RED`, parity unchanged at `4,402 PASS`.
   - Task 2 is DONE (already landed): `CDI_DISC_DATA` streams `cards.bin` /
     `abilities_strings.bin` / `bytecode.bin` through 64-slot record, 12-slot
     string, and 16-slot bytecode LRUs; only packed offset tables stay resident.
   - Task 3 PARTIAL (`5213051f`): `s_opp_cause_fired[512]` retired onto
     `g->mods.opp_cause_fired_keys` (12,288 B host BSS, 1,028 B Amiga BSS);
     `[4096]` tables `g_card_alias_plus_one` / `g_ident_n` / `s_str_cache` /
     `s_score_current` were already gone. Amiga `.bss` = 86,296 B. Still open:
     `RB_MAX_CARD_IDS 4096` and `RbChoice` description buffers.
   - Task 4 RE-SCOPED: debug `fprintf`/`getenv` are already folded out by
     `RB_PROFILE_EMBEDDED` (`RB_FEAT_STDIO=0`, `RB_FEAT_DEBUG_TRACE=0`; zero
     undefined `fprintf`/`getenv` in the Amiga ELF). `flat_isa` emits a
     1,143-entry opcode index in which **138 abilities (12.1%) are lowered**;
     the other 1,005 carry the `0xFFFF` sentinel and fall through to
     `rb_execute_effect_ex()`. It is already excluded from console builds
     (`RB_NO_FLAT_ISA` / `CDI_DISC_DATA` / `RB_ROM_STRINGS`), so removing it
     would change host parity without saving console RAM. Amiga
     `.text + .rodata` = 642,472 B of genuine gameplay code; `< 300 KB` is not
     reachable by debug stripping. Do **not** spend cycles on piecemeal Flat
     ISA lowering or Rust-on-Saturn (`wasm2c`).
4. **Commit every green milestone.**

---

## 7. Semantic parity analysis (2026-12-26)

`engine_c_wip/tools/trace_parity_analysis.py` is now called automatically by
`run_rust_trace_parity.py` (and can be run standalone with
`py -3 tools/trace_parity_analysis.py --summary <run>/summary.json --out <run>`).
It replaces line-count clustering with four maps:

1. **Keyed semantic diffs** — `trace_replay.c` qsorts canonical lines and
   compares by index, so a missing/extra line shifts every following pair.
   Diffing by semantic key (`Z:<seat>:<zone>`, `M:<kind>:<id>[:variant]`,
   `PD`, `PH`, ...) over the printed line multiset cancels shift pairs and
   yields real key/value deltas; zone deltas are classified by card-count
   transfer (`skipped_mill`, `missing_draw`, `missing_discard`,
   `wrong_seat_routing`, `zone_order_diff`, ...).
2. **Ability-AST feature fail rates** across ALL 5,999 traces joined to
   `cards/abilities.json` + `cards/cards.json` (`action`, `condition`, `cost`,
   `dynamic_count`, `per_unit_source`, extra keys), with lift against the
   corpus baseline (7.4% on v73i4).
3. **Triggering op × semantic diff class** grouping (no line counts).
4. **Card + ability-index clusters** ranked by diverged trace count, with
   Japanese card text and compact parsed ability JSON, plus a highest-signal
   test shortlist ranked by max feature lift.

The report opens with **"THESE ARE THE PROBLEMS — ranked fix shortlist"**:
each row joins triggering op, keyed semantic symptom, attributed card+ability,
highest-lift AST feature, and heuristic C handler file pointers (e.g.
`src/ability/choice.c`, `src/ability/effects/look.c`, `src/core/modifiers.c`,
`src/ability/dynamic_count.c`), followed by a C-file impact table. On the
breadcrumb corpus, 285/375 diverged traces point at `choice.c`, 76 at
`modifiers.c`, 55 at `effects/move.c`, 55 at `effects/draw.c`.

An env-gated one-line breadcrumb in `engine/tests/helpers/trace.rs::emit_action`
(`# ABIL card=<card_no> id=<rust_id> ab=<idx> action=<label>`, ignored by the C
replay parser as a comment) records the active ability before every `A` op:
63,200 / 81,230 ops on the regenerated corpus carry an exact card+ability,
giving 208 exact breadcrumb attributions among 375 diverged traces.

**v73i4 (4,550 PASS / 444 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY):**
236/444 first-diff blocks contained positional-shift pairs (846/3,125
printed pairs were shift artifacts). Triggering op: `A select` 178 (40.1%),
`A pass` 56, `A fire_idx` 56, `A resume` 54, `A play` 35, `A activate` 30,
`R recalc` 15 — choice-answer/continuation is 52.3%. Top semantic classes:
`prompt_mismatch` 138, `prompt_options_mismatch` 61, `reveal_mismatch` 42,
`mod_blade_mismatch` 26, `mod_heart_mismatch` 25. Highest-lift AST features:
`action=reveal_until_live_card` (5/6, 11.3×), `dynamic_count:own_waited_side_blade_total`
(16/21, 10.3×), `extra_key=per_group` (7/10, 9.5×), `extra_key=delta`
(10/15, 9.0×), `extra_key=cache` (15/30, 6.8× — `PL!-bp6-006`),
`per_unit_source=previous_moved_cards` (17/107, 2.2×).

**Other two categories (unverified tests):**
- `PARTIAL` (411 traces, 757 blocked steps): 388 have a `SYNC` with a
  non-`none` `PD` immediately before `A select` (264) / `A resume` (124) —
  `SelectCard` 230, `SelectTarget` 111, `SelectAutoAbility` 41,
  `SelectHeartColor` 6. Their prompts came from untraced fixture calls; C's
  ability queue is not serialized in `SYNC`, so `trace_replay.c` cannot answer
  them yet. Unlocking them requires an `R`-op / queue import, not a C rules fix.
- `SETUP_ONLY` (594 traces): `ops=0`, `R`-ops=0 — pure helper/assertion unit
  tests (`test_modules::gain` 53, `yell` 52, `score` 48, `energy` 32, ...)
  with no engine transition to verify. They are honest non-coverage, not
  hidden parity gaps.

Regenerated corpus with breadcrumbs (`traces_20261226_abil`, Rust 6,532 passed):
`4,619 PASS / 375 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`; top card+ability
cluster `PL!-bp6-006-R＋ ab#0` (13 diverged / 8 passed).

## 8. Console AST executor profile (`--no-flat-isa`, C388 verified 2026-12-26)

`run_rust_trace_parity.py --no-flat-isa` copies the C sources to an isolated
tree and builds with `-DRB_NO_FLAT_ISA`, so `rb_flat_isa_run()` is compiled out
of `game_state_abilities.c` (verified: `nm -u` shows zero `rb_flat_isa_run`
references in that object), matching the console dispatch path exactly while
leaving the host `.o` cache untouched. Output goes to a separate
`rb_test_cache_no_flat_isa` cache and records `c_profile` in `summary.json`.

Full replay of `traces_20261226_abil` (5,999 traces) under both profiles:

| Profile | PASS | DIVERGED | PARTIAL | SETUP_ONLY | CRASH | actions_ok | actions_fail | resyncs | blocked_steps |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| host (`flat_isa` fast path) | 4,619 | 375 | 411 | 594 | 0 | 29,505 | 628 | 1,421 | 788 |
| console (`RB_NO_FLAT_ISA`) | 4,619 | 375 | 411 | 594 | 0 | 29,505 | 628 | 1,421 | 788 |

**0 per-trace status differences.** The 138 lowered abilities in `flat_isa_gen.h`
(1,005 of 1,143 are `0xFFFF` sentinels falling through to the AST) produce
identical state to the AST executor on this corpus. Report:
`C:/Users/trios/AppData/Local/Temp/rb_trace_parity/run_no_flat_isa_20261226`.
This closes C388's measurement gap; adding `--no-flat-isa` to CI remains part
of C389 (see `NEXT_WORK_HANDOFF.md` T3).

