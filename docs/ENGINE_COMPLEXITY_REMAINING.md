# Remaining engine structural debt

Structural-debt inventory for the C port, aligned to
[C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md) priorities (P0–P5). This is a
reference inventory, not a second work order: the master plan owns sequencing
and acceptance.

Current measured baseline (2026-12-30, `traces_cr1` / `report_sc1`):
full trace parity **5,605 PASS / 136 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**,
0 crashes; C host gate **60/0**; `make regen-check` PASS;
`sizeof(GameState) = 33,008 B` after `cc5db761` (was 55,056 B);
`match_soak` 32/32 and
`multi_match_soak` 20/20; Rust oracle gate **6,531/0**.

| Priority | Area | Status |
|---|---|---|
| P0 | Prompt/resolver structural cleanup | Struct retired to per-call scratch; hygiene ratchet remains |
| P1 | Immutable effect-tree arena | Partly landed |
| P2 | Trace v3-B paused-state export/import | Delta `SYNC` + direct hooks landed; PARTIAL/SETUP_ONLY 0 |
| P3 | Shared-mechanism divergence burndown | Ongoing (136 DIVERGED) |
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

**Landed (`ce954e24`, `af7105d7`, `8f7ebdb3`, `a8009ec5`):** the legacy struct
is retired to genuine per-call scratch (1,216 B -> 72 B + one dynamic
`RbI16Vec`): 7 dead fields and three 64-entry arrays deleted; `selected_cards`
collapsed onto the single dynamic `GameState.selected_cards` pool (deleting
`publish_selected_cards` + 7 call sites and the shadow-copy carry loop);
`rb_selection_enter` persists the working pool even when `owner == idx`;
`answer_indices` deleted in favour of passing `(answer_ids, n_answer_ids)`
directly to the reveal handler; and the 352-byte `pending_choice` `RbChoice`
copy replaced by two scalar facts. `choice_resolver_cleanup` retains the
per-answer `moved_cards` accumulator (measured as NOT derivable from the
canonical `RbResolverState.selection.moved_cards` — delta derivation regressed
to 587 DIVERGED); removing the cleanup changed malloc reuse timing and exposed
a latent dangling read (19 crashes), so its exact free timing is load-bearing.
Duplicate draw/look/move prompt payload structs and answer string round-trips
were already removed (`ddbcd67d`; typed `RbChoiceResult` dispatch).

**Outstanding:** hygiene ratchet only — no zero-caller helpers, no stale
deleted-file references (old `choice.c` monolith comments), no tombstone essays.

## P1 — Immutable effect-tree arena

**Partly landed (2026-12-30):** immutable per-match `RbAbilityStore` decodes each
printed bytecode ability once; borrowed `const Ability *` views replace decode/free
loops across GameState-aware call-sites; gained abilities are stable heap objects
retired on clear/remove; `RbResolverTrees` holds borrowed pointers; entry decode
  cache and `detached_trees` deleted; inline activation folds modify_cost into a
  shallow clone. Process-lifetime cache unification (2026-12-30): deleted the
  duplicate per-match `RbAbilityStore` (−24 B GameState), removed the dead
  `GameState *` argument from `rb_card_ability_get`, and migrated all remaining
  engine one-shot decode/free loops (`card_identity_ability_matches`,
  `local_any_trigger_prefix`, `rb_card_fires_on_opponent_effects`,
  `rb_has_cannot_baton_touch_protection`, `test_ability_index_for_trigger`,
  `rb_ability_flags`) onto borrowed views; vm.c TEMPORARY PROBE instrumentation
  removed. Remaining scope: `effect_arena` still deep-clones parked
  continuations/overrides; split mega-files; consolidate ungated stderr prints.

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

**Landed (2026-12-30, stage-area unification):** one Rust-owned
`STAGE_AREA_WIRE` / `stage_position_index` in `engine/src/core/types.rs` now
serves every Rust stage-area decoder (`MemberArea::from_str`,
`check_effect_position`, condition/activation position gates) and replaces the
redundant `ZoneId::StageCenter/StageLeft/StageRight` variants with
`ZoneId::Stage`. `tools/gen_wire_schema.py` generates the three C views
(`rb_stage_area_from_str`, `rb_stage_area_compat_from_str`,
`rb_stage_side_from_str`) from that same table, replacing ~40 scattered C
`strcmp` position chains; C-only legacy spellings stay in one explicit
generator list. Zero parity status/metric changes.

**Landed (2026-12-30):** `tools/gen_wire_schema.py` generates 6 closed-set
`*_from_str` families (142 wire names), the 3 stage-area decoders and the
canonical `rb_core_zone_to_str` switch from the Rust wire vocabularies into
`include/rb_wire_schema_gen.h`; `enums.c` dropped all hand-transcribed `strcmp`
arms and `src/core/data.c` lost its 29-row `rb_zone_names` + 4-row alias table
and linear scans (`424cadc0`). `regen-check` verifies the generated header.

**Landed (2026-12-30, `bf65f386`):** Rust's hidden-on-SYNC vocabulary gained
`CR` (per-seat yell-reveal counts), imported by `trace_replay.c`, and C's
`condition/location.c` mirrors Rust's two-sided yell-reveal differential for
`comparison_target=opponent` with no `count`. Cleared 3 DIVERGED traces with
zero regressions (5,601 PASS / 140 DIVERGED, `report_cr1`). `01e9ce3e` also
replaced two deep `rb_effect_arena_clone` calls with shallow
`rb_effect_arena_borrow` roots for `or_card_types` overrides.

**Landed (2026-12-30, `4a9e9688`):** C's three parallel zone enums
(`RbCoreZone`, `RbZoneId`, `RbAbilityZone`) and their 3 decoders / 3 encoders
collapsed onto Rust's single `ZoneId` -> `RbCoreZone` with generated
`rb_core_zone_from_str` / `rb_core_zone_to_str`. Deleted `rb_ability_zone_pairs`,
`rb_zone_id_from_ability_zone`, `rb_zone_id_to_ability_zone`, and duplicate
`rb_zone_equivalent`; one `rb_core_zone_equivalent` mirrors
`ZoneId::equivalent`. Net −346 lines; zero parity status/metric changes.

**Landed (2026-12-30, `a04c7d0f`):** `GameState.recently_state_changed` now
carries Rust's `(cause_player, cause_card)` pair beside each `(cid, from, to)`
window entry (`state_changes.rs:160-199`), written through one shared
`rb_state_change_cause_player` helper and imported from hidden `RS` on `SYNC`.
`eval_state_change`'s primary scan reads the recorded cause directly instead of
inferring a player from the cause card's zone (standalone synthetic
`activating_card` ids have no zone). 4 `DIVERGED -> PASS`, 0 regressions
(5,605 PASS / 136 DIVERGED, `report_sc1`).

**Landed (2026-12-30, `a75bb916`):** deleted the duplicate `RbCondZoneKind`
enum (24 enumerators) and its 28-rule `rb_cond_zone_kind` decoder. One
`rb_cond_zone_from_str` runs the generated `RbCoreZone` table plus the 7 legacy
condition spellings outside Rust's `ZoneId::from_str`, folding each onto the
exact canonical zone it already shared. All 139 `RB_CZ_*` sites migrated; two
now-dead fallback branches in `count_in_zone`/`zone_ids` and ~20 redundant zone
OR clauses deleted. Net −51 lines; identical parity status and metric totals
(`report_zk2` vs `report_sc1`).

**Landed (2026-12-30, `cce90603`, `a8dad08f`, `a1db374b`, `6466e1b4`,
`252f7b93`, `9c9c0dfe`):** every closed-set C wire encoder is now generated
from Rust (`rb_action_type_to_str`, `rb_target_player_to_str`,
`rb_operator_to_str`, `rb_effect_card_type_as_str`, `rb_effect_state_as_str`);
`enums.c` retains only the irregular human-facing `rb_action_type_label`.
`RbCondOpKind` (11 enumerators) and its four duplicated comparison switches
collapsed onto Rust's `compare_with_operator` spelling table
(`RbCompareOp` + generated `rb_compare_op_from_str`) and one `rb_compare_op`
core; C's `compare_counts_op`, `rb_compare_counts` and `rb_cost_threshold_met`
now fail closed like Rust's `compare_counts`. `rb_cond_cmp_type` delegates to
generated `rb_comparison_type_from_str` from Rust `ComparisonType::from_str`;
`cannot_place` uses one `rb_cond_zone_from_str`-backed zone matcher. Nine
generated wire families / 159 names; zero parity status/metric changes
(`report_cmp3` vs `report_sc1`).

**Landed (2026-12-30, `report_pu2_can`):** `rb_per_unit_zone_from_str` is
generated from Rust `ability/util/per_unit.rs::per_unit_zone` with C-only
legacy per-unit spellings in one explicit generator table, returning the same
`RbCoreZone` vocabulary. `per_unit.c` deleted its ad-hoc `pu_unit_zone`
string table and switched all six zone→pool dispatchers to typed zone codes
(−21 `strcmp`, −15 `rb_core_zone_is` string lookups). Now 9 generated wire
families / 177 names. Parity status, metric totals and the exact 136-trace
DIVERGED set unchanged (`report_pu2_can` vs `report_cmp5`).

**Landed (2026-12-30, `d434fd4f`, `report_seat1`):** seat-string dispatch is
now Rust-owned. `core/player.rs::Seat` gained the two canonical rules
`Seat::from_label` (exact `"p1"`/`"p2"` + ASCII-case-insensitive `"player1"`/`"player2"`,
else `None`) and `Seat::normalize_wire_id` (exact `"player1"`->`"p1"`,
`"player2"`->`"p2"`, else pass-through). All duplicated Rust parsers in
`core/game_state`, `abilities/{mod,choice,queue}`, `ability/util/cost.rs`,
`core/runtime_flags.rs` and `bot/observation.rs` now delegate to them.
`tools/gen_wire_schema.py` generates `rb_seat_from_label` and
`rb_seat_normalize_wire_id` into `rb_wire_schema_gen.h`, collapsing 38 C
`strcmp` seat-dispatch sites across 10 files to 0. Rust gate 6,531/0; C gate
60/0; both soaks; canonical parity `report_seat1` identical in status, metrics
and 136-trace DIVERGED set to `report_cut1`.

**Landed (2026-12-30, `e6bf9abb`, `report_ct1`):** card-type spelling is
Rust-owned via `core/card/data.rs::CARD_TYPE_WIRE`; `CardType` and
`EffectCardType` both derive their `from_str`/`as_str` from it. C's generated
`rb_effect_card_type_from_str` / `rb_effect_card_type_as_str` /
`rb_effect_card_type_is` replace 70 `strcmp` card-type dispatch sites across
19 C files. Rust gate 6,531/0, C gate 60/0, both soaks, canonical parity
identical to `report_seat1`.

**Landed (2026-12-30, `72392837`, `04788975`, `6ae001b3`, `94fa3851`,
`05bdf4f0`, `2953c10c`):** P0 tombstone archaeology removed (76 blocks, ~730
lines, plus one stale prototype restored for a live call site); pay/skip gate
route typed; four dead reset-only tracking ledgers deleted (−272 B
`sizeof(GameState)`). `tools/gen_wire_schema.py` now generates
`rb_target_player_is`, `rb_heart_color_from_str`, `rb_heart_name_to_index`,
`rb_effect_state_from_str` and `rb_effect_state_is` from Rust's
`TargetPlayer`, `heart_color_table!` and `EffectState`; ~220 `strcmp` dispatch
sites migrated across 25 C files (`strcmp(` total ~2,100 → 1,224). Rust gate
untouched (no Rust changes); C gate 60/0, regen-check PASS, both soaks PASS,
canonical parity identical in status, metrics and DIVERGED set.

**Outstanding schema work:**

- Move `energy.rs` under-member→energy / empty_area special-case shapes to
  canonical parser output.
- Decide legitimate use of legacy trigger position scan (corpus has no
  position words currently).
- Emit a typed per-unit descriptor so C stops re-deriving `per_unit_type` /
  `location` / `per_unit_heart_colors` strings (the zone half is now typed;
  pseudo-zones and effect-filter strings remain).
- Migrate C zones/actions/conditions/choices to typed enums where `strcmp`
  dispatch remains; keep strings at presentation boundaries only.

**Outstanding fixed-capacity storage** (corpus-measured limits, not rules
bounds): `RB_MAX_ZONE 128` / `RB_MAX_RECENTLY_MOVED 64` history arrays
(`look_tx.reveal_ids`, `cannot_active_cards` and `card_appearance_source_*`
retired in `17394bce` / `cc5db761`).
True rules bounds (stage 3, live 3, deck 60, energy 12) are not debt.

**Landed (2026-12-30, `582c1dc1`, `8fb953b5`, `32b7e709`, `92d92c19`):** all
four earlier corpus-measured caps are retired in favour of owned growable
storage: `GainTargets.blade/heart` (`RbI16Vec`, `misc.c`), `RB_MISC_MAX_TARGETS`
scratch arrays, `RB_LOOK_POOL_CAP 64` (`RbLookPool.cards` `RbI16Vec`), and
`RB_QUEUE_DEPTH 12` / `RB_MAX_AUTO_ABILITY_OPTIONS` (the ability queue entry
stack is now `rb_queue_reserve_entries`-grown, auto-ability option arrays are
sized by `g->queue.n_entries`). Because `realloc` moves the entry stack, entry
pointers are re-derived by index after every enqueue-capable call in the drain
loop, `pca_resolve_entry`, and the choice-resume completion tail; those three
sites were use-after-realloc bugs that caused a non-deterministic single-trace
parity regression before the fix. C gate 60/0, regen-check PASS
(`sizeof(GameState)` 34,616 B), both soaks PASS, two consecutive full parity
runs at 5,605 PASS / 136 DIVERGED with identical metrics and DIVERGED set.

**Landed (2026-12-30, `24fc1b6f` + current):** two corpus-measured caps retired
in favour of owned growable storage: `RB_TRIGGER_SEEN_MAX 64` (the per-scan
trigger dedupe in `turn/triggers.c` is now a growable vector) and
`RB_MAX_ACTIVATED_THIS_TURN 64` (`GameState.cards_activated_this_turn` is now
an owned `RbI16Vec`; the AH ledger writer pushes through `rb_i16vec_push`, and
`rb_game_destroy` frees it). C gate 60/0, regen-check PASS (`sizeof(GameState)`
54,664 B), both soaks PASS, canonical parity identical to `report_ct1` in
status, metrics and row-by-row DIVERGED set.

**Code-size/dispatch measurements** (current tree): 75 C/H files under `src/`
plus 11 headers under `include/`; ~104k lines in `src/`; `include/rabuka.h`
4,180 lines; `include/rabuka_internal.h` 930 lines; generated
`include/rb_effect_extras.h` 2,481 lines. Largest C units include
`src/core/game_state_abilities.c` 4,672, `src/ability/effects/move.c` 4,721,
`src/core/bytecode_blob.c` 7,004, `src/ability/effects/misc.c` 3,629,
`src/ability/cost.c` 3,545, `src/ability/condition.c` 3,491,
`src/ability/vm.c` 3,277, `src/turn/live.c` 3,254. 1,224 `strcmp(` call
sites in `src/`. Shrink `rabuka.h` to the external surface only.

## Observability and diagnostics

332 `fprintf(stderr, ...)` sites remain across `src/`; a 26-line enclosing-scope
census shows only ~10 truly bare, of which most are fatal-error, test-harness
or server-startup messages. The diagnostic trace prints are already gated
behind `rb_debug_enabled("RB_MOVE_DEBUG")` or `rb_ability_debug_enabled()`.
Keep fatal/startup prints unconditional; gate any remaining diagnostic print
behind the cached debug facility rather than adding new raw `stderr` writes.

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
