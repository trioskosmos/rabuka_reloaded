# Technical debt ledger

**Recorded 2026-12-12. Status: documented only — nothing here is fixed by
recording it.** This file is the canonical home for the two ranked audits
below; fix status, when work starts, is updated here (and defect rows still
go in [FINDINGS.md](FINDINGS.md)).

Two source lists, both originally numbered 1–12, are preserved verbatim in
evidence and re-labelled to avoid collision:

- **E1–E12** — engine (`engine/src/...`) debt.
- **P1–P12** — parser / generated-artifact pipeline debt ("Ranked tech-debt
  list" in the source audit).

Fix-size tags (`S`/`M`/`L`) are the audit's estimates, kept per item.

## Status update (2026-12-12, later — concurrent-session pass, two rounds)

Round 1 landed E2/E8/E9/E10/E11/E12 + parser items while the other session
owned `build.rs`/`test_inventory.py`/`FINDINGS.md`/`tracking.rs`/`resource.rs`
etc. That session's Batch D1 (`ad380ebd`) then landed P7 (digest hard-fail),
P10 ratchet-doc fix and the E5 single-scan constituents, freeing those files.
Round 2 (this update) claimed them: P6 OUT_DIR generation, P11 doc splits,
E4 util splits, P1 inventory untracking, and the recorded partial remainders
below. Full suite after round 2: see Fix log at the end of this file
(live llcg/T4 in-flight work in the other session can flap independently).

| Item | Status | What landed |
|---|---|---|
| E1 | PARTIAL | `tm_event_matches` dedupes the 3 turn-movement filter copies in `resolve_moved_cards_source` (movement.rs) + `[MOVED_SOURCE]` trace; `write_batch_views` unifies the typed-twin batch writers (modifiers.rs). Field-level consolidation still deferred: the `recently_moved_cards` Option field + `entry_trigger_moved_cards` fallback chain remain (each leg load-bearing for fixture/legacy paths; deletion requires migrating ~180 hits + fixture seeding). Re-assessed 2026-12-13: no safe increment without that migration. Concurrent session landed `e2ea1a1a`: `turn_area_movements` field deleted, preceding-moved pool unified (15 files, incl. characterization tests). Residual: `recently_moved_cards` Option + `entry_trigger_moved_cards` fallback chain remain; `tracking.rs` carries a further in-flight diff at last check. 2026-12-13 addendum (D28): shadow field DELETED — typed batch is the sole stored form, id lists derive via `recently_moved_cards()`; census showed zero direct test seeds and no tracking.rs references, so the migration was src-only |
| E2 | DONE | `matches_with_mods` family incl. transitive twins (`matching_ids_`, `count_matching*_`, `count_filtered_`, `resolve_per_unit_*_with_mods`); condition sites migrated, `effective_cost_gate` deleted. Basis by evaluation kind (QA-pinned both ways): condition contexts pass mods (Q304), per-unit tallies pass None/printed (Q298), min/max always printed. Residual closed 2026-12-13: `select_card.rs` validation closure already snapshots `cost_modifiers` (found landed); the looked-at re-prompt eligibility filter now also uses `matches_with_mods` with the same snapshot |
| E3 | DONE* | `recalculate_constants` decomposed into `recalc_prologue` + `accumulate_constant_entry` (791-line loop body, brace-matched with a proper Rust lexer — nested block comments/raw strings defeated naive scanners; the if-close sits at nonstandard indent 20, gate-close at 16) + `commit_recalculated_constants`. Caller keeps gate + activating_card save/restore. *Loop is now a dispatcher: per-arm splits landed 2026-12-13 (`accumulate_modify_score_constant`, `accumulate_gain_ability_from_source_constant`, `accumulate_modify_required_hearts_global_constant`, `accumulate_gain_ability_constant`, `accumulate_modify_required_hearts_constant`, `accumulate_sequential_constant`, `accumulate_gain_resource_constant`, `accumulate_restriction_constant` — verbatim bodies, all 8 arms); `accumulate_constant_entry` is now a pure dispatcher (jyouji-status prologue + one-line arm calls) |
| E4 | DONE | util.rs 4549→100 lines (imports + mod decls + re-exports only). Sections split along headers into `util/{per_unit,distinct,zones,query,filter_build,utility,gates,cost,predicates,filter,revealed}.rs`; effect-source fn in filter.rs, zone count in zones.rs. Paths unchanged via re-exports |
| E5 | DONE | `CardDatabase.name_to_ids` index (built in `load_or_create`/`card_binary`, maintained in `create_copy`) adopted by `qualifying_name_set` (index path, scan fallback when unbuilt). Residual closed 2026-12-13: `_for` twins (`card_matches_heart_colors_for`, `card_matches_all_heart_colors_for`, `card_matches_characters_for`) thread the already-fetched `&Card` through `check_heart_colors`/`check_card_property`/`check_ability_filter`/`check_exclude_names`/`card_matches_name_fragments` — one DB probe per candidate in `matches_with_mods` |
| E6 | DONE | `reconcile_resolution_zone` (phases) + `pay_sequential_cost` extracted. `handle_optional_cost_payment` decomposed 2026-12-13 (`skip_optional_cost`, `settle_optional_energy_prepayment`, `optional_gate_is_pending`/`mark_optional_cost_accepted`, `pay_optional_wait_costs`, `try_accept_optional_move_cost`, `pay_optional_sequential_subcosts`, `execute_effect_after_optional_cost`; caller is now a linear orchestrator). `pay_cost_inner` decomposed 2026-12-13 (`pay_cost_choice_condition`, `pay_cost_energy` + `offer_any_number_energy_payment`, `pay_cost_energy_condition`, `pay_cost_reveal` + `auto_reveal_all_cost_cards`; 328→62 lines, verbatim moves, misindented EnergyCondition loop reindented). `execute_gain_resource`/`resolve_gain_resource_targets` decomposed by the concurrent session (`572ebd90`, `resource.rs` clean at last check) — E6 complete. `execute_performance_phase` decomposed 2026-12-13 (`flatten_need_heart_modifiers`, `snapshot_initial_yell_reveals`, `apply_pending_reyell_rebuild`, `enrich_performance_snapshot`, `scan_post_snapshot_autos`, then the resume/fresh setup destructure into `resume_pending_performance`/`begin_fresh_performance` returning a module-level `PerfSetup` struct with `Option<Option<PerfSetup>>` pause semantics preserving the 8.3.10 early-exit and both 8.3.14 pause branches; ~497→127 lines) |
| E7 | DONE* | `claim_scan_tail` + `scan_cond_skip!` macro unify stage/live/off-board tails and prefilters (macro because a `&mut self` helper cannot borrow-check against the db-borrowed condition). Per-loop zone guards remain, genuinely different |
| E8 | DONE | One `PreviousSelected` resolver; comparison/location/ability_ops consume it |
| E9 | DONE | `revealed_history_for_seat`; card_count fallback scoped. Residual closed 2026-12-13: initial/re-yell snapshots now carry parallel owner vecs (`initial_yell_revealed_card_owners`/`re_yell_revealed_card_owners`, written at both snapshot sites) and `revealed_history_for_seat` owner-filters those segments (`extend_owned_segment`) |
| E10 | DONE* | One precedence-based resolver (`CountSource`/`PerUnitRequest`/`resolve_per_unit` in `util/per_unit.rs`) backs all four legacy per-unit fns (now thin wrappers pinning precedence+terminal) and the three `dynamic_count` moved arms (local enum deleted). All documented divergences preserved as variant semantics (terminals, host-drop, distinct, printed-cost Q298, inverted waitroom precedence). Gain/draw/constant dispatch chains now also unified: profile-based `resolve_per_unit_matching_count` (GAIN/CONSTANT/DRAW profiles) backs `calculate_gain_multiplier`, `constant_per_unit_units`, and `execute_draw`'s per-unit block; `apply_per_unit_source_overrides` deleted (overrides live in the resolver) |
| E11 | PARTIAL | Deferred-cost leak fixed at 4 bypass sites + resolver-reuse reset; unknown-owner pass now logged (`[PHASE_GATE]`) but retained (load-bearing legacy). 2026-12-13 addendum: the reveal-pool instance of the same fallback (`revealed_cards_for_seat` keeps unrecorded-owner cards) now logs `[REVEALED_OWNER_FALLBACK]` per call with the unrecorded count; still retained because test fixtures seed `revealed_cards` directly (T7 migrated the production-shaped seeds). 2026-12-13 addendum (audit-driven rewrite): deferred-cost settlement unified — divergent choice-answer epilogues (finalize vs reveal-A/B vs hand-payment finishes vs choice_condition) collapsed onto one explicit-verdict `settle_deferred_costs(gs, pay)` + shared `finish_sequential_cost` resume + a structural premature-`mark_cost_paid` guard on half-paid SequentialCosts (`queue.rs`), `classify_resume` gained the pending-actions `Reprocess` arm, and cost availability counting now reads the GameState revealed pool for `revealed_cards` sources. Found via Hanamaru `PL!S-bp2-007` (parser leg dropped + engine legs dropped on resume — both fixed, behavioural pay/decline tests added). Residual fail-open fallbacks remain scheduled (unknown owner⇒P1, `compare_counts`⇒true, unhandled draw source⇒Ok, `energy_state="wait"`⇒pass, has_moved subject discards) |
| E12 | DONE* | See round 1. Kept deliberately: `compat.rs` cfg shims (GBA), RAII guard fields |
| P1 | DONE* | All generated inventories untracked+gitignored (`TEST_INVENTORY.json` + MDs + ABILITY_MATRIX/FAMILIES); CI regenerates before `--check` (ratchets still gate). Remaining churn: abilities.json/binaries/gen.rs still tracked by design (bytecode freshness gate diffs them) |
| P2 | PARTIAL | Step order is now data (`_steps` table in `_normalize_parsed_effect`, modes inplace/walk/src1/src2) + phase list. Regen verified byte-identical (`unique_abilities` equal). 2026-12-13: three corpus/normalize folds landed behind regen-hash equality (sha256 `c0553fb3…` before/after each): `_propagate_late_alternative_card_property` → tail of `_fix_condition_enrichment` (its only run-site was consecutive); `_fix_bp8_energy_under_gain_not_location` → `_fix_member_with_energy_under_per_unit` visitor (the `per_unit_type` is set there, at corpus time — `_clean_gain_resource` at normalize time cannot see the engine spelling); `_fix_bp8_hand_shortfall_blades` → pre-emptive arm in `_mark_success_pile_difference` (threshold regex-extracted, no hardcoded "7"). `_FinalizationPipeline.run` per-ability sequence is now a named `_steps` tuple table (`_fix_both_target_to_self` extracted). Attempted `_fix_bp8_sunny_day_different_name` fold into `_clean_gain_resource` was REVERTED on regen evidence (idx 324 lost the propagated top-level `group_names`); promoted to generic `_fix_different_name_selected_exclusion` instead. Later same day: `_fix_leaked_condition_heart_colors` folded into `_fix_condition_enrichment` tail and `_fix_cost_card_property` into `_normalize_cost_shape` (root-only via `_is_root`, matching corpus scope) — both regen-hash-identical. Then `_fix_collective_heart_color_presence` into the same enrichment tail (after the leak strip, preserving corpus order) and `_fix_primary_effect_trailing_period` into `_fix_primary_negation` tail — both regen-hash-identical. Then `_fix_dollchestra_primary_split` + `_fix_surplus_heart_revert` sequenced into `_fix_conditional_on_result` (restructure renamed `_fix_cor_restructure`; wrapper runs restructure→split→revert on every path, preserving corpus order incl. early returns) — regen-hash-identical. Then `_fix_cor_followup_self_cost_pass` (self-cost stamp, incl. sequential-wrapped CORs) and `_fix_propagate_context` appended to the same wrapper tail in corpus order — both regen-hash-identical. Remaining: fold the rest of `_CORPUS_FIXES` (6 entries) one at a time behind regen-diff. `_fix_revealed_to_bottom_then_look`, `_fix_different_name_selected_exclusion`, `_fix_chosen_colour_absence_gate` and `_fix_included_heart_colors_intersection` sequenced into the same wrapper tail in corpus order (mutually disjoint text anchors vs the intervening card-specific passes; regen-hash-identical). (`_fix_member_with_energy_under_per_unit` sequenced into the same wrapper tail — a pure parse-handler fold is impossible: `card_type` is stamped by `_per_unit_filters` after `_per_unit_count_type` and the gain `location` later still, so the retag+pops must stay at corpus position.) (`_fix_self_revival_allow_occupied_stage` + `_fix_occupied_stage_by_text` folded into one root-only `_stamp_allow_occupied_stage` finalization step — regen-hash-identical. `_fix_live_card_set_phase_misparse` proven dead on the current corpus (rule 075 covers all live-card-set clauses; zero 減らす-form cards) and deleted, with its 減らす-form coverage added as handler rule `action_075b_reduce_live_card_set_limit` in parser_rules.py — regen-hash-identical. `_fix_named_character_exclusion`, `_fix_surplus_heart_per_unit` and `_fix_score_increase_cap` sequenced into the COR wrapper tail in corpus order — regen-hash-identical each. `_fix_distinct_cost_per_unit`, `_fix_cost_waited_delayed_restriction` and `_fix_single_member_cost_pick_without_target` sequenced into the same tail in corpus order — regen-hash-identical each. 6 entries remain: the COR wrapper plus 5 card-specific named passes (selected-vs-self-or-gate, hime, rina, nico, solitude), kept named by design — their payloads are single-card hardcoded legs, not generic clause shapes.) |
| P3 | DONE* | Bottom import removed (lazy call-time imports); stale `parser_rules.py` docstring corrected 2026-12-13. Monolith split still pending (lowest-risk first block measured: validation tail `_validate_effect`+rules table+`_list_rules` → `parser_validate.py`; effect/condition handler blocks need callback injection — deferred). 2026-12-13: first extraction block landed — `_VALIDATORS`/`_KNOWN_ACTIONS`/`_KNOWN_CONDITIONS`/`_validate_condition_types`/`_validate_effect` (205 lines, line-identical probe-verified against HEAD) → `parser_validate.py` (leaf module, imported at parser top beside the other siblings); semantic-check cluster (`_enrich_effect_type`/`_validate_semantic`/checks, 849 lines, line-identical probe-verified vs HEAD) extracted same day; parser re-exports `_validate_effect`/`_enrich_effect_type`/`_validate_semantic` so extract + pipeline_report imports are unchanged. Concurrent session landed `4f1d25dc`: corpus/front/list-rules extracted (`parser_corpus.py` 408 lines, `parser_front.py` 478, `parser_reports.py`; `parser.py` −1074 lines, regen pair updated). Remaining: handler/cascade blocks (now largely in `parser_front.py`; callback injection — deferred) |
| P4 | DONE* | Conditions: explicit `_CONDITION_FRONT_PRIORITY`. Effects: named bands (1000 front / 2000 rules / 3000 structural / 4000 singletons, ×10 spacing); order verified identical (82 rules) |
| P5 | PARTIAL | Fallback twin merged into `_apply_shared_finalize_hooks` (regen-identical verified); stale wired-comment fixed. Two handlers promoted to generic rules (`_try_start_ability_lock`, `_try_opponent_draw_choice` with parameterized count; regen-identical). 2026-12-13: three more phrase-generic bp8 handlers renamed to shape names (`_try_energy_under_each_of_two_hosts`, `_try_activate_named_then_wait`, `_try_sacrifice_then_same_area_return`; regen-identical) and `_fix_bp8_sunny_day_different_name` → `_fix_different_name_selected_exclusion`. Later same day: `_fix_bp8_reveal_to_bottom_then_look` → `_fix_revealed_to_bottom_then_look` (dropped the 「5枚見る」 needle, look count read from the fused look_action), `_fix_bp8_setsuna_chosen_colour_absence` → `_fix_chosen_colour_absence_gate` (group read from the replaced arm), `_fix_bp8_dress_code_intersection` → `_fix_included_heart_colors_intersection` — all regen-hash-identical. Remaining `_try_bp8_*`/`_fix_bp8_*` are card-specific payloads (hardcoded heart colours/thresholds/legs: hime, rina, nico, solitude) |
| P6 | DONE | build.rs generates the test-module tree into OUT_DIR with `#[path]` decls; 132 tracked `mod.rs` deleted; `run_all.rs` pulls via inline-mod `include!`. Adding a test file needs no tree edits and dirties nothing |
| P7 | DONE | Batch D1 (other session): digest mismatch hard-fails, mtime warns. (Found while working: HEAD manifest/abilities pair was inconsistent — regenerated via compile_abilities; bin.z/gen.rs unchanged) |
| P8 | DONE (retired) | `--add` checklist/card-no parity landed round 1; per-function pin hashing implemented (D5). 2026-12-13: docstring example fixed (showed 2 of 4 required checks) and a FOUND-WHILE-WORKING bug fixed — `certify_abilities.py` crashed with `UnicodeEncodeError` on cp932 consoles (`report()` print of em-dash/Japanese); stdout now reconfigured to utf-8. Measured baseline (clean HEAD worktree): 147/192 entries already invalidated before this session's edits (91 corpus regroupings + whole-file hash drift across ~37 engine files) — recertification is per-entry human re-review, not mechanical re-pinning (blindly re-adding would falsify the registry). RETIRED 2026-12-14 (D42): 149/192 invalidated measured — permanent CI red + per-batch churn treadmill, superseded by 1141/1142 behavioural coverage; script, registry and CI gate deleted |
| P9 | PARTIAL | Consumer-less `cards_gen.rs` dual-write removed. Consumed copies kept+documented (C-port text parse, SNES bytecode_data.c). 2026-12-13: stale `.gitignore` line for `cards/build/cards_gen.rs` deleted (nothing writes it there; verified in `compile_cards.py`) |
| P10 | DONE | Batch D1 docs fix verified by direct count: drain blind sites = 0, baselines `{}` correct. One soft-guard site in the other session's uncommitted `live_success_rules_test.rs` (their file when they commit it) |
| P11 | DONE | `FINDINGS.md` closed history → `docs/archive/FINDINGS_CLOSED.md` (headings verified preserved; status stays in FINDINGS). `TEST_AUDIT_PLAN.md` split into policy (kept) + `docs/TEST_AUDIT_BACKLOG.md` (gaps/queue/history, verbatim) |
| P12 | DONE* | Mitigated where it bit (CRLF-normalized hashes, digest hard-fail P7). Residual: python extract writes CRLF on Windows (gitattributes normalizes; digest check reads normalized git bytes —regen pair via compile to resync) |

### Reprioritised backlog (2026-12-13)

Test pruning (T6 splits, Tier-S/A/B vacuous deletions) is DONE as a work
stream — remaining test work below is coverage additions only. Ranked by
wrong-gameplay risk, not by ease:

- **P0-1 Guilty Night `PL!S-bp7-025-L` behavioural coverage.** — DONE
  (D21): both printed options driven (wait-two with eligibility +
  delayed-restriction asserts, draw, single-eligible boundary).
- **P0-2 E1 movement permissive legs.** — DONE (D22): all five
  pass-throughs gated on typed evidence; unknown destinations fail
  closed (EnergyDeck/UnderMember arms added). Full suite green with
  zero test edits.
- **P1-3 E1 field deletion** — DONE (D28): shadow field deleted; census
  showed the tracking.rs blocker never referenced the field and tests
  seed only via the setter. Snapshot fallback chain remains by design
  (durable enqueue-time evidence).
- **P1-4 Parser fragile gates** — DONE (D23/D26/D29): corpus fixes and
  front handlers derive gates/payloads from printed shapes (regen
  zero-diff each). Remaining exact phrases are shape-defining anchors
  (activate-named quoted form — sole corpus user verified; sacrifice
  このメンバー以外 anchor), kept deliberately.
- **P1-5 Queue index u8→usize** — DONE (D27): indexes widened; payload
  JSON numbers unchanged.
- **P2-6 Thin jidou coverage** — CLOSED as scanner artifact (D25):
  HS-bp8-018 and the other flagged cards are driven in dedicated files;
  the direct-count metric under-credits them. Q58/Q59 identified and
  pinned with an engine fix (stage-exit reset); Q61 documented
  not-applicable (no decline prompt exists for single autos); Q60
  matches engine behaviour by construction (autos auto-resolve).
- **P2-7 Engine latent silences** — DONE (D24): warn-level visibility at
  all four sites behind corpus probes; grant_blade_heart already
  error-logged.
- **P3-8 Decisions, not engineering** — OPEN, needs a human call: P8
  registry (147 human recertifications — staff it or retire it; blind
  re-pin falsifies it); P9 dual-write copies (consumed, documented —
  ready to close out); Kanon pb2-001 representation (deliberate
  encoding, outcomes verified equivalent — skip).

New issue found while working (fixed): two dirty-tree test files used
`Phase` without import (E0433) — imports added, then deduplicated against
the other session's identical fix. Test files under `test_modules/` are
that session's; left alone after dedupe.

---

## E — Engine debt

### E1. Movement tracking is a 5+-system stack with fallback precedence

- Evidence: `engine/src/core/game_state/mod.rs:367` `recently_moved_cards`,
  `:377` "Typed twin … kept in lockstep", `:392` `batch_movements`, `:395`
  `turn_area_movements`, `:400` `turn_movements`, `:510` `pending_events:
  GameEvent`. Counts (excl. llcg): `recently_moved` 180 hits/37 files,
  `turn_movements` 19, `batch_movements` 29, `cards_moved_this_turn` 18.
  `ability/condition/movement.rs:80-88` builds the source by fallback chain
  (`moved_cards` → `entry_trigger_moved_cards` → `recently_moved_cards`), then
  `:91-136` re-filters against `turn_movements` twice.
- Why it costs: documented bug at `movement.rs:183-195` — legacy
  `preceding_moved` path ignored `target`, so P1's watcher fired on P2's card
  and the card ended up in both `p1.hand` and `p2.waitroom`. Every new
  watcher must reconcile all sources.
- Fix: **L**.

### E2. Printed-cost vs effective-cost split-brain (CardFilter has no mods)

- Evidence: `engine/src/ability/util.rs:2322`
  `pub fn matches(&self, db, id, skip_empty)` — no `GameModifiers`;
  `:2348-2367` `cost_limit`/`min`/`max` use printed `c.cost`; `:2354`
  `card.cost.or(c.score)`; `:2421` `card.cost.unwrap_or(99)`. Condition side
  patches around it: `ability/condition/location.rs:17-22` "The generic
  CardFilter::matches reads the printed cost … a baton partner reduced from
  15 to 10 must read as 10 here" via `effective_cost_gate` at `:22-48` (only
  2 call sites, `:201`, `:1124`); `ability/condition/predicates.rs:116`
  `printed_cost` vs `:124` `effective_condition_cost`.
- Why it costs: same clause answers differently depending on which path
  evaluates it.
- Fix: **M**.

### E3. `recalculate_constants` is a ~989-line god function on the hot path

- Evidence: `engine/src/core/game_state/modifiers.rs:1056`
  `pub fn recalculate_constants` through `:2044` (next fn `:2050`); `:110-116`
  comment admits a prior ~550-line loop "blocked extracting the accumulation
  half"; call sites: `turn/phases.rs:124,254,1514` are explicit "skipped —
  deliberately" sites; `:2116` "runs a couple of times per action". 28 textual
  `recalculate_constants()` call sites engine-wide; file is 3,811 lines.
- Why it costs: highest change-risk function in the engine; perf-sensitive by
  its own timers/comments.
- Fix: **M–L**.

### E4. `ability/util.rs` god file (4,045 lines) mixing ≥8 responsibilities

- Evidence: section headers at `util.rs:31` EFFECT SOURCE, `:62` ACTIVATION
  GATES, `:184` MODIFY COST, `:706` CARD PREDICATES, `:1932` UNIFIED FILTER
  STRUCT, `:2735` QUERY, `:2978` ZONE HELPERS, `:3583` PER-UNIT CALCULATION,
  `:3964` DISTINCT FILTERING. Largest fns: `calculate_play_cost_reduction`
  `:305` (~149 lines), `CardFilter::matches` `:2322` (~114),
  `place_card_in_zone` `:3431` (~116).
- Why it costs: cost, filtering, zone placement, per-unit math, and
  constituent-name logic collide in one file; merges conflict.
- Fix: **L** (split along existing headers).

### E5. Full-DB scans + repeated `get_card` on hot filter paths

- Evidence: `util.rs:2913-2934` `qualifying_constituent_names` does
  `db.cards.iter().enumerate().any(...)` with `card_matches_group_str` per
  group — per name, per candidate (looped at `:2954` in
  `expand_constituent_candidates`; also called from
  `ability/choice/select_card.rs:159`). `util.rs:2335-2339` comment claims
  "ONE database probe" after previously "up to ten times per candidate", but
  `check_heart_colors(db, id)` at `:2141-2147` and `check_card_property(db,
  id)` at `:2294` re-probe by id while `check_group` at `:2115` takes the
  already-fetched `&Card`. Global: `get_card(` 731 hits / 110 files.
- Why it costs: O(candidates × names × DB × groups) in constituent expansion;
  SipHash probes repeated per candidate in bot action enumeration.
- Fix: **M** (name→indices index; thread `&Card` through helpers).

### E6. God functions cluster in phases / cost / resource

- Evidence: `engine/src/turn/phases.rs:464` `execute_performance_phase`
  ~525 lines (resumed-pending state, yell, re-yell, resolution-zone reconcile
  at `:764-789`, `clear_revealed_cards` at `:273,284,407`);
  `ability/cost/handlers.rs:1384` `pay_cost_inner` ~413 lines; `:1844`
  `handle_optional_cost_payment` ~307; `ability/effects/resource.rs:867`
  `execute_gain_resource` ~537 and `:1649` `resolve_gain_resource_targets`
  ~474.
- Why it costs: resume/pause logic interleaved with rules logic; hard to
  test sub-paths.
- Fix: **M–L each**.

### E7. Event-bus dispatch triplicated across three subscriber loops

- Evidence: `engine/src/core/game_state/abilities/event_bus.rs:537`
  `dispatch_event_scan` repeats the same skeleton 3× — stage (`:568`), live
  zone (`:676`), off-board (`:749`): `auto_indices` → `get_card` →
  `watch_mask` gate → save/restore `activating_card` +
  `ConditionContext::with_moved_cards` prefilter (`:624-629`, `:696-703`,
  `:776-783`) → `live_success` claim (`:649-659`, `:722-732`, `:786-796`) →
  `claim_batch_key` (`:660`, `:733`, `:797`). Only the stage loop computes
  multiplicity (`:641-642`).
- Why it costs: any gate fix must be made in 3 places; divergence risk is
  structural.
- Fix: **M**.

### E8. `previous_selected` stringly-typed, re-implemented per site

- Evidence: 12 hits / 6 files. `ability/condition/comparison.rs:68,74`
  classify it; `:234-253` name-match with constituent alignment guard
  (`selected_names.len() == selected_card_ids.len()`) at `:242`; the identical
  guard re-implemented at `ability/condition/location.rs:990-1014` (`:1000`);
  `ability/effects/ability_ops.rs:358` interprets it via a different source
  (`self.selection.cards` vs `selected_card_ids` elsewhere).
- Why it costs: Q359 constituent semantics already patched in ≥2 condition
  sites; effect site uses a third source of truth.
- Fix: **M** (one resolver returning ids + chosen constituent).

### E9. Revealed-cards owner policy canonicalized but widely bypassed

- Evidence: canonical helper `util.rs:3890-3920` claims "the single
  owner-filtering policy … rather than keeping a second copy" and
  `:3895-3897` "fixtures and a few legacy paths fill revealed_cards directly"
  with unrecorded owner kept (`_ => true`, `:3915`). Counts:
  `.revealed_cards` 89 textual hits vs `revealed_cards_scoped` 15. Raw
  unscoped reads remain: `ability/condition/card_count.rs:1635`
  `total_effective_cost(&revealed_cards)`; `ability/condition/movement.rs:
  923-929` manually unions 5 revealed vectors (initial/re-yell/current/cheer)
  bypassing seat scoping.
- Why it costs: opponent reveals can leak into counts on raw paths;
  permissive missing-meta default hides bugs instead of failing.
- Fix: **M**.

### E10. Per-unit counting copied across three layers

- Evidence: `util.rs:3570` `resolve_discard_per_unit_count`, `:3642`
  `calculate_per_unit_multiplier`, `:3727` `resolve_per_unit_count`, `:3825`
  `resolve_per_unit_score_sum`; plus `ability/dynamic_count.rs:93-94`,
  `:102-103`, `:140-141` — the same `recently_moved.len().u8_count()` fallback
  repeated in three arms (`previous_moved_cards`, `previous_draw`,
  `these_waitroom_placed_count`), each with different precedence vs
  `moved_cards`/`last_cost_discard_count`.
- Why it costs: precedence bugs (documented at `dynamic_count.rs:78-97`,
  waived-cost drawing incorrectly).
- Fix: **S–M**.

### E11. Documented residuals: fallback/legacy/deferred are the standing vocabulary

- Evidence (excl. llcg): `fallback` 174 hits/63 files, `legacy` 65/37,
  `deferred` 81/22, `pre-existing` 3, `latent` 4, `TODO` 0. Top files:
  `ability/vm.rs` 22 fallback/legacy hits, `ability/condition/card_count.rs`
  9. Concrete: `ability/condition/mod.rs:178,186` unknown owner passes both
  arms "preserves the legacy unwrap_or(true)"; `location.rs:999` "otherwise
  legacy full-name_key equality"; `ability/choice/select_card.rs:206`
  "latent: no current producer" and `:254` "not yet implemented or
  unsupported" zone error. Deferred-cost state machine spread across
  `ability/resolver.rs:208-210` (`deferred_costs` field),
  `ability/cost/handlers.rs:20` pay / `:35` discard, `ability/choice/mod.rs:
  219-221` branchy pay-vs-discard, `ability/compound/conditional_on.rs:
  263-268` clear-on-skip.
- Why it costs: fallbacks silently accept unknown/wrong states; deferred
  costs must be cleared on every resume path.
- Fix: **M per cluster, L unified**.

### E12. Dead / unreachable code with evidence

- Evidence: `engine/src/core/types.rs:273-283` `Duration::ThisLive` —
  "Currently UNREACHABLE. Nothing constructs this variant … those arms
  currently prove nothing"; `engine/src/bot/v8_model.rs:743-750`
  `commitment`/`commit_rate` `#[allow(dead_code)]` — "not yet by production
  code"; `engine/src/game/game_setup.rs:1752-1756` `AreaCandidate::name`
  `#[allow(dead_code)]` display-only. Non-bin `#[allow(dead_code)]`: 13 sites
  (`compat.rs`×3, `bot/v8_live.rs`×3, `bot/v8_model.rs`×3,
  `bot/solver/main_dag.rs`×3, `game_setup.rs`×1.
- Why it costs: dead variants force exhaustive-match arms that test nothing;
  computed-but-unused bot fields burn build time.
- Fix: **S**.

---

## P — Parser / generated-artifact pipeline debt (ranked list)

### P1. Every parser commit drags an 11-file generated cascade; binary diffs are unreviewable

- Evidence: `943f8df3` changed `parser.py` by only 61 lines but touched 22
  files (1859 ins / 303 del total), incl. `cards/abilities.json` (84),
  `cards/build/abilities.bin.z`, `abilities_strings.bin`,
  `generation_manifest.json`, `docs/ABILITY_MATRIX.md`,
  `docs/TEST_AUDIT_PLAN.md`, `engine/src/ability/abilities_gen.rs`,
  `engine/tests/CERTIFIED_ABILITIES.json` (115), `TEST_COVERAGE.md`,
  `TEST_INVENTORY.json` (582 stat lines), `TEST_INVENTORY.md`. Same shape in
  `81c46b00` (parser +41 → 19 files) and `f1d64073` (parser +92 → 19 files,
  `TEST_INVENTORY.json` 461 lines).
- Chain: `cards.json` → `cards/ability_extraction/extract_card_abilities.py`
  → `cards/abilities.json` (2,192,175 B) → `cards/compile_abilities.py:1`
  ("Auto-compiler… generates bytecode + Rust decoder") → tracked
  `cards/build/{abilities.bin.z, abilities_strings.bin, cards.bin.z,
  generation_manifest.json}` (only these 4 tracked in `cards/build/`, per
  `git ls-files`) + `engine/src/ability/abilities_gen.rs` (102,903 B, header
  L1 "Auto-generated by compile_abilities.py"). Regen commands are spelled in
  `engine/build.rs:257,265,283,302`.
- Cost: review noise; a 8-byte binary change (35676 -> 35684) hides inside
  ~2k lines of generated churn; reviewers cannot tell signal from regen.
- Fix: **M** (stop tracking derived registries/inventories, or split regen
  into a separate mechanical commit/CI check).

### P2. Three stacked, order-sensitive post-pass layers in the parser (_normalize → _repair_corpus → _FinalizationPipeline)

- Evidence: `cards/ability_extraction/parser.py:14783-14853`
  `_normalize_parsed_effect` makes ~26 fix/split/restore/walk calls in 70
  lines; `parser.py:17776` `_repair_corpus` iterates the `_CORPUS_FIXES`
  tuple (assembled `parser.py:17742-17773`, incl. wrapper passes at
  `:16749,:16867`) over every ability; `parser.py:17848-17871`
  `_FinalizationPipeline.run` adds ~7 more, with comments like "Must follow
  _fix_condition_enrichment" (`:17859-17861`) and "Run last, over the FINAL
  tree" (`:17828`). Counts (regex `^\s*def _fix_` / `_split_` / `_restore_`
  over file text): 46 `_fix_*`, 15 `_split_*` (826, 851, 2212, 5321, 9569,
  9806, 10044, 11006, 11039, 13958, 14096, 14272, 14569, 14860, 15751), 2
  `_restore_*` (14128, 14168).
- Cost: high change risk — reordering or adding a pass can silently undo an
  earlier one; correctness relies on comment-enforced ordering, not
  structure.
- Fix: **L** (fold passes into handlers at source, one pass at a time behind
  regen-diff).

### P3. `parser.py` monolith (19,309 lines) dwarfs its "split" modules; circular import resolved by bottom-of-file import

- Evidence: `parser.py` = 19,309 lines / 836,008 B / 536 defs (counted via
  `Path.read_text(encoding='utf-8').splitlines()`; PowerShell
  `Measure-Object -Line` reports 17,429 — method-dependent). Siblings are
  small: `parser_utils.py` 1409 lines/59 defs, `parser_rules.py` 802/57,
  `cost_parser.py` 444/24, `parser_fields.py` 188, `parser_vocab.py` 103 —
  combined ~2,850 lines vs 19,309. `parser.py` imports them at `:90`
  (utils), `:155` (cost), `:174` (fields), `:298` (vocab), but
  `_ACTION_RULES` only at `:19298`, because `parser_rules.py:16` does
  `from parser import` (…11 names…); `parser.py:19299-19302` documents
  "deferred circular import… every helper those setters need is defined
  above this line."
- Cost: navigation/review burden; the bottom import is a fragile ordering
  covenant invisible at the rule definitions.
- Fix: **L** (extract condition/effect handler blocks into modules with
  explicit helper injection).

### P4. Dispatch is first-match-wins on enumeration index, with runtime `insert(0, …)` reprioritization

- Evidence: `PriorityRegistry` (`cards/ability_extraction/parser_utils.py:
  1115-1155`) sorts by (priority, name) (`:1141`), dispatch returns first
  non-None (`:1148-1154`). But priorities are just list indices: conditions
  `parser.py:5130-5133` ("Registration index IS the priority"), effects
  `parser.py:12980-12982`. Effect order = `_EFFECT_DISPATCH_ORDER`
  (`:12902`): 14 hand-placed narrow handlers (`:12905-12940`), then
  `*_EFFECT_RULES` (`:12941`; 103 `EffectPattern(` occurrences file-wide),
  `*_STRUCTURAL_EFFECT_RULES` (`:11613`, ~48 rows), then 8 singletons
  (`:12943-12954`); consumed at `parser.py:1541-1549`. Condition tiering is
  documentation-only (`parser.py:4775-4779`), and handlers are promoted by
  `_CONDITION_DISPATCH_ORDER.insert(0, …)` at `:5122`, `:4841` (also
  `:4912,4988,5075`).
- Cost: inserting a rule mid-list or at 0 silently reprioritizes everything
  after it; no explicit priority numbers to diff/review.
- Fix: **M** (named/stable priorities; ban `insert(0)`).

### P5. Expansion-specific and card-specific handler/fix families; duplicated handler-vs-fallback logic

- Evidence: 86 `_try_*` defs total (`^\s*def _try_`, range `:919-12838`),
  incl. 8 `_try_bp8_*` (`:12496-12838`, also front-loaded in dispatch at
  `:12917-12934`) and 10 `_fix_bp8_*` (`:17273-17720`). 232 literal `PL!`
  card references in `parser.py` comments (counted via regex). Fallback path
  duplicates finalize logic: `parser.py:1592-1596` calls itself the
  "Fallback-path twin of the hooks in _finalize_effect." One deliberately
  unwired helper remains documented dead weight: `parser.py:14807-14809`
  "_type_count_as_multiple is NOT wired." Negative result: no `_try_*`/
  `_fix_*` is referenced only once (name-count ≤1 test found none dead by
  that measure).
- Cost: per-expansion one-offs accumulate; twin paths must be maintained in
  sync by hand.
- Fix: **M** (promote bp8 shapes to generic rules; merge fallback twin).

### P6. `engine/build.rs` writes ~134 tracked `mod.rs` files into the source tree

- Evidence: `engine/build.rs:78-186`
  `generate_test_module_declarations` regenerates every `mod.rs` under
  `tests/test_modules` from the directory listing (called `:330-338`), with
  hardcoded exceptions (`EXCLUDED_MODULES=["pvp_room_test"]` `:89`; cfg-gate
  hack `:138-145`). It rewrites only when content differs (`:83-84,148-164`),
  so the "dirties on every build" claim is false — but right now
  `git status --short -- engine/tests` shows 34 modified `mod.rs` files (93
  insertions, 0 deletions) out of 134 tracked (`git ls-files
  "engine/tests/**/mod.rs"`), because the tree carries uncommitted new test
  files (sample diff: `effects/choice/per_card/mod.rs` +1 `pub mod` line).
- Cost: generated-but-tracked files must be committed alongside tests;
  stale/missing entries = confusing dirty trees; build has filesystem side
  effects in-tree.
- Fix: **M** (generate into `OUT_DIR` + `include!`, or gitignore + CI regen
  check).

### P7. Stale-generated-blob guard is warning-only locally

- Evidence: `engine/build.rs:254-306` computes staleness (3 mtime checks +
  manifest SHA check `:280-281`), then `:307-311`: "if stale { panic!(…) }"
  is commented out and `let _ = stale;` discards it; comment says CI
  deny-warnings must gate it instead.
- Cost: false confidence — a stale `abilities.bin.z`/`abilities_gen.rs`
  builds and tests green locally, surfacing far from cause (the comment at
  `:244-245` acknowledges exactly this failure mode). Mtime checks also
  admitted unreliable (`:278` "mtime lies after a fresh checkout").
- Fix: **S** (hard-fail on digest mismatch at least; keep mtime as warning).

### P8. Certification registry: coarse whole-file invalidation, 192/1142 coverage, add/validate checklist mismatch

- Evidence: `engine/tests/CERTIFIED_ABILITIES.json` has 192 entries
  (`len(entries)`), 191,598 B, vs 1142 abilities (`NUM_ABILITIES` in
  `abilities_gen.rs:15`). `cards/certify_abilities.py:84-111` `--check`
  invalidates on: idx out of range, `card_no` regrouped (`:91-95`),
  `ir_hash` mismatch (`:96-98`, canonical JSON hash `:58-62`), any pinned
  engine file's whole-file SHA-256 changing (`:99-104`; CRLF-normalized
  only, `:47-55`), pin file missing, or incomplete checklist (`:108-110`).
  `--check` exits 1 if any invalidated (`:131-135`). Inconsistency: `--add`
  accepts a subset of checks (`:165-169`) but `validate_entry` then
  immediately flags the missing ones.
- Cost: false invalidation churn (one edit anywhere in `phases.rs`
  decertifies); 83% of abilities uncertified.
- Fix: **M** (hash per-function/dispatch-arm region; require all 4 checks at
  `--add`).

### P9. Duplicate generated copies on disk (dual-write), some gitignored

- Evidence: `cards/compile_abilities.py:823` writes
  `cards/build/abilities_gen.rs` and `:826` writes the identical content to
  `engine/src/ability/abilities_gen.rs`; `:833-834` writes `bytecode_data.c`
  to both `cards/build/` and `platforms/snes/`. On disk but gitignored
  (`.gitignore:133,151,152,214`): `cards/build/{abilities_gen.rs (102,903
  B), cards_gen.rs (652,150 B), bytecode_data.c (669,615 B), abilities.bin,
  cards.bin}`. Only `abilities_strings.bin` is un-ignored by exception
  (`.gitignore:236`).
- Cost: stale-duplicate risk (which copy did the C port read?); ~2 MB of
  untracked generated litter per checkout. (Note:
  `condition_decoder_gen.rs`/`effect_decoder_gen.rs` headers point to their
  own generators — `generate_condition_decoder.py` L1-5,
  `generate_effect_decoder.py` L1-2 — separate from `compile_abilities.py`.)
- Fix: **S** (single canonical output; delete or document the C-side
  copies).

### P10. Quality ratchets: both baselines are empty `{}` while code comments still describe a 353-site backlog

- Evidence: `engine/tests/SOFT_GUARD_BASELINE.json` and
  `DRAIN_LOOP_BASELINE.json` are each 4 bytes containing `{}`. Ratchet
  logic: `cards/test_inventory.py:496` "count may only go DOWN", site-list
  check `:878-912` (`check_soft_guard_ratchet`), rewrite via
  `--update-softguard-baseline` `:915-920`. But `test_inventory.py:504-520`
  still narrates "353 of those 629" blind drain-loop sites as the live
  backlog. `engine/tests/TEST_QUALITY.md:3-6` is auto-generated and
  explicitly "Report-only: rows are review prompts, not failures"
  (currently small: `no_assert` (1), `no_drive` (1), `pendency_only` (3),
  rest 0) — and it is itself modified in git status.
- Cost: either the backlog was cleared and the comments are stale (false
  alarm for future readers), or the baselines were emptied without the sites
  going away (ratchet silently failing). Needs one verification run to
  distinguish — flagged, not run.
- Fix: **S** (verify counts once, then fix comments or restore baselines).

### P11. Two mega-docs with triple roles; FINDINGS has zero open rows but 1,359 lines of closed history

- Evidence: `docs/FINDINGS.md` = 1359 lines / 162,948 B; canonical status
  home (`:3-6`), yet OPEN table is empty (`:17-20` "No open rows.") and the
  bulk is long-form closed incidents; internal line refs already stale
  (e.g. `:478` cites "parser.py L15452"). `docs/TEST_AUDIT_PLAN.md` = 1553
  lines / 93,745 B; self-described "living maintenance document… policy
  canonical; dated campaign history and live backlog retained" (`:3-6`),
  with a QA table carrying a "Remaining edge focus" column (`:37-58`) and an
  instruction to update it in the same change (`:60`) — and it churns in
  parser commits (+28 lines in `943f8df3`) despite being a plan/history doc.
- Cost: navigation/search cost in both; policy, backlog, and history edited
  together in every batch makes diffs noisy and ownership unclear.
- Fix: **M** (archive closed FINDINGS rows; split TEST_AUDIT_PLAN into
  policy vs backlog).

### P12. CRLF: protection is strong on paper, residual risk documented in hashes/mtimes

- Evidence: `.gitattributes:1-27` exists: `* text=auto eol=lf` (`:2`),
  per-extension `eol=lf` for `.rs`/`.py`/`.json`/`.toml`/`.md`/… (`:5-17`),
  binary list (`:20-27`). Residual evidence it isn't sufficient in practice:
  `cards/certify_abilities.py:47-55` comment records `phases.rs` flipping
  line endings and invalidating entry 572 "with zero content change";
  `engine/build.rs:278` notes mtime-based freshness "lies after a fresh
  checkout."
- Cost: occasional phantom invalidations/warnings on Windows checkouts; no
  repo-wide churn observed in this sweep.
- Fix: **S** (already mitigated where it bit; extend content-hash checks
  instead of mtimes per item P7).

---

## T — Test-suite debt (2026-12-12 sweep, `engine/tests`: 1,314 files / 5,786 tests excl. llcg bridge)

### T1. Generic `drain_choices()` is the dominant prompt idiom (508 sites / 179 files)

- Evidence: bare `.drain_choices();` = 508 occ; `select_indices(&[0])` = 1,104 /
  438 files; `select_indices(&[])` = 525 / 285. Strict variants are rare by
  comparison (`drain_choices_taking` 105 / 46 files). The helper
  (`helpers/choices.rs:60-77`) declines skippable prompts and takes option 0 of
  mandatory ones for ANY kind; its own doc warns a wrong answer is followed by
  an absence assertion that still passes. Generated `TEST_QUALITY.md` still
  lists 93 `drain_zero_may_decline` rows.
- Cost: unexpected prompt kinds are silently answered instead of failing.
- Fix: **L** (508 sites; or make `drain_choices()` assert the kinds it saw).
- **Status 2026-12-13: DONE.** All 504 semicolon sites + 2 `let _ =` discards converted to capture+assert form (measured kinds per site via a temporary `DIAG_DRAIN_ALL` probe in `drain_choices` + filtered single-threaded runs per directory; probe removed after). Zero bare `recv.drain_choices();` statements remain under `engine/tests/test_modules` (verified by anchored grep). Semantics deliberately unchanged (`drain_choices` still declines/takes by `allow_skip`); only the discard became an assertion. Note most sites drain zero prompts (`kinds=[]`) — those now assert emptiness, turning no-op drains into regression pins.

### T2. Blind-loop ratchet at zero, but docs/baseline disagree with the tree

- Evidence: detector replica counts **0 blind loops** (matching
  `DRAIN_LOOP_BASELINE.json` = `{}` and commit `0a26d38c` "baseline 345->0"),
  yet `docs/FINDINGS.md` still narrated 345 remaining sites (fixed in Batch D1,
  see Fix log). Soft-guard detector finds 1 site vs `SOFT_GUARD_BASELINE.json`
  = `{}`: `rules/phases/live_success_rules_test.rs:604` — present only in the
  other session's uncommitted tree; HEAD is clean (verified `git show`).
  The naming regex also credits any `assert` word or `drain_choices(` call.
- Cost: canonical docs misdirect the next auditor.
- Fix: **S** (done for docs in Batch D1; site belongs to the other session's
  in-flight file when they commit it).

### T3. Direct state pokes bypass real flows at suite scale

- Evidence (line counts): `stage.stage[i] =` 1,510 / 388 files + whole-array
  assignment 2,058 / 522; zone `.cards.push` 6,437 / 852; direct internal
  triggers 653 / 213; `state.mods.` 2,963 / 591; `recalculate_constants()` 830 /
  184; `current_phase =` 131 / 82.
- Cost: impossible boards/windows exercised instead of production paths.
- Fix: **L** (incremental: route through play helpers).

### T4. Pooled-id aliasing escapes and lenient id fallback

- Evidence: `helpers/mod.rs:356-370` — `new_id()` past pool depth falls back to
  the shared template id; `.id(` = 8,045 calls / 793 files. Detector rows:
  same instance in two stage slots (`butterfly_wing_suppress_test.rs`,
  `formation_change_test.rs`), unresolvable literal `PL!-bp5-003-R` silently
  staging a different print (`distinct_group_activation_discount_q228_test.rs:323`).
- Cost: impossible boards measured; typo'd card numbers pass on the wrong card.
- Fix: **S** for flagged sites; **M** systemic guard (panic on unresolvable id /
  pool exhaustion is breaking — filler floods rely on the fallback).
- **Status 2026-12-13:** last unpinned file closed — `common.rs` consts
  `W7_SHIZUKU` (bp8-003-P) / `W7_NIJI_WITH_BLADE` (bp1-003-P) pinned by a new
  resolution test in `common.rs` itself (staging sites in `shizuku_test.rs`
  already asserted). Systemic panic guard remains rejected on evidence
  (attempted in Batch D4, broke 156 tests; rationale recorded at
  `helpers/mod.rs` `card_id`).

### T5. Duplicated setup idioms despite central helpers

- Evidence: `fn setup*` = 262 defs / 246 files (93 distinct names); local
  `fn fill_decks` = 85–90 defs (some verbatim copies of `helpers/mod.rs:706-713`);
  drive helpers (`resolve_all`/`drive_to`/`advance_to`/`play_to`) 226 / 145 files.
- Cost: every helper change is paid dozens of times; copies drift.
- Fix: **M** (mechanical hoist into `helpers/` or `test_modules/support/`).
- **Status 2026-12-13: DONE for hoistable variants.** Count-parameterised
  helpers added (`fill_decks_n`, `fill_decks_default_n`, `append_decks_n`,
  `append_decks_default_n`, `append_decks_new_ids_n`); 44 of 61 local defs
  migrated (body-classified census: delegators, param clear/append, literal +
  FILLER-const shared-id, new_id-once — verified `id()`≡`new_id()` consume
  path — and per-push distinct-instance groups). 17 defs remain local by
  design, each genuinely variant: `id_ref` peek-semantics (4, peek ≠ consume),
  hand-push extras (4), asymmetric deck sizes (4), two-id drain (1),
  energy-deck side effect (1), distinct snapshot return (1), MEMBER asym (2).
  8 `FILLER` consts orphaned by the migration were deleted (compiler-verified).

### T6. Mega test files mix many cards/waves

- Evidence: `rules/ver109_bp08_test.rs` 5,055 lines / 151 tests;
  `integration/full_round/real_card_phase_walkthrough_and_ability_suite_test.rs`
  3,966 / 66; several more >1,000 lines.
- Cost: slow fault localisation, merge friction, in-file copy drift.
- Fix: **M–L** (split by card/wave; mechanical under the single `run_all` crate).
- **Status 2026-12-13:** re-measured (ver109_bp08_test.rs was 5,127 lines;
  wave11/sections splits already extracted). Wave-10 tail executed same day:
  lines 4551–EOF (577 lines, sections 50–53) moved verbatim to
  `ver109_bp08_wave10_test.rs` with its `setup()`/`FILLER`/`W10_TOMODACHI`/
  `W7_HASU_LIVE_3`/`W7_MUS_LIVE` dependencies duplicated; ver109 now 4,550
  lines (its orphaned `TurnEngine` import removed). Suite unchanged (5977).
  Same day: `real_card_phase_walkthrough_and_ability_suite_test.rs` tail
  (lines 2930–EOF, 1,041 lines: energy-capacity/Umi/Dia/revealed-ownership/
  choice-condition/Kanon/Hanamaru/Rise-Up-High/Kosuzu) extracted verbatim to
  `real_card_phase_walkthrough_edge_cases_test.rs` (deps measured: only
  `advance_to_live_card_set_p1`/`advance_to_live_start` from the head,
  duplicated; no reverse deps). Source now 2,929 lines. Suite unchanged (5977).
  Same day: ver109 Wave-10-first block (sections 43–49, 757 lines) extracted
  verbatim to `ver109_bp08_wave10_first_test.rs` (deps: `setup()` + 9 consts
  duplicated, no reverse deps); ver109 now 3,792 lines, and its orphaned
  local W7 const block + `w7_drain`/`w7_pay_hand_cost` copies (unused since
  the bp08_sections split; six of them re-orphaned by this extraction) were
  deleted — test warnings 79→51. Same day: sections 38–42 (747 lines:
  Eri/Rin leave-stage offers, Eri live-start gates, Rin waitroom cost,
  Ranju/Karin/Hime) extracted verbatim to `ver109_bp08_wave9_test.rs`
  (deps measured: only `setup()`/`FILLER` from the head, duplicated; no
  reverse deps; orphaned `Choice` import removed from ver109). ver109 now
  2,931 lines. Suite unchanged (5977). Same day: sections 26/36/37
  (484 lines: yell-reveal counting, Library recycle/score, EdelinieN)
  extracted verbatim to `ver109_bp08_sections26_37_test.rs` (deps: only
  `setup()` duplicated; no reverse deps). ver109 now 2,446 lines. Same day:
  sections 19–24 (779 lines: Sayaka cost-scaled blades + live-start legs,
  Seras debut tutor, Eutopia most-hearts grant, Circle of Love surplus
  scoring, Aiishii wait-cost lock + cost-boost gate) extracted verbatim to
  `ver109_bp08_sections19_24_test.rs` (deps: only `setup()`/`FILLER`
  duplicated). ver109 now 1,667 lines. Same day: sections 10–18 (833 lines:
  Kotori start ability, Rin yell re-colour, Nigi deck-bottom recycle, Izumi
  wait immunity + sacrifice return, Promise two-branch choice, Honoka
  required-heart gates, Kosuzu live-start blades, Kaho mill gate) extracted
  verbatim to `ver109_bp08_sections10_18_test.rs` (deps: `setup()`/`FILLER`/
  `SERAS` duplicated; orphaned BladeColor/HeartColor/AbilityTrigger imports
  removed from ver109). ver109 now 832 lines. Same day: sections 5–9
  (374 lines: Iko baton-touch extra draw, Berry Train named-activation
  chain, Seras start-ability lock, LL joint copy sources, Ayumu
  energy-under distribution) extracted verbatim to
  `ver109_bp08_sections5_9_test.rs` (deps: only `setup()` duplicated).
  ver109 now 458 lines. Same day: sections 2–4 (270 lines: Koton
  cannot-play gate, Snow halation orange blade-heart grant, Umihare
  success-zone score-reference bonus) extracted verbatim to
  `ver109_bp08_sections2_4_test.rs` (deps: `setup()`/`dollchestra_member` +
  KOTON/SNOW_HALATION/UMIHARE/DOLLCHESTRA_VANILLA consts duplicated;
  orphans removed from ver109 head). ver109 now 170 lines. Same day:
  section 1 extracted verbatim to `ver109_bp08_section1_test.rs`
  (`setup()`/`AI_COST`/`FILLER` duplicated) and the now-empty
  `ver109_bp08_test.rs` retired — the 5,127-line mega-file no longer
  exists; its content lives in `ver109_bp08_{section1,sections2_4,
  sections5_9,sections10_18,sections19_24,sections26_37,wave9,wave10,
  wave10_first}_test.rs` + `bp08_sections/` + `ver109_bp08_stay_test.rs`.
  Inventory `--check` after the rename: no new ratchet failures (only the
  foreign uncommitted soft guard in `live_success_rules_test.rs`). Same day: `real_card_phase_walkthrough_and_ability_suite_test.rs` tail (lines 2155–EOF, 775 lines: You Q186/Q129/LiveStart, Bella, LovePeace, Hareruya, Wien, turn-limit — 14 tests) extracted verbatim (line-identical probe) to `real_card_phase_walkthrough_you_onward_test.rs` (deps: `advance_to_live_card_set_p1`/`advance_to_live_start` duplicated). Source now 2,155 lines. Suite unchanged (5987). Same day: Nico block (lines 1052–2153, 1,102 lines, 13 tests) extracted verbatim (line-identical probe; zero uses of the advance helpers, so none duplicated) to `real_card_phase_walkthrough_nico_test.rs`. Source now 1,054 lines. Suite unchanged (5987). Same day: Distortion+Ayumu block (lines 449–1050, 602 lines, 13 tests) extracted verbatim (line-identical probe; `advance_to_live_card_set_p1`/`advance_to_live_start`/`assert_energy` duplicated) to `real_card_phase_walkthrough_distortion_test.rs`. Source now 453 lines (phase-walkthrough smoke + Ai Screaam + PR-debut remainder). Suite green (5987 own-count; 5998 with concurrent foreign llcg tests). Same day: `position_change_draw_and_rotation_multi_card_fixes_test.rs` tail (lines 771–1528, 758 lines: Keke/Chisato/Natsumi/Kanon/Karin, 14 tests + 3 in-chunk advance helpers) extracted verbatim (line-identical probe) to `position_change_draw_and_rotation_late_test.rs`. Source now 771 lines. Suite green (5998). Same day: `energy_and_member_under_test.rs` Sayaka tail (lines 757–1463, 707 lines, 17 tests + `trigger_sayaka_live_start` helper) extracted verbatim (line-identical probe; head helpers `place_energy_under`/`seed_deck`/advance pair duplicated) to `energy_and_member_under_sayaka_test.rs`. Source now 757 lines. Suite green (5998). Same day: `live_each_time_victory_road_through_real_live_rounds_test.rs` tail (lines 475–1443, 969 lines: ab#1 LiveSuccess ordering T12–T18 + Baad Cage T19–T23) extracted verbatim (line-identical probe; head helpers duplicated except unused `total_all_heart`) to `live_each_time_victory_road_late_test.rs`. Source now 475 lines. Suite green (5998). Same day: `card_ability_test.rs` tail (lines 654–1392, 739 lines: Hanayo/Suki/Wien/Mia/Fu, 23 tests + in-chunk helpers) extracted verbatim (line-identical probe after one apostrophe fix) to `card_ability_late_test.rs`. Source now 654 lines. Suite green (5998). Same day: `parser_issues_e2e_test.rs` tail (lines 808–1385, 578 lines: issues 9–17) extracted verbatim (line-identical probe; advance pair + local `fill_decks` duplicated) to `parser_issues_e2e_late_test.rs`. Source now 808 lines. Suite green (5998). Same day: `erena_debut_cost_nine_or_less_opponent_wait_test.rs` tail (lines 718–1362, 645 lines: prompted-path/ownership/chooser/debut-scan/re-entry/wait-immunity/P＋ tests) extracted verbatim (line-identical probe; consts + `debuted_with_opponent_stage`/`offered_candidate_ids`/`is_waited`/`heart05` duplicated, `heart06` omitted unused) to `erena_debut_cost_nine_or_less_opponent_wait_late_test.rs`. Source now 718 lines. Suite green (5998). Same day: `performance_snapshot_audit_test.rs` review tail (lines 855–1288, 434 lines: `dump_perf_review` + TEST 11–15) extracted verbatim (line-identical probe; `setup_game`/`run_to_end_abilities`/advance duplicated) to `performance_snapshot_audit_review_test.rs`. Source now 855 lines. Suite green (5998). Same day: `fodder_only_abilities_test.rs` tail (lines 478–1114, 637 lines: bp3_004 onward, 21 tests) extracted verbatim (line-identical probe; consts + `setup`/`take`/`drain`/`pay_then_take`/`fire_dual_live_start` duplicated) to `fodder_only_abilities_late_test.rs`. Source now 478 lines. Suite green (5998). Same day: `ver109_bp08_wave11_test.rs` tail (lines 519–1110, 591 lines: Sunny Day Song + section-8 pin groups) extracted verbatim (line-identical probe; consts + `setup()` duplicated, `ENERGY_CARD` omitted unused) to `ver109_bp08_wave11_late_test.rs`. Source now 520 lines. Suite: 6004 passed, 2 failed — both foreign untracked llcg tests, proven failing at HEAD baseline via stash probe (correctly re-run from `engine/`). Same day: `position_change_multi_test.rs` formation-change tail (lines 616–1062, 447 lines incl. trailing helpers) extracted verbatim (line-identical probe; `game_state_ref`/`pending_target_options` duplicated back into the source, whose earlier tests also call them) to `position_change_multi_late_test.rs`. Source now 631 lines. Suite: 6004 passed, 2 failed (both foreign untracked llcg tests, baseline-proven pre-existing). Same day: `parser_issues_e2e_part3_test.rs` tail (lines 564–1017, 454 lines: issues 11–13 + Q206 + Saikou edges) extracted verbatim (line-identical probe; `fill_decks` + advance pair duplicated) to `parser_issues_e2e_part3_late_test.rs`. Source now 564 lines. Suite: 6005 passed, 1 failed (foreign llcg, baseline-proven). Same day: `real_card_phase_walkthrough_nico_test.rs` tail (lines 453–1108, 656 lines: cost-filter onward, 7 tests) extracted verbatim (line-identical probe; no helper duplication needed) to `real_card_phase_walkthrough_nico_late_test.rs`. Source now 453 lines. Suite: 6005 passed, 1 failed (foreign llcg, baseline-proven). Same day: `live_each_time_victory_road_late_test.rs` T18-onward tail (lines 620–1071, 452 lines: T18 force-drain, T14 own-live, Baad Cage T19–T23) extracted verbatim (line-identical probe after one kanji fix; head helpers duplicated except unused `total_all_heart`) to `live_each_time_victory_road_baad_test.rs`. Source now 620 lines. Suite green (6006 passed, 0 failed — foreign llcg failures also cleared upstream). Same day: `real_card_phase_walkthrough_edge_cases_test.rs` Kanon-onward tail (lines 522–1068, 547 lines) extracted verbatim (line-identical probe; advance pair duplicated) to `real_card_phase_walkthrough_edge_cases_late_test.rs`. Source now 522 lines. Suite green (6006 passed, 0 failed). Same day: `nahone_live_start_same_name_test.rs` sections 10–20 tail (lines 513–993, 481 lines) extracted verbatim (line-identical probe; head helpers duplicated except unused `get_heart_modifier`) to `nahone_live_start_same_name_late_test.rs`. Source now 513 lines. Suite green (6006 passed, 0 failed). Same day: `live_start_member_count_branches_draw_discard_heart_and_score_test.rs` Branch-2-onward tail (lines 264–979, 716 lines) extracted verbatim (line-identical probe; advance helpers duplicated back into the source for its earlier tests; `live_window_deltas` head-only) to `live_start_member_count_branches_late_test.rs`. Source now 283 lines. Suite: 6018 passed, 1 failed (new foreign untracked llcg test; this batch touches no engine code). Same day: `joint_card_live_start_test.rs` bp6-onward tail (276 lines: bp6 trio + identity checks) extracted verbatim (line-identical probe; advance helpers duplicated) to `joint_card_live_start_late_test.rs`. Source now 698 lines. Suite: 6018 passed, 1 failed (foreign llcg in-flight test; batch touches no engine code). Same day: `live_success_recover_different_group_name_to_hand_ll_bp5_002_l_test.rs` ab#1 tail (473 lines) extracted verbatim (line-identical probe; `fill_deck` + `force_live_success` duplicated) to `live_success_recover_different_group_name_late_test.rs`. Source now 448 lines. Suite green (6019 passed, 0 failed). Same day: `copied_ability_registration_lifecycle_test.rs` re-grant-onward tail (451 lines: withdraw/re-grant, two-source, zone-exit, real-phase-walk, filter discrimination) extracted verbatim (line-identical probe after one tab-byte fix; consts + reader/staging helpers duplicated, `KINOKO`/`arm_live_success_window` omitted unused) to `copied_ability_registration_lifecycle_late_test.rs`. Source now 513 lines. Suite green (6019 passed, 0 failed). Same day: `ver109_bp08_sections10_18_test.rs` sections 15–18 tail (361 lines: Promise/Honoka/Kosuzu/Kaho) extracted verbatim (line-identical probe; `FILLER` + `setup()` + SUGARBEAT consts duplicated) to `ver109_bp08_sections15_18_test.rs`. Source now 494 lines. Suite green (6021 passed, 0 failed). Same day: `liella_milled_per_unit_blades_test.rs` optional-pay recovery tail (517 lines, 9 tests) extracted verbatim (line-identical probe; no helper duplication needed) to `liella_milled_per_unit_blades_recovery_test.rs`. Source now 379 lines. Suite green (6021 passed, 0 failed). Same day: `double_baton_touch_draw_deploy_q193_q194_test.rs` string-path tail (351 lines: string-parsing helper + explicit/choice double-baton paths) extracted verbatim (line-identical probe; advance/drain helpers duplicated) to `double_baton_touch_string_path_test.rs`. Source now 485 lines. Suite green (6029 passed, 0 failed). Same day: `performance_snapshot_audit_test.rs` TEST 8–10 outcome tail (325 lines) extracted verbatim (line-identical probe; `setup_game`/`run_to_end`/`dump_perf` + advance duplicated) to `performance_snapshot_audit_outcome_test.rs`. Source now 531 lines. Suite green (6029 passed, 0 failed). All previously >1,000-line owned test files are now split (foreign untracked llcg tests excluded; the split outputs themselves are among the largest remaining files). Same day: `look_count_from_total_live_score_test.rs` tail (lines 463–811, 349 lines: picked-card routing, unpayable-cost fizzle, multi-fire, deck-boundary and live-zone score-reading cases — 11 tests) extracted verbatim (line-identical probe; `trigger_live_success`/`setup_honoka`/`pay_optional_cost`/`pay_cost_and_get_look_count`/`drain_after_look` duplicated) to `look_count_from_total_live_score_late_test.rs`. Source now 461 lines. Suite green (6029 passed, 0 failed). Same day: `parser_issues_e2e_test.rs` issues 5–7 tail (lines 344–806, 463 lines: Solitude Rain heart-colour scoring, Natsumi blade ×4, Hajimari required-heart set ×3 — 8 tests + `distinct_note_colors` helper) extracted verbatim (line-identical probe; advance pair + `fill_decks` duplicated, `HeartColor` import moved) to `parser_issues_e2e_issues5_7_test.rs`. Source now 341 lines (orphaned `HeartColor` import removed). Suite green (6029 passed, 0 failed). Same day: `reyell_order_and_combinations_test.rs` both-orders tail (lines 317–806, 490 lines: Daisuki+Umi, Umi+Mitsuki incl. generated-actions pin, Natsumi+MIRAI TICKET, LiveStart ±yell-count, yell-from-bottom — 7 tests + 3 run-helpers) extracted verbatim (line-identical probe; 16 consts + 4 deck/yell helpers duplicated) to `reyell_order_and_combinations_both_orders_test.rs`. Source now 307 lines (8 orphaned consts removed; unused `HeartColor` import dropped from the new file). Suite green (6029 passed, 0 failed). Same day: `b9_more_test.rs` Tiny Stars tail (lines 238–799, 562 lines: mid-file `HeartColor` import + `trigger_live_start` helper + 7 tiny-stars tests + Kanan timing test) extracted verbatim (line-identical probe) to `b9_more_tiny_stars_test.rs`. Source now 237 lines (`HeartColor` import relocated to the head — head tests still use it). Suite green (6038 passed, 0 failed). T6 is now parked: every owned test file is <810 lines; further splits are diminishing-returns churn.

### T7. Reveal/yell state fabricated instead of driven

- Evidence: `revealed_cards` seed ops 180 / 62 files; `yell_occurred = true` 32 /
  19; seat-tagging door `push_revealed_card` only 19 / 9 files.
- Cost: owner/scope tagging and reveal lifecycle — the conservation-bug class —
  bypassed precisely where yell scope is under test.
- Fix: **M** (migrate seed sites to `push_revealed_card`).
- **Status 2026-12-13: DONE for push/clear sites.** All 24 `revealed_cards.clear()`
  → `clear_revealed_cards()` (meta-aligned; also fixes stale-meta misalignment)
  and all 107 `revealed_cards.push(...)` seeds (context-classified per file:
  seat 0 `RevealType::Yell`, except the both-players walkthrough pair at
  seats 0/1) → `push_revealed_card(...)`; the one whole-vec assignment site
  converted likewise (ids collected first to satisfy the borrow checker).
  Cheer-buffer pushes (2) intentionally untouched (seat already encoded).
  Remaining seed form: `yell_occurred = true` (32 sites) — no helper door
  exists; a trivial setter would be API invention, left as direct field sets.

### T8. Confusable card numbers: 2 unpinned files (63 pinned healthy)

- Evidence: `TEST_QUALITY.md` similar-cards detector: 63 rows pinned with
  `assert_card_identity`; 2 unpinned: `live_start_aqours_center_cost_nine_…`
  (bp2-001-R vs pb1-001-R) and `rules/bp08_sections/common.rs`
  (bp1-003-P vs bp8-003-P).
- Fix: **S** (Batch D1: identity asserts added in both files' staging sites).

### T9. "Characterization / expected-fail" naming is stale

- Evidence: `strict_engine_bug_expected_fail_test.rs` header itself states every
  named bug is fixed and all ten pass as regression pins; assert messages still
  said "engine gives {value}".
- Fix: **S** (Batch D1: renamed to `strict_engine_regression_pins_test.rs`,
  phrasing fixed).

### T10. Absence-only / pendency-only residue (detector-measured, 5 sites)

- Evidence: generated buckets `no_assert` 1, `no_drive` 1, `pendency_only` 3.
- Fix: **S** (Batch D1: prompt kinds named at the live_start_aqours and
  hard_tier sites; timer test asserts via new `Timer::label()`; the sayaka
  `no_drive` leg is a generation-parity test — documented false positive, the
  generation gate is the contract and direct activation is not refused).

### T11. Blind fixed-count phase stepping (4 sites)

- Evidence: `TEST_QUALITY.md` `blind_phase_stepping` rows: zero_tested (×1),
  energy_state (×1), debut_cost_ten (×2) — all `for _ in 0..5 { game.pass() }`
  to reach LiveCardSet.
- Fix: **S** (Batch D1: converted to `advance_to_phase(LiveCardSetFirstAttacker)`).

### T12. Warning rot: silenced discards and blanket dead-code allows

- Evidence: `let _ =` 109 / 76 files; `#[allow(dead_code)]` 17 / 14 files incl.
  whole-impl allows in helpers; `use crate::helpers::*` in 1,125 files hides
  unused imports. Zero real `#[ignore]`/`assert!(true)`.
- Cost: dead helpers accumulate invisibly.
- Fix: **S–M** (narrow impl-level allows in touched files).
- **Status 2026-12-13:** blanket impl allows in `helpers/{choices,mod,assertions,diagnostics}.rs`
  removed; compiler enumerated the truly-dead subset, deleted
  (`find_firable_ability`, `count_debug_trace`, the whole unused
  BoardSnapshot subsystem in assertions.rs). The diagnostics dump family
  (`dump_structured_log`/`dbg_all`/…) kept under a single narrowed allow on
  that impl (on-demand debugging tooling, documented). Also swept in this
  session (found while working): lib unused imports in `util.rs`/`zones.rs`/
  `per_unit.rs`/`utility.rs` (leftovers of the E4 split), unused
  `CountSource::{One,Zero,Scalar}` variants + unread `PerUnitRequest.moved_cards`
  (E10 leftovers), dead `PolicyNet::action_logit`, unused-mut/vars in
  `modifiers.rs`/`game_setup.rs`/`live_game.rs`, noop clone in `change_state.rs`.
  Test-crate warning count 77→73, lib 24→(see fix log).

---

## Fix log

- **2026-12-12, Batch D1 (test/docs debt quick wins + P7 + E5)**:
  P7 digest mismatch now hard-fails `engine/build.rs` (mtime-only staleness
  stays a warning; verified digest matches today). T2/P10 stale backlog text
  corrected (`docs/FINDINGS.md` DRN/DRN-1, `cards/test_inventory.py` narration;
  baselines verified correct for the committed tree). T8 identity pins in the
  Deep Resonance file + `shizuku_look`. T9 rename + phrasing. T10 prompt kinds
  named (Deep Resonance ×2 as SelectTarget, hard_tier gate as SelectCard),
  `Timer::label()` added + asserted. T11 four blind-step sites →
  `advance_to_phase`. E5: `expand_constituent_candidates` now builds the
  qualifying-constituent set in ONE DB scan per pool instead of per name per
  candidate (`util.rs`). Suite at commit: 5966 passed / 0 failed (full run).
  Note: the Q361/Q359 Batch-C changes and this batch are unpushed local
  commits; `master` was fast-forwarded to include Batch C after a branch
  switch mid-session.
- **2026-12-12, Batch D2 (T4 flagged sites)**:
  `butterfly_wing_suppress_test.rs` — both tests staged the SAME pooled
  filler id in two stage slots; now distinct instances via `new_id`.
  `distinct_group_activation_discount_q228_test.rs` — the cost-11 leg used
  literal `PL!-bp5-003-R`, which does not exist (prints are AR/P/R＋/SEC);
  `game.id()` silently fell back to another print. Now the P print with
  `assert_card_identity` on both cost-ten and cost-eleven fixtures.
  `formation_change_test.rs`'s duplicated-id board is the intentional
  regression fixture for the slot-keyed plan (doc comment says so) — left
  as-is. E8's `PreviousSelected` unification and E10's
  `moved_count_by_precedence` were found already landed by the parallel
  session (sweep was stale there); the only E8-adjacent change from this
  session is `can_activate_effect` now threading `chosen_names`, riding
  along uncommitted in `resolver.rs` with that session's diff. Suite at
  commit: 5966 passed / 0 failed (full run over the shared dirty tree).
- **2026-12-12, Batch D3 (T7 migrations + T5 exact-duplicate hoist)**:
  T7 — yell seed sites in 8 files migrated from direct
  `revealed_cards.push/clear` to `push_revealed_card` (owner-tagged
  `RevealType::Yell`) and `clear_revealed_cards()` (meta-aligned resets):
  the two You pb2-005 files, Yoshiko pb2-033, the discard-revealed re-yell
  pair, both no-blade-heart files, the strict pins file, and this session's
  Q361 file. T5 — deleted 27 local `fill_decks` copies whose bodies were
  semantically identical to `helpers::fill_decks` (15 split-loop + 12
  joint-loop variants; call sites now resolve to the central helper via
  the existing `crate::helpers::*` glob). Remaining local variants differ
  in deck size (10/12/20/40/50/60) and stay until a count-parameterised
  helper replaces them. Suite at commit: 5967 passed / 0 failed (full run
  over the shared dirty tree; one transient q298 failure mid-batch was
  the parallel session's in-flight E2 constant-count change, since fixed
  by them — verified isolated + full green).
- **2026-12-12, Batch D4 (T1 yell-dir sample)**:
  The eight bare `drain_choices()` sites under `jidou/yell/` now capture
  and assert the drained prompt kinds (empty-after-decline sites assert
  `seen.is_empty()`; performance-entry loops assert kinds ⊆
  {SelectAutoAbility} or {SelectAutoAbility, SelectCard}, measured via a
  temporary DIAG print run, since removed). Remaining ~500 generic
  `drain_choices()` sites (T1) continue in later batches. Note: during
  this batch the parallel session's E3/E4 extraction saves repeatedly
  broke compilation mid-flight (util `per_unit`/`zones` module moves,
  `modifiers.rs` brace imbalance at the `accumulate_constant_entry`
  tail); one extra closer in that tail was removed from this session
  (`modifiers.rs` left uncommitted for that session to land with their
  extraction) and the tree was re-verified stable+green before commit.
  Suite at commit: 5967 passed / 0 failed (full run over the shared tree).
- **2026-12-12, Batch D4 (round-2 claims: E1/E2/E3/E4/E5/E6/E7/E10/E11
  remainders + P1/P2/P4/P5/P6/P11)**:
  P6: build.rs generates test modules into OUT_DIR (`#[path]` decls, inline-
  mod `include!` in run_all.rs); 132 tracked generated `mod.rs` deleted.
  P11: FINDINGS closed history → `docs/archive/FINDINGS_CLOSED.md`;
  TEST_AUDIT_PLAN split into policy + `TEST_AUDIT_BACKLOG.md` (verbatim).
  P1: `TEST_INVENTORY.json` untracked/gitignored. P2: normalize steps are
  now an explicit `_steps` table (regen `unique_abilities` byte-identical).
  P4: effect dispatch named bands 1000/2000/3000/4000 (order verified
  identical). P5: fallback twin merged into `_apply_shared_finalize_hooks`
  (regen-identical verified). E2: `*_with_mods` twins across count/matching/
  per-unit helpers; basis = evaluation kind (Q304 effective in conditions,
  Q298 printed in tallies — both pins green). E3: commit tail extracted.
  E4: `util/{per_unit,distinct,zones}.rs` split out of util.rs (4549→~3580
  lines) with re-exports. E5: name index adopted in `qualifying_name_set`.
  E6: `pay_sequential_cost` extracted. E7: `scan_cond_skip!` macro unifies
  stage/live prefilters. E10: shared `per_unit_zone_cards`. E11: unknown-
  owner pass logged. E1: `tm_event_matches` dedupes movement.rs filters
  (field consolidation still blocked on the other session's uncommitted
  tracking.rs/game_state/mod.rs fixes). Also: HEAD manifest↔abilities
  digest pair was inconsistent (pre-existing) — regenerated via
  compile_abilities (bin.z/gen.rs unchanged). Full-run evidence: see the
  verification run recorded with this change (other session's uncommitted
  T4 exact-print helpers change + llcg work can flap independently).
- **2026-12-12, Batch D5 (round-3 remainders)**:
  E2 twins completed (`matching_ids_`, `count_matching*_`, `count_filtered_`,
  `resolve_per_unit_*_with_mods`) with basis-by-evaluation-kind semantics
  (Q298+Q304 both pinned green). E3 accumulation-loop extraction attempted
  and reverted (brace imbalance; HEAD loop block transplanted back —
  prologue/commit extractions remain). E4: `util/zones.rs` split (ZONE
  HELPERS). E6: `apply_per_unit_source_overrides` extracted from
  `calculate_gain_multiplier` (resource.rs hunks from the parallel session
  ride along in the same commit, D1 precedent). E1: `write_batch_views`
  unifies the typed-twin batch writers in modifiers.rs. P1: remaining
  generated MD inventories untracked+gitignored (CI regenerates first).
  P2: `_fix_energy_difference_dynamic_count` folded into
  `_canonicalize_dynamic_counts` (regen `unique_abilities` identical).
  P8: per-function pins (`path#fn` → `fn:<name>:<region sha>`, back-
  compatible whole-file pins unchanged; probe-verified stability).
  P9: canonical-ownership comments at compile_abilities dual writes +
  regen_all.sh stale gitignore-line refs fixed.
  Suite: 5967 passed / 0 failed (full run; other session's uncommitted
  T4 helpers change stashed for the run and restored after).
- **2026-12-13, Batch D6 (E5/E6/E9 residuals + P2 folds + P5/P9/P8-docs +
  T1/T4/T5/T7/T12 + found-while-working sweep)**:
  Baseline established first: 5976 passed / 0 failed on the incoming dirty
  tree (other sessions' `resource.rs`/`llcg`/3DS work left untouched).
  E5: `_for` heart/character twins; one-probe `matches_with_mods`. E2
  residual closed (looked-at re-prompt now effective-cost). E6:
  `handle_optional_cost_payment` decomposed into 7 helpers (behavior-identical
  moves; misindented sequential-subcost block reindented). E9: snapshot
  owner vecs + history filtering; E11 reveal-pool fallback now logged.
  Dead code (E12-class, compiler-verified): `PerUnitRequest.moved_cards`,
  `CountSource::{One,Zero,Scalar}`, `claim_live_success_fire`,
  `unit_names_own_group` wired instead of deleted, `PolicyNet::action_logit`,
  lib unused imports (E4-split leftovers). Parser: P2 folds ×3 +
  finalization `_steps` table (each regen-hash-identical, sha256
  `c0553fb3…`; sunny-day fold attempted and reverted on hash evidence —
  idx 324 top-level `group_names` — promoted by rename instead); P5 generic
  renames ×4; P3/P9 stale doc/gitignore lines; P8 docstring + cp932 crash
  fix (found while working). Tests: T1 DONE (506 sites converted,
  DIAG-measured, zero bare drains remain); T5 (44/61 fill_decks hoisted,
  parameterized helpers; 17 genuinely-variant locals kept); T7 (24 clears +
  107 pushes + 1 assignment migrated to the meta door); T4 common.rs pin
  test; T12 blanket allows removed (dead BoardSnapshot subsystem deleted,
  diagnostics dumpers kept under one narrowed allow). P8 baseline proven by
  clean-HEAD worktree: 147/192 invalidated pre-existing (zero net added).
  Suite: 5977 passed / 0 failed (full run; +1 new pin test). Remaining open
  after this batch: E1 field consolidation, E3 per-arm splits, E6
  `resource.rs` halves (other session's file), P2 remaining corpus folds,
  P3 monolith extraction, P8 recertification (147 human re-reviews),
  T3 incremental, T6 mega-file splits (Wave-10 block sized/ready).
- **2026-12-13, Batch D7 (post-D6 continuation: E3 arms complete, P2/P3 folds,
  T6 splits ×7)**:
  P2: member-with-energy + revealed/different-name/chosen-colour/included-heart
  sequenced into the COR wrapper tail (each regen-hash-identical, sha256
  `c0553fb3…`); `_CORPUS_FIXES` now 6 entries (wrapper + 5 card-specific named
  passes kept by design). E3: all 8 `accumulate_constant_entry` arms extracted
  (`accumulate_*_constant` helpers, verbatim bodies); the loop is now a pure
  dispatcher. (One full run showed a single foreign llcg failure, proven
  pre-existing by stash-baseline at HEAD `modifiers.rs`.) P3: validation
  tables + `_validate_effect` (205 lines) and the semantic cluster (849 lines)
  extracted line-identical (probe-verified vs HEAD) to `parser_validate.py`;
  parser re-exports the pipeline entry points, extract/pipeline_report imports
  unchanged. T6: ver109 mega-file retired into 10 split files; real_card suite
  3,970→453 lines (edge_cases/you_onward/nico/distortion extractions);
  position_change, energy-under Sayaka, live_each_time, card_ability and
  parser_e2e tails extracted — every move line-identical probe-verified with a
  green full suite after each batch (5977→5998 passed; growth is concurrent
  foreign llcg tests). Sweep: inventory `--check` shows only the foreign
  soft-guard + generated-doc diffs; remaining `#[allow(dead_code)]` sites are
  documented kept-by-design (compat cfg shims, RAII guard fields, bins).
  Still open (documented in the status table): E1 field consolidation (no safe
  increment without migrating ~180 hits), E6 `resource.rs` halves (other
  session's uncommitted file), P8 147 human recertifications, P3 handler/
  cascade blocks (callback injection), T3 incremental, remaining >1,000-line
  T6 files (erena, performance_snapshot_audit, fodder_only, wave11,
  position_change_multi, parser_issues_e2e_part3). Suite at last batch: 5998
  passed / 0 failed (full run).
- **2026-12-13, Batch D8 (T6 continuation)**:
  `look_count_from_total_live_score_test.rs` picked-card/deck-boundary tail
  (349 lines, 11 tests) extracted verbatim (line-identical probe; five head
  helpers duplicated) to `look_count_from_total_live_score_late_test.rs`;
  source now 461 lines. Suite: 6029 passed / 0 failed (full run). Still
  open (per status table): E1 field consolidation (blocked on the foreign
  `tracking.rs` diff), P8 recertification (human per-entry), P3 handler/
  cascade blocks (callback injection), T3 incremental, remaining
  700–810-line T6 files (reyell_order, b9_more,
  sections19_24, you_onward, …).
  Also same day: `parser_issues_e2e_test.rs` issues 5–7 tail (463 lines,
  8 gameplay tests) extracted verbatim (line-identical probe) to
  `parser_issues_e2e_issues5_7_test.rs`; source now 341 lines, orphaned
  `HeartColor` import removed. Suite: 6029 passed / 0 failed (full run).
  All moved tests are behavioural gameplay tests (drive `TestGame`, assert
  observable modifiers/zones) — no parser-structure or JSON-reading asserts
  (verified by grep on both extraction files).
  Also same day: `reyell_order_and_combinations_test.rs` both-orders tail
  (490 lines, 7 tests) extracted verbatim (line-identical probe) to
  `reyell_order_and_combinations_both_orders_test.rs`; source now 307
  lines (8 orphaned consts removed). Suite: 6029 passed / 0 failed
  (full run).
  Also same day: `b9_more_test.rs` Tiny Stars tail (562 lines, 8 tests)
  extracted verbatim (line-identical probe) to
  `b9_more_tiny_stars_test.rs`; source now 237 lines. Suite: 6038 passed
  / 0 failed (full run). T6 splits parked below ~810 lines — remaining
  TECH_DEBT work is the real-items list (E1 consolidation, P8 human
  recertification or retirement, parser P2/P3 residuals, T3 pockets).
- **2026-12-13, Batch D9 (audit-driven rewrites; 3 subagent audits:
  parser fidelity, engine evaluation, vacuous tests)**:
  Parser wrong-gameplay #1 FIXED: Hanamaru `PL!S-bp2-007` ab#1 cost leg 2
  (bare move to deck bottom) shipped with no source/count/card_type
  (idx 128, the only source-less move_cards in the corpus) — generic
  reveal→bare-move linking added to `_normalize_cost_shape`
  (`source=revealed_cards`, count/card_type inherited from the reveal
  leg); regen diff = exactly idx 128. Engine rewrite (found while
  proving it): cost-choice epilogues unified — `settle_deferred_costs`
  now takes an explicit verdict at every site (finalize, reveal A/B,
  hand-payment finishes, auto-declines, choice_condition branch);
  shared `finish_sequential_cost` resumes half-paid sequentials in all
  epilogues; `mark_cost_paid` refuses premature marks on half-paid
  SequentialCosts (declines excepted, verdict-before-mark reorders at 5
  sites); `classify_resume` gained the pending-actions Reprocess arm;
  `check_zone_cost_availability` counts the GameState revealed pool for
  `revealed_cards` sources. Behavioural: Hanamaru pay (revealed live →
  deck bottom, then look) + decline (hand/deck exact) tests — both legs
  are observable printed outcomes. Suite: 6048 passed / 0 failed (full
  run). NEXT ranked actual issues from the audits (not yet done):
  parser Kanon deploy-or-hand two-option collapse; parser `custom`
  hard-fail guard; engine fail-open sweep (compare_counts⇒true,
  unhandled draw source⇒Ok, energy_state wait⇒pass, unknown owner⇒P1,
  has_moved subject/exclude_self discard, ability-filter evaluator
  split); Tier-S vacuous test rewrites (s9 tautology, cascade-smoke
  conditional, q39 smoke delete, s_bp2_021 disjunction, replacement
  trio); E1 movement legs (pool extraction + M1d gate).
- **2026-12-13, Batch D10 (engine fail-open sweep, audit #2/#8/#9/#12/#13)**:
  `compare_counts` now fails CLOSED on unknown operators (warn + false);
  five duplicated fail-open sites routed through it (state-change cost
  limit, required-hearts score filter, constant cost-reduction threshold,
  heart-colour gate, ability-filter gate). Corpus probe first: only
  known spellings reach count comparisons (`in`/`values` membership and
  front-cost comparison already return earlier); full suite green proves
  no live gate depended on the old default. Also: `energy_state="wait"`
  arm implemented (was unconditional pass; unknown states fail closed);
  position condition unknown spellings fail closed (+left/right aliases);
  unhandled draw/shuffle sources now return `Err` (was silent Ok no-op;
  corpus draws are deck-only, audited); DynamicCount owner resolved via
  `locate_card` (was stage-contains/P1-default), centre-slot default and
  unknown-reference silent-0 now warn + 0; movement dispatch gained
  `has_moved`/`not_moved` standalone arms (were occupancy-fallback /
  unconditional true) and unknown movement+location fails closed;
  `execute_custom` parse-gap now logs at error; `Unsupported` conditions
  now run field pre-dispatches before failing closed at dispatch.
  Suite: 6049 passed / 0 failed (full run). Next: D11 has_moved subject
  resolution (temporal exclude_self + standalone subject) with
  distinguishing behavioural tests (Special Color centre-move vs
  side-move; Chisato other-member-move draw).
- **2026-12-13, Batch D11 (has_moved subject resolution)**:
  Parser stamps `self_target` on temporal `has_moved` nested nodes whose
  printed subject is このメンバー (regen diff = exactly idx 1072 Kinako
  bp4-017, 1074 Natsumi bp4-020, 1134 Chisato sd2-003). Engine: temporal
  (state.rs) and standalone (movement.rs `evaluate_has_moved`) now resolve
  the printed subject — `exclude_self` → any OTHER stage member moved;
  `position` → current slot occupant matching group filter moved (empty
  slot never widens); `self_target` → activating/triggering member moved;
  group-only → any group member moved; unqualified temporal keeps the
  any-member scan (Live with a smile! shape), standalone keeps
  position_change_events watcher default. Previously both evaluators
  discarded every qualifier (self-move satisfied 「ほかのメンバー」;
  other-move satisfied 「このメンバー」). Behavioural distinguishing tests:
  sd2-003 other-move→no bonus / self-move→bonus, bp5-014 self-move→no
  debut draw, Special Color side-Liella!-only-move→no score. (Stash-
  baseline re-run starved twice under concurrent-build contention;
  distinguishing established by code path — fire_trigger sets no
  triggering member, so the old any-scan credited both negative cases.)
  Suite: 6061 passed / 0 failed (full run). Next ranked rewrites:
  owner-resolution unification (unknown owner⇒P1 across resolve_master_id,
  phase gate, reveal owner, dynamic counts), Tier-S vacuous-test rewrites,
  parser `custom` hard-fail guard.
- **2026-12-13, Batch D12 (owner-resolution unification)**:
  `resolve_master_id` fallback now uses `locate_card` seat (all zones incl.
  decks/under/exclusion) instead of the narrow `owner_of_card` — which
  stays narrow for its physical-zone callers (movement recorder prefers
  non-deck zones by design, modifiers.rs). `resolve_target_player[_mut]`
  unknown/`both` targets now log at error. Condition `resolve_self_player`
  prefers the queue entry's recorded player, then `locate_card` (was
  `contains_card` scan missing deck/under/transient owners). Phase gate
  fails closed on unknown owner (was pass-on-both-arms) and unknown phase
  string (corpus spellings audited: main/active_phase/live_phase only).
  `target_player_index` returns `None` for unresolvable masters instead of
  defaulting self→P1/opponent→P2. Opponent-live-success owner via
  `locate_card`, fail-closed when unresolvable (was: off-zone P2 card
  classified P1-owned, inverting whose success counts). Behavioural pin:
  Strawberry Trapper owned by P2 sitting in P2's main deck measures P1's
  success → +2 (old code measured P2's failed result). Suite: 6070 passed
  / 0 failed (full run). Next: Tier-S vacuous-test rewrites (s9 tautology,
  cascade-smoke conditional, q39 smoke, s_bp2_021 disjunction, replacement
  trio), parser `custom` hard-fail guard.
- **2026-12-13, Batch D13 (Tier-S vacuous-test rewrites)**:
  s9 heart test: literal tautology (`check || !check`) replaced with
  discriminating before/after counts (heart01 1→2 visible to the
  requirement check, verdict honestly false while heart00 missing,
  both pipelines pinned colour-for-colour). Replacement/source smokes:
  hand-pushed movement events replaced with real resolver MoveCards
  executions (submission-order recording; cause = activating card on a
  real move). Deleted `replacement_two_on_one_event_choose_order`
  (hand-push duplicate of the rewritten s9 test) and
  `q39_q34_q33_q31_q29_basic_pins` (asserted only DB existence for five
  named rulings). Cascade smoke: conditional body (zero asserts when
  hand check failed) made unconditional with a loud hand assertion.
  s_bp2_021: soft `if let Some(choice)` prompts became strict expects;
  disjunctive asserts (`contains || len+1`, `revealed || !deck`) became
  exact deck-bottom/length and revealed-pool assertions. Suite: 6068
  passed / 0 failed (full run; −2 deleted vacuous fns). Next: Tier-A
  redundant existence tests (behavioural siblings exist — kaguya dup,
  parser-e2e issue13-15 trio, you_bp3_005 verdict-only, maki/hanamaru
  parse pins) + parser `custom` hard-fail guard.
- **2026-12-13, Batch D14 (Tier-A redundancies + parser custom gate)**:
  Deleted existence-only fns whose cards are driven behaviourally
  elsewhere (verified per card): kaguya duplicate (sibling drives the
  real LiveSuccess recovery), parser-e2e issue13/15 (Mitsuki/MIRAI
  TICKET driven in reyell both-orders tests), and the whole
  `live_success_compare_revealed_draw_test.rs` (Maki/Hanamaru parse pins +
  You verdict-only fn — all superseded by behavioural siblings:
  q301-crossroads, success-zone stage-cost, and the completed
  differential test). Issue14 Koware was NOT redundant (its LiveSuccess
  surplus effect had no behavioural test): replaced with two driven
  tests (opponent surplus 3→lost+score+1; surplus 1→lost, no score).
  Parser: `custom` removed from `_KNOWN_ACTIONS`; extraction now
  hard-fails on any untyped `custom` action node post-normalize
  (validate-only run verified: 0 nodes in current corpus). Suite: 6071
  passed / 0 failed (full run, private target dir — shared dir was
  corrupted by concurrent-session build races, E0786). Next: D15 E1
  movement-source legs (pool extraction + tm-empty gate + leg tags).
- **2026-12-13, Batch D15 (E1 movement-source legs)**:
  `resolve_moved_cards_source` new-format sourcing now goes through the
  single `preceding_moved_pool()` chain (ctx → enqueue snapshot →
  global) instead of its open-coded copy, preserving the one divergence
  (Some(empty) snapshot stays terminal-empty → turn-wide branch) and
  tagging the `[MOVED_SOURCE]` trace with the supplying leg. The
  tm-empty per-card pass is gated: an id with no typed movement fact is
  rejected when the turn log is populated (fixture seeding no longer
  passes zone filters for free); production ids pass via snapshot leg
  (enqueue-time typed snapshot — Q358 watchers 2–3 resolve after the
  batch itself is cleared), a live typed-batch entry (post-live
  placements derive Unknown-zone facts legitimately), or an entirely
  empty turn log (fixture world). First gate iteration (typed fact must
  carry a known destination) broke Q358's three failed-live placements
  — traced via [MOVED_SOURCE] legs, corrected as above; no test edits.
  Field deletion (`recently_moved_cards` Option) remains deferred
  (~180-hit fixture migration). Suite: 6071 passed / 0 failed (full
  run, private target dir). Next: Tier-A/B leftovers (Dia heart-clause
  behavioural test, setsuna/love-wing parse-pin deletions), then
  remaining audit items (ability-filter evaluator split, placement
  destination validation, queue u8 index).
- **2026-12-13, Batch D23 (parser fragile gates)**:
  Corpus fixes generalised from exact phrases to printed shapes, each
  regen-verified ZERO `unique_abilities` diff: Mia
  `_fix_selected_vs_self_or_gate` now gates on the two-alternative
  shape (「場合についても同じことを行う」) with self-targeting scoped by
  the printed selected-vs-self subjects (both present required —
  a per-leg 「このメンバー」 check lost Mia's own stamp, caught by diff
  probe); Hime select count read from 「のうちNつを選ぶ」; Rina leg-1
  gate regexed for any count and `group_names` carries ALL printed
  『』 groups (was `[groups[0]]`); Nico blade/cost clause fragments
  read from text with literal fallbacks. Solitude recolour fix was
  already fully text-derived. Suite: 6076 passed / 0 failed (full
  run, private target dir, jobs=2 after repeated E0786 metadata
  corruption under parallel-build memory pressure). Remaining:
  parser_front handler payload derivations (audit #5/#6), P1-3 E1
  field deletion (tracking.rs still foreign-modified), P1-5 queue u8,
  P2 thin jidou + latent silences.
- **2026-12-13, Batch D24 (P2-7 latent silences)**:
  Visibility-only fixes behind corpus probes: unsupported
  `modify_yell_source` now warns (was debug; corpus is deck_bottom-only);
  unknown `modify_score` operations warn at both delta sites (was silent
  delta 0; corpus ops are add/remove/set); unknown `card_property`
  warns at both move matchers (was silent reject-all; all six corpus
  spellings already covered). `grant_blade_heart` already error-logs —
  unchanged. No behaviour changes. Suite: 6076 passed / 0 failed
  (full run, private target dir, jobs=2).
  Remaining: parser_front payload derivations, HS-bp8-018 thin-jidou
  test, queue u8 widening, E1 field deletion (tracking.rs blocked),
  P8 decision.
- **2026-12-13, Batch D25 (Q58/Q59 turn-limit rulings)**:
  Identified uncovered Q58–Q61 from qa_data.json (generic rulings,
  no related cards). Q58 (two copies fire independently) and Q59
  (leave+return resets ターン1回) now have behavioural tests on
  Kanon sd2-012. Q59 exposed a real engine gap: turn-limit keys are
  (instance, ability, turn) with no zone epoch, so a stage-exit+return
  did NOT reset — fixed at the recorder choke point
  (`push_movement_event`: stage→non-stage exits clear the card's
  turn-limit entries; stage↔stage keeps them). Pre-fix Q59 test failed
  (heart stuck at 1), post-fix passes (2). Q61 (decline at trigger) is
  not applicable to this engine's prompt model — single autos
  auto-resolve without a prompt; documented in the test file, no test
  written. Thin-jidou audit recheck: HS-bp8-018 and the other flagged
  cards are in fact driven (scanner direct-count artifact) — item
  closed. Suite: 6078 passed / 0 failed (full run, private target
  dir, jobs=2). Remaining: parser_front payload derivations, queue
  u8 widening, E1 field deletion (tracking.rs still foreign-modified),
  P8 decision.
- **2026-12-13, Batch D26 (parser_front payload derivations)**:
  Kanji/fullwidth counts now parse (`as_int_mixed` in parser_utils:
  digits, full-width, 一–九, 十 compounds) in the front handlers that
  previously missed kanji-spelled counts entirely and fell through to
  generic parses (start-ability-lock cost limit — the generic reading
  is the OPPOSITE restriction; opponent-draw count; energy-return
  draw/discard counts; return-member-deploy counts). Energy-under
  handler now derives per-host cap (それぞれN枚まで) × host count
  (this member + counted others) instead of pinned 2/2, with a
  regex-shaped gate. Sacrifice/return counts read from the printed
  clause. Every derivation regen-verified ZERO `unique_abilities`
  diff (current users all spell digits). Suite: 6078 passed / 0 failed
  (full run, private target dir, jobs=1 after repeated E0786/rustc
  resource crashes under concurrent builds; includes one-line visibility
  widen of `choose_fast_in_dag_choice` to unblock the foreign
  regret_miner bin).
  Remaining: handler gate phrases that are still exact (activate-
  named quoted form, sacrifice このメンバー以外 anchor — shape-defining,
  kept), queue u8 widening, E1 field deletion, P8 decision.
- **2026-12-13, Batch D27 (queue index u8→usize)**:
  `AbilityQueue.current_index`, `QueueState` entry_index (×4), and the
  constant-context stack widened u8→usize; saturating/try_from caps and
  the [QUEUE_CAP] degradations removed (direct assignment at
  pause_for_choice, push_constant_context, set_current_entry).
  `AutoAbilityOption.queue_index` was already usize; serde payloads are
  JSON numbers, so web/chooser wire format is unchanged. No queue can
  alias entries past 255 any more. Suite: 6078 passed / 0 failed (full
  run, private target dir, jobs=2).
- **2026-12-13, Batch D28 (E1 shadow-field deletion)**:
  `GameState.recently_moved_cards: Option<SmallVec<i16>>` DELETED. The
  typed batch (`recently_moved_typed`) is now the only stored form;
  `recently_moved_cards()` derives the id list from it (writers always
  kept the two in lockstep). All production writers migrated
  (`write_batch_views` no longer stores ids, `push_movement_event` no
  longer pushes them, `set_recently_moved_cards` setter derives typed
  only, save/restore in turn actions keeps typed+from_zone only), and
  ~35 reader sites moved to the getter. `PerUnitRequest.recently_moved`
  became owned `Option<SmallVec>` (was a borrow of the deleted field).
  Census first: tests seed exclusively via the setter (zero direct
  field seeds), and `tracking.rs` never referenced the field — the
  long-standing blocker did not actually block this. The entry snapshot
  fallback chain (`entry_trigger_moved_cards`) remains by design
  (durable enqueue-time evidence). Suite: 6078 passed / 0 failed (full
  run, private target dir, jobs=2). Remaining genuinely-open items:
  P8 staff-or-retire decision, parser exact-gate leftovers (kept,
  shape-defining), Q60 decline semantics (no prompt exists for single
  autos — engine already auto-resolves mandatorily), E11 revealed-pool
  unrecorded-owner keep (logged, fixture-load-bearing).
- **2026-12-13, Batch D29 (parser payload derivations, audit #6)**:
  Hardcoded payloads now read from print, each regen-verified ZERO
  `unique_abilities` diff: grant-blade-heart `blade_type` derived from
  the printed blade_heartNN icon (was literal b_heart08);
  success-zone score-ref sign/operation derived ([＋+−-] capture;
  a −2 variant no longer parses as +2); character-specific heart gain
  count from icon occurrences (was pinned 1 while blade counted icons);
  restored chosen-heart gain count derived (kanji-aware); count-as
  weight kanji-aware via new `as_int_mixed` (parser_utils: digits,
  full-width, 一–九, 十 compounds). Suite: 6078 passed / 0 failed (full
  run, private target dir, jobs=2).
  Remaining: E11 revealed-pool keep (logged, fixture-load-bearing),
  P8 staff-or-retire decision, Q60 decline semantics (no prompt exists
  for single autos; engine auto-resolves mandatorily — matches ruling
  for non-turn-1 autos by construction).
- **2026-12-13, Batch D30 (E11 revealed-owner fail-closed)**:
  `revealed_cards_for_seat` + snapshot `extend_owned_segment` now DROP
  unrecorded-owner reveals when seat-scoped (was: kept for both seats,
  leaking opponent reveals into own-seat counts). Census first: zero
  direct pool seeds remain in tests (T7 door migration complete) and
  the one src restore site carries metas in parallel. Test seeds migrated
  to the push door (extend/push sites in 6 files found via the flip's
  8 failures — split-line seeds the first census pattern missed).
  Suite: 6078 passed / 0 failed (full run, private target dir, jobs=2).
  Remaining genuinely-open: P8 staff-or-retire
  decision (user call), parser exact-gate leftovers (shape-defining
  phrases kept deliberately).
  Remaining: E1 field deletion (tracking.rs still foreign-modified),
  P8 decision.
- **2026-12-13, Batch D31 (web wiring: v17/v18/v19 + server default)**:
  Outside-ledger audit found the playable app lagging the engine: the
  web UI dropdown stopped at v16 (v17/v18/v19 unexposed despite
  registry entries) and web_server defaulted unknown/empty ai_policy
  to BotKind::V7 at five sites. Dropdown now offers v19/v18/v17 above
  v15 (v15 stays the selected interactive default); server fallbacks
  unified on V15. Suite: 6077 passed / 0 failed (full run, private
  target dir, jobs=1; includes analyze.rs index casts from the D27
  widening). Next by leverage:
  all-942-card random-draft conservation fuzzing in CI (currently an
  8-game single-deck smoke), hot-path search speedups
  (HOT_PATH_AUDIT.md), remaining-deck bot audits.
- **2026-12-14, Batch D32 (item 1+3: corpus fuzz + pooled-sim swaps)**:
  `bot_arena --fuzz-decks` deals a fresh legal deck per seat per game
  (48M+12L, ≤4 per base number, default energies for the missing 12),
  sampled deterministically from (--seed, game, seat) over 1078 member
  + 262 live bases, through the existing DecisionAudit conservation
  gate; failure recipes record the per-game decklists for `--replay`.
  Requires --games; incompatible with --batch/--replay/--compare. CI
  gains a 400-game fuzz step beside the 8-game smoke. First 120-game
  sweep (seed 11) clean in 4.9s debug — and immediately surfaced D33.
  Item 3 increment: the five remaining discard-after-use `sim_clone`
  sites in main_dag/choice_eval now take/recycle pooled sims
  (`take_pooled_sim` is value-identical to `sim_clone`); the audit's
  bigger options (undo journal, incremental constants) remain measured
  rejections/scoped projects per HOT_PATH_AUDIT.md. Suite: 6083 passed / 0 failed (full run, private target dir, jobs=2).
- **2026-12-14, Batch D33 (item 1 finds: target zone-leak + either)**:
  Fuzz stderr carried 2154× `resolve_target_player unknown target
  'deck'` + 1584× `'either'`. Root causes: (a) the shuffle leg's
  zone-word target ("deck") survived the shuffle→move_cards rewrite in
  `_fill_draw_shuffle` — seat-2 activators of PL!HS-bp6-031-L /
  PL!HS-bp8-012-N shuffled PLAYER 1's waitroom (PL!HS-pb1-012-R escaped
  only via the multiple_targets+deck both-path). Parser now derives the
  printed subject in `_fill_draw_shuffle` + the deck-bottom fold
  (regen diff: exactly idx 435/841/846/851); engine both-path also
  triggers on target=="both", and a lone "deck" warns + resolves as
  self instead of player1. (b) `resolve_condition_player("either")`
  fell through to the player1 default (error spam + wrong-seat gates;
  final counts already handled either per-side) — now resolves to the
  activating owner like "both". Behavioural pins:
  shuffle_to_deck_bottom_owner_scope_test (seat-2 own-waitroom, both
  players own-decks, PR-029 either-side cost13). Suite: 6083 passed / 0 failed (full run, private target dir, jobs=2).
- **2026-12-14, Batch D34 (item 2: belief known-hand tracking)**:
  `GameState.publicly_seen_hand_cards[2]` records, at the movement
  choke point, cards entering a hand from PUBLIC zones (waitroom /
  discard / stage / success / live / revealed / energy) and drops them
  when they leave the hand; deck→hand is never recorded. Belief gains
  `opponent_known_hand_live_numbers`: folded unconditionally into the
  mirror histogram's spent-removal (certain info, not gated by
  V15_OPP_LIVE_DEPLETE like the estimate arm), starvation-zero now
  spares a known-held Live, and p_post is 1.0 when a Live is known in
  hand. Tests in bot_belief_depletion_tests (recorder→belief composition,
  private-draw exclusion, histogram depletion). Remaining-deck audits
  run 2026-12-14 (v15 vs random, 24 games/deck, seed 5, audit trails
  scanned): hasunosora_cup 18-0, muse_cup 19-0, 5CP3Z idou 17-0 — zero
  failed decisions, zero stuck/timeout ends on all three; v18 spot
  check (4 games hasunosora_cup, debug build) completes with only
  debug-slowness timeouts. The three prior-pass claims (SUKI tiebreak,
  LiveVictoryDetermination score-blindness, Kasumi scry) already have
  fixes in tree; a deeper blindness audit followed (D35). CI-seed
  fuzz re-verified post-D33: 200 games clean, either/deck error lines
  3738 -> 0. Suite: 6083 passed / 0 failed (full run, private target
  dir, jobs=2).
- **2026-12-14, Batch D35 (choice blindness audit + rollout scry fix)**:
  Subagent audit of choice_eval/live_solver/mulligan found the next
  blindness class beyond the three fixed tiebreaks: (1) `hand_v` prices
  hand Lives/Members flat regardless of score/blade/colour identity
  (main_dag evaluate_end_of_main leaf — fires on essentially every Main
  choice); (2) the same flat pricing for cards landing in hand at
  Performance/LiveStart roots (choice_eval hand_val); (3) the fast
  projection chooser inside every live projection scores stage targets
  without per-colour need coverage (proj_need default OFF); (4)
  mulligan roles are binary with max-not-sum colour match and Energy
  invisible. Items 1–3 and 5 have env-gated mechanisms already
  (V15_HAND_LIVE_QUALITY, V15_PERF_ENERGY_FREE, V15_PERF_COVER_TIE,
  V15_PROJ_NEED, V15_MULLIGAN_FIX…) defaulting OFF — candidates for
  paired A/B, NOT blind flips. Fixed now (same shape as the root fix):
  `choose_main_choice_rollout` lacked both the scry top-of-deck bonus
  AND the unexecutable-candidate skip its ranked-root sibling has —
  the Kasumi dump-hits failure recurred inside PIMC rollouts.
  `scry_top_bonus` extracted to a shared helper; rollout chooser now
  skips unexecutable candidates with the same log line. Suite: 6095
  passed / 0 failed (full run, private target dir, jobs=2; D35–D37
  verified together).
- **2026-12-14, Batch D36 (IR audit gaps: optional-prereq legs)**:
  Subagent IR audit found 5 real parser gaps (verified firsthand):
  idx974 Shiori sd2-010 (discard leg dropped → free activate+blade),
  idx881 Sayaka sd1-002 (grant tail leaked into select filter, grant
  unexecutable), idx147 Kanan bp7-003 (restriction duration missing),
  idx114/938 (same discard shape, suboptimal encodings). Fixes:
  `_try_optional_discard_then_consequence` (parser_front; accepted
  branch re-executes the offer committed, per the engine's Pay-runs-
  conditional-only contract), `_try_look_then_group_grant`
  (conditional_on_result over the look, preceding_moved group gate),
  choice-option restriction duration derivation. Regen diff exactly
  idx {114,147,881,938,974}. NOTE: the audit's idx115/366 "free
  discount" claims were FALSE POSITIVES — the old IR shape is exactly
  what the engine's `play_time_reduction_plan` recognizer consumes
  (turn/phases.rs ShuffleWaitroom/WaitStage); an attempted parser
  re-encode broke the prompt offer and was reverted. Behavioural pins
  for both cards now lock the engine-plan contract in.
  conditional_on_optional gained the empty-hand auto-skip for
  unpayable discard offers (idx938 empty-hand pin).
- **2026-12-14, Batch D37 (silent-fallback sweep + seat energy fix)**:
  Subagent fallback audit: (1) REACHABLE — move/mod.rs active-energy
  increment was seat-hardcoded to player1 (seat-2 Rin debut granted
  player1 phantom energy); now master-resolved. (2) card_count
  unlisted-location substitution now traces at debug. (3–8) Latent
  fail-closed batch: unhandled AbilityFilter variants warn+false
  (×2 evaluators), baton-touch unknown filter/card_type warn+false,
  zone_cards unknown-zone warn, unknown state/energy-state warn+false,
  unknown energy state_change/draw destination warn, unknown compound
  operator warn+false, and explicit legitimate arms + warns in all
  six wire decoders (condition.rs). Corpus-probed unreachable-today
  for the latent set. Pooled-clone extension (item 3): clone_for_search
  (13 sites), pimc determinization clones, v7 playout clone now take
  pooled sims via take_pooled_raw (value-identical; cold-pool fallback
  is a single clone, fixing the old double-clone miss path).
- **2026-12-14, Batch D38 (Arc-shared effect children + gate/dedup/yell
  micro-opts)**: allocator share measured 23.5% of wall (alloc_tracker
  build, 44.5M allocs/31 games). `AbilityEffect` compound children +
  `effect_steps` converted Box→Arc (generator map entries re-wrap
  Box→Arc at decode; `compound` itself stayed Box because
  `compound_branch_mut` make_mut per setup made full-Arc SLOWER in
  interleaved A/B). Effect clones on the execution path are now
  refcount bumps for the tree children. Also: triple condition-gate
  elimination (Early verdict threaded via `session.pre_gated_pass` —
  same effect was gated up to 3× per resolution); proj fallback builds
  yell categories once from the sim deck instead of 2–3 rescans;
  dedup keys use inline SmallVec (no per-action heap Vec); double-baton
  hand+deck scan flag-gated first; stage top-2 costs without Vec+sort;
  looked-at reveal log counts instead of building Strings. A
  `choice.take()` optimization was tried and REVERTED same-day (a
  dozen suite hangs — handlers re-read `awaiting.choice` on
  resume/reprompt paths). Includes a minimal compile-unblock of the
  foreign platform_ui.rs trait-default (inlined show_detail body;
  unsized self cannot forward as dyn). Suite: 6095 passed / 0 failed
  (full run, private target dir, jobs=2); bytecode-vs-JSON oracle
  green under json_path_test.
- **2026-12-14, Batch D39 (zone Cow conversions)**: location-condition
  card list, ability_filter_scope, and per-unit tally zone resolution
  return `Cow<[i16]>` (borrowed slice on the common path; materialize
  only on retain/filter branches). Interleaved bench vs Arc2 binary:
  +0.8%/+2.2% aps (ahead both rounds, small). Suite: 6095 passed / 0
  failed.
- **2026-12-14, Batch D40 (fail-open sweep round 2 + choice-cost
  payable arms)**: Reachable R1 fixed: `choice_cost_branch_payable`
  judged only 2 of the 4 corpus branch shapes — the pay-energy branch
  (Hanamaru PL!S-bp6-007, idx562) and the group-wait branch (Kotori
  PL!-pb2-012-P＋, idx367) defaulted payable, so unpayable branches
  were offered and only failed at payment. Both arms now mirror their
  pay-side rules (active energy ≥ count; active candidates ≥ exact
  count, ≥1 for ceilings); unknown shapes warn + default payable.
  Sequential validation threads an earlier leg's declared self-wait
  into later choice-leg judgement, so PL!-pb2-012-P＋ with a 1-card
  hand and one Printemps ally is refused upfront instead of paying
  leg 1 then fizzling at leg 2 (Rule 9.4.2.3).
  `pay_cost_choice_condition` refuses when no branch is payable
  (autos reach payment without activation-time validation). Latent
  cluster fail-closed/visible: unknown master in
  `resolve_target_player[_mut]` now error-logs (was silent P1/P2
  default); revealed-move owner scope aligned with
  `revealed_cards_for_seat` (ownerless = neither seat; stale
  keep-comments in `revealed.rs` corrected); filtered-draw unknown
  destination `Err`s (was default-to-hand); `conditional_on_result`
  without `result_condition` suppresses the followup + warns (was
  unconditional); compound/or/any_of with a MISSING conditions array
  fail closed + warn (present-but-empty unchanged); card-count
  self-seat unresolvable fails closed (was gap-0 pass); unhandled
  cost action warns at validate / `Err`s at pay (was silent `Ok` =
  free). Behavioural pins: Kotori wait-branch filter + both-unpayable
  refusal; Hanamaru energy-branch filter (paying by discard grants
  the printed +2; fixture seeds the opponent-success-≥2 gate the
  trace exposed — test bug, engine correct) + both-unpayable
  resolves nothing. Corpus probes: latent arms unreachable today
  (filtered-draw destinations hand-only, 28/28 COR carry a
  `result_condition`, compound nodes carry arrays). Parser IR audit
  re-run: zero verified gaps at structural-smell granularity.
  Deferred (`modifiers.rs` under the concurrent session): L3
  required-hearts-constant unknown-op/bound, L5 ownerless-limbo
  materialization; audit tail L2/L7/L10–L12/L14/L15/L17/L18 remains
  for D41. Suite: 6099 passed / 0 failed (full run, private target
  dir, jobs=2; +4 new tests).
- **2026-12-14, Batch D41 (fail-open audit tail)**: The D40 audit's
  remaining latent items, each firsthand-verified: required-hearts
  constant unknown/`set` op now warns + skips (was: increase) and its
  bound uses fail-closed `compare_counts` (incomplete-bound parity
  with `OriginalScoreFilter` kept deliberately); ownerless limbo
  cards error-log + stay unmaterialized (was: P1 waitroom);
  both-stage constant-gate self-player checks (neither-stage now
  `None`, was P2 default); success-zone GainResource unknown resource
  and ModifyScore unknown op warn + skip (was: silent / add);
  success-zone catch-all names the skipped action at debug;
  `parse_heart_color` warns on unknown spellings (Heart00 fallback
  kept); set-blade-type unknown type skips entirely (was: expiries
  pushed, no colour), set-blade-count unknown position warns +
  clears (was: applied to every stage card); energy state-change
  validated at entry (was: prompt machinery then no-op); heart-type
  unresolved (`selected` without recorded choice) warns + skips
  (was: colourless recolour), heart-copy member/source misses warn;
  modify-cost / required-hearts-success / yell-count / modify-limit
  unknown ops warn (were debug/silent); success-replacement without
  player refuses + unknown player Errs (was: literal `"player1"`
  default silently selecting P2); dynamic-count unparseable
  `base_reference` warns (×2); both-condition unknown location
  fails closed (was: both-zones union); frontend choice filter warns
  on unknown `card_type` (execution re-validates; `"card"` legit);
  surplus-heart revert without `is_p1` warns + skips (was: P1
  default). L2 (empty answers to mandatory prompts) attempted
  fail-closed and REVERTED on 121-test evidence: the empty-answer
  decline idiom in drain helpers is load-bearing legacy — now
  warn-visible only, documented at the guard. `move/source.rs`
  Silent insufficiency left as documented design. Foreign import
  hunks in modifiers/heart/reyell/choice ride along (D5 precedent).
  Suite: 6099 passed / 0 failed (full run, private target dir,
  jobs=2).
- **2026-12-14, Batch D42 (P8 certification registry retired)**:
  Decision (user-directed "do all"): RETIRE, not staff. Measured
  149/192 entries invalidated (91 pre-existing corpus regroupings +
  per-batch engine-hash churn; D40's `handlers.rs`/`card_count.rs`
  edits alone re-invalidated pins), so `certify --check` was
  permanently red in CI and recertification would re-churn with the
  next engine batch. Deleted `cards/certify_abilities.py` +
  `engine/tests/CERTIFIED_ABILITIES.json`, removed the coverage.yml
  cert step + path triggers, updated `TEST_AUDIT_PLAN.md` (policy:
  checklist survives as the new-pin standard) and the
  `test_inventory.py` missing-registry hint. Behavioural coverage
  (1141/1142 driven + asserted) carries the review queue.
- **2026-12-14, Batch D43 (bot A/Bs + units experiment)**: Paired
  A/Bs vs v8 (aqours_cup, seed 11, jobs=12, time-boxed via measured
  gps per AGENTS): `V15_PERF_ENERGY_FREE` +0.25pp p=0.625 (800g,
  noise, stays OFF); `V15_PERF_COVER_TIE` 0 discordant/800 (inert on
  this deck, stays OFF); `V15_PROJ_NEED` −0.25pp p=0.82 (800g, OFF);
  `V15_MULLIGAN_FIX` −0.50pp p=0.81 (800g, 84-80 discordant, OFF);
  `V15_HAND_LIVE_QUALITY` +1.21pp at 2400 paired games (82.4% ->
  83.6%, discordant 64-35, McNemar p=0.0046, no measurable gps
  cost) — FLIPPED default ON behind `V15_OLD_HAND_LIVE_QUALITY=1`
  restore flag; verified byte-identical to the env-armed candidate
  (0 discordant/800). Concurrent session's board_st fold in
  main_dag.rs rides along (D5 precedent). Units experiment
  (details in HOT_PATH_AUDIT.md): units=16 aps penalty real (won by
  units=1 in 3/3 interleaved pairs under heavy load drift), build
  ~2x faster — KEEP units=1 release profile. Suite: 6099 passed /
  0 failed (D41 run; bot flip is decision-side only, arena-verified
  byte-identical).
- **2026-12-14, Batch D44 (SelectTargetKind consolidation)**: Game-code
  audit R3: `generate_pending_choice_actions` dispatched on raw
  target strings (9 sites) while the resolver already used the typed
  `SelectTargetKind` enum — which lacked `area_select` (a real
  produced target, `selection.rs`) and `rule_12_1` (`loop_detect.rs`).
  Both added as variants; game_setup's offer generation and
  result_handlers' answer guards now match on the enum; the resolver
  gains explicit fallthrough arms for both. Behaviour-identical
  (same strings, same arms). Suite: 6100 passed / 0 failed.
- **2026-12-14, Batch D45 (parser derived payloads)**: Three
  sole-user hardcodes generalised behind zero-diff regen (unique
  sha256 `d3dfc66f…` before/after): blade-limit offsets now read
  from print (「枚数にNを足した数」, 「Nつ以上少ない」; the
  activating-member row's offset stays 1 — 「より少ない数」 prints
  no numeral, semantics fixed); group-wait consequence group taken
  from the parsed trigger clause (was literal 虹ヶ咲); granted
  heart colour read from the clause text (was pinned heart01).
  Bytecode quartet regenerated via compile_abilities (HEAD's tracked
  bin.z was stale by 30 bytes — compile output reproduces the
  concurrent session's dirty quartet exactly). Suite: 6100 passed /
  0 failed.
- **2026-12-14, Batch D46 (parser front-2 extraction)**: The 5
  front-priority condition handlers + `_CONDITION_FRONT_PRIORITY`
  and the 6 effect optionals moved line-identical (probe-verified
  segment hashes) from parser.py to parser_front.py via the proven
  `bind()` injection; `deduped_groups` moved with them (parser.py
  imports it back). Registry construction stays in parser.py.
  parser.py 17,366 -> 16,6xx lines. Regen zero-diff (unique sha256
  `d3dfc66f…` unchanged); validate-only clean. Suite: 6100 passed /
  0 failed.
- **2026-12-14, Batch D47 (parser text-utils extraction)**: Text
  extraction band (954 lines, 49 defs) moved line-identical to new
  `parser_text.py`; `SEQUENTIAL_MARKER` moved with it (re-imported),
  `parse_condition` bind-injected (same pattern as parser_front).
  parser.py re-exports the 37 externally-referenced names plus the
  `card_overrides`/`parser_rules` import surface
  (`TRIGGER_GATE_SEPARATORS` caught by validate run). Two missing
  import rounds during verification (`_heart_ids` from parser_vocab;
  `LOCATION_PATTERNS`/`COUNT_PATTERN`/`_is_real_condition`/
  `_quoted_names` — probe had missed annotated assignments in
  parser_utils). Regen zero-diff (`d3dfc66f…`); validate-only
  clean. Suite: 6100 passed / 0 failed.
- **2026-12-14, Batch D48 (parser condition-enrich extraction)**:
  Enrich band (791 lines: comparison-target helpers,
  `_extract_*`/`_infer_*`/`_enrich_*`, `_CONDITION_TYPE_RULES`)
  moved line-identical to new `parser_enrich.py`, with
  COMPARISON_TARGETS/OPERATORS/TYPES tables; imports parser_text /
  parser_fields / parser_utils leaves only (the two apparent
  parser-outside deps were comment mentions). parser.py
  15,759 -> 14,941 lines. Regen zero-diff (`d3dfc66f…`);
  validate-only clean. Suite: 6100 passed / 0 failed.
- **2026-12-14, Batch D49 (parser action-defaults extraction)**:
  Consolidated-normalization band (1,086 lines: card-type
  vocabulary, `_infer_card_type`, `_fill_*` family,
  `_fill_defaults`) moved line-identical to new
  `parser_defaults.py`, plus `_blade_icon_is_target_filter` (sole
  band caller). parser.py 17,342 -> 13,854 lines over D46-D49.
  Regen zero-diff (`d3dfc66f…`); validate-only clean. Suite: 6100
  passed / 1 failed — the failure is the concurrent session's new
  llcg loopback test in their own game_link_tests.rs, unrelated
  (bytecode identical to the D48 green run).
- **2026-12-14, Batch D50 (execute_change_state decomposition)**:
  Game-code audit R2: candidate collection (prior-selection -> stage
  scan -> self-cost restrict -> Q275 retain) extracted verbatim to
  `collect_member_candidates` (None = the two self-cost early exits)
  and application (orientation writes, history, recalc, budget,
  bookkeeping, re-trigger) to `apply_change_state_targets`.
  execute_change_state 577 -> ~340 lines; the inline block's
  `let _ = player;` borrow-end made explicit at the call site.
  Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D51 (play-action builder dedup)**: Game-code
  audit R1 part 1: the three `PlayMemberToStage` constructions in
  `generate_main_phase_actions` (normal / no-baton / double-baton)
  shared every display-gated field; extracted verbatim to
  `make_play_member_action`. Sites now differ only in description,
  costs, area/index, baton flag and card indices. Suite: 6101
  passed / 0 failed.
- **2026-12-14, Batch D52 (shared activation offer gate)**: R1
  part 2: stage-closure and discard loops duplicated the use-limit
  + effective-cost payable pair; extracted to
  `activation_offer_cost` (gate order preserved at both sites —
  stage keeps its suppression/position/debut gates before the
  call). generate_main_phase_actions ~922 -> ~700 lines over
  D51+D52. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D53 (execute_position_change decomposition)**:
  Game-code audit R4: six mode arms extracted verbatim from the
  543-line dispatcher — each-time watcher, opponent-front choice,
  select-source choice, both-targets, this_member (formation /
  source / stored-area / activating), named-member choice. The
  dispatcher now reads as rule-log -> watcher -> destination
  routing -> select/both/this/named calls -> direct move.
  Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D54 (display prelude extraction)**: Game-code
  audit R5: `collect_looked_ids`, `phase_actor_id` (the duplicated
  mulligan/live first-second-attacker matches) and
  `build_bonus_triggers` extracted verbatim from
  `game_state_to_display`. Display-only; suite green.
- **2026-12-14, Batch D55 (describe_effect typed dispatch)**:
  `describe_effect` matched on wire strings (`effect.action.to_str()`);
  all 47 arms (incl. 2 combined) now match the typed `ActionType`
  via the enums wire table, so a renamed variant fails to compile
  instead of falling through to `effect.text`. Bodies unchanged.
  Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D56 (parser walk extraction)**: Post-processing
  band (1,814 lines: _walk propagators, split/restore/collapse
  normalizers, field-propagation schema) plus the clause-text
  helpers moved line-identical to new `parser_walk.py`. parser.py
  17,342 -> 11,977 lines over D46-D56. Regen zero-diff
  (`d3dfc66f…`); validate-only clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D57 (parser per-unit extraction)**: Per-unit
  band (530 lines) moved line-identical to new `parser_perunit.py`;
  CHOICE_MARKER/_INERT_ACTIONS moved with it (re-imported);
  parse_action/condition/effect + _try_look_and_select +
  _normalize_wire_enums bind-injected. parser.py now 11,469 lines.
  Regen zero-diff (`d3dfc66f…`); validate-only clean. Suite: 6101
  passed / 0 failed.
- **2026-12-14, Batch D58 (parser finalize-A extraction)**: Normalize
  helpers after _normalize_parsed_effect (1,101 lines) moved
  line-identical to new `parser_finalize.py`; kernel entries
  (parse_ability/parse_effect/_normalize_parsed_effect + 3 handler
  helpers) bind-injected. parser.py now 10,386 lines. Regen
  zero-diff (`d3dfc66f…`); validate-only clean. Suite: 6101
  passed / 0 failed.
- **2026-12-14, Batch D59 (parser finalize-B extraction)**: Finalize
  band (1,322 lines: _propagate_context, _apply_recursive_fixes,
  COR restructure + conditional-on-result wrapper, _CORPUS_FIXES,
  _repair_corpus) plus _infer_heart_source/_infer_baton_touch and
  the ALT_INHERITED_KEYS tables moved line-identical into
  parser_finalize.py (bind extended with parse_condition +
  _try_implicit_sequential). parser.py now 9,026 lines (from
  17,342 at D46). Regen zero-diff (`d3dfc66f…`); validate-only
  clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D60 (parser condition-handlers extraction)**:
  Condition handler band (2,107 lines: 35 _try_* handlers,
  CONDITION_PATTERNS, dispatch order) moved line-identical to new
  `parser_condh.py`; TEMPORAL_PATTERNS/CONDITION_MARKERS/
  DURATION_MARKER/COMPOUND_OPERATOR moved with it;
  parse_condition/parse_effect bind-injected. parser.py now
  6,931 lines. Regen zero-diff (`d3dfc66f…`); validate-only
  clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D61 (parser effect-cascade extraction)**: The
  95-def effect cascade band (3,420 lines: _try_/_set_/_matches_/
  _build_* handlers between condition registry and structural
  table) moved line-identical to new `parser_cascade.py`;
  marker constants moved with it; parse_action/condition/effect
  bind-injected. Assignment-style handlers (16 EffectPattern
  constants) needed a second import-back round, plus
  COUNT_PATTERN/_try_or imports in the new header. parser.py now
  3,521 lines (from 17,342 at D46). Regen zero-diff
  (`d3dfc66f…`); validate-only clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D62 (parser effect-rules extraction)**: Rules
  tables band (849 lines: structural list, registry rows, setters)
  plus _try_yell_source_modifier moved line-identical to new
  `parser_effect_rules.py`; registration order preserved (file
  order = priority). First attempt spliced wrongly (deletion-order
  bug: yell-source assignment sits before the segment) — restored
  and re-run with descending-order deletion, probe-verified.
  parser.py now 2,722 lines. Regen zero-diff (`d3dfc66f…`);
  validate-only clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D63 (parser dispatch+tail extraction)**:
  Dispatch handlers (_try_two_step_zone_move,
  _try_optional_state_change_consequence, _rule_name) appended to
  parser_cascade.py; tail helpers (_normalize_wire_enums, prune/
  dedupe, cost-shape, parenthetical merge) appended to
  parser_finalize.py. Two bind calls sat inside the moved ranges
  (perunit bind before _prune_dead_event_keys, front bind before
  _EFFECT_FRONT_PRIORITY) — relocated back to parser.py verbatim.
  parser.py is now kernel-only (~2,200 lines: parse entry points,
  registries, pipeline). Regen zero-diff (`d3dfc66f…`);
  validate-only clean. Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D64 (negated-skip extraction)**: The
  negated-ability logging/completion block extracted verbatim from
  `process_current_ability` to `skip_negated_ability` (the doc's
  resolver-borrow warning does not apply: logging-only). Suite:
  6101 passed / 0 failed.
- **2026-12-14, Batch D65 (COR named-exclusion fold)**: The
  named-character exclusion block folded out of
  `_fix_conditional_on_result` into `_fix_named_character_exclusion`
  (parser_finalize), registered as a normalize step after
  enrich_characters. Regen zero-diff (`d3dfc66f…`) — the exclusion
  is order-insensitive w.r.t. the COR restructure (same nodes).
  Suite: 6101 passed / 0 failed.
- **2026-12-14, Batch D67 (parser loud fallbacks + grant gate)**: The
  heart04/heart02 silent fallbacks in the waitroom/both-totals
  setters now raise at regen (corpus-verified dead today — both
  sole users print the icon). The grant-blade-heart gate generalises
  from literal `blade_heart08.png` to any `blade_heartNN.png` icon
  (setter already derived the type; its b_heart08 fallback now
  raises instead). Regen zero-diff (`d3dfc66f…`). Suite: 6102
  passed / 0 failed.
- **2026-12-14, Batch D68 (self-live-return gate relaxation)**:
  `_try_self_live_return_then_discard_then_score` required a
  compound condition; now any real condition qualifies (group-leg
  location patch preserved for both shapes). Legs stay
  shape-defining (live_zone->hand is the handler's anchor clause).
  Regen zero-diff (`d3dfc66f…`). Suite: 6102 passed / 0 failed.
- **2026-12-14, Batch D69 (chosen-heart fold ATTEMPTED + reverted)**:
  Folding `_fix_chosen_heart_or_look_choice` into
  `_try_look_and_select` failed three ways, each caught by regen
  diff at idx415 (bp8-006): handler-time wrap never fires (stray
  `heart_colors` arrives downstream); normalize src1 step fires but
  downstream pipeline steps re-add root `heart_colors` the corpus
  wrap had cleared. Corpus pass restored verbatim; regen hash back
  to `d3dfc66f…`. Dead parser.py corpus import removed. Suite:
  6102 passed / 0 failed.
- **2026-12-14, Batch D70 (remaining-pool assessment, no code)**:
  Close-out review of what is left after D40-D69. (1) COR folds
  (superlatives, selected-vs-self gate, cost-moved two-legs,
  heart-recolour gate): assessed DEFERRED — each rebuilds from the
  fully parsed tree at corpus time, and D69 proved downstream
  pipeline steps mutate normalize-time output (root heart_colors
  re-added), so corpus timing is load-bearing, not incidental.
  (2) `recalculate_constant_cost_modifiers_with_ids` arm pattern:
  structural only, below the R1-R5 already landed. (3) Undo-journal
  phase 0: condition was arena throughput binding — it is not
  (paired A/Bs run 800-2400 games in 1-5 min at jobs=12; CI fuzz is
  400 games bounded); revisit if sim budgets grow ~10x. (4) Bot
  env-flag A/Bs beyond the D35 five: available on request (the
  inventory in D35's audit lists candidates; each is a paired run).
  Suite: 6102 passed / 0 failed.
- **2026-12-13, Batch D16 (Dia hearts + premise-pin deletions)**:
  Dia `PL!S-bp6-004-SEC` file: pendency-only offer test now answers the
  prompt strictly and asserts placement (deck top) + heart02/heart04
  gains; the blind-answer test gained outcome asserts (exactly one live
  placed on top, other remains, hearts gained); mixed-ability test
  gained deck-top + heart asserts. The gain-hearts half of Dia's printed
  ability now has positive behavioural coverage (was: zero heart asserts
  anywhere). Deleted Setsuna premise pair (metadata + harness-setter
  tests; matrix tests below drive the constant behaviourally) and the
  love-wing debug existence test (siblings drive blade grants).
  Suite: 6068 passed / 0 failed (full run, private target dir).
  Remaining audit items: ability-filter evaluator split
  (location.rs check_ability_filter ignores NoAbilityType/unknown
  locations vs ability_filter.rs), placement destination validation,
  Tier-B parse pins (hand_size/pb2_optional/pb2_repeatable/kinako/
  timestamp/cross-seat/lovepeace — pending per-item sibling checks),
  queue u8 index widening, parser Kanon two-option representation
  (deliberate encoding today; behavioural outcomes verified equivalent).
- **2026-12-13, Batch D17 (ability-filter evaluator unification)**:
  The location-path `check_ability_filter` (location.rs) now shares
  `ability_filter_scope` with the ability_filter evaluator (stage/hand/
  discard/energy/live zones; unknown location falls back to the
  activating card instead of returning true and ignoring the filter),
  and gained the missing `NoAbilityType` arm (some scanned card lacks
  every listed trigger type; was `_ => true`). Corpus audit first:
  location-path ability_filter shapes are stage/has_ability only
  (Butterfly Wing), so no live gate changes behaviour; standalone
  NoAbilityType conditions (Eri bp4-002, Rin bp4-014) already routed
  through the proper evaluator. Suite: 6068 passed / 0 failed (full
  run, private target dir). Remaining audit items: placement
  destination validation (unknown destination silently lands in hand),
  Tier-B parse-pin deletions, queue u8 index widening.
- **2026-12-13, Batch D18 (placement destination validation)**:
  `place_card_in_zone` unknown non-empty destinations now refuse
  visibly (warn + waitroom + `false`) instead of silently landing in
  hand and reporting success — a misspelled/pseudo destination was a
  free draw. Empty destination keeps the waitroom convention.
  SameArea full-stage fallback changed hand→waitroom (Stage-arm
  convention; was an inconsistent free draw). UnderMember placement
  without a vacated slot warns (centre-first fallback hides callers
  that forgot their slot; behaviour preserved). Corpus destinations
  audited first (all live spellings resolve Zone::from_str except
  pseudo deck_top_or_bottom, which resolves before the writer).
  Behavioural pins: unknown-dest refusal (waitroom, not hand, false),
  empty-dest convention, same-area-full waitroom. Suite: 6071 passed /
  0 failed (full run, private target dir). Remaining: Tier-B parse
  pins (per-item sibling checks), queue u8 index widening, E1 field
  deletion (fixture migration), P8 human recertification.
- **2026-12-13, Batch D19 (Tier-B parse pins)**:
  Deleted parse-shape pins whose printed outcomes are driven
  behaviourally in sibling tests (hand-size look dispatch reference —
  run() siblings assert offered/hand/waitroom counts through the real
  debut; pb2-optional wait-shape pin — gate tests drive the printed
  −2 through real payments; pb2-repeatable prompt-shape fn — a property
  of every choice prompt, not this card). Replaced the pb2-repeatable
  three-option parse pin with driven option tests: option 0 grants the
  centre member +1 blade (asserted), option 2 draws 1 then discards 1
  (hand/deck/waitroom deltas asserted) — options 0 and 2 previously had
  no behavioural coverage. Sharpened fu_pb1 debut assert from
  sum==1 to the named chosen member (prompt index 0 = left-side member
  receives the heart; unchosen gains nothing) so a wrong-index mapping
  now fails. Suite: 6069 passed / 0 failed (full run, private target
  dir). Remaining: kinako multiname + cross-seat mirror + lovepeace
  total-hearts decisions, n_bp7 fixture premise, queue u8 widening,
  E1 field deletion, P8 human recertification.
- **2026-12-13, Batch D20 (remaining Tier-B deletions)**:
  Deleted lovepeace q149 pure-sum fn (Q150 heart comparison driven
  behaviourally adjacent), cross-seat mirror fn (stage-assignment
  tautology + abilities-non-empty; HOT PASSION!! driven in round5
  seat-relative tests — Guilty Night coverage hole recorded in the
  reprioritised backlog P0-1), n_bp7 fixture premise fn (unit-field
  pin; debut tests below drive the printed gain), and the whole
  kinako_hs_test.rs (sole fn asserted DB name shape; subject never
  staged). `timestamp_singleton` kept deliberately (score drift pin vs
  roadmap). Reprioritised backlog section added to the status table:
  test pruning is finished as a work stream; remaining order is
  P0 Guilty-Night coverage + E1 permissive legs, P1 E1 field deletion /
  parser fragile gates / queue u8, P2 thin-jidou + latent silences,
  P3 decisions (P8 staff-or-retire). Suite: 6065 passed / 0 failed
  (full run, private target dir).
- **2026-12-13, Batch D21 (P0-1 Guilty Night coverage)**:
  New behavioural file for `PL!S-bp7-025-L` ab#0 (previously zero
  behavioural coverage — only the deleted cross-seat tautology named
  it): wait option waits exactly the cost<=4 opponents (filtered
  eligibility count pinned, cost-11 member never waited, delayed
  cannot-activate restriction asserted via
  `mods.is_delayed_cannot_active`), draw option draws exactly one and
  waits nobody, single-eligible boundary (2まで = up to) waits the one
  cheap opponent only. Fixture costs pinned via assert_card_cost
  (first cut used a cost-9 "cheap" member and a cost-2 "expensive"
  one — both caught by the eligibility asserts). Suite: 6076 passed
  / 0 failed (full run, private target dir). Next: P0-2 E1 permissive
  movement legs.
- **2026-12-13, Batch D22 (P0-2 E1 permissive movement legs)**:
  `resolve_moved_cards_source` downstream pass-throughs gated on typed
  evidence: unknown owner passes only with an empty turn log (fixture
  world); discard-match for unlocatable ids requires a typed fact (or
  empty log); source-zone verification falls back to the typed fact's
  recorded source and rejects fact-less ids when the log is populated;
  placement-only (「控え室に置かれる」) rejects fact-less unlocatable ids
  likewise. Unknown destination zones now fail closed with warn —
  after adding the missing EnergyDeck/UnderMember arms (3 live corpus
  condition nodes use them; previously passed unfiltered). Full suite
  green with zero test edits: no production flow relied on the
  pass-throughs; Q358-class unlogged placements pass via typed facts /
  snapshot leg. Suite: 6076 passed / 0 failed (full run, private
  target dir). Remaining: P1-3 E1 field deletion (blocked on foreign
  tracking.rs), P1-4 parser fragile gates, P1-5 queue u8, P2 thin
  jidou + latent silences, P3 decisions.
