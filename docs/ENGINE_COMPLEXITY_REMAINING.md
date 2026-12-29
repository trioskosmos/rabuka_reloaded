# Remaining engine structural debt

Structural-debt inventory for the C port, aligned to
[C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md) priorities (P0–P5). This is a
reference inventory, not a second work order: the master plan owns sequencing
and acceptance.

Current measured baseline (2026-12-30, `traces_id1` / `report_id1`):
full trace parity **5,563 PASS / 178 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**,
0 crashes; C host gate **60/0**; `make regen-check` PASS;
`sizeof(GameState) = 56,016 B`; `match_soak` 32/32 and
`multi_match_soak` 20/20; Rust oracle gate **6,531/0**.

| Priority | Area | Status |
|---|---|---|
| P0 | Prompt/resolver structural cleanup | Partly landed, remainder in progress |
| P1 | Immutable effect-tree arena | Outstanding |
| P2 | Trace v3-B paused-state export/import | Delta `SYNC` + direct hooks landed; PARTIAL/SETUP_ONLY 0 |
| P3 | Shared-mechanism divergence burndown | Ongoing (178 DIVERGED) |
| P4 | Parser-owned typed schema + stringly dispatch | Outstanding |
| P5 | Completion gates | Outstanding |

## P0 — Prompt / resolver structural cleanup

**Done (do not redo):**

- Slice 1: continuation roots (`deferred_eff`, `resume_eff`, `after_look`,
  `target_selection_eff`) are non-owning views; independent clones live in
  `GameState.effect_arena`.
- Slice 2: `RbChoice` uses owned dynamic strings and `RbI16Vec`/`RbStrVec`
  instead of fixed string/option arrays; lifecycle in `src/ability/types.c`.
- Slice 3: `look.c` parked select / follow-up / or_parent slots are owned arena
  clones shared with resolver views.
- Prompt-owned payload cleanup: `is_select_action`, `discard_order_any`,
  filter group/heart, move destination/state/order/allow_occupied,
  draw payload (`draw_count`/`target`/`source`/`dest`/`ctype`/`self_id`) and
  `look_owner` / `after_look` live on `RbChoice`; `RbResolverDraw` /
  `RbResolverLook` structs deleted (`ddbcd67d`); dead resolver
  owner/session/in-flight fields deleted; answering seat is `RbChoice.actor`
  (`session.actor` deleted; 4 tracked regressions).
- Inline activation wrapper is arena-owned; stale `queue.cur` is clamped before
  prompts; plain `select` over `live_card_zone` peeks.

**Outstanding:**

- Retire the duplicate draw/look accessors and stale comments left after moving
  the prompt payload onto `RbChoice`; keep only genuinely needed call surface.
- Retire the legacy stack-local `RbAbilityResolver` in
  `choice_internal.h` / `choice_misc.c` / `choice_position.c` where it
  duplicates GameState/resolver state; keep only genuinely per-call context.
- Kill remaining answer string round-trips and route flags where a typed
  `ChoiceResult` / route payload can replace `strcmp` dispatch.
- Hygiene ratchet: no zero-caller helpers, no stale deleted-file references
  (old `choice.c` monolith comments), no tombstone essays.

## P1 — Immutable effect-tree arena

**Outstanding; this is the largest structural debt.**

- Card ability effects/conditions are still decoded/cloned per activation and
  per parked continuation. `GameState.effect_arena` is a growing copy path
  (`rb_effect_arena_clone` in `engine.c`, `cost.c`, `compound.c`, `move.c`,
  `choice_*.c`, `custom.c`, …), backed by `detached_trees` and per-resolution
  `RbResolverTrees` keepalive decodes (`activation`, `cont`, `entry`,
  `activation_act` wrapper).
- Goal: load effects/conditions once per match into an immutable arena; queue
  entries and pending actions hold stable handles/pointers instead of
  deep-cloning trees per step/prompt. Then delete the `effect_arena` copy path,
  `detached_trees`, the `activation_act` lifetime workaround, and the duplicated
  deep-clone/free bodies between `vm.c` and `alloc.c`.
- Keep `tools/trace_replay.c` `SYNC` preservation intact and watch soak
  leak/UAF detectors. Single-owner rule for the arena: any non-owning vector
  (`pending_deferred_costs`, `pending_repeat_actions`, `paused_cmd_keep`) must
  clear/free views only, never arena-owned effect roots.

## P2 — Trace v3-B paused-state export/import

**Done:** trace v3-A hidden ledgers (`RC` heart-recolour conversions, `WI`
wait-immunity members, `AI` ability invalidations, `SN` performance snapshots
including per-colour surplus, `TE` temporary-effect revert ledger) are exported
from Rust and imported authoritatively by C.

**Landed (`b348beb0` + current):** delta `SYNC` import preserves C's live
prompt / queue / resolver when the live `PD` matches Rust's, direct Rust entry
hooks cover the previously untraced `GameState`/`TurnEngine` calls, Rule 12-1
loop protocol is ported, `Trace::flush` suppresses no-op traces, and `ID` /
`ME` / `SH` imports close identity and anonymous-energy gaps. Result:
`PARTIAL 146 → 0`, `SETUP_ONLY 467 → 0`.

**Remaining optional hardening:** a full paused-state serializer (`SYNC` carrying
ability queue entries, `pending_actions`, resolver state, queue index) so C can
resync without a matching live `PD`. Not blocking parity.

## P3 — Shared-mechanism divergence burndown (≥3 traces per cause)

Diagnostic clusters live in
[DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md); ranked current
clusters (see master plan §3 P3):

1. Prompt / phase / resume boundary (largest; preceded by `A select` 44,
   `A play` 24, `A resume` 17, `A pass` 14) — target Rust `choice/` /
   `resolver.rs` prompt construction and resume routes.
2. Modifier / score / heart / blade windows — `M->*` 17, `E->E` 8, `ST->*` 7,
   `O->*` 6 — target Rust modifier window lifecycle vs C modifiers/score.
3. Zone-transfer ledger — `Z->Z` 24, `U->Z` 4 — target Rust movement ledger
   (`position_change_events`, `turn_area_movements`, `batch_movements`,
   provenance) vs C move pipeline.
4. Reveal ledger provenance — `REV->*` 7 (+ involvement in `ST->REV`) — target
   Rust reveal selection/pruning/meta vs C `choice_reveal.c`.

Tracked debt: 4 PASS→DIVERGED regressions from `eb35653d` (`session.actor`
removal) are accepted known debt to fix via the shared seat mechanism, never
per-card branches.

## P4 — Parser-owned typed schema, fixed caps and stringly dispatch

**Done:** typed effect extras accessors (generated) and zero literal lookups
under `src/ability`; dynamic prohibition vectors; dynamic `RbModMap` /
`RbSparseI16`; typed per-unit `PerUnitCountRequest` in Rust and shared C
per-unit owner; dynamic resolver/queue selection/continuation lists and
`selected_cards` working pool; header split into `rabuka_internal.h`.

**Done for fixed caps:** owned dynamic vectors for `temp_effects`,
`delayed_gained_effects`, `ability_invalidations`, gained-ability slots and
per-slot store, `mods.recolour` conversions and sources, turn-limited use
ledger (`queue.use_keys`/`use_counts`), `perf_need_heart_union`,
`replacement_effects`, live need-heart capture buffer, and prohibition lists.
The `state_effects` suite pushes past the old caps (temp effects 48, gained
slots 12, recolour conversions 6, use ledger 40, need-heart union 160,
replacement effects 20) and asserts `rb_game_destroy` frees/zeroes them.

**Outstanding schema work:**

- Move `energy.rs` under-member→energy / empty_area special-case shapes to
  canonical parser output.
- Decide legitimate use of legacy trigger position scan (corpus has no
  position words currently).
- Migrate remaining typed `EffectFilter` payloads and emit a typed per-unit
  descriptor so C stops re-deriving `per_unit_type` / `location` /
  `per_unit_heart_colors` strings.
- Migrate C zones/actions/conditions/choices to typed enums where `strcmp`
  dispatch remains; keep strings at presentation boundaries only.

**Outstanding fixed-capacity storage** (corpus-measured limits, not rules
bounds): `RB_QUEUE_DEPTH 12` / `RB_MAX_AUTO_ABILITY_OPTIONS` (embedded queue
entries), `RB_LOOK_POOL_CAP 64` (the look-pool cards array), `RB_MAX_ACTIVATED_THIS_TURN 64`,
`RB_MAX_ZONE 128` / `RB_MAX_RECENTLY_MOVED 64` history arrays, `RB_TRIGGER_SEEN_MAX 64`
(`turn/triggers.c`), `RB_MISC_MAX_TARGETS` (`effects/misc.c`). True rules
bounds (stage 3, live 3, deck 60, energy 12) are not debt.

**Code-size/dispatch measurements** (current tree): 75 C/H files under `src/`
plus 11 headers under `include/`; ~104k lines in `src/`; `include/rabuka.h`
4,479 lines; `include/rabuka_internal.h` 933 lines; generated
`include/rb_effect_extras.h` 2,481 lines. Largest C units include
`src/core/game_state_abilities.c` 4,672, `src/ability/effects/move.c` 4,721,
`src/core/bytecode_blob.c` 7,004, `src/ability/effects/misc.c` 3,629,
`src/ability/cost.c` 3,545, `src/ability/condition.c` 3,491,
`src/ability/vm.c` 3,277, `src/turn/live.c` 3,254. Still ~2,100 `strcmp(` call
sites in `src/`. Shrink `rabuka.h` to the external surface only.

## Observability and diagnostics

~326 `fprintf(stderr, ...)` sites remain across C/H, some ungated. Consolidate
behind one cached debug/log facility, remove unconditional prints, and keep
permanent diagnostics gated and cheap.

## What is already done — do not re-propose

- Typed effect extras accessors and zero literal lookups under `src/ability`;
  dynamic prohibition vectors; pending-choice `resume_route` ownership; dynamic
  `RbModMap`/`RbSparseI16`; typed per-unit request in Rust + shared C owner;
  dynamic resolver/queue selection/continuation lists; `rabuka_internal.h`
  header split; dead prototype/duplicate helper cleanup.
- Fixed-capacity state ledgers replaced by owned dynamic vectors.
- Do not reintroduce: pointer-keyed side tables, global relays,
  `SYNC` queue-import-for-PASS hacks, per-card branches, restored
  compact-profile caps/clamps, or weakened tests documenting a gap.
- Anti-goals from master plan §1 also hold: no `step_results` / `ValueRef` /
  `RbStepState`, no piecemeal Flat ISA lowering, no restored deleted code.
