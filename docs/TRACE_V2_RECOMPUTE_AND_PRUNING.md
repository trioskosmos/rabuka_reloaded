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
