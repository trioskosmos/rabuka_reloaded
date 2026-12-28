# Trace Oracle Contract (Trace-v2 and Stage 1 v3)

The behavioural oracle for the C port is **the Rust test corpus executed with `RABUKA_TRACE_DIR` set**, replayed by `engine_c_wip/tools/trace_replay.c`. Rust is the oracle; C must reproduce the same live state after every engine action. This document defines the protocol, statuses, known blind spots and the Stage 1 extensions. Work order and Definition of Done live in [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md).

## 1. Current measured state

Last recorded sweep: `report_p2e_v3a` (`74c3fe3f`, after v3-A + P2 steps 1–5), 5,999 trace files from `%TEMP%/rb_trace_parity/traces_v3a`, host AST-only — identical status/metric totals to `report_v3a3` below (v3-A + `2f45d830`, 0 regressions from the structural P2 steps):

- **5,116 PASS / 185 DIVERGED / 221 PARTIAL / 477 SETUP_ONLY**, 0 crashes
- `actions_ok=29,417`, `actions_fail=264`, `ar_mismatch=16`, `sync_bad=15`, `checks_ok=117`, `checks_fail=7`, `blocked_steps=442`, `resyncs=709` (totals include `unknown.trace`, which several tests overwrite concurrently and whose content is nondeterministic; excluding it: `actions_ok=22,810`, `actions_fail=263`, `ops=23,516` unchanged vs `report_dyn2`, `resyncs=708`); `te_unsupported` reported per trace
- vs `report_dyn2` (5,106 / 199 / 217 / 477): **DIVERGED→PASS 10** (q353 recolour x3, Chisato blade expiry, area-move expiry x2, Circle of Love surplus x4), **DIVERGED→PARTIAL 4** (wait-immunity prompt-blocked fixtures), **0 status regressions**
- Tracked debt for v3-B: `erena_…_a_wait_immune_opponent_member_is_offered_but_not_actually_waited` (already DIVERGED) now has `CHECK 2 pending` fail — a fixture mutates `wait_immune_members` while a `SelectTarget` prompt is open, so the canonical dirty check now emits `SYNC`, and C cannot import the open prompt (`load_block` resets it) → subsequent steps are `prompt_blocked`. Fixed by P3 (paused queue/choice serialization).
- Rust corpus: `6,531 passed, 0 failed` (full gate green after Stage 1 hooks)
- Prior baseline (`report_trackF`): 5,068 PASS / 237 DIVERGED / 217 PARTIAL / 477 SETUP_ONLY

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
- `A <op> ...` — an engine action executed by Rust on its live state. C executes the op on its live state and compares its own canonical dump against the following `S` block without importing it.
- Direct fixture ops (emitted when a test calls `GameState` methods outside a traced `TestGame` wrapper; enter emits `SYNC` pre-state if dirty, leave emits the post-state `S` block):
  - `A trigger_auto_idx <card_rid> <ability_index> <seat> <trigger_key> <moved_csv|-> <member_rid|-> <activating_card_rid|->`
  - `A process_pending <seat> <activating_card_rid|->`
- `R recalc` — direct `GameState::recalculate_constants()` call from a Rust test; C runs its own `rb_recalc_constants()` and compares the following `S` block.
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
- `CL B|C|X|S|ZB|ZS|H|ZH|N|T|R ...` — hidden constant-ownership ledgers (imported on `SYNC`, currently excluded from equality)
- `DA <card_id> <turns>` — delayed cannot-active counters
- `TM <0|1> <ids>` — turn movement ledger (imported, currently excluded from equality)
- `AH|AP|PC <ids>` — per-turn activated/appeared/paid-cost histories (imported, currently excluded from equality)
- `REV <tokens>` — revealed cards
- Trace-v3 hidden-state lines (emitted on every canonical block, imported
  authoritatively on `SYNC`/`RESYNC`, excluded from S-block equality):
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
- `PH <display phase> <turn>` and `FA <0|1>`
- `PD <choice_type>:<count>` and `PF <filtered indices csv>` — pending prompt summary

The harness sorts canonical lines before comparison; intra-block ordering is irrelevant.

## 3. Known blind spots to close in Stage 1 (trace v3)

1. **Queue / paused state is not serialized.** `SYNC` does not carry ability-queue entries, `pending_actions`, resolver selection/awaiting/in-flight/carried state or queue state/current index. This is why 411 traces block on prompt-context before `A select`/`A resume`. Rust-side `AbilityQueue.entries` is private and `AbilityQueueEntry.resolver` is `serde(skip)`; Stage 1 adds a behaviour-preserving snapshot accessor/serializer in the trace path (not gameplay changes) and C imports it on `SYNC`/`RESYNC`.
2. **Hidden state is excluded from equality.** `CL`, `TM`, `AH`, `AP`, `PC` are imported but dropped by `normalize_line`; `PD`/`PF` are dropped on `SYNC`. Once C represents them cleanly, compare them so hidden divergence cannot accumulate.
3. **Partial/diff detail truncation.** `TR2_MAX_DIFF_PER_FILE` and default diff budget truncate reports; use verbose/large reports when diagnosing.
4. **Ability identity spans namespaces** (`abilities.json` index, Rust `card_no`+`ability_index`, C `rust_id`+`aidx`, flat-ISA global index). Trace breadcrumbs carry `card_no@rust_id` and ability index; the coverage manifest must join these to `cards/abilities.json`/`cards/cards.json` explicitly.
5. **The oracle proves C ≡ Rust, not C ≡ printed card text.** Parser/Rust defects are shared; keep parser round-trip/wire-contract checks and add text/FAQ-derived cases where possible. Bad Rust should be refactored/rewritten using git and the 6,000+ tests: behaviour-preserving cleanups stay legal at any time; gameplay changes require trace regeneration and the matching C change.

## 4. How to run

From repo root (default builds C AST-only; Rust trace generation runs the test suite with `RABUKA_TRACE_DIR`):

```
py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter <substr> --limit 200
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c \
  --trace-dir <existing trace dir> --limit 0 --out <report dir>
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --no-flat-isa \
  --trace-dir <existing trace dir> --limit 0 --out <report dir>
py -3 engine_c_wip/tools/trace_parity_analysis.py --summary <report>/summary.json --out <report>
```

Outputs: `<out>/summary.json`, `<out>/report.md`, and semantic analysis when invoked by the driver. Replay binaries are built through the devkitPro MSYS2 login shell; see [engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) and §4 of the master plan.

## 5. Gates

- A trace is `PASS` only with real executed steps and zero state/AR/CHECK/sync diffs; `SETUP_ONLY` is not coverage.
- Stage 1 CI gate: Rust suite → regenerate traces → replay C, ratcheting PASS and metrics; plus `--no-flat-isa` parity, C host gate (+ soak) and ASan/UBSan build.
- Full-match differential record/replay (same seed + same action sequence, full state compare after each action) complements the unit trace corpus.
- Definition of Done numbers are in [C_PORT_MASTER_PLAN.md §5](C_PORT_MASTER_PLAN.md#5-definition-of-done-full-port).
