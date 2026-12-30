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
- **Only target shared root causes hitting ≥3 DIVERGED traces** for behavioural work;
  no per-card branches, no restored deleted bad code, no `SYNC` layout hacks.
- **Acceptance for structural slices:** fewer fields/pools/lifetime workarounds/lines;
  code clearer. C gate 60/0 + `make regen-check` + full parity + both soak suites.
  1–4 root-caused regressions are tracked owner-approved debt only when explicitly
  accepted; never add a test-specific branch.
- **Anti-goals:** pointer-keyed side tables, new global relays, fixed-capacity
  truncation, per-card special cases, `step_results`/`ValueRef`/`RbStepState`,
  piecemeal Flat ISA lowering, restoring deleted code.

## 2. Current measured state (2026-12-31, `traces_cr1` / `report_b8`)

| Gate | Result |
|---|---|
| Full trace parity (`traces_cr1`, `report_b8`, 5,741 files) | **5,642 PASS / 99 DIVERGED / 0 PARTIAL / 0 SETUP_ONLY**, 0 crashes |
| C host gate (`bash tools/run_all_parallel.sh 4`) | **60 PASSED / 0 RED** |
| `make regen-check` | **PASSED**, `sizeof(GameState) = 33,008 B` (pinned ceiling 2,097,152) |
| Soak | `match_soak` **32/32 PASS**, `multi_match_soak` **20/20 PASS**, 0 crashes |
| Rust oracle gate | 6,531 passed / 0 failed |

Trace buckets:
- `DIVERGED` 99 = genuine C behaviour differences, grouped under §3 P3 below.
- `PARTIAL` **0** / `SETUP_ONLY` **0** — cleared by delta `SYNC` import, direct
  Rust entry-point hooks, Rule 12-1 loop protocol, no-op trace suppression, and
  explicit `ID <rust_id> <card_no>` bindings. `blocked_steps=4` remains inside
  already-DIVERGED traces.

### Recently landed structural foundation (do not redo)

- **Slice 1:** continuation roots (`deferred_eff`, `resume_eff`, `after_look`,
  `target_selection_eff`) are non-owning views; independent clones go through
  `GameState.effect_arena`; `rb_game_destroy`'s alias-containment pass deleted.
- **Slice 2:** `RbChoice` fixed arrays replaced with owned dynamic strings and
  `RbI16Vec`/`RbStrVec`; lifecycle in `src/ability/types.c`.
- **Slice 3:** `look.c` parked select/follow-up/or_parent slots are owned arena
  clones (shared with resolver views).
- **Soak green:** inline activation wrapper arena-owned (fixed UAF); stale
  `queue.cur` clamped before prompts; plain `select` over `live_card_zone` peeks.
- **Prompt-owned payload cleanup:** `is_select_action`, `discard_order_any`,
  filter group/heart, move destination/state/order/allow_occupied, draw payload
  (`draw_count`/`target`/`source`/`dest`/`ctype`/`self_id`) and
  `look_owner`/`after_look` live on `RbChoice` (`b6890146`, `ddbcd67d`);
  `RbResolverDraw`/`RbResolverLook` structs deleted; dead resolver
  owner/session/in-flight fields deleted; `session.actor` deleted (answering
  seat is `RbChoice.actor`; deck-placement seat now derives from
  `RbChoice.target_player_id` like Rust `position.rs:451-453`).
- **Hygiene:** dead public/static functions, file-local `extern rb_*`, direct
  `RB_TRACE_CARD` getenvs, stale platform source lists, tombstones and stale
  `choice.c` comments are eliminated/being eliminated. `gen_data_cdi.c` is LIVE on
  CD-i/Amiga — never delete.
- **Trace parity harness (`9eb869a6`, `b348beb0`, and current):** direct Rust
  entry hooks (`scan_auto`, `scan_live_start`, `scan_live_success`, `check_timing`,
  `resume_with_choice`, `move_live_success`, `advance_phase`, `record_boundary`),
  typed `ME` movement events + `SH` stage hearts, delta `SYNC` import preserving
  live prompt/queue on matching `PD`, Rule 12-1 loop protocol, `ID` identity
  bindings, anonymous (`-1`) `ME` energy events, and Rust-faithful
  `needs_dispatch_prefilter` alignment. 31 root-caused DIVERGED traces cleared
  with 0 regressions.
- **Live victory / snapshot alignment (`2026-12-30`):** pre-8.3.13
  `perf_total_hearts` capture, Rust snapshot-lifecycle defaults with raw
  allocations carried until populate/finalize, full LVD re-entry via Rust's
  one-shot live-success flags + stored verdict reuse, and authoritative SN
  import preserving only non-serialized C carriers. SU promoted into the default
  compare mask (zero new diffs); `SN` new divergences 388 → 17. Baseline
  5,571 PASS / 170 DIVERGED; C gate 60/0, regen-check PASS, both soaks PASS.
- **Shared-mechanism fixes (`2026-12-30`, twice):**
  - `misc.c try_create_target_selection_choice`: restored Rust's
    `self_incoherent_member_target` exception (`!activating_is_member &&
    card_type == member_card`), so a live card's 「メンバー1人」 with
    `target:self`/per_unit now opens the stage SelectCard prompt instead of
    auto-picking; 177 → 176.
  - Q301 success-zone replacement (`live.c` / `move.c`): new
    `pending_success_replacement_return_to_hand` flag set from
    `revealed_from_hand` / hand / revealed_cards source in
    `rb_move_maybe_prompt_success_replacement`; an accepted replacement
    returns the replaced card concealed to hand instead of the waitroom
    (live-victory path still waitrooms); 176 → 170. `move_cards` test updated
    to Rust's Q301 expectation.

### Known gotchas

- P2/P3 historical rejected experiments: `SYNC` queue/event-log preservation
  variants and per-card patches were measured and rejected; do not re-propose.
- `condition_decoder_gen.rs` / `effect_decoder_gen.rs` are generated; never hand-edit.
- No JSON-reading tests: assert engine behaviour, never pipeline artifacts.

## 3. Active work order (prioritized)

### P0 — Finish prompt/resolver structural cleanup

1. Delete duplicate draw/look/move prompt accessors and stale comments left
   after the payload move onto `RbChoice`.
2. Retire the legacy stack-local `RbAbilityResolver` struct in
   `choice_internal.h` / `choice_resume.c` where it duplicates GameState/resolver
   state; keep only genuinely per-call context.
   - **Landed (`ce954e24`, `af7105d7`, `8f7ebdb3`, `a8009ec5`):** retired the
     legacy struct down to genuine per-call scratch (1,216 B -> 72 B + one
     dynamic `RbI16Vec`): deleted 7 dead fields and the three 64-entry scratch
     arrays, collapsed `selected_cards` onto the single dynamic
     `GameState.selected_cards` working pool via `choice_sel_n` /
     `choice_sel_at` / `choice_selected_push` (dedup at the write boundary),
     deleted `publish_selected_cards` + its 7 call sites + the shadow-copy carry
     loop, and made `rb_selection_enter` persist the working pool even when
     `owner == idx`. Then deleted `answer_indices` (multi-index answers pass
     directly from `RbAnswerCtx` to the reveal handler) and the 352-byte
     `pending_choice` `RbChoice` copy (two scalar facts in its place).
     `choice_resolver_cleanup` retains ownership of the distinct per-answer
     `moved_cards` accumulator, which cannot be derived from the canonical
     `RbResolverState.selection.moved_cards`. Duplicate draw/look/move prompt
     accessors and answer string round-trips are already gone (`ddbcd67d`,
     typed `RbChoiceResult` dispatch).
3. Kill remaining answer string round-trips / route flags where a typed
   `ChoiceResult` / route payload can replace `strcmp` dispatch.
4. Keep the dead-code/comment hygiene ratchet: no zero-caller helpers, no stale
   deleted-file references, no tombstone essays.

### P1 — Immutable effect-tree arena (Stage 2 #2) — **PARTLY LANDED**

- Landed `ac0312c7` / `f3bb5634` / `98f0f7d2`: immutable per-match `RbAbilityStore`
  (`rb_ability_store_get` / `rb_card_ability_get`) decodes each printed bytecode
  ability once and lends `const Ability *` for the match; gained abilities are
  stable heap objects retired (not freed) on clear/remove so borrowed views
  survive (Rust `Arc<Ability>` semantics). `RbResolverTrees` now holds borrowed
  activation/cont pointers; entry decode cache and `detached_trees` are gone.
  GameState-aware decode/free call-sites across engine, live, phase, triggers,
  modifiers, tracking, condition, look, move, cost, choice, renderer, util and
  game_state_abilities borrow from the store; inline activation folds
  modify_cost into a shallow clone instead of mutating the shared decode.
  Gate 60/0, regen-check PASS (`sizeof(GameState) = 53,080`), soaks PASS,
  parity 5,571 / 170 (172/177 cleared via shared mechanisms).
- **Single process-lifetime printed-ability cache (2026-12-30):** deleted the
  duplicate per-match `RbAbilityStore` (GameState −24 B -> 53,056 B), its
  1,143-slot upfront `calloc`, and `rb_ability_store_get`/`rb_ability_store_free`.
  `rb_card_ability_get(card_idx, n)` now drops its dead `GameState *` argument
  and resolves through the existing `rb_ability_ref_resolve` OnceLock-style
  cache; `rb_ability_cache_clear()` hooks `rb_unload`/`rb_load`/`rb_load_mem`
  for dataset swaps. Migrated the last 5 engine one-shot decode/free loops
  (`card_identity_ability_matches`, `local_any_trigger_prefix`,
  `rb_card_fires_on_opponent_effects`, `rb_has_cannot_baton_touch_protection`,
  `test_ability_index_for_trigger`) plus `rb_ability_flags` onto borrowed
  views. Gate 60/0, regen-check PASS, both soaks PASS, parity 5,571 / 170
  with all metric totals identical to `report_probe_rm`.
- **Shallow arena roots (2026-12-30, `69b3aa9c`, `e0cfe840`):**
  `RbEffectArena` now carries a per-root ownership class (deep / node / extras).
  The inline activation wrapper, its adjusted-cost node, and five read-only
  deferred/target-selection continuations in `state.c`, `misc.c`, `move.c` are
  shallow arena roots rather than recursive deep clones of immutable ability
  trees. `rb_effect_arena_borrow` parks a single node for read-only
  continuations; `rb_effect_arena_free` frees deep roots recursively and shallow
  roots without touching borrowed children/strings. Parity and all metric
  totals unchanged.
- Remaining:
  - `effect_arena` still deep-clones at genuinely mutating sites (compound
    step copies, custom routed effects, look/move card-type overrides, repeat
    actions); split mega-files; consolidate ungated stderr prints.
  - Split mega-files (game_state_abilities.c ~4.7k, move.c ~4.7k, misc.c ~3.6k,
    cost.c ~3.5k, condition.c ~3.5k, util.c ~3.3k, live.c ~3.3k, vm.c ~3.3k).
  - Remove TEMPORARY PROBE instrumentation from `src/ability/vm.c` (decode hot
    path) and consolidate remaining ungated `fprintf(stderr, ...)` behind the
    debug facility.

### P2 — Trace v3-B paused-state export/import — **PARTIAL/SETUP_ONLY cleared**

- Delta `SYNC` import + direct entry hooks + Rule 12-1 loop protocol brought
  `PARTIAL` 146 → 0 and `SETUP_ONLY` 467 → 0 (`b348beb0`, `traces_delta3`).
- Optional remaining hardening: full ability-queue / resolver serialization in
  `SYNC` so resyncs do not depend on a matching live `PD`. Not blocking parity.

### P3 — Shared-mechanism divergence burndown (≥3 traces per cause)

Work queue is the generated boards: `DIVERGENCE_FAMILIES.md` (families),
`MISSING_BLOCKS.md` (AST-shape blocks) and `FAILING_ABILITY_SHEET.md` (one
self-contained entry per DIVERGED trace). Measured 2026-12-31 on `report_b8`
(99 DIVERGED): 86 distinct (card, ability) clusters and 94 AST-shape blocks
(89 singletons, 5 pairs) — the remaining tail is ~90 distinct ability
behaviours concentrated in `choice.c` / `ability_queue.c` (64 traces),
`util.c` (21), `modifiers.c` (20), `move.c` / `draw.c` (17 each). The ≥3 rule
therefore applies at the **handler/mechanism** level (same C function / Rust
branch), not at the symptom or card level; triage all traces at once and fan
out by handler lane with `--trace-list` subset replay.

Ranked clusters (see `DIVERGENCE_BURNDOWN_PLAN.md`):
1. **Prompt / phase / resume boundary** — largest (preceded by `A select` 44,
   `A play` 24, `A resume` 17, `A pass` 14). Target Rust `choice/` / `resolver.rs`
   prompt construction and resume routes.
2. **Modifier / score / heart / blade windows** — `M->*` 17, `E->E` 8, `ST->*` 7,
   `O->*` 6. Target Rust modifier window lifecycle vs C modifiers/score.
3. **Zone-transfer ledger** — `Z->Z` 24, `U->Z` 4. Target Rust movement ledger
   (`position_change_events`, `turn_area_movements`, `batch_movements`,
   provenance) vs C move pipeline.
4. **Reveal ledger provenance** — `REV->*` 7 (+ involvement in `ST->REV`).
   Target Rust reveal selection/pruning/meta vs C `choice_reveal.c`.

### P4 — Parser-owned typed schema (Stage 1/2 #4/#7)

- **Stage-area vocabulary unification (2026-12-30):** Rust collapsed
  `ZoneId::StageCenter/StageLeft/StageRight` into `ZoneId::Stage` and made
  `core/types.rs::STAGE_AREA_WIRE` + `stage_position_index` the ONE decoder for
  stage-area strings. Deleted duplicate `activation_position_index`, the
  hand-rolled `check_effect_position` match, and `MemberArea::from_str`'s own
  string table (all delegate to the single table). C removed the matching
  `RB_CORE_ZONE_STAGE_*` / `RB_ABILITY_ZONE_STAGE_*` variants and ~40 scattered
  `strcmp` position chains in favour of generated `rb_stage_area_from_str`,
  `rb_stage_area_compat_from_str` (explicit C-only aliases) and
  `rb_stage_side_from_str`, produced by `tools/gen_wire_schema.py` from Rust's
  `STAGE_AREA_WIRE`. All vocabulary widths stay Rust-owned; C-only legacy
  spellings live in one explicit generator table.
- **Two-sided yell-reveal differential (2026-12-30, `bf65f386`):** ported Rust
  `location.rs`'s `comparison_target=opponent` + no-`count` branch in C
  `condition/location.c`, and added hidden-on-SYNC `CR` (per-seat
  `cheer_revealed_cards` counts) to the Rust trace exporter and C replayer.
  Cleared the top 3-trace cluster (渡辺 曜 `PL!S-bp3-005-R`) with 0 regressions:
  **5,601 PASS / 140 DIVERGED** (`report_cr1`).
- **State-change cause attribution (`a04c7d0f`):** C's
  `recently_state_changed` window now carries Rust's `(cause_player, cause_card)`
  pair beside each `(cid, from, to)` entry (`state_changes.rs:160-199`), written
  by one shared `rb_state_change_cause_player` helper and imported from `RS` on
  `SYNC`. `eval_state_change`'s primary scan reads the recorded cause directly
  instead of inferring the player from `rb_owner_of_card(cause_card)` (which
  fails for standalone synthetic activating cards). 4 `DIVERGED -> PASS`, 0
  regressions: **5,605 PASS / 136 DIVERGED** (`report_sc1`).
- **Single condition-zone vocabulary (`a75bb916`):** deleted `RbCondZoneKind`
  (24 enumerators) and its 28-rule hand-written decoder. One
  `rb_cond_zone_from_str` now runs the generated `RbCoreZone` (Rust `ZoneId`)
  table plus 7 legacy condition spellings outside `ZoneId::from_str`, folding
  each alias onto the canonical zone it already shared. All 139 `RB_CZ_*`
  references migrated; two dead legacy fallback branches and ~20 redundant
  zone OR clauses removed. Net −51 lines; zero parity status/metric changes
  (`report_zk2` vs `report_sc1`).
- **Generated closed-set vocabularies + one comparison core
  (`cce90603`, `a8dad08f`, `a1db374b`, `6466e1b4`, `252f7b93`, `9c9c0dfe`):**
  `tools/gen_wire_schema.py` now emits every closed-set C wire encoder
  (`rb_action_type_to_str`, `rb_target_player_to_str`, `rb_operator_to_str`,
  `rb_effect_card_type_as_str`, `rb_effect_state_as_str`), the Rust-owned
  `compare_with_operator` spelling table (`rb_compare_op_from_str` +
  `RbCompareOp`), and `rb_comparison_type_from_str` from Rust
  `ComparisonType::from_str`. Deleted hand-written `rb_action_type_to_str`,
  four other wire encoders, `RbCondOpKind` (11 enumerators) and its four
  duplicated comparison switches; all C comparison sites now share one
  `rb_compare_op` core with explicit policies and fail closed like Rust's
  `compare_counts`. `game_state_abilities.c`'s `cannot_place` matcher uses one
  `rb_cond_zone_from_str`-backed `cannot_place_zone_eq`. Nine generated wire
  families / 159 names; `make regen-check` fails on Rust/C drift. Zero parity
  status/metric changes (`report_cmp3` vs `report_sc1`).
- **Generated per-unit zone decoder (`report_pu2_can`):**
  `rb_per_unit_zone_from_str` is generated from Rust
  `ability/util/per_unit.rs::per_unit_zone` (+ explicit C-only legacy
  spellings) and returns `RbCoreZone`, never a third zone enum. `per_unit.c`
  deleted its ad-hoc `pu_unit_zone` string table and converted
  `per_unit_zone_cards`, `per_unit_score_sum`, `rb_per_unit_distinct_cost`,
  `pu_score_zone_cards`, `rb_dynamic_per_unit_units` and
  `rb_gain_per_unit_multiplier` to typed zone codes (−21 `strcmp`, −15
  `rb_core_zone_is` lookups). 9 generated wire families / 177 names; parity
  status, metric totals and the 136-trace DIVERGED set are identical to
  `report_cmp5`. The generic drain's Rule 9.5.3.2 ordering-prompt producer
  (`rb_queue_try_auto_order_prompt`) also honours `depth_first_cutoff`, matching
  Rust's single producer (`queue.rs:43-52`) and `rb_process_player_abilities_depth`
  (`report_cut1`: identical parity status/metrics).
- **Rust-owned seat vocabulary (`d434fd4f`, `report_seat1`):**
  `engine/src/core/player.rs::Seat` now owns the TWO seat-string rules:
  `Seat::from_label` (exact `"p1"`/`"p2"` or ASCII-case-insensitive
  `"player1"`/`"player2"`, else `None`) and the narrower exact wire-id
  normaliser `Seat::normalize_wire_id` (`"player1"`->`"p1"`,
  `"player2"`->`"p2"`, everything else untouched). Rust call sites in
  `core/game_state`, `abilities/{mod,choice,queue}`, `ability/util/cost.rs`,
  `core/runtime_flags.rs` and `bot/observation.rs` were collapsed onto them.
  `tools/gen_wire_schema.py` mirrors both into `rb_seat_from_label` and
  `rb_seat_normalize_wire_id`, collapsing 38 C `strcmp` seat-dispatch sites
  across 10 files to 0; `make regen-check` guards drift. Rust gate 6,531/0,
  C gate 60/0, both soaks, canonical parity 5,605 PASS / 136 DIVERGED with
  identical metrics and DIVERGED set to `report_cut1`.
- **Single card-type wire table (`e6bf9abb`, `report_ct1`):**
  `core/card/data.rs::CARD_TYPE_WIRE` is now the one owner of the
  `"member_card"` / `"live_card"` / `"energy_card"` spellings for both
  `CardType` and `EffectCardType` in Rust. `tools/gen_wire_schema.py` derives
  `rb_effect_card_type_from_str`, `rb_effect_card_type_as_str` and
  `rb_effect_card_type_is` from it, replacing 70 C `strcmp` card-type dispatch
  sites across 19 files. Rust gate 6,531/0, C gate 60/0, both soaks, canonical
  parity 5,605 PASS / 136 DIVERGED identical to `report_seat1`.
- **P0 hygiene + typed gate route (`72392837`, `04788975`):** all 76
  `TOMBSTONE` archaeology blocks (~730 lines) retired with no zero-caller
  helpers left behind; `emit_pay_skip_gate`'s stringly `route` parameter
  replaced by typed `RB_ROUTE_OPTIONAL_COST`; dead tracking ledgers
  (`turn1_abilities_played[64]`, `n_turn2_abilities_played`,
  `n_areas_placed_this_turn`, `n_auto_ability_trigger_counts`) and their
  reset-only `tracking.c` helpers deleted (`sizeof(GameState)` 55,056 →
  54,784 B). All gates and parity unchanged.
- **Generated vocabulary waves (`6ae001b3`, `94fa3851`, `05bdf4f0`,
  `2953c10c`):** `tools/gen_wire_schema.py` now derives
  `rb_target_player_is`, `rb_heart_color_from_str` / `rb_heart_name_to_index`
  (from Rust `heart_color_table!` + one explicit C-friendly alias list) and
  `rb_effect_state_from_str` / `_is` from Rust `EffectState::from_str`.
  Collapsed ~220 scattered `strcmp` sites (TargetPlayer, HeartColor,
  active/wait) onto those generated predicates; `strcmp(` count in `src/`
  fell from ~2,100 to 1,224. `make regen-check` guards Rust/C drift; all
  gates and canonical parity (5,605 PASS / 136 DIVERGED) unchanged.
- **Shallow arena roots (`01e9ce3e`):** `or_card_types` overrides in `look.c`
  and `move.c` now use `rb_effect_arena_borrow` (class-1 shallow root) instead
  of deep-cloning the immutable source tree.
- **Single C zone enum (2026-12-30, `4a9e9688`):** collapsed C's three parallel
  mirrors of Rust's one `ZoneId` (`RbCoreZone`, `RbZoneId`, `RbAbilityZone`)
  onto `RbCoreZone`, with one generated `rb_core_zone_from_str` /
  `rb_core_zone_to_str` pair. Deleted `rb_ability_zone_pairs`,
  `rb_zone_id_from_ability_zone`, `rb_zone_id_to_ability_zone` and the duplicate
  `rb_zone_equivalent`; `rb_core_zone_equivalent` is the single mirror of
  `ZoneId::equivalent`. Net −346 lines across 33 files, 0 parity status/metric
  changes (`report_zone_enum1` vs `report_baton3`).
- **Wave 3.1 (2026-12-30, `afca8976`):** `tools/gen_wire_schema.py` now derives
  the 7 closed-set `*_from_str` tables (179 wire names: TargetPlayer, Operator,
  ZoneId, ActionType, SelectTargetKind, EffectCardType) directly from the Rust
  wire vocabularies into `include/rb_wire_schema_gen.h`; `enums.c` lost all 164
  hand-transcribed `strcmp` arms (−203 lines), and `make regen-check` runs
  `--verify` so Rust variant/alias drift fails the gate. C-only legacy aliases
  are an explicit list in the generator. Next: convert the ~530 zone-family
  `strcmp` sites onto generated `rb_core_zone_is` / interned tokens.
- Move `energy.rs` under-member→energy / empty_area special-case shapes to
  canonical parser output.
- Decide legitimate use of legacy trigger position scan (corpus has no position
  words currently).
- Migrate remaining typed `EffectFilter` payloads and emit a typed per-unit
  descriptor so C stops re-deriving `per_unit_type` / `location` /
  `per_unit_heart_colors` strings.
- Then migrate C zones/actions/conditions/choices to typed enums where `strcmp`
  dispatch remains; keep strings at presentation boundaries only.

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

# Family board (P3 work queue)
py -3 engine_c_wip/tools/trace_family_board.py --report <report_dir> --out <report_dir>/families --doc docs/DIVERGENCE_FAMILIES.md

# Full trace parity (run ALONE; do not race the build/cache; ~40 s)
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_cr1 --limit 0 --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/report_NNN --threads 4
```

Compare `summary.json` status counts and all metric totals against the current
baseline. Record the report name here only when the baseline changes.

**Rust changes** (only when needed): from `engine/`,
`CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`
must stay green (baseline 6,531/0).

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
  board (the P3 work queue, ranked by shared root cause; regenerate with
  `engine_c_wip/tools/trace_family_board.py`).
- [MISSING_BLOCKS.md](MISSING_BLOCKS.md) — all DIVERGED traces grouped by
  (class, symptom, trigger, effect actions, condition types); generated by
  `engine_c_wip/tools/trace_missing_blocks.py`.
- [FAILING_ABILITY_SHEET.md](FAILING_ABILITY_SHEET.md) — one self-contained
  entry per DIVERGED trace (op, ability + text, first diff block, C hints) for
  parallel root-causing; regenerate with `trace_missing_blocks.py --sheet`.
- [ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md) — structural debt
  inventory.
- [RUST_SIMPLIFICATION.md](RUST_SIMPLIFICATION.md) — Rust oracle cleanup rules.
- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) — trace
  contract.
- [../engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) — C build tiers/caches.
- `.workbuddy-ai/memory/` — session landing history.
