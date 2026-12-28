# Remaining engine complexity to cut out

Measured on `main` at `c3912026` (full C gate 60/0, `make regen-check` PASSED,
full parity `report_p2f_v3a` on `traces_v3a`: **5,116 PASS / 185 DIVERGED /
221 PARTIAL / 477 SETUP_ONLY**, 0 status changes vs `report_p2e_v3a`, 0 crashes;
`actions_fail` 264, `ar_mismatch` 16, `sync_bad` 15, `checks_fail` 7,
`blocked_steps` 442, `resyncs` 709).

This file is the cut list, not a work order duplicate. The canonical plan is
[C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) — **§1.0 is the binding directive:
rewrite the C execution core around one owned serializable resolver value per
queue entry; do not chase individual abilities or keep moving single fields.**
The measured divergence waves in [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md)
are diagnostics, not a patch queue. Every item below is structural debt that
still shapes the C engine and the trace oracle.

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

This is trace-contract v3 work, split into two tiers (see
[C_PORT_MASTER_PLAN.md §2.0](C_PORT_MASTER_PLAN.md)):

- **v3-A (P1, landed `7cb197f5`): hidden ledgers that do not need the queue
  model** — standing heart-recolour conversions (`RC`), wait-immunity members
  (`WI`), ability invalidations (`AI`), performance snapshots incl. per-colour
  surplus (`SN`), temporary-effect revert ledger (`TE`). Exported from Rust
  `canonical_lines_of`, imported authoritatively by C `load_block`, excluded
  from S-block equality like `CL`/`TM`. Measured `report_v3a3`: DIVERGED→PASS
  10, DIVERGED→PARTIAL 4, 0 regressions. No per-card C fallbacks or
  replay-only heuristics were added.
- **v3-B (P3, after the continuation rewrite): paused state** — ability queue
  entries, pending choice, resolver selection/awaiting/carried state. Blocked
  on the single owned continuation model (item 2 below).

## 2. Continuation / ownership remains a hybrid of values, scratch fields and raw AST pointers

- Inline activation still builds a heap `AbilityEffect` wrapper around
  `cost`/`effect` and parks raw cells in `activation_act`/
  `activation_keepalive` (`engine.c`), while sequential tails are deep-cloned
  into `RbQueueEntry.pending_actions[]` and resolved through a single drain.
- P2 steps 1–6 (`6790a08f`/`df9f8a16`/`8b661c45`/`cbbd9789`/`74c3fe3f`/
  `c3912026`) moved detached trees to `GameState`, `deferred`/
  `target_selection_eff`/`choice_result`/`snapshot_requested`/
  `last_action_result` and the three `RbEffectPtrVec` continuation vectors
  (`pending_deferred_costs`, `pending_repeat_actions`, `paused_cmd_keep`) onto
  `RbResolverState`, `pending_success_replacement_card_id` onto `GameState`,
  and deleted `activation_keepalive`/`activation_act`/`cont_keepalive` from
  `GameState` in favour of `RbResolverState.trees`. The remaining
  `queue.*` scratch is `choice_options` (also read by host `match_runner`),
  `selected_heart_color` (Rust's global channel via `prohibition_effects`),
  `auto_ability` (queue FSM), `last_optional_cost_result` (inline-path
  fallback), `choice_entry`/`sel_owner` (queue coordination).
- `RbChoice` still has fixed string lists (`heart_options[8][24]`,
  `characters[16][32]`) and fixed option arrays; the answer route is owned by
  `RbChoice.resume_route` but the payload is not a single typed value.
- `seq_keep`/`custom_keep` effect-copy pools (`compound.c`, `alloc.c`) are
  GameState-owned (no longer file-static) with pinning, two-pass GC and a
  reachability scan across all resolvers, plus `activation_keepalive`/
  `cont_keepalive`/`entry_keepalive` decode keepalive slots. All of them are
  lifetime workarounds for raw AST pointers that a value-owned continuation
  would delete; deleting them is the remaining big P2 rewrite.
- `rb_try_phase4` / `rb_try_all_distribution` remain retired entry points kept
  only for historical reasons.

Cut (§1.0 of the master plan): collapse inline/queue continuations onto one
owned serializable value per resolution. Delete `activation_keepalive`,
`cont_keepalive`, `activation_act`, the `entry_keepalive` decode ring,
`seq_keep`/`custom_keep`, `rb_effect_keep_reachable`, the two-pass GC /
pin / frame counters, and `rb_game_destroy`'s alias-containment pass. The
root cause is documented at `compound.c:42-89`: C parks raw `AbilityEffect *`
into `resume_eff` across prompt round-trips, so every decoded-tree owner has
to be propped up by a separate lifeline. Once the continuation itself is an
owned value on `RbResolverState`, all of those mechanisms disappear together
and paused state becomes exportable for trace v3-B.

**Step 7 blocker (measured 2026-12-29, reverted):** replacing both pools with
a GameState-owned arena of deep clones compiles and deletes the pin/frame/GC
machinery, but `console_shell` aborts at `rb_game_destroy`:
`rb_effectptrvec_clear` frees `pending_deferred_costs` /
`pending_repeat_actions` / `paused_cmd_keep` pointers that the arena also
owns. Make those three vectors non-owning (arena = single owner) before
retrying the pool deletion.

## 3. Fixed-capacity arrays still silently bound behaviour

Already converted to owned dynamic vectors (`0f4ec81d`, `cc3c6e8c`):
`temp_effects`, `delayed_gained_effects`, `ability_invalidations`, the
gained-ability slot/per-slot store, `mods.recolour` conversions and sources,
the turn-limited use ledger (`queue.use_keys`/`use_counts`),
`perf_need_heart_union`, `replacement_effects`, the live need-heart capture
buffer, the detached-tree pool, and the prohibition lists (Track B). The
`state_effects` suite now pushes past the old caps for temp effects (48), gained
slots (12), recolour conversions (6), use ledger (40), need-heart union (160)
and replacement effects (20), and asserts `rb_game_destroy` zeroes/frees them.

`rabuka.h` still defines hard caps that can drop or truncate state, including:
`RB_QUEUE_DEPTH 12` / `RB_MAX_AUTO_ABILITY_OPTIONS` (the embedded queue entries
array), `RB_LOOK_POOL_CAP 64`, `RB_EFFECT_KEEP_CAP 64`,
`RB_ENTRY_KEEPALIVE_SLOTS 4`, `RB_MAX_ACTIVATED_THIS_TURN 64`, the
appearance/paid-cost/revealed/movement history arrays
(`RB_MAX_RECENTLY_MOVED`, `RB_MAX_ZONE`), and `RB_TRIGGER_SEEN_MAX` /
`RB_MISC_MAX_TARGETS` in C files. Some are true rules bounds (stage 3, live 3,
deck 60, energy 12); the rest are corpus-measured storage limits that should
march to the same ownership model.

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

There are ~320 `fprintf(stderr, ...)` sites across C/H and several debug macros
repeated per file. Raw `fprintf` calls are not consistently gated (the old
unconditional `[YELL_COND]` print in `condition/location.c` was gated in
`0f4ec81d`, but other unconditional sites remain). Debug output is still part
of some code paths' control flow reasoning. Consolidate behind one cached
debug/log facility, remove unconditional prints, and keep permanent
`log::debug!`-style diagnostics gated and cheap.

## 6. Concrete behavioural fixes still identified but not landed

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
cost routing (`5d7f15ee`, 3 more DIVERGED→PASS, 0 regressions); yell gate
scoped to plain location conditions (`0f4ec81d`, PR023 DIVERGED→PASS); the
fixed-capacity state ledgers above replaced by owned dynamic vectors
(`0f4ec81d`, `cc3c6e8c`, 0 regressions, `report_dyn2` 5,106 / 199 / 217 / 477).

**Do not reintroduce:** pointer-keyed side tables, global relays, `SYNC`
queue-import-for-PASS hacks, per-card branches, restored compact-profile
caps/clamps, or weakening tests to document a gap.
