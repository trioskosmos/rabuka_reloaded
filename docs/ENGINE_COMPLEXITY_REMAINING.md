# Remaining engine complexity to cut out

Measured on `main` at `5d7f15ee` (full C gate 60/0, `make regen-check` PASSED,
full parity `report_wrap`: **5,105 PASS / 200 DIVERGED / 217 PARTIAL / 477
SETUP_ONLY**, `actions_fail` 289, `ar_mismatch` 16, `sync_bad` 16,
`checks_fail` 6, `blocked_steps` 440, `resyncs` 731).

This file is the cut list, not a work order duplicate. The canonical plan is
[C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md); the measured divergence waves
are in [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md). Every item
below is structural debt that still shapes the C engine and the trace oracle.

## 1. The trace oracle still imports only visible state

The single largest remaining source of false DIVERGED rows is trace-v2's
`SYNC` block. It carries canonical visible state (`Z`/`ST`/`M`/`E`/`PD`/`PF`/
`SU`/`REV`/`TM`/`CL`...) but not the engine's hidden ledgers. When a Rust test
uses an untraced high-level call or a direct `game.state.*` mutation, the
trace emits `SYNC`; C can only import what was printed. Verified examples:

- `q353_solitude_rain_constant_hearts_recolour_test` (3 traces): `mods.recolour`
  conversion ledger (snapshot/shifted source colours) is not exported;
  C starts with `n_recolour = 0` and cannot shift later constant heart02 gains.
- `double_baton_touch_blade_grant_per_liella_moved_test::
  chisato_natsumi_blade_bonus_expires_at_live_end` (and the sibling
  `duo_pb2_000` traces): `SYNC` imports the visible `M blade 28458 2`, but not
  the `temp_effects` revert ledger, so C has nothing to expire at live end.
  (`trace_replay.c` saves C's own `temp_effects` across SYNC, but cannot invent
  the ledger for a mutation that happened only in Rust.)
- `ver109_bp08_sections19_24_test::circle_of_love_*` (4 traces): the fixture
  pushes a `PerformanceSnapshot` with per-colour `surplus_hearts`; `SU` exports
  only the scalar surplus counts, so C's colour-filtered surplus count reads 0.
- 40 of the 200 DIVERGED traces contain a `SYNC` after at least one traced `A`
  action — the population that can be polluted by this class.
- The paused ability/queue state (`RbResolverState`, `RbQueueEntry`,
  `RbChoice`) is still not serialized either, which is also why prompt-blocked
  checkpoints remain PARTIAL.

This is trace-contract v3 work: export/import every hidden ledger that can
change future behaviour (temp effects, recolour conversions, snapshots,
`yell_occurred`, ability invalidations/wait immunity, movement/appearance
histories, paused resolver/queue state), then regenerate traces. Do not add
per-card C fallbacks or replay-only heuristics to hide the gap.

## 2. Continuation / ownership remains a hybrid of values, scratch fields and raw AST pointers

- Inline activation still builds a heap `AbilityEffect` wrapper around
  `cost`/`effect` and parks raw cells in `activation_act`/
  `activation_keepalive` (`engine.c`), while sequential tails are deep-cloned
  into `RbQueueEntry.pending_actions[]` and resolved through a single drain.
- `RbResolverState` / `RbQueueEntry` still carry many `resume_*` scratch fields
  plus selection/awaiting/carried/condition-cache dynamic lists (Track F moved
  the lists, not the state model itself).
- `RbChoice` still has fixed string lists (`heart_options[8][24]`,
  `characters[16][32]`) and fixed option arrays; the answer route is owned by
  `RbChoice.resume_route` but the payload is not a single typed value.
- Detached debut/activation effect trees live in a process-global
  `static AbilityEffect *s_detached_trees[48]` (`engine.c:48`), alongside the
  `compound.c` pin pool. Both are lifetime workarounds that a value-owned
  continuation would delete.
- `rb_try_phase4` / `rb_try_all_distribution` remain retired entry points kept
  only for historical reasons.

Cut: collapse inline/queue continuations onto one owned serializable value per
resolution, delete detached-tree pools and scratch fields, and make paused
state exportable for trace v3.

## 3. Fixed-capacity arrays still silently bound behaviour

`rabuka.h` still defines dozens of hard caps, including: `RB_QUEUE_DEPTH 12`,
`RB_MAX_TEMP_EFFECTS 32`, `RB_MAX_ABILITY_INVALIDATIONS 16`, `RB_GAINED_SLOTS
8`, `RB_USE_TRACK 32`, `RB_MAX_PROHIBITIONS 256`, `RB_MAX_RECOLOUR_CONV 4` /
`RB_MAX_RECOLOUR_SRC 4`, `RB_LOOK_POOL_CAP 64`, `RB_EFFECT_KEEP_CAP 64`,
`RB_MAX_AUTO_ABILITY_OPTIONS = RB_QUEUE_DEPTH`, `RB_ENTRY_KEEPALIVE_SLOTS 4`,
`RB_MAX_DELAYED_GAINED 8`, `RB_MAX_PERF_NEED_HEART_MODS 32`, and
`RB_TRIGGER_SEEN_MAX` / `RB_MISC_MAX_TARGETS` in C files. Some are true rules
bounds (stage 3, live 3, deck 60, energy 12); the rest are corpus-measured
storage limits that can drop or truncate state. Track D/F already proved the
dynamic map/vector pattern (`RbModMap`, `RbSparseI16`, `RbI16Vec`, `RbStrVec`);
the remaining fixed lists should march to the same ownership model.

## 4. Still-large stringly dispatch and oversized translation units

Measured on this HEAD: 110 C/H files, ~111k lines; `rabuka.h` 4,532 lines,
generated `rb_effect_extras.h` 2,481 lines, `rabuka_internal.h` 1,056 lines;
largest units are `core/game_state_abilities.c` 4,873, `effects/move.c` 4,728,
`cost.c` 3,687, `effects/misc.c` 3,622, `util.c` 3,410, `condition.c` 3,400,
`vm.c` 3,308, `turn/live.c` 3,253, `turn/triggers.c` 2,473, `turn/phase.c`
2,469. There are still ~2,799 `strcmp(` calls in C/H. Typed extras accessors
are generated and Track A removed literal lookups under `src/ability`, but
many zone/action/role/provider/condition branches still compare raw strings
and repeat hand-written shape checks. `engines/c` has no equivalent of Rust's
single `AbilityResolver` state machine; the same behaviour is spread across
`engine.c`, `cost.c`, `choice/**`, `effects/**`, `resolver.c`, `triggers.c`,
and `turn/*`.

Cut by subsystem: finish typed zone/action/provider enums, make the resolver
model a single owned state machine, and shrink `rabuka.h` to the external
surface only.

## 5. Observability and diagnostics are still tangled into engine source

There are ~327 `fprintf(stderr, ...)` sites across C/H and several debug macros
repeated per file. Some diagnostics are unconditional (e.g. the `[YELL_COND]`
print in `condition/location.c:284`; `RB_DEBUG_LOG` is gated by
`RB_MOVE_DEBUG`, but raw `fprintf` calls are not consistently gated). Debug
output is still part of some code paths' control flow reasoning. Consolidate
behind one cached debug/log facility, remove unconditional prints, and keep
permanent `log::debug!`-style diagnostics gated and cheap.

## 6. Concrete behavioural fixes still identified but not landed

- `condition/location.c:289` gates every `card_count`/location evaluation with
  `if (yell_trigger && !g->yell_occurred) return 0;`. Rust has that gate only
  in `evaluate_location_condition` (property/scan paths), not in
  `evaluate_card_count_condition`. This is why
  `promo_and_bp_edges_test::pr023_yell_with_three_same_group_members_grants_heart01_and_heart04`
  a clean direct `fire_idx` test, grants nothing in C while Rust grants
  heart01+heart04. Fix: route card-count with `count` through the count path
  before applying the yell gate (and keep the gate for plain location scans).
- `condition_evaluation_test::both_players_get_own_live_start_effects` still
  diverges after the first ordering prompt: P2's live-start blade/discard
  effects do not resolve after P1's prompt chain. Triage the queue handoff
  between `rb_process_pending_auto_abilities_for_player` and the resume path
  for the non-active seat; this is a normal engine path, not a hidden-state
  gap.
- The Wave 2 look/reveal worktree (`divergence-wave2`) has uncommitted WIP in
  `choice_select.c` and `draw.c` left by the interrupted subagent; review it
  before reuse and do not treat it as a landed change.

## 7. What is already done and should not be re-proposed

Already landed: typed effect extras accessors and zero literal lookups under
`src/ability` (Track A); dynamic prohibition vectors (Track B); pending-choice
`resume_route` ownership (Track C); dynamic `RbModMap`/`RbSparseI16` (Track D);
typed per-unit `PerUnitCountRequest` in Rust and shared C per-unit owner
(Track E); dynamic resolver/queue selection/continuation lists and
`selected_cards` working pool (Track F); header split into
`rabuka_internal.h` (Track G); dead prototypes/duplicate helpers cleanup;
Wave 0 attribution and Wave 1 candidate/option contract; activation energy
cost routing (`5d7f15ee`, 3 more DIVERGED→PASS, 0 regressions).

**Do not reintroduce:** pointer-keyed side tables, global relays, `SYNC`
queue-import-for-PASS hacks, per-card branches, restored compact-profile
caps/clamps, or weakening tests to document a gap.
