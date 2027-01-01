# Trace Oracle Contract (Trace-v2 and Stage 1 v3)

The behavioural oracle for the C port is **the Rust test corpus executed with `RABUKA_TRACE_DIR` set**, replayed by `engine_c_wip/tools/trace_replay.c`. Rust is the oracle; C must reproduce the same live state after every engine action. This document defines the protocol, statuses, known blind spots and the Stage 1 extensions. Work order and Definition of Done live in [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md).

## 1. Current measured state

<!-- AUTO-GENERATED BEGIN: trace-baseline -->
See [C_PORT_MASTER_PLAN.md §2](C_PORT_MASTER_PLAN.md) for the authoritative baseline. Latest sweep: `report_dp17` on corpus `traces_20270101_160000` (5,745 traces):

- **5,726 PASS / 19 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**, 0 crashes
- `actions_fail=28`, `ar_mismatch=2`, `sync_bad=0`, `checks_fail=0`, `ops_skipped=0`, `blocked_steps=1`
- Rust corpus: `6,531 passed, 0 failed`
<!-- AUTO-GENERATED END: trace-baseline -->

`PARTIAL` / `SETUP_ONLY` were cleared via delta `SYNC` import, direct Rust
entry hooks, Rule 12-1 loop protocol, no-op trace suppression and explicit `ID`
bindings.

Statuses:

| Status | Meaning |
|---|---|
| `PASS` | ≥1 verified action block matched live C state, 0 skipped ops, 0 AR/check/sync diffs |
| `DIVERGED` | live C state after an action differed, or AR/CHECK/sync round-trip failed |
| `PARTIAL` | no diffs on executed steps, but some steps were blocked (`ops_skipped`, missing prompt/queue context after fixture `SYNC`, etc.) |
| `SETUP_ONLY` | only fixture setup / direct-state syncs; zero verified engine transitions |
| `CRASH` | C crashed or could not open the trace |

`SETUP_ONLY` is honest non-coverage and never counts toward ability coverage. `PARTIAL` is not accepted as a permanent artifact: it marks state C cannot yet reconstruct, so it is a Stage 1 target.

## 2. Trace protocol (v2, current)

A trace file is Rust's own test run recorded by `engine/tests/helpers/trace.rs`:

- `V 2` — format marker
- `SYNC` + `S <block>` — fixture/untracked state mutation. C **imports** the block, dumps its own state, and checks round-trip (`sync_ok`/`sync_bad`); never counted as a verified transition.
- `A <op> ...` — an engine action executed by Rust on its live state. C executes the op on its live state and compares its own canonical dump against the following `S` block without importing it. Direct-hook ops beyond the wrapper set: `scan_auto`, `scan_autos_both`, `scan_live_start`, `scan_live_success`, `check_timing`, `move_live_success`, `advance_phase`, `record_boundary`, plus `process_pending` / `trigger_auto_idx`.
- `ID <rust_id> <card_no>` — explicit identity binding emitted by `TestGame::consume_id`, so a Rust card ID that never appears in a zone `@id` token (e.g. a synthetic `recently_moved_cards` batch) is still resolvable in C.
- Direct fixture ops (emitted when a test calls `GameState` methods outside a traced `TestGame` wrapper; enter emits `SYNC` pre-state if dirty, leave emits the post-state `S` block):
  - `A trigger_auto_idx <card_rid> <ability_index> <seat> <trigger_key> <moved_csv|-> <member_rid|-> <activating_card_rid|->`
  - `A process_pending <seat> <activating_card_rid|->`
- `R recalc` — direct `GameState::recalculate_constants()` call from a Rust test; C runs its own `rb_recalc_constants()` and compares the following `S` block.
- `R recalc_sz` — direct `GameState::evaluate_success_zone_constant_abilities()` call; C runs `rb_evaluate_success_zone_constant_abilities()` (clears `mods.need_heart[]` before re-evaluating success/live-bag 常時 abilities), then compares the following `S` block. The op split is required because the two Rust recomputes clear different modifier maps and both fired the same `R recalc` op before, making as_long_as zone-exit tests unmatchable in C.
- `AR <ok|err>` — whether Rust's engine call returned `Ok`/`Err`.
- `X <spec>` + `CHECK <n> <pass|FAIL> <actual> <expected>` — hooked assertions.
- `# ABIL card=<card_no> id=<rust_id> ab=<idx> action=<label>` — diagnostic breadcrumb comment before each `A` op; ignored by replay.
- `# RESOLVE card=<card_no> id=<rust_id> ab=<idx> trigger=<key>` — ability-execution coverage comment emitted when an ability actually starts resolving (queue entry start, constant scan, success-zone/under-card constant scan); ignored by replay, consumed by `engine_c_wip/tools/ability_exec_coverage.py`.

Canonical `S` block lines (Rust `canonical_lines_of` / C `dump_live_lines`):

- `Z <seat> <zone> <tokens>` for hand/deck/waitroom/live/success/energy/energy_deck (`card_no@rust_id` tokens; `-` empty)
- `E <seat> <active_energy>`
- `ST <seat> <slot card token|x3>` and `U <seat> <slot> <under-card tokens>`
- `O <card_id> <orientation>`
- `M blade|score|cost|btype|heart|need ...` — absolute committed modifier totals, sorted
- `CL B|C|X|S|ZB|ZS|H|ZH|N|T|R ...` — hidden constant-ownership ledgers (imported on `SYNC`, excluded unless enabled via `RB_TR2_COMPARE`)
- `DA <card_id> <turns>` — delayed cannot-active counters
- `TM <0|1> <ids>` — turn movement ledger (imported, excluded unless enabled via `RB_TR2_COMPARE`)
- `RM <ids>` — typed current moved batch (`recently_moved_typed`); `ME <batch_start> <rows>` — turn-wide typed movement log (`moved_id:src:dst:cause_card:cause_player:effect_only`), including `-1` for anonymous energy pseudo-cards; `SH <seat> <hearts8>` — pre-computed stage hearts (`SH` is compared by default)
- `AH|AP|PC <ids>` — per-turn activated/appeared/paid-cost histories (`AH` is compared by default; `AP`/`PC` excluded unless enabled)
 - `REV <tokens>` — revealed cards; `RV <owner>:<kind>:<source>,...` —
   index-aligned reveal metadata (`owner+1`, kind `0|1|2|3`, source card id or
   `-1`). Two-field `owner:kind` records from older traces remain readable.
- Trace-v3 hidden-state lines (emitted on every canonical block, imported
  authoritatively on `SYNC`/`RESYNC`; `RC`, `WI`, `AI` are compared by default):
  - `RC <rid>:<dest>:<n_src>[:<color>:<snap>:<shifted>...];...` — standing
    heart-recolour conversions (`mods.heart_recolour_conversions`), `-` empty
  - `WI T|C <rid>:<owner_seat>,...` — triggered / constant wait-immunity
    members (`wait_immune_members`, `constant_wait_immune_members`), `-` empty
  - `AI <rid>:<trigger>:<duration>:<created_turn>;...` — ability invalidations,
    `-` empty
  - `SN <seat>:<turn>:<total_hearts8>:<surplus8>:<score>:<success>:<notes>:<n_lives>[:<rid>:<score>:<passed>:<req8>:<fill8>...];...`
    — performance snapshots (per-colour surplus, total hearts, live verdicts),
    `-` empty
  - `TE <effect_type>|<duration>|<target_seat>|<data_kind>|<payload>;...` —
    temporary-effect revert ledger (`temporary_effects`), `-` empty
  - `GA <rid>:<hash>[,<hash>...];...` — authoritative gained-ability store
    (`gained_card_abilities` / C `gained_slots`): ordered FNV-1a 32-bit digest
    of `full_text + 0 + triggers`, `-` empty. Emitted unconditionally on every
    canonical block so a fixture `clear_gained_abilities_for_card` changes the
    fingerprint and triggers a pre-op `SYNC` (previously the trace was
    byte-identical, C kept its revoked 常時 and re-applied withdrawn blades on
    the next `R recalc`). Imported authoritatively on `SYNC` (full and delta);
    excluded from S-block equality unless `RB_TR2_COMPARE=GA`.
- `PH <display phase> <turn>` and `FA <0|1>`
- `PD <choice_type>:<count>` and `PF <filtered indices csv>` — pending prompt summary

The harness sorts canonical lines before comparison; intra-block ordering is irrelevant.

## 3. Known blind spots still open

1. **Part of the hidden ledgers is still excluded from S-block equality.**
   `normalize_line` blanks hidden-ledger lines whose bit is clear in
   `tr2_compare_mask` (imported on `SYNC` only). The 31 prefixes are
   `TM CL TE WI RC AI SN AH AP AS RA LS PC TS RS YC DR RM RV SU ME SH BT CR TP DT RZ DP GA`.
   `RB_TR2_COMPARE` takes a comma-separated prefix list (or `all` to enable
   every implemented emitter, `none` to restore the historical all-hidden
   baseline); it is additive on top of the default.
   **ON BY DEFAULT: `RC WI AI AP AS DR AH SH YC SU`.** Historical verification
   when these emitters entered the default mask (2026-12-30, `traces_id1`):
   5,564 PASS / 177 DIVERGED with zero new diffs; current counts are in §1.
   The original 9 emitters plus SU reach that state:
   - `YC`: C cleared `yell_occurred` while a non-`SelectAutoAbility` prompt was
     pending (`live.c`); Rust keeps it until the resume branch.
   - `AH`: `rb_clear_card_movement_tracking` never cleared
     `n_cards_activated_this_turn`, and `phase.c`'s turn rollover hand-rolled
     its clears instead of calling it; the rollover now calls the Rust-equivalent
     single function (which also clears `n_turn_movements` and baton touch).
   - `SH`: `rb_rebuild_stage_hearts_with_yell` summed every historical
     snapshot's yell blade hearts (Rust filters `s.turn == turn`), and full
     `SYNC` reset `test_game_new()` dropped hidden `mods` state that `M` lines
     cannot reconstruct (`heart_override`, `heart_copy`, `heart_multiplier`,
     recolour) — `load_block` now detaches/preserves it across the reset.
   **Still excluded (C emitters exist but bookkeeping differs on the corpus):**
   `TM`, `CL`, `SN`, `PC`, `RA`, `LS`, `TS`, `RM`. Historical per-ledger figures
   (pre-slice baseline; re-measure as root causes land): `CL 37`, `TS 124`,
   `LS 270`, `PC 745`, `RM 1951`, `RA 1230`, `TM 417`; `SN` had 17 new DIVERGED
   beyond the 177 default after the 2026-12-30 live-victory/snapshot alignment
   (`5,547 PASS / 194 DIVERGED`, down from 388). `SU` reached zero new
   divergences and was promoted into the default compare mask by aligning
   shared mechanisms with Rust:
   - **Snapshot heart pool timing** (`live.c`): `rb_perform_live` captures the
     pre-8.3.13 stage+yell pool into `perf_total_hearts` (and restores it across
     a Rule 8.3.14 choice pause); the allocation path may use later hearts but
     `snap.total_hearts` stays verbatim. Empty-live snapshots use
     `member_contributions` base+bonus like Rust `empty_live_performance`.
   - **Snapshot lifecycle**: build_snapshot carries printed base live scores and
     zero verdict/required/filled fields; raw allocations live in
     `alloc_filled` until `rb_populate_live_verdicts` derives required/filled/
     passed/score, and `rb_finalize_snapshot_fields` stamps p0_wins/p1_wins.
   - **Full LVD re-entry**: `rb_execute_live_victory_determination` reruns from
     the top on every entry, gated by Rust's `live_success_triggered_this_turn`
     / `live_success_p1_fired` / `live_success_p2_fired` flags with
     `rb_stored_live_verdict` reuse, instead of the old `stage == 3` move-only
     shortcut that left snapshot success/surplus stale after a success-zone
     choice.
   - **Authoritative SN import**: `import_sn_line` replaces the preserved
     snapshot list from Rust's canonical SN lines, carrying forward only the
     non-serialized C-side fields (raw allocations, yell cards/blade hearts,
     p0_wins/p1_wins) so fixture-injected snapshot mutations survive while
     engine-produced values are compared. Surplus lifecycle/typed temp revert
     from `04d09bdf` completes SU.
    `TE`, `RS`, `ME` and `CL X` have no C-side emitter yet (C does not
   retain the original Rust descriptor for `ME`/`TE`, or the recently-state-
   changed rows for `RS`). `GA` has an emitter, but `RB_TR2_COMPARE=GA`
   measured 4 new diffs on `traces_20270101_171558_17384`: Rust's
   `gained_card_abilities` accumulates a duplicate identical gained 常時
   (`ai_grant_expires_through_the_real_live_end_rollover` and two
   `lifecycle_tail_idempotence` traces) or a second distinct gain that C
   skips (`the_copy_ignores_a_member_of_an_unnamed_character`), so `GA` stays
   import-authoritative on `SYNC` and excluded from default S-block equality
   until that shared gained-store lifecycle gap is closed. Enabling `TM` alone historically dropped `PASS`
   5,511 → 5,103 and raised `DIVERGED` 205 → 613.
2. **`PD` compares only `<variant>:<count>` and `PF` indices**, not answering
   seat, `allow_skip`, or option order/targets on `SelectTarget` /
   `SelectAutoAbility`. `SYNC` drops `PD`/`PF` from equality.
3. **Full paused-state serializer is not implemented.** Delta `SYNC` preserves
   C's live queue/choice/resolver when `PD` matches, and direct hooks cover the
   untraced entry points (`0 PARTIAL` today); but if a resync is needed while a
   prompt is open and `PD` does not match, C reloads without queue/resolver
   state. See §1 for the current `blocked_steps` count inside already-DIVERGED
   traces.
4. **Not all entry points are hooked.** Every `TestGame` wrapper action and the
   direct `GameState`/`TurnEngine` calls named in §2 are traced; any new direct
   fixture call into the engine bypasses tracing until a hook is added.
   Nested `TestGame` lifetimes are stack-safe: a short-lived helper game no
   longer clears the outer game's recompute/resolve/direct-op hooks.
5. **Partial/diff detail truncation.** `TR2_MAX_DIFF_PER_FILE` and default diff budget truncate reports; use verbose/large reports when diagnosing.
6. **Ability identity spans namespaces** (`abilities.json` index, Rust `card_no`+`ability_index`, C `rust_id`+`aidx`, flat-ISA global index). Trace breadcrumbs carry `card_no@rust_id` and ability index; the coverage manifest must join these to `cards/abilities.json`/`cards/cards.json` explicitly.
7. **The oracle proves C ≡ Rust, not C ≡ printed card text.** Parser/Rust defects are shared; keep parser round-trip/wire-contract checks and add text/FAQ-derived cases where possible. Bad Rust should be refactored/rewritten using git and the 6,000+ tests: behaviour-preserving cleanups stay legal at any time; gameplay changes require trace regeneration and the matching C change.

## 4. How to run

From repo root (default builds C AST-only; Rust trace generation runs the test suite with `RABUKA_TRACE_DIR`):

```
py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter <substr> --limit 200
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c \
  --trace-dir <existing trace dir> --limit 0 --out <report dir>
py -3 engine_c_wip/tools/trace_parity_analysis.py --summary <report>/summary.json --out <report>
py -3 engine_c_wip/tools/refresh_docs.py --report <report dir>
```

### Rust-vs-trace corpus audit

The trace corpus intentionally excludes bot, parser, projection, direct-API and
pure unit tests. To prove that exclusion mechanically, list the Rust tests and
compare them with the `# test` headers emitted into a trace directory:

```
CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target \
  cargo test --tests -- --list > rust_test_list.log 2>&1
py -3 engine_c_wip/tools/trace_corpus_audit.py \
  --test-list rust_test_list.log --trace-dir <existing trace dir> \
  --json trace_audit.json --out trace_audit.md --fail-on-engine-gaps
```

`engine_gap_no_trace` is the only failing category: a test creates a
`TestGame`, drives a traced action, yet emits no trace. Every other category is
reported with its source/line and a concrete out-of-scope reason. Tests that
run `TestGame` on unnamed worker threads are reported as
`unknown_worker_trace`; their blocks are aggregated in `unknown.trace`.

Outputs: `<out>/summary.json`, `<out>/report.md`, semantic analysis when invoked
by the driver, and refreshed derived docs/boards from `refresh_docs.py`. Replay
binaries are built through the devkitPro MSYS2 login shell; see
[engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) and master plan §4.
The engine has only the native AST executor (`--no-flat-isa` is a deprecated no-op).

## 5. Gates

- A trace is `PASS` only with real executed steps and zero state/AR/CHECK/sync diffs; `SETUP_ONLY` is not coverage.
- Stage 1 CI gate: Rust suite → regenerate traces → replay C, ratcheting PASS and metrics; plus C host gate (+ soak) and ASan/UBSan build.
- Full-match differential record/replay (same seed + same action sequence, full state compare after each action) complements the unit trace corpus.
- Definition of Done numbers are in [C_PORT_MASTER_PLAN.md §5](C_PORT_MASTER_PLAN.md#5-definition-of-done-full-port).
