# Remaining engine structural debt

Structural-debt inventory for the C port, aligned to
[C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md) priorities (P0–P5). This is a
reference inventory, not a second work order: the master plan owns sequencing
and acceptance. A code-measured catalogue of the remaining shit implementations
(the pointer-keyed `rules.c` side table, stringly leaf dispatch, fixed stack
scratch, dead `RbFullChoice`, compiler warnings) is in
[C_ENGINE_SHIT_IMPLEMENTATIONS.md](C_ENGINE_SHIT_IMPLEMENTATIONS.md).

**Ordering (owner, 2026-12-31): the structural refactors listed here (the
numbered R1–R11 Refactor queue in master plan §3) are done BEFORE the
remaining divergence burndown (P3).** Divergence work resumes once that queue
is empty, or to fix a regression a refactor introduced.

<!-- AUTO-GENERATED BEGIN: complexity-baseline -->
Current measured baseline (`report_rz2` on corpus `traces_20270101_090335_28372`): full trace parity **5,704 PASS / 41 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**, 0 crashes; C host gate **60/0**; `make regen-check` PASSED (`sizeof(GameState) = 16,664 B`, ceiling 2,097,152); `match_soak` 32/32 PASS and `multi_match_soak` 20/20 PASS; Rust oracle gate **6,531/0**.
<!-- AUTO-GENERATED END: complexity-baseline -->

| Priority | Area | Status |
|---|---|---|
| P0 | Prompt/resolver structural cleanup | Done (per-call scratch + hygiene ratchet) |
| P1 | Immutable effect-tree arena | Done (R3 mega-file splits, R4 clone audit, R5 stderr census) |
| P2 | Trace v3-B paused-state export/import | Delta `SYNC` + direct hooks landed; PARTIAL/SETUP_ONLY 0 |
<!-- AUTO-GENERATED BEGIN: complexity-p3 -->
| P3 | Shared-mechanism divergence burndown | Ongoing (41 DIVERGED) |
<!-- AUTO-GENERATED END: complexity-p3 -->
| P4 | Parser-owned typed schema + stringly dispatch | R7/R8/R9 done (typed descriptors, route dispatch, keyword gates, parser-stamped `energy_place_shape`) |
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

**Done (do not redo):** the legacy struct is retired to genuine per-call scratch
(1,216 B → 72 B + one dynamic `RbI16Vec`): `selected_cards` collapsed onto
`GameState.selected_cards`, `answer_indices` replaced by direct
`RbAnswerCtx` → reveal-handler passing, and the 352-byte `pending_choice`
`RbChoice` copy replaced by two scalars. `choice_resolver_cleanup` retains the
per-answer `moved_cards` accumulator — NOT derivable from canonical selection
state (delta derivation regressed to 587 DIVERGED), and its exact free timing is
load-bearing (removing it changed malloc reuse and exposed a dangling read /
19 crashes). Duplicate prompt payload structs and answer string round-trips are
gone (typed `RbChoiceResult` dispatch).

**Outstanding:** hygiene ratchet only — no zero-caller helpers, no stale
deleted-file references (old `choice.c` monolith comments), no tombstone essays.

## P1 — Immutable effect-tree arena

**Partly landed (do not redo):** one process-lifetime printed-ability cache lends
borrowed `const Ability *` views; gained abilities are stable heap objects
retired on clear/remove (Rust `Arc<Ability>` semantics); `RbResolverTrees` holds
borrowed pointers; entry decode cache and `detached_trees` deleted; inline
activation folds `modify_cost` into a shallow clone. `RbEffectArena` carries a
per-root ownership class (deep / node / extras) with shallow `rb_effect_arena_borrow`
roots for the inline activation wrapper, adjusted-cost node, read-only
continuations and `or_card_types` overrides; `rb_effect_arena_free` never touches
borrowed children/strings. `vm.c` TEMPORARY PROBE instrumentation is removed.

**Done (R3–R5):** all eight mega-files split (16 TUs + 4 internal headers,
build-list sync ratchet in `make regen-check`); the remaining redundant deep
clones at mutating sites deleted (independent owned values keep their clones);
all 333 `fprintf(stderr, ...)` sites audited — gated or fatal/startup/overflow
diagnostics only. Remaining `rb_effect_deep_clone` calls are independently-owned
values (gained abilities, replacement bodies, parked costs, delayed effects,
choice options).

## P2 — Trace v3-B paused-state export/import

**Done:** trace v3-A hidden ledgers (`RC` heart-recolour conversions, `WI`
wait-immunity members, `AI` ability invalidations, `SN` performance snapshots
including per-colour surplus, `TE` temporary-effect revert ledger) are exported
from Rust and imported authoritatively by C. Delta `SYNC` import preserves C's
live prompt / queue / resolver when the live `PD` matches Rust's, direct Rust
entry hooks cover previously untraced `GameState`/`TurnEngine` calls, Rule 12-1
loop protocol is ported, `Trace::flush` suppresses no-op traces, and `ID` /
`ME` / `SH` imports close identity and anonymous-energy gaps. Result:
`PARTIAL 146 → 0`, `SETUP_ONLY 467 → 0`.

**Remaining optional hardening:** a full paused-state serializer (`SYNC` carrying
ability queue entries, `pending_actions`, resolver state, queue index) so C can
resync without a matching live `PD`. Not blocking parity.

## P3 — Shared-mechanism divergence burndown (≥3 traces per cause)

Current counts and ranked families are auto-generated in
[C_PORT_MASTER_PLAN.md §3 P3](C_PORT_MASTER_PLAN.md); diagnostic clusters live in
[DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md). The four mechanism
lanes are prompt/phase/resume boundary, modifier/score/heart/blade windows,
zone-transfer ledger, and reveal ledger provenance.

Tracked debt: 4 PASS→DIVERGED regressions from `eb35653d` (`session.actor`
removal) are accepted known debt to fix via the shared seat mechanism, never
per-card branches.

## P4 — Parser-owned typed schema, fixed caps and stringly dispatch

**Done (do not redo):** typed effect-extras accessors (generated) with zero
literal lookups under `src/ability`; dynamic prohibition vectors, `RbModMap` /
`RbSparseI16`, resolver/queue selection/continuation lists and `selected_cards`
working pool; `rabuka_internal.h` header split; Rust-owned closed-set wire
vocabularies generated into `include/rb_wire_schema_gen.h` (9 families / 177
names) with `make regen-check --verify` guarding Rust/C drift — single
`RbCoreZone` enum, `STAGE_AREA_WIRE` / `stage_position_index`, `Seat::from_label`
+ `Seat::normalize_wire_id`, `CARD_TYPE_WIRE`, `rb_per_unit_zone_from_str`,
heart-color / effect-state / target-player / operator / comparison tables, one
`rb_compare_op` core failing closed like Rust's `compare_counts`, and
`rb_cond_zone_from_str` folding 7 legacy spellings onto canonical zones.
Also landed: `CR` hidden yell-reveal ledger + two-sided differential in
`condition/location.c`, `(cause_player, cause_card)` attribution in
`GameState.recently_state_changed` (`eval_state_change` reads the recorded cause
because synthetic `activating_card` ids have no zone), `depth_first_cutoff` in
`rb_queue_try_auto_order_prompt`, typed `RB_ROUTE_OPTIONAL_COST`, deletion of
76 `TOMBSTONE` blocks and dead reset-only tracking ledgers, and replacement of
**all corpus-measured fixed caps** by owned growable vectors (`temp_effects`,
`delayed_gained_effects`, `ability_invalidations`, gained-ability slots,
`mods.recolour` conversions/sources, `queue.use_keys`/`use_counts`,
`perf_need_heart_union`, `replacement_effects`, `GainTargets.blade/heart`,
`RB_LOOK_POOL_CAP`, `RB_QUEUE_DEPTH` / `RB_MAX_AUTO_ABILITY_OPTIONS`,
`RB_TRIGGER_SEEN_MAX`, `RB_MAX_ACTIVATED_THIS_TURN`, prohibition lists).
Load-bearing invariant: because `rb_queue_reserve_entries` `realloc` moves the
entry stack, entry pointers are re-derived by index after every enqueue-capable
call in the drain loop, `pca_resolve_entry` and the choice-resume completion
tail (omitting any of these caused use-after-realloc regressions).
The `state_effects` suite pushes past the old caps and asserts
`rb_game_destroy` frees/zeroes them.

**Done (R7–R9):**

- Typed `ConditionRoute` / `PerUnitMode` dispatch (generated wire families +
  `condition/routes.c` fail-closed route dispatch + typed constant-chain mode
  dispatch).
- `RbPerUnitDesc` / `rb_effect_pu_desc`: one typed projection of
  `per_unit_type`, `location`, `per_unit_source`, `per_unit_mode` and
  `per_unit_heart_colors`, consumed by the score/constant/dynamic/draw/gain
  chains instead of re-deriving strings at each evaluation.
- Legacy trigger position scan resolved: Rust gates on parser-stamped
  `Ability.keywords` (`gates.rs`), absent from the corpus wire, so C now
  iterates typed `RbKeyword` instead of `strstr(ability->triggers)`.
- Sorted binary-lookup descriptor tables for blade colour, choice target kind
  and trace effect type; unified `rb_compare_op` comparison core;
  `strcmp` 925 → 879 (refresh_docs metric; strings now live at presentation/debug boundaries and
  generic wire-key lookup).
- Parser-stamped `energy_place_shape`
  (`cards/ability_extraction/parser_energy.py` → `EnergyPlaceShape` →
  `rb_energy_place_shape_from_str`) replaces all `source`/`destination`/
  `state_change` shape sniffing in `engine/src/ability/effects/energy.rs` and
  C's `h_place_energy_under_member_impl`; both engines fail closed on a
  missing or unknown shape, and C's dead `under_member→energy` wait branch is
  deleted.

**Outstanding fixed-capacity storage:** none corpus-measured. Every
`RB_MAX_ZONE` / `RB_MAX_RECENTLY_MOVED` history array and the filter scratch
`exclude_cards[RB_MAX_ZONE]` are retired; true rules bounds (stage 3, live 3,
deck 60, energy 12) are not debt.

<!-- AUTO-GENERATED BEGIN: complexity-observability -->
Measured on the current `engine_c_wip` tree: 75 C/H files under `src/` plus 12 headers under `include/`; 107,293 lines in `src/`; 334 `fprintf(stderr, ...)` sites; 1,228 `strcmp(` call sites; `sizeof(GameState) = 16,664 B` (`make regen-check`).
<!-- AUTO-GENERATED END: complexity-observability -->

Largest C units include `src/core/bytecode_blob.c`, `src/ability/effects/move.c`,
`src/core/game_state_abilities.c`, `src/ability/effects/misc.c`, `src/ability/cost.c`,
`src/ability/condition.c`, `src/ability/vm.c` and `src/turn/live.c`. Shrink
`include/rabuka.h` to the external surface only.

## Observability and diagnostics

A 26-line enclosing-scope census shows only ~10 truly bare `fprintf(stderr, ...)`
sites, mostly fatal-error, test-harness or server-startup messages. Diagnostic
trace prints are already gated behind `rb_debug_enabled("RB_MOVE_DEBUG")` or
`rb_ability_debug_enabled()`. Keep fatal/startup prints unconditional; gate any
remaining diagnostic print behind the cached debug facility rather than adding
new raw `stderr` writes.

`RbZone` (8-value movement-side projection in `rabuka.h`) is a deliberate
narrowing of `RbCoreZone`, not a third zone vocabulary: `rb_zone_of_str`
explicitly refuses `deck_bottom` / `energy_deck` instead of misplacing them,
and `rb_zone_id_to_movement_zone` / `appearance_source_zone_id` are the two
load-bearing conversion edges pinned by `test_audit_zones.c` and
`test_position_and_source.c`. Do not collapse it without replacing those
narrowing rules and their tests.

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
