# C Port Master Plan — Active Work Order

> This file is the **active plan only**. Detailed per-commit landing notes live in
> `.workbuddy-ai/memory/` and git history; do not append a changelog paragraph for
> every change here.

## 1. Scope and governing rules

- **Rust is the behavioural oracle. The C port must match Rust's shared mechanisms,
  not emulate symptoms card-by-card.**
- **Never truncate output**; capture runs to files and read them. Never use
  throwaway patch scripts — use exact edits.
- **Tests:** only `cargo test --tests` (Rust) and `cargo test --tests` / C gate as
  documented in `engine_c_wip/TESTING.md`. Never `cargo check` / `cargo build`.
- **C build shell:** devkitPro MSYS2 only:
  `C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd .../engine_c_wip && ..."`.
  Use `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target` and keep
  test caches outside OneDrive.
- **Refactor-first ordering (owner, 2026-12-31): do the structural C
  refactors (P0/P1/P4 below) BEFORE worrying about the remaining divergences
  (P3).** Work down the numbered Refactor queue in §3 first; divergence
  burndown resumes only once that queue is empty (or to fix a regression a
  refactor itself introduced). Do not stop at small surgical patches while
  structural debt remains.
- **Only target shared root causes hitting ≥3 DIVERGED traces** for behavioural work;
  no per-card branches, no restored deleted bad code, no `SYNC` layout hacks.
- **Acceptance for structural slices:** fewer fields/pools/lifetime workarounds/lines;
  code clearer. C gate 60/0 + `make regen-check` + full parity + both soak suites.
  1–4 root-caused regressions are tracked owner-approved debt only when explicitly
  accepted; never add a test-specific branch.
- **Anti-goals:** pointer-keyed side tables, new global relays, fixed-capacity
  truncation, per-card special cases, `step_results`/`ValueRef`/`RbStepState`,
  piecemeal Flat ISA lowering, restoring deleted code.

<!-- AUTO-GENERATED BEGIN: master-baseline -->
## 2. Current measured state (report_s10, `traces_s10`)

Measured from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_s10` (5,748 traces replayed).

| Gate | Result |
|---|---|
| Full trace parity | **5,694 PASS / 54 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**, 0 crashes |
| C host gate (`bash tools/run_all_parallel.sh 4`) | **60 PASSED / 0 RED** |
| `make regen-check` | **PASSED**, `sizeof(GameState) = 33,008 B` (pinned ceiling 2,097,152) |
| Soak | `match_soak` **32/32 PASS**, `multi_match_soak` **20/20 PASS**, 0 crashes |
| Rust oracle gate | 6,551 passed / 0 failed |

Trace buckets:
- `DIVERGED` 54 = genuine C behaviour differences, grouped under §3 P3 below.
- `PARTIAL` 0 / `SETUP_ONLY` 0 — status semantics and harness gaps are in [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md); `blocked_steps=1` inside already-DIVERGED traces.
- Diff metrics: `actions_fail=123`, `ar_mismatch=4`, `sync_bad=37`, `checks_fail=0`, `ops_skipped=0`, `resyncs=124`.
<!-- AUTO-GENERATED END: master-baseline -->

`PARTIAL` / `SETUP_ONLY` were cleared by delta `SYNC` import, direct Rust
entry-point hooks, Rule 12-1 loop protocol, no-op trace suppression, and explicit
`ID <rust_id> <card_no>` bindings.

### Structural foundation already landed (do not redo)

- **Ownership/lifetime:** continuation roots (`deferred_eff`, `resume_eff`,
  `after_look`, `target_selection_eff`) are non-owning views; independent clones
  live in `GameState.effect_arena`; `look.c` parked slots are owned arena clones.
  The inline activation wrapper is arena-owned; stale `queue.cur` is clamped
  before prompts; plain `select` over `live_card_zone` peeks.
- **Prompt-owned payloads:** `RbChoice` owns dynamic strings (`RbI16Vec` /
  `RbStrVec`) and the select/discard/filter/move/draw/look payloads; answering
  seat is `RbChoice.actor` (`session.actor` deleted), deck-placement seat derives
  from `RbChoice.target_player_id` (Rust `position.rs:451-453`).
  `RbResolverDraw`/`RbResolverLook`, dead resolver owner/session/in-flight
  fields and `rb_game_destroy`'s alias-containment pass are gone.
- **Trace harness:** direct Rust entry hooks, typed `ME` movement events + `SH`
  stage hearts, delta `SYNC` import preserving live prompt/queue on matching
  `PD`, Rule 12-1 loop protocol, `ID` bindings, anonymous (`-1`) `ME` energy
  events, and Rust-faithful `needs_dispatch_prefilter`.
- **Live victory / snapshot alignment:** pre-8.3.13 `perf_total_hearts` capture,
  Rust snapshot-lifecycle defaults, full LVD re-entry via Rust's one-shot
  live-success flags + stored verdict reuse, authoritative `SN` import
  preserving only non-serialized C carriers. `SU` is in the default compare mask.
- **Shared-mechanism fixes:** `self_incoherent_member_target` exception in
  `misc.c try_create_target_selection_choice`; Q301
  `pending_success_replacement_return_to_hand` in `live.c` / `move.c`
  (accepted replacement returns concealed to hand; live-victory path waitrooms).

### Known gotchas / guardrails

- `gen_data_cdi.c` is **LIVE on CD-i/Amiga** — never delete it.
- P2/P3 historical rejected experiments: `SYNC` queue/event-log preservation
  variants and per-card patches were measured and rejected; do not re-propose.
- `condition_decoder_gen.rs` / `effect_decoder_gen.rs` are generated; never hand-edit.
- No JSON-reading tests: assert engine behaviour, never pipeline artifacts.

## 3. Active work order (prioritized)

### Refactor queue — do these BEFORE P3 divergence work

Numbered structural refactors still open, in priority order (detailed scope
under each P-section below):

| # | Refactor | Where | Status |
|---:|---|---|---|
| R1 | Delete duplicate rotation executor + typed misc dispatch + delete executor string table | P1 | **Done** (`c911a15f`) |
| R2 | Shrink `include/rabuka.h` to the external surface: move the ~340 src-only prototypes (+ internal-only structs) into `rabuka_internal.h`; delete dead prototypes | P1 | **Done**: 336 src-only prototypes + inline helpers moved to `rabuka_internal.h` (0 dead prototypes found; `rabuka.h` 721→358 declarations, 4,524→4,066 lines) |
| R3 | Split mega-files: `game_state_abilities.c` (4,946), `move.c` (4,872), `misc.c` (3,809), `cost.c` (3,746), `condition.c` (3,588), `live.c` (3,547), `util.c` (3,277), `vm.c` (3,285) | P1 | **Done** (all 8 split, every original mega-file now ≤3,354 lines; 16 new TUs + 4 internal headers; build-list sync ratchet in `make regen-check`): gained-ability store split to `src/core/game_state_gained.c` (`game_state_abilities.c` 4,946→4,638); moved-card evidence + `resolve_moved_cards_source` split to `src/ability/condition/movement_evidence.c` (`condition.c` 3,588→3,219); loop detection / state hashing / Rule 12-1 protocol split to `src/core/game_state_loop.c` (`game_state_abilities.c` 4,638→4,506); zone card access + move/place helpers split to `src/ability/util_zone.c` (`util.c` 3,277→2,673); queue drain entry resolution / cost override block split to `src/core/game_state_ability_process.c` (`game_state_abilities.c` 4,506→3,717); stage-placement choice / deck-top-bottom prompts split to `src/ability/effects/move_stage.c` (`move.c` 4,872→4,543); pay-all-discard / surplus-heart / formation-finalize handlers split to `src/ability/effects/misc_formation.c` (`misc.c` 3,809→3,441); success-zone / replacement choice / re-yell hooks split to `src/turn/live_success.c` (`live.c` 3,547→2,988); state queries / cost / seat resolution / choice context split to `src/core/game_state_queries.c` (`game_state_abilities.c` 3,717→3,097); `resolve_cards_from_source` family + shared `move_internal.h` split to `src/ability/effects/move_sources.c` (`move.c` 4,543→3,997); condition field lookup / comparison / zone-count helpers split to `src/ability/condition/field_lookup.c` (`condition.c` 3,219→2,886); both-target arm dispatch split to `src/ability/effects/misc_both.c` (`misc.c` 3,441→3,178); `execute_move_cards_both` / `execute_selected_cards_from_zone` split to `src/ability/effects/move_execute.c` (`move.c` 3,997→3,603); play-cost reduction / CSV group matchers + `cost_internal.h` split to `src/ability/cost_reduction.c` (`cost.c` 3,746→3,354); ConditionLocals / generated-style condition decoder + `vm_internal.h` split to `src/ability/vm_condition_decode.c` (`vm.c` 3,285→1,827); card-selection prompt construction / stage+zone filters split to `src/ability/effects/move_prompt.c` (`move.c` 4,872→3,006) |
| R4 | Eliminate remaining `effect_arena` deep clones at mutating sites (compound step copies, custom routed effects, look/move card-type overrides, repeat actions) | P1 | **Done**: look/move/state/compound/custom sites already arena-owned or borrowed; deleted the last redundant deep clones (both `for_self`/`for_opponent` arms in `misc.c` now hand the stack-built arm straight to `store_pending_actions`, which deep-clones once). Remaining `rb_effect_deep_clone` calls are independently-owned values (gained abilities, replacement bodies, parked costs, delayed effects, choice options) |
| R5 | Consolidate ungated `fprintf(stderr, ...)` behind the cached debug facility (keep fatal/startup prints) | P1 | **Done** (audit only): all 333 `fprintf(stderr, ...)` sites are either gated (`rb_debug_enabled` / `rb_ability_debug_enabled` / `rb_trace_card_id` / `RB_DEBUG_LOG`) or fatal/startup/overflow/ALLOC_FAIL/test-harness diagnostics that the scope explicitly keeps; no ungated tracing prints remain |
| R6 | Kill remaining answer string round-trips / route flags where a typed `ChoiceResult` payload replaces `strcmp` dispatch; delete duplicate prompt accessors/stale comments | P0 | **Done**: replaced `RbQueueEntry.choice_route_raw[64]` + `strncmp("position_change:opponent:")` with typed `RbRawChoiceRoute`; deleted dead `RbChoiceResult.target/position/heart_colors/heart_types` string fields and their unreachable `atoi`/`rb_stage_area_from_str` fallback arms in `choice_emit.c`; updated stale route comments. Verified on `report_r6b` (5,674/74, C gate 60/0, regen-check, both soaks) |
| R7 | Migrate remaining typed `EffectFilter` payloads + emit a typed per-unit descriptor so C stops re-deriving `per_unit_type`/`location`/`per_unit_heart_colors` strings | P4 | **Done**: unified the duplicated stringly `per_unit_type` dispatch and reduction arithmetic of the inline activation and processed-entry cost paths into one typed `RbPuCostPlan` (`rb_pu_cost_plan` in `cost_reduction.c`, `strcmp` 1,183→1,178); added `RbPerUnitDesc` / `rb_effect_pu_desc` (one typed projection of `per_unit_type`, `location`, `per_unit_source`, `per_unit_mode`, `per_unit_heart_colors`) and migrated score/constant/dynamic/draw/gain chains to it; deleted the dead fixed-capacity `exclude_cards[RB_MAX_ZONE]` scratch from `RbCardFilter` and `LocalCardFilter` (-512 B each). Verified on `report_r9d` (5,674/74, C gate 60/0, regen-check, both soaks) |
| R8 | Migrate C zones/actions/conditions/choices to typed enums where `strcmp` dispatch remains; strings at presentation boundaries only | P4 | **Done**: R8a replaced the 90-arm linear `strcmp(key, ...)` chain in `vm_condition_decode.c` with a sorted typed field-descriptor table (`RbCondWireShape` + `offsetof(ConditionLocals)` slots) and six shared wire-shape readers (80 regular fields via one typed dispatch, 10 exceptional shapes bespoke; `strcmp` 93→4, 1,468→1,066 lines). R8b did the same for `vm.c`'s effect-body decoder: sorted 58-key `RbEffectField` table + binary lookup driving both the filter pre-pass and one typed switch with `offsetof` compound sub-effect slots (`strcmp` 94→27, 1,821→1,764 lines). R8c collapsed `per_unit.c`'s 31 hand-transcribed clause spellings into one sorted `RbPuClause` table + `pu_clause_from_str` (plus a typed `DistinctType` decoder); every tally/score/draw/gain/cost profile now switches on typed clause codes (`strcmp` 52→6). Verified on `report_r8a`/`report_r8b`/`report_r8c` (5,674/74, C gate 60/0, regen-check, both soaks). R8d added typed `rb_condition_route_*` dispatch (`condition/routes.c`, fail-closed on missing/foreign routes) and typed `per_unit_mode` dispatch in `rb_constant_per_unit_units` (`report_r9c`). R8e retired the legacy `strstr(ability->triggers)` keyword gates in favour of typed `Ability.keywords` (`RbKeyword`), replaced the blade-colour, choice-target and trace-effect-type linear `strcmp` chains with sorted binary-lookup descriptor tables, and routed recolour / wait-to-active comparisons through `rb_compare_op` / `cond_ref_compare`; `strcmp` 925→879 (refresh_docs metric). Verified on `report_r9e`/`report_r9f` (5,674/74, C gate 60/0, regen-check, both soaks, tight-profile compile of all changed TUs) |
| R9 | Move `energy.rs` under-member→energy / `empty_area` special-case shapes to canonical parser output; decide the legacy trigger position scan | P4 | **Done**: parser stamps `energy_place_shape` once on every `place_energy_under_member` effect (`cards/ability_extraction/parser_energy.py`, hard gate in `extract_card_abilities.py`); Rust `EnergyPlaceShape` / `engine/src/ability/effects/energy.rs` and C `rb_energy_place_shape_from_str` / `h_place_energy_under_member_impl` dispatch on the typed discriminant and fail closed, deleting all `source`/`destination`/`state_change` shape sniffing (including C's dead `under_member→energy` wait branch). Corpus gates: `energy_place_shape_wire_consistency_test.rs` + `test_parser_stamps.py`. Legacy trigger position scan decided: Rust gates on parser-stamped `Ability.keywords` (`gates.rs`), and `"keywords"` is absent from the ability string table, so C iterates typed `RbKeyword` in `resolver.c` instead of scanning `ability->triggers` text; both gates are no-ops on the corpus exactly like Rust |
| R10 | Retire the corpus-measured fixed-capacity history arrays (`RB_MAX_ZONE 128`, `RB_MAX_RECENTLY_MOVED 64`) for owned growable vectors | P4 | **Done**: retired every fixed-capacity history/zone array embedded on
`GameState` — `RbBag` owns growable `v/n/cap`, and the four `RB_MAX_ZONE`
ledgers plus the `RB_MAX_REVEALED_CARDS` reveal/provenance parallel arrays
collapsed into owned `RbI16Vec` and `RbRevealVec` (`RbRevealSnapVec` for
yell snapshots). `sizeof(GameState)` 33,280→28,944→23,112→21,496→20,240→19,320 B;
verified on `report_r10d`/`report_r10g`/`report_r10b`/`report_r10c`/
`report_r10d2` (5,674/74, C gate 60/0, regen-check, both soaks). Filter
scratch `exclude_cards[RB_MAX_ZONE]` was deleted in R7; legacy `RbFullChoice`
remains for P4 |
| R11 | P0 hygiene ratchet: no zero-caller helpers, no stale deleted-file references, no tombstone essays | P0 | **Done**: deleted 15 zero-caller helpers plus dead setup/live/describe clusters (-1,582 lines; `strcmp` 1,194→1,183); stale comments referencing deleted helpers rewritten. Verified on `report_r11a` (5,674/74, C gate 60/0, regen-check + both soaks) |

P2's full paused-state serializer (optional hardening) is not in the queue —
it does not block parity.

### P0 — Finish prompt/resolver structural cleanup — **DONE**

All four items are landed and verified (R6 / R11 in the §3 queue table carry
the measurements); the hygiene ratchet (item 4) is standing policy.

1. ~~Delete duplicate draw/look/move prompt accessors and stale comments left
   after the payload move onto `RbChoice`.~~ (R6)
2. Retire the legacy stack-local `RbAbilityResolver` struct in
   `choice_internal.h` / `choice_resume.c` where it duplicates GameState/resolver
   state; keep only genuinely per-call context.
   - **Done (do not redo):** legacy struct reduced to per-call scratch
     (1,216 B → 72 B + one dynamic `RbI16Vec`); `selected_cards` collapsed onto
     the single dynamic `GameState.selected_cards` working pool; `answer_indices`
     and the 352-byte `pending_choice` `RbChoice` copy deleted.
     `choice_resolver_cleanup` still owns the per-answer `moved_cards`
     accumulator: it is NOT derivable from canonical selection state (delta
     derivation regressed to 587 DIVERGED) and its exact free timing is
     load-bearing (removing it exposed a dangling read / 19 crashes).
3. Kill remaining answer string round-trips / route flags where a typed
   `ChoiceResult` / route payload can replace `strcmp` dispatch.
4. Keep the dead-code/comment hygiene ratchet: no zero-caller helpers, no stale
   deleted-file references, no tombstone essays.

### P1 — Immutable effect-tree arena (Stage 2 #2) — **LANDED**

- **Done (do not redo):** one process-lifetime printed-ability cache
  (`rb_ability_ref_resolve` / `rb_card_ability_get`) lends `const Ability *`
  views for the match; gained abilities are stable heap objects retired (not
  freed) on clear/remove (Rust `Arc<Ability>` semantics); `rb_ability_cache_clear`
  hooks `rb_unload`/`rb_load`/`rb_load_mem`. Every engine decode/free call site
  borrows from the cache; inline activation folds `modify_cost` into a shallow
  clone. `RbEffectArena` carries a per-root ownership class (deep / node /
  extras): inline activation wrapper, adjusted-cost node, read-only
  deferred/target-selection continuations and `or_card_types` overrides are
  shallow roots via `rb_effect_arena_borrow`; `rb_effect_arena_free` does not
  touch borrowed children/strings. `vm.c` TEMPORARY PROBE instrumentation is gone.
- **Remaining:** none — the last P1 slices were R3 mega-file splits, the R4
  clone audit and the R5 stderr census, all **Done** in the §3 queue table.

### P2 — Trace v3-B paused-state export/import — **PARTIAL/SETUP_ONLY cleared**

- Delta `SYNC` import + direct entry hooks + Rule 12-1 loop protocol brought
  `PARTIAL` 146 → 0 and `SETUP_ONLY` 467 → 0 (`b348beb0`, `traces_delta3`).
- Optional remaining hardening: full ability-queue / resolver serialization in
  `SYNC` so resyncs do not depend on a matching live `PD`. Not blocking parity.

### P3 — Shared-mechanism divergence burndown (≥3 traces per cause) — **after the Refactor queue**

Work queue is the generated boards: `DIVERGENCE_FAMILIES.md` (families),
`MISSING_BLOCKS.md` (AST-shape blocks) and `FAILING_ABILITY_SHEET.md` (one
self-contained entry per DIVERGED trace). The ≥3 rule applies at the
**handler/mechanism** level (same C function / Rust branch), not at the symptom
or card level; triage all traces at once and fan out by handler lane with
`--trace-list` subset replay.

<!-- AUTO-GENERATED BEGIN: master-p3 -->
Measured on `report_s10` on corpus `traces_s10`: **54 DIVERGED**, 48 AST-shape blocks, 7 mechanism families.

| Family | Traces | Share | Top classes |
|---|---:|---:|---|
| `prompt_resume_boundary` | 19 | 35% | prompt_mismatch (17), prompt_options_mismatch (2) |
| `modifier_windows` | 13 | 24% | mod_score_mismatch (4), mod_heart_mismatch (4), mod_blade_mismatch (3) |
| `zone_transfer_ledger` | 13 | 24% | zone_transfer:missing_deck_return (2), zone_transfer:zone_presence_only (2), stage_mismatch (2) |
| `reveal_provenance` | 2 | 4% | reveal_mismatch (2) |
| `energy_ledger` | 2 | 4% | energy_mismatch (2) |
| `phase_flow` | 2 | 4% | phase_mismatch (2) |
| `other` | 3 | 6% | other_delta (2), sync_roundtrip_fail (1) |

Top semantic classes: `prompt_mismatch` (17), `mod_score_mismatch` (4), `mod_heart_mismatch` (4), `mod_blade_mismatch` (3), `zone_transfer:missing_deck_return` (2), `reveal_mismatch` (2).
Top ops: `A resume` (15), `A select` (10), `A process_pending` (8), `A activate` (4), `A advance_phase` (4), `A play` (3).
Top C handler lanes: `src/ability/choice.c` (34), `src/ability/ability_queue.c` (34), `src/core/modifiers.c` (13), `src/ability/effects/move.c` (8), `src/ability/effects/draw.c` (6).
<!-- AUTO-GENERATED END: master-p3 -->

Ranked clusters (see `DIVERGENCE_BURNDOWN_PLAN.md`):
1. **Prompt / phase / resume boundary** — target Rust `choice/` / `resolver.rs`
   prompt construction and resume routes.
2. **Modifier / score / heart / blade windows** — target Rust modifier window
   lifecycle vs C modifiers/score.
3. **Zone-transfer ledger** — target Rust movement ledger
   (`position_change_events`, `turn_area_movements`, `batch_movements`,
   provenance) vs C move pipeline.
4. **Reveal ledger provenance** — target Rust reveal selection/pruning/meta vs C
   `choice_reveal.c`.

### P4 — Parser-owned typed schema (Stage 1/2 #4/#7)

- **Done (do not redo):** Rust owns every closed-set wire vocabulary; C mirrors
  them through `tools/gen_wire_schema.py` into `include/rb_wire_schema_gen.h`
  (12 generated wire families / 211 names), with C-only legacy spellings in one
  explicit generator table and `make regen-check --verify` guarding Rust/C drift.
  This covers the single `RbCoreZone` enum (C's three parallel `ZoneId` mirrors
  deleted), stage-area unification (`STAGE_AREA_WIRE` / `stage_position_index`),
  seat rules (`Seat::from_label`, `Seat::normalize_wire_id`), `CARD_TYPE_WIRE`,
  `rb_per_unit_zone_from_str`, heart-color / effect-state / target-player /
  operator / comparison-type tables, and one `rb_compare_op` core that fails
  closed like Rust's `compare_counts`. C's `RbZone` is a deliberate narrowing of
  `RbCoreZone` (see `ENGINE_COMPLEXITY_REMAINING.md`).
  Also landed: two-sided yell-reveal differential + hidden `CR` ledger,
  state-change `(cause_player, cause_card)` attribution, `depth_first_cutoff`
  in the ordering-prompt producer, typed `RB_ROUTE_OPTIONAL_COST` gate route,
  all corpus-measured fixed caps replaced by owned growable vectors, and
  deletion of `TOMBSTONE` archaeology / dead tracking ledgers.
- **Done (R7/R8):** every item that was listed under "Remaining" here is
  landed and verified — see the R7 / R8 / R9 rows in the §3 queue table:
  typed `EffectFilter` payload interpretation and the `RbPerUnitDesc`
  per-unit descriptor (R7), the typed condition-route / per-unit-mode /
  keyword / descriptor-table migrations with strings kept at presentation
  boundaries (R8a–R8e), and the parser-stamped `energy_place_shape` shapes
  (R9). The Refactor queue is empty; P3 divergence burndown is the next
  active lane.

### P5 — Completion gates (Stage 4)

- Full-match differential record/replay across seeds; zero crashes/leaks/UB.
- 100% unique ability / ability-bearing card coverage with executed passing traces.
- Platform profile builds (console/tight/RB_FEAT_DESC_TEXT=0) + scripted smoke
  tests; CI ratchets for Rust gate → trace regen → C replay, C gate, soak.

## 4. Verification recipe

From repo root, per slice:

```powershell
# C gate + regen (devkitPro MSYS2 shell)
C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && make -j6 all && make regen-check && rm -rf /tmp/rb_test_cache && bash tools/run_all_parallel.sh 4"

# Soak (same shell, after gate cache exists)
C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && RB_TEST_CACHE=/tmp/rb_test_cache RB_SOAK_TIMEOUT=120 bash tools/run_one_suite.sh tests/test_match_soak.c && RB_TEST_CACHE=/tmp/rb_test_cache RB_SOAK_TIMEOUT=120 bash tools/run_one_suite.sh tests/test_multi_match_soak.c"

# Fast family iteration (subset replay, seconds; use while developing a fix)
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_cr1 --trace-list <report>/families/trace_lists/<family>.txt --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/subset_x --threads 4

# Full trace parity (run ALONE; do not race the build/cache; ~40 s)
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_cr1 --limit 0 --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/report_NNN --threads 4
```

Compare `summary.json` status counts and all metric totals against the current
baseline, then refresh all derived docs with the command below (no manual edits
to baseline numbers or generated boards).

### Adding a C source (build files are automated)

`make regen-check` now runs `python3 tools/add_c_source.py --check` as a ratchet
over all 10 build files (host Makefile, Amiga, CD-i app/CDI/probe, Dreamcast,
Genesis, Saturn, Jaguar native/Windows). After adding a new `src/... .c` to the
host `Makefile` `SRC` list, run from repo root:

```
py -3 engine_c_wip/tools/add_c_source.py src/path/to/new.c
py -3 engine_c_wip/tools/add_c_source.py --all   # insert every missing non-omitted source
```

The tool reads the host `SRC` list as canonical, preserves each platform's
format and deliberate omissions (`OMIT` table), and is idempotent. `--check`
fails on any drift so a split cannot land with a stale platform build file.

### How to refresh derived docs

After any parity run, from repo root:

```
py -3 engine_c_wip/tools/refresh_docs.py
```

Defaults to the latest `report_*` directory under
`C:/Users/trios/AppData/Local/Temp/rb_trace_parity/`. Pin a report and/or feed
gate logs with optional flags:

```
py -3 engine_c_wip/tools/refresh_docs.py --report <report_dir> \
    --gate-log <gate.log> --regen-log <regen.log> --soak-log <soak.log> --rust-log <cargo.log>
```

This regenerates `DIVERGENCE_FAMILIES.md`, `MISSING_BLOCKS.md` and
`FAILING_ABILITY_SHEET.md`, and replaces every `AUTO-GENERATED BEGIN/END` block
in the active docs. Never hand-edit those blocks or generated boards; the
generator is deterministic, so rerunning with the same report is a no-op.

**Rust changes** (only when needed): from `engine/`,
`CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`
must stay green (see §2 baseline).

## 5. Definition of Done (full port)

- Rust oracle frozen at recorded commit; trace v3 exports/imports full paused state
  and compares hidden state.
- 1,143/1,143 unique abilities and all ability-bearing cards covered by executed
  passing traces; 0 DIVERGED, 0 real-step PARTIAL, 0 actions_fail, 0 ar_mismatch,
  0 sync_bad, 0 checks_fail.
- Full-match differential replays pass across seed corpus with zero crashes/UB/leaks.
- C gate 60/60 + soak + console profile builds/smoke tests green; CI ratchets wired.
- No pointer-keyed side tables, no fixed-capacity silent truncation, no stringly
  engine dispatch, no continuation scratch/flag duplication, no deep-cloned effect
  trees/pin ledgers; typed schema-generated definitions.

## 6. Companions

- [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md) — measured clusters and
  wave plan (diagnostic atlas, not a card patch queue).
- [DIVERGENCE_FAMILIES.md](DIVERGENCE_FAMILIES.md) — generated mechanism-family
  board (the P3 work queue, ranked by shared root cause).
- [MISSING_BLOCKS.md](MISSING_BLOCKS.md) — all DIVERGED traces grouped by
  (class, symptom, trigger, effect actions, condition types).
- [FAILING_ABILITY_SHEET.md](FAILING_ABILITY_SHEET.md) — one self-contained
  entry per DIVERGED trace (op, ability + text, first diff block, C hints) for
  parallel root-causing.

All three boards and the `AUTO-GENERATED` blocks in the companion docs are
refreshed by `py -3 engine_c_wip/tools/refresh_docs.py` (§4).
- [ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md) — structural debt
  inventory.
- [RUST_SIMPLIFICATION.md](RUST_SIMPLIFICATION.md) — Rust oracle cleanup rules.
- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) — trace
  contract.
- [../engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) — C build tiers/caches.
- `.workbuddy-ai/memory/` — session landing history.
