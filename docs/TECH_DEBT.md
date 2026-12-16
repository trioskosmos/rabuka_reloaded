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
- **P3-8 Decisions, not engineering** — CLOSED: P8 registry RETIRED
  2026-12-14 (D42, measured 149/192 invalidated — permanent CI red);
  P9 dual-write copies (consumed, documented — ready to close out);
  Kanon pb2-001 representation (deliberate encoding, outcomes verified
  equivalent — skip).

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

---

## Post-D70 audit backlog (2026-12-15 sweep — all items below adopted as work)

Independent re-audit after D70 (four parallel sweeps: engine, parser,
tests, repo periphery). Ledger DONE claims re-verified still true
(E3/E4/E6/E7 decompositions, TODO/FIXME = 0 in engine+parser,
`#[ignore]` = 0, `_try_bp8_*`/`_fix_bp8_*` defs = 0, executable `PL!`
literals in parser = 0). New/stale findings, ranked:

### Tier 1 (gameplay / false-confidence risk)

- **A1 (E11 residual, highest priority).** Twin `resolve_target_player[_mut]`
  at `core/game_state/abilities/mod.rs:627-662` / `:812-847` error-log an
  unknown master/target then still default to P1 (self/unknown) or P2
  (opponent) — an ability can be offered to / executed for the WRONG player.
  Third silent resolver `opponent_id` (`:857-863`) returns P1 for any
  unrecognised id, no log. A fail-closed resolver exists at
  `ability/util/cost.rs:504` (`target_player_index -> Option<u8>`), so
  semantics depend on entry point. `"player1" => "p1"` normalisation is
  spelled out at 6+ sites. Fix: one `Option<u8>` seat resolver shared by
  all variants; unknown ⇒ refuse (no prompt, no execution), never default.
- **A2.** Divergent op-string defaults in `core/game_state/modifiers.rs`:
  global required-hearts `:1332-1340` unknown op silently *increases* (the
  twin D41 missed — its member arm `:1480-1494` warns+skips); cost arm
  `:2575` silently skips; `recalculate_constant_cost_modifiers_with_ids`
  (`:2246-2649`) triplicates the `BonusSource` push per op and `_ => {}`
  silently at `:2620`. 20 `operation_any()` raw-string sites in 8 files.
  Fix: typed `Operation` accessor + one `apply_op` helper; unknown warns+skips.
- **A3.** Silent `let _ =` on core execution paths (~7 of 111 total):
  `modifiers.rs:1318,3756` (inside `recalculate_constants`),
  `turn/live/resolution.rs:573`, `ability/choice/select_card.rs:418`,
  `ability/gates.rs:369,371`. Fix: warn-log the `Err`.
- **A4.** JSON-structural tests survive (banned by AGENTS.md):
  `live_success_surplus_score_zero_floor_test.rs` (6× `abilities.json` reads,
  shape asserts `:105-110`; behavioural sibling exists),
  `characterization/ability_golden_test.rs:7`, duplicative custom-scan in
  `run_all.rs:78-88`. Fix: delete/rewrite driven.
- **A5.** Soft guard landed: `live_success_rules_test.rs:604`
  `if …has_pending_choice() {` vs `{}` baseline (ratchet flags as NEW);
  same file 948 lines breaches the T6 ~810 park. Fix guard strictly; split file.
- **A6.** Parser silent fallbacks: `parser_condh.py:984` swallows
  KeyError/IndexError; `parser_utils.py:1348-1352` setter exceptions print
  only, parse continues half-mutated; `extract_card_abilities.py:697-701`
  decoder-regen failure warning-only then validates against stale decoders;
  `:675` missing compile script silently skips bytecode regen. Fix: count/log,
  hard-fail decoder step.

### Tier 2 (structural, when touching)

- **A7. DEPRIORITISED (user directive 2026-12-15): llcg is an experiment.**
  `game/llcg.rs` (9,117 lines): `answer_prompt` `:1148-6980` is a
  5,833-line god function, 174 raw `ptype ==` comparisons. Not in original
  ledger (llcg excluded from E-counts). Fix incrementally per ptype ONLY
  if llcg work resumes; do not spend cleanup budget here while it stays
  experimental.
- **A8 (E1 residual).** Snapshot fallback chain intact:
  `resolve_moved_cards_source` (`ability/condition/movement.rs:89`, 517
  lines) chains ctx → enqueue snapshot → global; ~180 `recently_moved`
  hits unchanged. Ledger PARTIAL accurate; needs planned enqueue migration.
  Progress D104: enqueue side migrated — `snapshot_movements` is now
  captured centrally in `build_ability_queue_entry` (trigger.rs:291)
  instead of per-caller overwrites; reader-side chain remains.
  Progress D105: `preceding_moved_pool` snapshot leg is terminal
  (movement.rs:78); `moved_fact` global fallthrough remains.
  Progress D106: `moved_fact` snapshot leg is terminal too
  (movement.rs:48); global fallback only when no snapshot recorded.
  Progress D107: revealed-move verdict snapshot-terminal
  (movement.rs:1068); position/energy legs remain.
  Progress D108: energy leg snapshot-terminal (movement.rs:1280+);
  position-change `in_current_batch` global leg remains.
  Progress D109: position-change batch leg snapshot-terminal
  (movement.rs:1156); global leg only with no current entry.
  Progress D110: M1d typed-batch leg scoped to no-snapshot
  (movement.rs:181+); engine reader chain complete except llcg.
- **A9 (P3 stale-DONE).** `parser.py` 2,229 kernel ✓, but `parser_cascade.py`
  3,660 lines/99 defs and `parser_finalize.py` 2,985/79 are new god-modules;
  kernel `parse_action` 481 lines; family 23.4k vs 19.3k monolith. Fix: split
  cascade/finalize along handler bands (line-identical moves, regen-diff gate).
- **A10 (P2).** Stack stands 37+9+6; COR wrapper 355 lines
  (`parser_finalize.py:2205-2559`). D69 deferral mechanism partly
  mis-attributed (`_propagate_context` does not touch `heart_colors`;
  walk/defaults heart extraction at `parser_walk.py:442`, `parser_defaults.py:966`
  re-stamps). Stamp-guard or corpus-last validator (S/M) beats full fold (L).
  Value low: 5 remaining corpus passes each fire on exactly 1 ability.
- **A11 (T3).** Direct-state pokes unchanged/grown: `.cards.push(` 6,576/912,
  `state.mods.` 3,044/622, `recalculate_constants()` 837/194. Incremental only.
- **A12.** Evaluator dispatchers >300 lines remain: `condition/state.rs:23`
  (451), `condition/location.rs:747` (438), `effects/score.rs:291` (428),
  `condition/card_count.rs:19` (399). Churn-only.

### Tier 3 (repo hygiene)

- **A13.** Deploy sprawl: `deploy-fly.yml:33` flies with no `fly.toml`;
  Render double-trigger (`deploy-server.yml:36-58` + `render.yaml:4-11`
  autoDeploy); `cloudbuild.yaml` orphaned; README `deployment_scripts/`
  nonexistent + `yourusername/…/main/` URL vs `master`-only workflows.
- **A14.** Tracked scratch: `engine/{test_run7,t_out,t_err,_persist_probe}.txt`
  (~2.5 MB, unreferenced); `.workbuddy-ai/` 33 tracked files despite
  `.gitignore:334` (108 commits/180d); orphan root `Cargo.lock` (no root
  `Cargo.toml`); `models/pair_residual_v1.bin` superseded by v2;
  `platforms/gba/full_old_display.rs` dead duplicate display impl.
- **A15.** Stale pointers: `docs/TEST_AUDIT_BACKLOG.md:216` invokes deleted
  `certify_abilities.py` (retired D42); `docs/README.md` omits 7 live docs;
  README card/ability counts self-contradictory (`:115-116` vs `:5`);
  this ledger's status table P3-8 row still says P8 OPEN though D42 retired it.
- **A16.** Hardcoded `C:\Users\trios\…` in tracked tools (13 hits; worst
  `tools/check_lz77.py:11`, `tools/deck_audit.py:33-34`); ~22 MB tracked
  fonts duplicated across `tools/font/` and `platforms/gba/assets/`.
- **A17.** Parser litter: dead `_fold_reveal_remainder_sweep`
  (`parser_walk.py:1885`, zero callers); `compile_cards.py:139,184-186`
  duplicate unconsumed 729 KB `cards.bin` in `engine/src/core/` + non-atomic
  `write_text` at `:161` (sole remaining P12 CRLF hole, untracked output).
- **A18.** 136 local branches (133 dated 2026-09-24/26) — merged-only prune.

### Explicitly not work

P5 effectively done (bp8 names gone; remaining corpus skeletons 1-ability
each, payloads text-derived; 2 `card_overrides.py` patches deliberate);
undo-journal deferred (throughput not binding, D70); frozen ports and
`engine_c_wip/` are owner/out-of-scope decisions; `platforms/ds/*` in-flight
on `feat/3ds-ui-motion` — do not disturb.

### D71 (2026-12-15, Tier 1 A1–A6 landed)

- **A1 (E11 residual, headline).** One fail-closed seat rule:
  `resolve_target_seat` + `try_resolve_target_player[_mut]` /
  `try_opponent_id` / `try_seat_index_by_id` in `abilities/mod.rs` +
  `game_state/mod.rs`. Legacy `resolve_target_player[_mut]` now serves an
  inert scratch player (`unresolved_target_scratch`, empty id/zones)
  instead of defaulting to P1/P2 — an unresolvable "self" can neither
  mutate nor be offered to the wrong real player. `opponent_id` legacy
  logs on unknown ids; `seat_index_by_id` logs on unknown ids.
  `target_player_label` unresolvable reads "?" (`try_target_player_label`
  added). Choice-execution paths migrated to `try_*` with refusal:
  `ability/choice/*` (27 sites), `effects/choice.rs` (incl. the
  choice_player_id opponent routing), `effects/selection.rs`,
  `game_setup` offer generation (`select_card_candidates`, activation
  gate now takes the subject card), `turn/actions` + `turn/phases`
  opponent scans, `condition/card.rs` opponent derivation from ctx self.
  Found while working: idle-queue pauses synthesise a placeholder queue
  entry with EMPTY `player_id` — `ability_master_id` now filters "" so
  it cannot shadow the activating-card fallback or read as seat 0.
  Behavioural pin: `unresolvable_target_never_defaults_to_a_real_seat`
  (phase_boundary_hygiene_tests). Wave-2 remainder: long-tail legacy
  callers in effects/cost/conditions still ride the scratch containment
  (safe, never a real seat) — migrate file-by-file to `try_*`.
- **A2.** `modifiers.rs`: global required-hearts arm unknown op now
  warns+skips (was silent increase — the twin D41 missed); member arm
  target via `try_resolve_target_player`; cost-modifiers per-unit seat
  now derives from the SOURCE card's owner (`owner_in_p1/p2` already
  computed for the gate ctx) instead of ambient master state — this was
  mis-seating every P2 constant's per-unit count to P1 after
  `activating_card` restore; op arm unified (one BonusSource push,
  unknown op warns+skips); `u8::try_from(..).unwrap()` → `u8_count()`.
- **A3.** Silent `let _ =` on core paths now warn-log:
  `modifiers.rs` ×2 (constant gain-source / required-hearts),
  `turn/live/resolution.rs` delayed gained, `select_card.rs` keep-shuffle
  both-draw. `record_use_limit` Pending/Final discards replaced with
  named verdict bindings (those phases return `None` by design).
- **A4.** JSON-structural tests deleted/rewritten driven:
  `live_success_surplus_score_zero_floor_test.rs` rewritten on baked-DB
  effects (+ surplus==1 driven pin); `ability_golden_test.rs` deleted;
  `run_all.rs` custom-action JSON scan deleted (extraction hard-fails
  on `custom` since D14). Legitimate bytecode-vs-JSON oracles
  (`json_path_test`-gated) untouched.
- **A5.** Soft guard at `live_success_rules_test.rs:604` restructured to
  strict kind dispatch (unexpected kind panics); duplicate-Karin assert
  made branch-strict (scan-once dedupe means the duplicate prompt no
  longer occurs — both branches pinned explicitly). Verified:
  soft-guard ratchet FAIL on HEAD, clean after (inventory --check).
- **A6.** Parser: swallowed guard/OR-helper errors counted
  (`parser_utils.note_swallowed_parse_error`, extractor prints totals —
  current corpus: zero); rule setters now RAISE instead of
  print-and-continue half-mutated (corpus: zero triggers);
  decoder-regen failure and missing compile/decoder scripts hard-fail
  (were warning/skip). Validate-only + `--check` green, zero-diff.
  Also fixed `test_inventory.py` cp932 crash on its final print.
  Fixture-class note: ~40 tests relied on the implicit-P1 default in
  direct ctx/resolver evaluation — fixed by declaring the subject
  (`new_with_self`, `activating_card`, resolver subject, explicit "p1")
  with assertions unchanged. Inventory regen after the test-count
  changes; trigger-path ratchet idx909 (PL!N-bp3-027) verified
  PRE-EXISTING on clean HEAD.
- Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining after D71: A7 llcg god function, A8 E1 snapshot chain,
  A9/A10 parser splits/folds, A11 T3 pockets, A12 evaluator sizes,
  A13–A18 repo hygiene (Tier 3), A1 wave-2 legacy migration.
- **2026-12-15, Batch D72 (A13–A18 repo hygiene + A17 parser litter)**:
  A13 deploy consolidation by secret evidence (`gh secret list`: only
  HF_TOKEN + RABUKA_BACKEND_URL exist) — deleted `deploy-fly.yml`
  (never fires: no token, no fly.toml), `deploy-server.yml` (GHCR+API
  never fires: no Render secrets; autoDeploy was the live path), and
  orphaned `cloudbuild.yaml`; `render.yaml` autoDeploy documented as
  THE single server trigger; README Option-1 rewritten to match.
  A14: untracked `engine/{test_run7,t_out,t_err,_persist_probe}.txt`
  (+ root-anchored `/engine/*.txt` ignore; `engine/rules/*.txt` kept),
  untracked `.workbuddy-ai/` (33 files, rule already existed), deleted
  orphan root `Cargo.lock`, superseded `models/pair_residual_v1.bin`,
  and unreferenced `platforms/gba/full_old_display.rs`.
  A15: stale-pointer fixes (BACKLOG certify note → retired D42;
  docs/README index +7 live docs; this ledger's P3-8 row corrected to
  CLOSED; README counts → 3,008 cards / 1,143 abilities / 6,102 tests
  in header, features, and tree; curl owner/branch → trioskosmos/master;
  fictional `deployment_scripts/` tree line removed).
  A16: hardcoded `C:\Users\trios\…` in `tools/check_lz77.py` /
  `tools/deck_audit.py` → repo-relative / `$TEMP`-based with env
  overrides (`RABUKA_CARD_ART_DIR`, `BOT_ARENA_EXE`); fonts: deleted
  byte-identical duplicate `platforms/gba/assets/NotoSubset.otf`
  (canonical copy in tools/font/, zero references), the 14-byte
  "404: Not Found" stub `tools/font/MPLUS1p-Regular.ttf`, and
  unreferenced `tools/font/MPLUS1p.ttf`. Kept deliberately:
  `yoster_ja.ttf` (live GBA/DS bake input), 16 MB
  `NotoSansCJKjp-Regular.otf` (canonical bake source), MPLUS1-Regular
  (3DS font build input).
  A17: deleted dead `_fold_reveal_remainder_sweep` (zero callers;
  `discard_remaining` is emitted at build in parser_cascade);
  `compile_cards.py` no longer writes the unconsumed duplicate
  `engine/src/core/cards.bin` (canonical `cards/build/cards.bin` is
  what cards_gen.rs includes) and pins `newline="\n"` (last P12 hole);
  stale duplicate bin deleted from disk. The shared
  `generation_manifest.json` collision is BY DESIGN (build_lib merge
  semantics + c_artifacts preservation) — normal flow recompiles
  abilities last; verified byte-identical digests after resync
  (only the engine_commit stamp refreshed).
  A18: deleted 107 merged September-2026 local branches
  (`git branch -d`, merged-to-master only): 136 → 29 local branches.
  Verification: extract `--validate-only --check` green (zero-diff
  parser), py_compile clean on touched tools, inventory regenerated
  (soft-guard ratchet clean; trigger ratchet idx909 pre-existing on
  HEAD — proven in a clean worktree). Suite unchanged since D71 green
  (6102 passed) — no engine src touched in D72.
- **2026-12-15, Batch D73 (A1 wave 2 complete + COR decomposition)**:
  All 180 remaining legacy `resolve_target_player[_mut]` sites in
  engine/src migrated to `try_*` with fn-appropriate refusal (effects
  score/deck/resource, cost handlers incl. `resolve_cost_player` now
  Option-returning, move pipeline, position/look/energy, change_state /
  required_hearts / reyell / blade / target / heart / restriction,
  conditional_on, modifiers restriction arm, turn/actions shortfall
  helper, resolver activation gate, abilities choice/effects), plus
  ~80 condition-layer `resolve_condition_player` sites to
  `try_resolve_condition_player` (bool fns refuse false; u8 count
  helpers return 0 — the known `<=0`-comparison exposure is documented
  at those helpers). Legacy wrappers DELETED (zero call sites remain
  repo-wide in src/tests/platforms): `resolve_target_player[_mut]`,
  `opponent_id`, `seat_index_by_id`, `resolve_condition_player`,
  `resolve_condition_opponent`, `target_player_label`, and the
  `unresolved_target_scratch` field + factory. Same class fixed in
  `distinct_stage_groups` (now resolves via the seat rule — callers
  pass "self" as well as ids; unknown counts 0 + error log),
  `cheer_count_by_id` / `set_cheer_count_by_id` / `score_bonus_by_id`
  (unknown id logs + 0/no-op instead of silently reading/writing
  player2). Seven `seat_index_by_id` callers in turn/ migrated to
  `try_seat_index_by_id` with explicit refusal. One compile fix:
  score.rs surplus closure restructured (`?` in u8 closure).
  A10 assessed DEFERRED with probe evidence: a blanket
  `_fill_heart_colors` stamp guard for choice/look_and_select roots
  would hit 5 choice roots + 10 look_and_select nodes that carry
  `heart_colors` today (engine consumption unverified) to fold ONE
  corpus pass firing on exactly one ability — risk > value; corpus
  passes stay corpus-last. COR wrapper decomposed instead: all 10
  former-corpus blocks extracted verbatim to `_cor_*` helpers in
  parser_finalize.py (wrapper is now a call sequence);
  `unique_abilities` sha256 identical before/after full regen
  (b8495c94…), abilities.json diff = stamps only. A7 (llcg)
  deprioritised per user directive — experiment, not cleanup budget.
  Suite: 6102 passed / 0 failed (full run, private target dir), twice
  (post-wave-2 and post-regen). Remaining: A9 cascade/finalize module
  splits (navigation only), A12 evaluator fn splits (navigation only),
  A11 T3 pockets (incremental), A8 E1 snapshot chain (planned
  migration; no safe increment).
- **2026-12-15, Batch D74 (A9a: cascade tail split)**:
  `parser_cascade_tail.py` (647 lines) extracted verbatim from
  parser_cascade lines 3062-3660 (field setters + duration/cannot-play/
  heart-choice handlers + D63 dispatch tail; segment byte-identical to
  HEAD, probe-verified). AST dependency probe: zero calls to earlier
  cascade defs; only bind-injected parse_* + leaf imports. Own bind()
  wired in parser.py `_bind_recursive_handlers`; cascade re-exports
  all 21 names (parser.py/effect_rules unchanged).
  `unique_abilities` sha256 identical (b8495c94…); cascade 3660→3091.
- **2026-12-15, Batch D75 (A9b: cascade conditional split)**:
  `parser_cascade_conditional.py` (776 lines) extracted verbatim
  (activation-history tiers, conditional alternatives, character
  gains, cost modification, answer choice, each-time watchers,
  opponent-action family; byte-identical segment probe-verified).
  Same wiring (re-export + bind). Cascade 3091→2397 lines; corpus
  hash identical, bytecode untouched. AST band probe for what
  remains: clean next bands are kore-niyori/conditional/activation
  (~420 lines, ext=∅) and placement/unless/shi-te (~290 lines, ext=∅);
  furthermore/sequential band has one outward call
  (`_rest_to_discard_node`) and conditional-sequential/choice calls
  `_set_choice_per_unit_multiplier` from the next band — both need
  import care; enrich/select-builder bands are cross-wired both ways.
  Suite: 6102 passed / 0 failed after each split.
- **2026-12-15, Batch D76 (A9c: conditional-effects band split)**:
  `parser_conditional_effects.py` (469 lines) extracted verbatim from
  parser_cascade (choice per-unit multiplier, kore-niyori cascade,
  period-conditional, generic 場合 conditional, ability activation,
  baton-touch conditional; byte-identical segment probe-verified).
  AST probe: ext=[] (only bind-injected parse_* + leaf imports);
  sole reverse caller `_try_choice` resolves via cascade re-export.
  Same wiring (re-export + bind). Cascade 2397→1985 lines; corpus
  hash identical (b8495c94…), suite 6102 passed. Remaining cascade
  bands: placement/unless/shi-te (~290 lines, clean), furthermore/
  sequential (one outward call `_rest_to_discard_node`), conditional-
  sequential/choice (outward call now lands in
  parser_conditional_effects), enrich/select builders (cross-wired);
  parser_finalize.py split still open.
- **2026-12-15, Batch D77 (A9d: placement/result band split)**:
  `parser_cascade_result.py` (336 lines) extracted verbatim from
  parser_cascade (PLACEMENT_MARKERS + `_fix_placement_condition`,
  kore-niyori result conditionals, sou-shinakatta, unless-pay,
  shi/te connector sequentials; byte-identical segment
  probe-verified; ext=[] and reverse=[] by AST probe — fully
  self-contained). Same wiring (re-export + bind). Cascade
  1985→1714 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining cascade bands:
  furthermore/sequential (one outward call `_rest_to_discard_node`),
  conditional-sequential/choice (outward call now lands in
  parser_conditional_effects), enrich/select builders (cross-wired
  both ways — joint move), look/followup machinery;
  parser_finalize.py (3,034 lines) split still open.
- **2026-12-15, Batch D78 (A9e: conditional-sequential/choice split)**:
  `parser_cascade_sequential.py` (371 lines) extracted verbatim from
  parser_cascade (select+energy split, stated-destination move step,
  conditional sequentials, sequential marker, preceding-moved
  condition resolution, bullet choice handler; byte-identical
  segment probe-verified). AST probe: ext=[] (the former outward call
  `_set_choice_per_unit_multiplier` now imports from
  parser_conditional_effects), reverse=[]. Same wiring (re-export +
  bind). Cascade 1714→1404 lines; corpus hash identical
  (b8495c94…), bytecode untouched, suite 6102 passed. Remaining
  cascade bands: furthermore/sequential (one outward call
  `_rest_to_discard_node` in the look/followup band), enrich/select
  builders + look/followup machinery (cross-wired both ways — joint
  move), implicit-sequential; parser_finalize.py split still open.
- **2026-12-15, Batch D79 (A9f: furthermore/sequential split)**:
  `parser_cascade_furthermore.py` (402 lines) extracted verbatim from
  parser_cascade (self-and-other, reveal-until-live, furthermore
  depth split + setter, sequential-duration, compound select,
  implicit sequential) together with `_rest_to_discard_node` — the
  band's sole outward call, moved with its consumer and re-exported
  for the look band that remains in cascade (both segments
  byte-identical probe-verified). Same wiring (re-export + bind).
  Cascade 1404→1076 lines; corpus hash identical (b8495c94…),
  bytecode untouched, suite 6102 passed. Remaining cascade bands:
  enrich/select builders + look/followup machinery (cross-wired both
  ways — joint move); parser_finalize.py (3,034 lines) split still
  open.
- **2026-12-15, Batch D80 (A9g: enrich/select + look/followup joint
  split — cascade body empty)**:
  `parser_cascade_select.py` (904 lines) extracted verbatim from
  parser_cascade (card-property/select filter enrichment, pool-filter
  walk, or-select criteria, look/select builders, heart-select
  reveal, look-action/followup machinery, reveal-until-chosen;
  byte-identical segment probe-verified). Same wiring (re-export +
  bind). Cascade trimmed to a 204-line header/re-export/bind shim
  (leaf imports removed after repo-wide attribute-access check: only
  comments matched). Cascade progression 3660→3091→2397→1985→1714→
  1404→1076→204. Corpus hash identical (b8495c94…), bytecode untouched,
  suite 6102 passed. Remaining A9: parser_finalize.py (3,034 lines)
  split; parser_condh.py (2,188) and parser_walk.py (1,884) are the
  next-largest bands if the split continues.
- **2026-12-15, Batch D81 (A9h: finalize wire-tail split)**:
  `parser_wire.py` (410 lines) extracted verbatim from
  parser_finalize.py (self-appearance strip, wire-enum normalization,
  dead trigger-key pruning, cost-shape normalization, clean/propagate/
  parenthetical tail; byte-identical segment probe-verified incl. the
  original triple blank line). AST probe: ext=[]/rev=[] (only leaf
  imports + bind-injected parse_condition). Same wiring (finalize
  re-export + single-kwarg bind in parser.py). Finalize 3034→2674
  lines; corpus hash identical (b8495c94…), bytecode untouched,
  suite 6102 passed. Remaining finalize bands by probe: B2
  collapse/gain (~340, clean), B3 member-selection (~370, clean), B6
  condition-enrichment tail (~220, clean), B4 characters/propagate
  (~300, ext=[] but reverse callers in B5 — re-export covers), B5
  propagate-context/recursive (~450, ext into B4), B7 COR (~700, ext
  into B1+B5), B1 (~160, reverse into B7 via re-export).
- **2026-12-15, Batch D82 (A9i: finalize collapse/gain split)**:
  `parser_gain.py` (376 lines) extracted verbatim from
  parser_finalize.py (collapse fields + position-change collapse,
  elided-condition location propagation, gain_ability target unleak,
  count-as-multiple typing, replacement-appearance typing, gained-
  effect enrichment; byte-identical segment probe-verified). AST
  probe: ext=[]/rev=[] (only leaf imports + bind-injected
  _card_property_from_icons/parse_effect). Same wiring (finalize
  re-export + bind with both kwargs in parser.py). Finalize
  2674→2347 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining finalize bands: B3
  member-selection (~370, clean), B6 condition-enrichment tail
  (~220, clean), B4 characters/propagate (~300, reverse into B5),
  B5 propagate-context/recursive (~450, ext into B4), B7 COR (~700,
  ext into B1+B5), B1 (~160, reverse into B7 via re-export).
- **2026-12-15, Batch D83 (A9j: finalize B3 member-selection split)**:
  `parser_postfix.py` (381 lines) extracted verbatim from
  parser_finalize.py (member-selection target fix, reference-name
  distinction, cost/select post-fixes, activated-this-turn marking
  with elliptical-history inheritance, unsupported child-location
  drop, compound branch context propagation; byte-identical segment
  probe-verified). AST probe: ext=[]/rev=[] (only leaf imports +
  bind-injected _mark_activated_this_turn). Same wiring (finalize
  re-export + bind in parser.py). Finalize 2347→2006 lines; corpus
  hash identical (b8495c94…), bytecode untouched, suite 6102 passed.
  Remaining finalize bands: B6 condition-enrichment tail (~220,
  clean), B4 characters/propagate (~300, reverse into B5), B5
  propagate-context/recursive (~450, ext into B4), B7 COR (~700,
  ext into B1+B5), B1 (~160, reverse into B7 via re-export).
- **2026-12-15, Batch D84 (A9k: finalize B6 condition-enrichment
  tail split)**: `parser_enrich_tail.py` (247 lines) extracted
  verbatim from parser_finalize.py (prefix condition reparse, action
  inference rules, both-target normalization, allow-occupied stamp,
  primary negation, compound gain split, spurious sequential cleanup,
  auto-condition extraction; byte-identical segment probe-verified).
  AST probe: ext=[]/rev=[] (only copy + leaf imports + bind-injected
  parse_condition). Same wiring (finalize re-export + single-kwarg
  bind in parser.py). Finalize 2006→1799 lines; corpus hash
  identical (b8495c94…), bytecode untouched, suite 6102 passed.
  Remaining finalize bands: B4 characters/propagate (~300, reverse
  into B5), B5 propagate-context/recursive (~450, ext into B4), B7
  COR (~700, ext into B1+B5), B1 (~160, reverse into B7 via
  re-export); then parser_condh.py (2,188) / parser_walk.py (1,884).
- **2026-12-15, Batch D85 (A9l: finalize B4 characters/propagate
  split)**: `parser_characters.py` (343 lines) extracted verbatim
  from parser_finalize.py (nested-effect keys, joined-character
  splitting, character enrichment, gain/per-unit cleaning, compound
  location propagation, alt-inherited key tables, heart-source and
  baton-touch inference; byte-identical segment probe-verified).
  AST probe: ext=[] (only leaf imports; no bind-injected names),
  reverse callers are B5's `_propagate_context` /
  `_apply_recursive_fixes` / `_fix_condition_enrichment` — covered by
  finalize re-export. Finalize re-export wired; no bind needed.
  Finalize 1799→1489 lines; corpus hash identical (b8495c94…),
  bytecode untouched, suite 6102 passed. Remaining finalize bands:
  B5 propagate-context/recursive (~450, ext now lands in
  parser_characters), B7 COR (~700, ext into B1+B5), B1 (~160,
  reverse into B7 via re-export); then parser_condh.py (2,188) /
  parser_walk.py (1,884).
- **2026-12-15, Batch D86 (A9m: finalize B5 propagate-context split)**:
  `parser_propagate.py` (474 lines) extracted verbatim from
  parser_finalize.py (context propagation walk, recursive fixes,
  chain-kind tables, sequential-chain source adoption, both-
  characters condition rebuild, condition enrichment; byte-identical
  segment probe-verified). AST probe: ext=[] (B4 calls now import
  from parser_characters), reverse = COR wrapper + `_repair_corpus`
  — covered by finalize re-export. No bind needed (no injected
  names used). Finalize 1489→1055 lines; corpus hash identical
  (b8495c94…), bytecode untouched, suite 6102 passed. Remaining
  finalize bands: B7 COR (~700, ext into B1 + now-extracted B5 via
  parser_propagate), B1 (~160, reverse into B7 via re-export); then
  parser_condh.py (2,188) / parser_walk.py (1,884).
- **2026-12-15, Batch D87 (A9n: finalize B7 COR + B1 co-move)**:
  `parser_cor.py` (896 lines) extracted verbatim from
  parser_finalize.py — B7 (COR restructure, named-character
  exclusion, per-unit folds, ten `_cor_*` helpers, conditional-on-
  result wrapper, `_CORPUS_FIXES`, `_repair_corpus`) together with
  B1 (property-negation split, sono-member condition binding,
  implicit single-member cost pick), the COR band's sole internal
  outward call. Both segments byte-identical probe-verified. AST
  probe on the combined segment: ext=[] (B5 calls now import from
  parser_propagate; corpus passes from parser_corpus), reverse=[]
  within finalize. Finalize re-export wired; no bind needed.
  Finalize is now a 221-line header/re-export/bind shim (progression
  3034→2674→2347→2006→1799→1489→1055→221); corpus hash identical
  (b8495c94…), bytecode untouched, suite 6102 passed. Remaining A9:
  parser_condh.py (2,188) / parser_walk.py (1,884) splits.
- **2026-12-15, Batch D88 (A9o: condh tail split)**:
  `parser_condh_tail.py` (456 lines) extracted verbatim from
  parser_condh.py (opponent-choice, unless-pay, position-change +
  fields, position, ability-filter, state-change, otherwise,
  card-property-from-icons, zone card-property, heart possession,
  live-mid; byte-identical segment probe-verified). AST probe:
  ext=[]/rev=[] (only leaf imports + condh marker constants, which
  the tail imports back — condh re-export placed after its marker
  assignments so the partial-init import resolves; registry at file
  end unchanged). Condh 2188→1785 lines; corpus hash identical
  (b8495c94…), bytecode untouched, suite 6102 passed. Remaining A9:
  condh bands (early handlers ~295 clean; card-count ~300 ext into
  movement band; stage/temporal ~360 ext into movement; movement/
  zone ~326 clean; appearance/state ~337 clean), parser_walk.py
  (1,884) split.
- **2026-12-15, Batch D89 (A9p: condh early-handlers split)**:
  `parser_condh_early.py` (332 lines) extracted verbatim from
  parser_condh.py (this-turn opponent live-success, complex delegate,
  character-each, compound, dual-distinct, distinct, blade-count;
  byte-identical segment probe-verified). AST probe: ext=[]/rev=[]
  (only leaf imports + condh COMPOUND_OPERATOR marker + bind-injected
  parse_condition). Same wiring (condh re-export after markers +
  single-kwarg bind in parser.py). Condh 1785→1504 lines; corpus
  hash identical (b8495c94…), bytecode untouched, suite 6102 passed.
  Remaining A9: condh bands (appearance/state ~337 clean; movement/
  zone ~326 clean; card-count ~300 ext into movement band via
  `_try_either_target`; stage/temporal ~360 ext into movement via
  `_fix_distributed_baton_arrival`), parser_walk.py (1,884) split.
- **2026-12-15, Batch D90 (A9q: condh appearance/state split)**:
  `parser_appearance.py` (365 lines) extracted verbatim from
  parser_condh.py (live-success-or-move, appear-or-move, appearance,
  energy-state, state, revealed-card conditions; byte-identical
  segment probe-verified). AST probe: ext=[]/rev=[] (only leaf
  imports; no bind-injected names, no condh markers). Condh
  re-export wired after marker constants; no bind needed. Condh
  1504→1183 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining A9: condh bands (movement/
  zone ~326 clean; card-count ~300 ext into movement via
  `_try_either_target`; stage/temporal ~360 ext into movement via
  `_fix_distributed_baton_arrival`), parser_walk.py (1,884) split.
- **2026-12-15, Batch D91 (A9r: condh movement/zone split)**:
  `parser_condh_movement.py` (345 lines) extracted verbatim from
  parser_condh.py (distributed-baton-arrival fix, place-restriction
  destination extraction, either-target, movement/energy-placed,
  zone-change verb/phrase tables, zone placement; byte-identical
  segment probe-verified). AST probe: ext=[] (only leaf imports),
  reverse = card-count band's `_enrich_card_count_condition` and
  stage/temporal's `_try_or` — covered by condh re-export. Condh
  1183→874 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining A9: condh bands
  (card-count ~300 — ext into movement now lands in
  parser_condh_movement; stage/temporal ~360 — ext same), then
  parser_walk.py (1,884) split.
- **2026-12-15, Batch D92 (A9s: condh card-count split)**:
  `parser_condh_cardcount.py` (338 lines) extracted verbatim from
  parser_condh.py (`_enrich_card_count_condition`,
  `_try_hand_count_compound`, `_try_card_count`,
  `_try_cost_override_condition`; byte-identical segment
  probe-verified). AST probe: ext=[] (sole outward call
  `_try_either_target` imports from parser_condh_movement),
  rev=[]. Condh re-export wired after marker constants +
  single-kwarg bind in parser.py. Condh 874→586 lines; corpus hash
  identical (b8495c94…), bytecode untouched, suite 6102 passed.
  Remaining A9: condh stage/temporal band (~360 — ext into movement
  via `_fix_distributed_baton_arrival`, now in
  parser_condh_movement), parser_walk.py (1,884) split.
- **2026-12-15, Batch D93 (A9t: condh stage/temporal split)**:
  `parser_condh_temporal.py` (414 lines) extracted verbatim from
  parser_condh.py (stage-area spellings + highest-cost-on-stage,
  both, activated-this-turn marking, self-became-wait,
  temporal-this-turn, phase gate, temporal turn phase, baton touch,
  temporal count, OR; byte-identical segment probe-verified). AST
  probe: ext=[] for condh-local defs (outward calls
  `_fix_distributed_baton_arrival` from parser_condh_movement and
  `_try_live_success_or_move`/`_try_appear_or_move` from
  parser_appearance import directly), rev=[]. Condh re-export wired
  after marker constants (temporal module imports TEMPORAL_PATTERNS
  back) + single-kwarg bind in parser.py. Condh 586→234 lines —
  header + markers + re-exports + registry only; condh body bands
  complete (progression 2188→1785→1504→1183→874→586→234). Corpus
  hash identical (b8495c94…), bytecode untouched, suite 6102
  passed. Remaining A9: parser_walk.py (1,884) split.
- **2026-12-15, Batch D94 (A9u: walk tail split)**:
  `parser_walk_tail.py` (932 lines) extracted verbatim from
  parser_walk.py lines 980-1882 (under-card/live-total marks, mixed
  state-change split, success-pile difference marking, gain-ability
  heart split, chosen-heart/distinct-names restores, dynamic-count
  canonicalization, three-way look split, mid-sentence duration
  stamping, baton-placement source inference, shuffle folds,
  parallel picks, gain-target typing; byte-identical segment
  probe-verified). AST probe on both sub-bands: ext=[]/rev=[]
  combined (only leaf imports; no bind()-injected names in walk at
  all). Walk re-export wired after its leaf imports (parser.py /
  parser_finalize sites unchanged). Walk 1884→1012 lines; corpus
  hash identical (b8495c94…), bytecode untouched, suite 6102
  passed. Remaining A9: walk core bands (clause-text helpers
  48-303 ext=[] rev into walker bands; text-context/heart/link
  propagators 303-721 ext into helpers; defaults/position/flags +
  `_walk` 721-980 ext into both) — cross-calls land in the helper
  module once it moves first.
- **2026-12-15, Batch D95 (A9v: walk clause-text helpers split)**:
  `parser_walk_helpers.py` (265 lines) extracted verbatim from
  parser_walk.py (condition-clause prefixes, own-clause text,
  anaphoric markers, position keywords, context-field/blocked-action
  tables, propagation gate, action-list cleaning, text ensuring,
  activation-position propagation; byte-identical segment
  probe-verified, incl. the four-blank-line gap after
  `_has_position_keywords`). AST probe: ext=[] (only parser_fields
  position detectors), reverse = `_walk` + heart/position
  propagators — covered by walk re-export (parser.py /
  parser_finalize `_own_clause_text` sites unchanged). Walk
  1012→774 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining A9: walk propagator bands
  (text-context/heart/link 303-721 orig — ext `_propagation_allowed`
  now lands in parser_walk_helpers; defaults/position/flags +
  `_walk` 721-980 orig — ext into helpers + propagators).
- **2026-12-15, Batch D96 (A9w: walk text-context/heart/link split)**:
  `parser_walk_propagators.py` (444 lines) extracted verbatim from
  parser_walk.py (clause separators, group-filter acceptance,
  condition-text helpers, group-names-from-context, text-context
  fields, heart-color extraction, all/targets, moved/revealed count
  binding, sequential links; byte-identical segment probe-verified).
  AST probe: ext(walk-local)=[] (outward `_propagation_allowed`
  imports from parser_walk_helpers directly), reverse = `_walk` —
  covered by walk re-export (parser.py / parser_finalize
  `_walk_propagate_sequential_links` sites unchanged). Walk
  774→371 lines; corpus hash identical (b8495c94…), bytecode
  untouched, suite 6102 passed. Remaining A9: walk defaults/
  position/flags + `_walk` band (orig. 721-980 — ext into helpers +
  propagators, both now separate modules).
- **2026-12-15, Batch D97 (A9x: walk core split — walk body empty)**:
  `parser_walk_core.py` (293 lines) extracted
  verbatim from parser_walk.py (counted-condition types + comparison
  words, comparison-operator inference, set-defaults,
  position/flags propagation, unqualified group-move fix, text
  cleanup, walk child keys, `_walk` driver; byte-identical segment
  probe-verified incl. the five-blank-line gap after
  `_walk_propagate_flags`). AST probe: ext(walk-local)=[]/rev=[]
  (outward calls import from parser_walk_helpers +
  parser_walk_propagators directly). Walk re-export wired; walk
  then trimmed to a 92-line header/re-export shim (leaf imports
  removed after repo-wide attribute-access check: only comments
  matched). Walk progression 1884→1012→774→371→92. Corpus hash
  identical (b8495c94…), bytecode untouched, suite 6102 passed.
  A9 parser splits complete for cascade/finalize/condh/walk.
  Remaining: A12 evaluator splits, A11 T3 pockets, A8 E1 snapshot
  chain (planned migration).
- **2026-12-15, Batch D98 (A12a: temporal dispatcher split, first)**:
  Probe of condition/{state,location,card_count}.rs + effects/score.rs
  (brace-span probe): >300-line fns today are
  `evaluate_temporal_condition` state.rs:25 (461),
  `evaluate_location_condition` location.rs:749 (446),
  `execute_modify_score` score.rs:291 (440),
  `resolve_zone_card_count` card_count.rs:19 (408),
  `evaluate_card_count_condition` card_count.rs:428 (377),
  `get_count_for_condition` card_count.rs:1371 (350).
  First clean split: the `during_live`/`this_live` arm of
  `evaluate_temporal_condition` extracted verbatim (dedent-only)
  into new private helper `evaluate_temporal_during_live`
  (state.rs:323, 167 lines); arm is now a one-line call (state.rs:265).
  Early `return`s in the arm map 1:1 to helper returns (arm value was
  the fn result); `'zone_loop` label stays internal. Span probe
  after: dispatcher 461→294 lines (under the 300 threshold).
  Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining A12: location dispatcher (446), score executor (440),
  card_count trio (408/377/350), temporal `this_turn` arm if the
  dispatcher grows again.
- **2026-12-15, Batch D99 (A12b: location dispatcher split)**:
  The final scan block of `evaluate_location_condition`
  (location.rs:1016-1193 pre-move: group override, zone-card Cow
  selection, collective `all_heart_colors_present` check,
  threshold/operator hoist + per-side match counting, revealed-heart
  collective check, `all_areas` gate, final compare) extracted
  verbatim — same indent, no dedent needed — into new private helper
  `evaluate_location_scan(condition, player, is_both, location)`
  (location.rs:1022); dispatcher tail is now a one-line return call
  (location.rs:1016). Block-internal early returns map 1:1 to helper
  returns; `card_db` rebind inside helper mirrors
  `check_card_property`. Deletion done in reverse chunk order with
  unique-context anchors (helper copy made plain duplicates).
  Span probe after: dispatcher 446→269 lines (under threshold);
  helper ~190 lines. Suite: 6102 passed / 0 failed (full run,
  private target dir). Remaining A12: score executor (440),
  card_count trio (408/377/350).
- **2026-12-15, Batch D100 (A12c: score executor split)**:
  The `live_total` arm of `execute_modify_score` (score.rs:339-499
  pre-move: per-unit effective value, delta match, unimplemented
  `set` refusal, owner/bonus resolution, floor clamp, apply +
  rule-log + temporary-effect record) extracted verbatim
  (dedent-only) into new private helper
  `execute_modify_score_live_total` (score.rs:587); arm is now a
  `return self.execute_modify_score_live_total(...)` call
  (score.rs:340). Effect locals are re-derived inside the helper
  from `effect` exactly as the caller derives them (same pattern as
  `per_unit_matching_count`'s wide-param style, with its
  `too_many_arguments` allow); caller-owned state
  (resolved_target/has_floor/orientation_modifiers/last_energy/
  surplus_heart_count/exclude_self_id) arrives as params — the last
  three are Copy, so the per-card path below is unaffected. Arm
  early returns (Err refusals, `set` Ok, final Ok) map 1:1.
  Deletion in reverse chunk order with unique-context anchors.
  Span probe after: executor 440→291 lines (under threshold).
  Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining A12: card_count trio (408/377/350).
- **2026-12-15, Batch D101 (A12d: zone card-count split)**:
  Two verbatim extractions from `resolve_zone_card_count`
  (card_count.rs:19, 408 lines). (1) The `count_filtered` closure
  became private method `count_zone_filtered(condition, hc,
  group_names, activating_id, zone_source, ct)` (card_count.rs:22;
  dedent-only) and all 12 call sites were rewritten to it — this
  also removes the closure's captures so arms can move. (2) The
  `Zone::Stage` match arm (pool assembly + state/baton/exclude-self
  filters + distinct-cost/types/filtered tail) extracted verbatim
  (dedent-only) into private helper `resolve_stage_card_count`
  (card_count.rs:352); arm is now a one-line call (card_count.rs:174).
  No early returns in either moved block (arm value was the match
  result). Span probe after: dispatcher 408→261 lines (under
  threshold); helpers ~60/~95 lines. Suite: 6102 passed / 0 failed
  (full run, private target dir). Remaining A12:
  `evaluate_card_count_condition` (377), `get_count_for_condition`
  (350).
- **2026-12-15, Batch D102 (A12e: card-count evaluator split)**:
  The two comparison-target blocks of `evaluate_card_count_condition`
  (opponent-gap arm + seats-differ/self-gap arm, pre-move
  card_count.rs:647-740) extracted verbatim — same indent — into new
  private helper `evaluate_card_count_comparison_target(condition,
  actual, count, target, location) -> Option<bool>`
  (card_count.rs:750); dispatcher now calls it and returns on
  `Some` (card_count.rs:648). Block returns map to `Some(...)`
  (including the fail-closed `return false` in the own-seat match,
  now `Some(false)`); `None` falls through to the plain threshold.
  Span probe after: dispatcher 377→288 lines (under threshold).
  Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining A12: `get_count_for_condition` (350) — the last
  >300-line evaluator.
- **2026-12-15, Batch D103 (A12f: count-for-condition split)**:
  The `comparison_type == "cost"` block of `get_count_for_condition`
  (pre-move card_count.rs:1465-1578: preceding-moved cost,
  revealed/no-location cost sum, max-cost self-comparison, fallback
  cost sum) extracted verbatim (dedent-only) into new private helper
  `count_for_cost_condition(condition, target) -> Option<u8>`
  (card_count.rs:1664); dispatcher calls it and returns on `Some`
  (card_count.rs:1465). First extraction dropped the block's outer
  `comparison_type == Some("cost")` guard, so the helper intercepted
  non-cost conditions — caught immediately by the full suite
  (88 failures, w38); fixed by restoring the guard as the helper's
  first statement (`!= cost -> None`), then green (w39). Lesson
  recorded: an extracted guard block must carry its outer condition
  into the helper or the call site. Span probe after:
  `get_count_for_condition` 350→239 lines. All six A12 ledger
  dispatchers are now under 300 (temporal 294, location 269, score
  291, resolve_zone 261, evaluate_card_count 288,
  get_count_for_condition 239); A12 complete. Suite: 6102 passed /
  0 failed (full run, private target dir). Remaining: A11 T3
  pockets (incremental), A8 E1 snapshot chain (planned migration).
- **2026-12-15, Batch D104 (A8a: movement snapshot captured centrally)**:
  Enqueue-site map for the E1 snapshot chain (`snapshot_movements`
  readers: movement.rs:1091/1271/1291/1312, abilities/mod.rs:565-582
  area-move snapshot getters): every engine enqueue goes through
  `build_ability_queue_entry` (trigger.rs:220), whose three callers
  each overwrote `entry.snapshot_movements = batch_movements.clone()`
  after building (`enqueue_printed_ability`, `enqueue_gained_ability`,
  `trigger_auto_ability_by_index_refs`); the builder itself
  initialized the field empty. Migration: builder now captures
  `self.batch_movements.clone()` directly (trigger.rs:291, same
  central-capture pattern as `trigger_appeared_cards` at :287) and
  the three post-build overwrites are deleted — values identical
  (no movement mutation between build and overwrite at any site).
  Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining A8: reader-side fallback chain in
  `resolve_moved_cards_source` (ctx → enqueue snapshot → global,
  movement.rs:90+) and the other snapshot readers still consult the
  global batch when the snapshot is absent/empty; llcg's entry
  construction (llcg.rs:971, deprioritised with A7) still initializes
  snapshot fields empty.
- **2026-12-15, Batch D105 (A8b: pool snapshot terminal)**:
  `preceding_moved_pool` (movement.rs:78) migrated to the explicit
  snapshot path: `Some(ev)` enqueue snapshot is now terminal even
  when empty (was: empty snapshot resurrected the global
  `recently_moved_cards` batch). This removes the divergence
  `resolve_moved_cards_source`'s new-movement path already refused
  (its comment updated); `None` (no entry / no batch recorded —
  fixture and manual setups) keeps the global fallback, and the ctx
  leg is unchanged. Affected readers: the legacy
  `resolve_moved_cards_source` path, `moved_card_pool` (card.rs:318),
  card_count preceding-moved count (card_count.rs:2001). Suite:
  6102 passed / 0 failed (full run, private target dir) — no fixture
  depended on global resurrection against an empty snapshot.
  Remaining A8: `moved_fact` still falls through to the global typed
  batch when the snapshot is present but lacks the card (movement.rs
  :48); other readers (revealed/position/energy snapshot legs) keep
  their snapshot-or-live shape; A11 T3 pockets incremental.
- **2026-12-15, Batch D106 (A8c: moved_fact snapshot terminal)**:
  `moved_fact` (movement.rs:48) migrated to the explicit snapshot
  path: when the current entry carries a typed snapshot
  (`trigger_moved_typed` is `Some`), the lookup returns the snapshot
  search result directly — `cid` absent yields `None` without
  consulting the global typed batch (whose facts may describe a
  later batch). The global fallback now only serves entries with no
  typed snapshot recorded (fixture/manual setups), mirroring
  `preceding_moved_pool` (D105). Callers (owner gate, typed-dest
  filter, fixture allowances in `resolve_moved_cards_source`) already
  handle `None` via locate/zone fallbacks. Suite: 6102 passed /
  0 failed (full run, private target dir). Remaining A8: other
  snapshot readers (revealed/position/energy legs in movement.rs)
  keep snapshot-or-live shapes; A11 T3 pockets incremental.
- **2026-12-15, Batch D107 (A8d: revealed-move snapshot terminal)**:
  `evaluate_revealed_card_moved` verdict (movement.rs:1068) migrated
  to the explicit snapshot path: when a current entry exists, its
  `snapshot_movements` verdict is terminal (batch/turn legs ignored);
  with no current entry (pre-enqueue scans) batch||turn applies as
  before. Was: `snapshot || batch || turn` unconditionally, which
  let live evidence from a possibly later batch satisfy the watcher
  after enqueue. Mirrors D105/D106. Suite: 6102 passed / 0 failed
  (full run, private target dir). Remaining A8: position-change
  `in_current_batch` global leg (movement.rs:1153) and the energy
  leg's snapshot-or-live triples (movement.rs:1277+) keep
  snapshot-or-live shapes; A11 T3 pockets incremental.
- **2026-12-15, Batch D108 (A8e: energy leg snapshot terminal)**:
  All three snapshot-or-live triples in the `moves` energy leg
  (movement.rs:1280+) migrated to terminal semantics gated on
  `has_entry`: `energy_val` (snapshot_has vs live_has), `dest_ok`
  (snapshot_dest_ok vs live_dest_ok), and `energy_player`
  (snapshot_player.or(live_player) → snapshot only when an entry
  exists). The pre-existing comment already stated the intended
  semantics ("post-enqueue the durable snapshot does [govern]") —
  the code now matches it. Live values still computed/logged as
  before. Suite: 6102 passed / 0 failed (full run, private target
  dir). Remaining A8: position-change `in_current_batch` global leg
  (movement.rs:1153); A11 T3 pockets incremental.
- **2026-12-15, Batch D109 (A8f: position-change batch leg terminal)**:
  The `position_change` arm's `in_current_batch` membership closure
  (movement.rs:1156) migrated to terminal semantics gated on
  `entry_present`: with a current entry, membership is ctx
  (`self.moved_cards`) or the entry trigger snapshot only — the
  global `recently_moved_cards` leg no longer rescues a cid absent
  from both (it could describe a later batch). With no current entry
  (pre-enqueue scans) the global leg applies as before. The
  `[POS_CHANGE_EVAL]` trace still logs the global batch for
  diagnosis. Suite: 6102 passed / 0 failed (full run, private target
  dir). Remaining A8: `resolve_moved_cards_source`'s own
  source-leg/global references (movement.rs:146/183-191 M1d gate
  typed-batch leg) and llcg entry construction (deprioritised);
  A11 T3 pockets incremental.
- **2026-12-15, Batch D110 (A8g: M1d gate typed-batch leg scoped)**:
  The M1d gate in `resolve_moved_cards_source` (movement.rs:181+):
  a pooled id with no turn-movement fact now passes via the live
  typed-batch leg only when no snapshot was recorded
  (`enq_snapshot.is_none()`); with a snapshot recorded, the snapshot
  leg is the terminal evidence source (mirroring D105/D106). The
  snapshot leg itself and the empty-turn-log fixture leg are
  unchanged, as is the global-pool leg (`source_leg == "global"`
  implies no snapshot by construction). Suite: 6102 passed /
  0 failed (full run, private target dir). Remaining A8: llcg entry
  construction only (deprioritised with A7); A11 T3 pockets
  incremental.
- **2026-12-15, Batch D111 (A11a: MainDeck bottom-placement cluster)**:
  Enumeration (engine/src): `.cards.push(` 84 lines/26 files,
  `.mods.` 466 lines/65 files. Smallest self-contained cluster found:
  MainDeck bottom placement. MainDeck convention is index 0 = top
  (zones.rs:832-835: push appends to the BOTTOM) but `MainDeck` had
  no placement API, so all 12 bottom-placement sites used raw
  `main_deck.cards.push(`. Added `MainDeck::add_to_bottom`
  (zones.rs:880, next to `draw_bottom`) and migrated all 12 sites,
  each verified bottom-intended in context: deck.rs reject-rotation
  x3 (comments already say "return to deck bottom"), source.rs
  search rejects x2, selection.rs keep-shuffle under-deck,
  look.rs/phases.rs refresh/mulligan (pre-shuffle), utility.rs
  `DeckBottom` arm, player.rs `refresh()` (comment: refreshed cards
  go to bottom), determinization.rs deck fill x2. Zero
  `main_deck.cards.push(` remain in engine/src; `transport.rs:41`
  energy push deliberately NOT migrated (`EnergyZone::add_card`
  would increment active count — that site places WAIT). Suite:
  6102 passed / 0 failed (full run, private target dir). Remaining
  A11: other `.cards.push(` clusters (energy_zone/energy_deck/
  waitroom/hand raw pushes in handlers/phases/zones/bot), `.mods.`
  pokes (466 lines/65 files in src).
- **2026-12-15, Batch D112 (A11b: EnergyDeck cluster)**:
  `EnergyDeck` was the remaining zone struct without an `add_card`
  API (Hand/Waitroom/SuccessLiveCardZone/LiveCardZone all have one).
  Added `EnergyDeck::add_card` (zones.rs:921, plain append — the deck
  has no active/waited distinction; `draw` reads index 0 so appends
  go to the bottom unread) and migrated all 13 raw
  `energy_deck.cards.push(` sites in engine/src, each verified
  append-intended in context: cost/handlers energy-condition payment
  return, utility `EnergyDeck` placement arm, move/handlers
  under-member fallback returns x4, turn/actions Q213 eviction /
  duplicate-member / orphaned-under / resolution-cleanup recycling
  x4, player.rs stage-leave under-card recycling, determinization
  deck fill, web_server debug cheat. Zero `energy_deck.cards.push(`
  remain in engine/src. Suite: 6102 passed / 0 failed (full run,
  private target dir; first attempt w48 died on a full disk —
  os error 112 writing the incremental query cache, cleared
  `debug/incremental` (~5.7 GB), rerun w49 green). Remaining A11:
  energy_zone/waitroom/hand/live-zone raw pushes (several are
  deliberate WAIT/active placements where `add_card` semantics
  differ — verify per site), `.mods.` pokes.
- **2026-12-15, Batch D113 (A11c: Hand/Waitroom cluster)**:
  Migrated all 13 non-llcg raw `hand.cards.push(` /
  `waitroom.cards.push(` sites in engine/src to the existing
  `Hand::add_card` / `Waitroom::add_card` (both plain appends, no
  active/waited semantics in either zone; each site verified
  append-intended in context): determinization hand fill x2 +
  waitroom fill, phases stage-replace/discard-to-waitroom x2,
  look chosen-to-hand, live resolution fail-to-waitroom,
  player.rs stage-leave recycling + `add_card_to_hand` now delegating
  to `hand.add_card`, match_runner scenario hand seed,
  turn/actions replaced-to-hand + orphaned-under-to-waitroom,
  pimc hand rebuild. Zero hand/waitroom raw pushes remain outside
  llcg (3 sites, deprioritised with A7). Suite: 6102 passed /
  0 failed (full run, private target dir). Remaining A11:
  energy_zone/live_zone/success_zone raw pushes (WAIT/active
  semantics differ per site — e.g. transport.rs drain places WAIT
  deliberately), `.mods.` pokes (466 lines/65 files in src).
- **2026-12-15, Batch D114 (A11d: SuccessLiveCardZone cluster)**:
  Enumeration of energy/live/success raw pushes (18 sites):
  energy_zone x5, live_card_zone x5 (incl. llcg), success x8
  (incl. llcg). SuccessLiveCardZone::add_card is a plain append with
  no active/waited semantics, so its cluster migrated cleanly: all 7
  non-llcg `success_live_card_zone.cards.push(` sites →
  `add_card(` (utility placement arm, web_server debug cheats x2,
  turn/actions success replacement, live resolution success
  placements x2, determinization fill), each verified append in
  context. Deliberately NOT migrated, per-site semantics differ:
  energy_zone pushes (transport.rs places WAIT deliberately —
  `EnergyZone::add_card` would start the card ACTIVE and increment
  the count; energy.rs placement manages active boundary manually;
  utility generic placement appends past the active boundary;
  determinization fill is followed by `set_active_count(view)`) and
  live_card_zone pushes (`LiveCardZone::add_card` returns Result and
  phases.rs:1518 would borrow-conflict with `active_player_mut`).
  Suite: 6102 passed / 0 failed (full run, private target dir).
  Remaining A11: energy_zone (5) + live_card_zone (4 non-llcg) raw
  pushes with per-site semantics decisions, `.mods.` pokes.
- **2026-12-15, Batch D115 (A11e: LiveCardZone cluster)**:
  `LiveCardZone::add_card` simplified to a plain append
  (zones.rs:569): its `can_place_card` validation is unconditionally
  true (Rule 8.2 — any hand card may be set), so the
  db-taking `Result` form only ever pushed and every caller already
  discarded the `Ok` (`let _ =`). Signature is now
  `add_card(card_id)` returning `()` like SuccessLiveCardZone;
  `can_place_card` kept as the query API. Updated the 3 existing bot
  callers (v8_live x2, live_solver x1) and migrated all 4 non-llcg
  raw `live_card_zone.cards.push(` sites, each verified append in
  context: utility generic placement arm, web_server debug cheat,
  phases live-set confirmation (borrow conflict gone with the db
  param), determinization live-zone fill. Zero live-zone raw pushes
  remain outside llcg (1 site, deprioritised). Suite: 6102 passed /
  0 failed (full run, private target dir). Remaining A11:
  energy_zone raw pushes (5) with per-site WAIT/active decisions,
  `.mods.` pokes (466 lines/65 files in src).
- **2026-12-15, Batch D116 (A11f: EnergyZone cluster + active-placement fix)**:
  Added `EnergyZone::add_card_wait` (zones.rs:713: append past the
  active boundary, count untouched — the named form of the raw push)
  and migrated all 5 `energy_zone.cards.push(` sites, each verified
  in context: transport.rs drain (WAIT explicit + `set_orientation`
  wait), energy.rs canonical wait placement (comment already said
  "don't increment"), utility generic placement arm (append =
  waited; the active accounting for generic moves lives in
  `finalize_card_movement`'s separate `active_energy_count += len`,
  so the arm must stay append-only or it would double-count),
  determinization fill (followed by `set_active_count(view)`).
  Analysis finding (user-prompted): `execute_energy_placement`'s
  ACTIVE branch used push+`add_active(1)`, which corrupts the
  positional active prefix when waited cards exist (promotes the
  first waited card instead of the placed one) — the exact failure
  `push_active` (zones.rs:761, used by `draw_energy`) documents.
  Active branch now uses `push_active` (insert at boundary);
  wait branch stays `add_card_wait`. NOT changed, recorded as
  finding: `finalize_card_movement` (move/mod.rs:802-816) still
  appends via the utility arm then increments the count — same
  positional quirk, acknowledged in its own comment (PL!-bp5-005);
  fixing it requires changing placement arm + finalize increment
  together (push_active there, drop the `+= len`), a separate
  behavior change. Suite: 6102 passed / 0 failed (full run, private
  target dir). Remaining A11: `.mods.` pokes (466 lines/65 files in
  src); energy_zone raw pushes now zero in engine/src.
- **2026-12-15, Batch D117 (A11g: last-event tracking fields)**:
  Enumeration of `.mods.` in engine/src: 466 lines total, only 59
  write-like (assignment/compound/mutating-call) across 11 files —
  the rest are reads and existing `GameModifiers` helper calls.
  Smallest self-contained cluster migrated: the two dedupe-tracked
  fields. Added `GameModifiers::record_opp_cause_fired(key) -> bool`
  (contains+push, returns newly-recorded), `clear_opp_cause_fired`,
  `record_under_move_host` (deduped push), and
  `clear_under_move_hosts` (game_modifiers.rs:447+ "LAST-EVENT
  TRACKING" section). Migrated: trigger.rs watcher dedupe
  (contains+push → `!record_opp_cause_fired(ekey)` continue),
  transport.rs host recording loop, and both clears
  (game_state/mod.rs `clear_effect_tracking`, modifiers.rs turn
  reset). Field reads (resource.rs clone) unchanged. Zero direct
  writes to either field remain outside game_modifiers.rs. Suite:
  6102 passed / 0 failed (full run, private target dir). Remaining
  A11 `.mods.` writes: last_cost_discard_count/last_cost_moved_card_ids
  (move/handlers.rs x2, paired with last_cost_energy_count reset in
  clear_effect_tracking), last_surplus_loss_count (resource.rs x1),
  heart_color_multiplier clear/remove (abilities/effects.rs x2),
  score bonus += (score.rs live_total helper x2), llcg removes x2
  (deprioritised), plus >4-write files (mod.rs x4 counted in probe
  tail, modifiers.rs internals).
- **2026-12-15, Batch D118 (A11h: last_cost_* cluster)**:
  Added `GameModifiers` helpers in the LAST-EVENT TRACKING section:
  `record_last_cost_discards(cards)` (count+ids set together, so the
  pair cannot disagree — replaces the paired assignments at
  move/handlers.rs cost-discard recording and choice/payment.rs x2
  hand-payment completions), `add_last_cost_discards(cards)`
  (accumulating discard recording in payment.rs), `add_last_cost_energy`
  (payment.rs energy payment), and `clear_last_cost_tracking`
  (all three fields; replaces the three reset lines in
  `clear_effect_tracking`, game_state/mod.rs). Saturating
  `u8::try_from` conversion matches `CountCast::u8_count` semantics
  without a new import. Reads unchanged (dynamic_count, deck,
  resource, score, display). Zero direct writes to the three fields
  remain outside game_modifiers.rs (grep-verified). Suite: 6102
  passed / 0 failed (full run, private target dir). Remaining A11
  `.mods.` writes: last_surplus_loss_count (resource.rs x1),
  heart_color_multiplier clear/remove (abilities/effects.rs x2),
  score bonus += (score.rs live_total helper x2), llcg removes x2
  (deprioritised), plus >4-write files (mod.rs tail, modifiers.rs
  internals).
- **2026-12-15, Batch D119 (A11i: heart-colour multiplier + surplus loss)**:
  Two small clusters migrated together (both are single-field
  lifecycles in the LAST-EVENT TRACKING section). Heart-colour
  multiplier: added `set_heart_color_multiplier` /
  `remove_heart_color_multiplier` / `clear_heart_color_multipliers`
  on `GameModifiers`; migrated heart.rs transform insert,
  abilities/effects.rs live-end clear and `set_heart_type` revert
  remove (sibling arm already used the `clear_blade_type_modifier`
  helper pattern). The `clear_all_for_card` internal remove stays
  (owner struct method). Surplus loss: added
  `set_last_surplus_loss_count`; migrated the single write at
  resource.rs surplus-gain zeroing (reads in card_count delta arms
  unchanged). Zero external writes to either field remain
  (grep-verified). Suite: 6102 passed / 0 failed (full run, private
  target dir). Remaining A11 `.mods.` writes: score bonus +=
  (score.rs live_total helper x2), llcg removes x2 (deprioritised),
  plus >4-write files (mod.rs tail, modifiers.rs internals).
- **2026-12-15, Batch D120 (A11j: constant score bonus fields)**:
  Added `GameModifiers::set_constant_total_score_bonuses(p1, p2)` and
  `add_constant_total_score_bonus(is_p1, delta)` (SCORE section,
  saturating — matching the success-zone constant path; the
  live_total helper previously used plain `+=`, saturating differs
  only beyond i16 range which bonus accumulation cannot reach).
  Migrated all 6 writes to `p1_/p2_constant_total_score_bonus`:
  score.rs live_total helper clamped-delta application (if/else →
  one helper call), modifiers.rs `recalculate_constants` pair
  assignment, and success-zone constant saturating adds. Zero
  external writes to either field remain (grep-verified). Suite:
  6102 passed / 0 failed (full run, private target dir). Remaining
  A11 `.mods.` writes: llcg removes x2 (deprioritised), plus
  >4-write files (mod.rs tail, modifiers.rs internals — largely the
  modifiers' own recompute internals).
- **2026-12-16, Batch D121 (PERF-1: engine micro-wins + test harness)**:
  Three-audit sweep (engine hot paths / Python pipeline / test-build
  workflow) executed in oracle-gated batches. Engine: PIMC's six
  per-candidate determinization clones (main CRN ×2 seq/par, race,
  live CRN ×2, mulligan) now use `take_pooled_raw` + `recycle_sim`
  (exact `clone_from` semantics, allocation reuse; the raw-clone
  sites D37's pooling claim had missed). `deduplicate_main_actions`
  (both key arms) and both empty-slot dedups: fresh `HashSet` per DAG
  expansion → inline `SmallVec` linear scan (≤48 actions). Two raw
  `env_flag` reads in live_game (`V15_TRACE_SET`, `V15_NO_LIVE`) →
  `env_once!`. `qualifying_name_set` hoisted out of the per-card loop
  in select_card.rs (new `qualifying_constituent_names_with_set`;
  set is a pure function of (DB, groups)). Removed now-unused
  `CountCast` import in move/handlers.rs (warning). Test harness:
  4 MB `cards.json` `include_str!` cfg-gated to non-`compact_card_data`
  (default build decodes the embedded blob and never read it); four
  eager trace labels gated on `trace.live()` (`ref_of` zone scans no
  longer run on normal runs); `select_via_generated` multi-index
  rejection hoisted before action generation (identical fallback).
  Deliberately NOT done, with reasons: always-on ABILITY_DEBUG
  (documented assertion substrate, helpers/mod.rs:287 — a previous
  quiet switch was removed as a trap); skipping single-index action
  generation in `select_indices` (it is the indices-validation path,
  not waste); `qualifying_name_set` pointer-keyed memoization
  (address-reuse staleness risk). Suite: 6102 passed / 0 failed
  (full runs w59+w60, private target dir; compile 116s→31s warm).
- **2026-12-16, Batch D122 (PERF-2: Python pipeline)**:
  `test_registry_coverage.py`: corpus load + `parse_ability` results
  cached across tests, `sorted_handlers()` hoisted, already-triggered
  handlers skipped (set-monotone, verdict-identical), early exit at
  full coverage. Measured 7.23s → 2.35s (3.1x, stashed-baseline A/B),
  5 passed. `test_inventory.py`: `@covers`/`@covers trigger=` lines
  precomputed once per file (was 2 full-text regex scans per
  ability×file pair); unicode-unescaped text cached lazily per file;
  `card_base`/`card_set` lru_cached; `_word_re` compiled-pattern
  cache replaces per-(name,body) recompilation; `split_rust_fns`
  lru_cached by (text, tests_only) (all callers read-only) with
  O(log n) bisect newline offsets replacing per-fn `text.count`;
  `_strip_rust_strings` lru_cached (8192); five ratchet counters
  share one `_test_file_texts()` pass instead of five rglob+re-reads.
  Measured `--check` 68.21s → 33.64s (2.0x); oracle identical —
  only the pre-existing idx909 trigger-path ratchet failure
  (`PL!N-bp3-027`, red on clean HEAD) before and after.
- **2026-12-16, Batch D123 (PERF-3: write-if-changed chain + CI dedup +
  comment fix-ups)**: Generated-output writers now byte-compare and
  skip identical writes, preserving mtimes so cargo does not rebuild
  through unchanged artifacts: `compile_abilities.atomic_write_bytes`
  (early return; atomic temp+rename kept for changed content),
  `build_lib.write_bytes_if_changed` (new; used by compile_cards for
  cards.bin/cards.bin.z/cards_gen.rs, by the manifest writer, and
  mirrored inline in both decoder generators and
  `tools/bake_deck_cards.py`). Manifest hashes come from memory when
  the caller supplies them in `extra` (compile_cards now passes
  blob/compressed hashes; both were previously re-read from disk,
  for compile_abilities after being overwritten anyway). Verified:
  full chain run on a synced tree left every generated file
  byte-identical with mtimes preserved (sole exception:
  `generation_manifest.json` — the two compilers alternate ownership
  of that single slot mid-chain and rewrite it back to identical
  bytes; merging per-compiler outputs is a schema change, deferred).
  `build.rs` mtime warnings for abilities_gen.rs/abilities.bin.z are
  now gated on the manifest input-digest witness (write-if-changed
  preservation made them false-positive); the digest hard-error path
  is unchanged. `rank_trigger_gaps.py` reads `TEST_INVENTORY.json`
  (fields re-derived for older schemas) instead of rebuilding the
  inventory: 1.8s, output = the single known idx909 gap.
  `refresh.py` default flow passes `regenerated=True` to `check()`,
  skipping the parser round-trip and inventory-freshness re-runs
  whose inputs were just produced in-process (~35s saved per default
  run; standalone `--check` unchanged). `bake_deck_cards.py` gained
  `--engine-only` (CI engine job writes no platform files; verified
  all seven platforms/*/decks_baked.rs mtimes untouched, DS included)
  — its engine outputs regenerated with new content (1267-deck table
  was stale vs the harvested decks; legitimate catch-up). CI
  (`engine-tests.yml`): oracle step executes only
  `bytecode_deep_matches_json_path` (compile remains the rot guard),
  perf-audit env folded into the main gate (Drop-only audit; was a
  third full execution), duplicate wire-contract/semantic steps
  removed (`refresh.py --check` remains the single gate), `docs/**`
  trigger narrowed to the two generated docs, actions/cache replaced
  by Swatinem/rust-cache (rustc-version-keyed, prunes incremental).
  `coverage.yml`: redundant second compile_abilities run removed
  (extract already subprocesses it); generate-then-check inventory
  retained per its documented ratchet rationale. Stale comments
  fixed: filter.rs SipHash (get_card is a dense Vec index), start.bat
  `C:\rust_targets` → `%TEMP%\rabuka_target` (AGENTS.md: C:\ denies
  rustc temp-archive deletion), Cargo.toml lib-size comment
  (162 files/5.29MB → 226 files/7.88MB, re-measured 2026-12-16), and
  PERF_ENGINE_COMBINED.md errata (lto WAS landed same-day; fast_alloc
  since demoted OFF/default-broken-MT per Cargo.toml:167-181).
  `rollout.rs`: fair determinizations precomputed once per seed and
  cloned per candidate in all three pricing loops (identical seeded
  samples; per-iteration reseeds preserved). Verification: full
  default `refresh.py --no-images` run 51.5s (all PASS except the
  pre-existing card-art parity on missing local downloads);
  `unique_abilities` canonical hash identical before/after regen;
  both workflow YAMLs parse; suite 6102 passed / 0 failed (w63).
  NOT done from the audits, recorded honestly: undo-journal search
  state (multi-week, ~1.3-1.8x ceiling), recalculate_constants
  cost-pass/guard micros (~4% ceiling), PublicObservation printed-
  feature caching, movement-condition nested scans, locate_card seat
  threading, run_all crate split, E0786 -j1/-j2 root cause, parser
  pattern precompiles (~0.5-1s), manifest per-compiler merge, and
  the D116 finalize_card_movement active-placement quirk.
- **2026-12-16, Batch D124 (PERF-4: locate_card seat threading)**:
  `ability_activation_gate_holds` (gates.rs) split into a locating
  wrapper + `gate_holds_with_subject` core +
  `ability_activation_gate_holds_for_player` for callers that already
  know the subject's owner. Both action-generation call sites in
  game_setup.rs (stage activations, discard activations) walk the
  ACTIVE player's own stage slots / waitroom, so they now thread
  `Some(active_player)` instead of paying a `locate_card` scan (worst
  case both players' full zone lists, P2 subjects scanning all of P1
  first) per gated ability per generation pass. The wrapper locates
  only when an activation gate actually exists (ungated abilities
  skip the scan entirely — previously the locate sat after the
  early returns too, so the saving is the gated-ability scan).
  Other locate_card callers audited and left alone with reasons:
  `resolve_self_player`/`resolve_master_id` fallbacks (zone order
  must be preserved exactly in duplicate-id states), dynamic_count
  success-pile arm, utility placement/removal, movement fallbacks,
  modifiers moved_fact/limbo paths — none has a caller-known seat.
  Suite: 6102 passed / 0 failed (full run w64, private target dir).
- **2026-12-16, Batch D125 (PERF-5: recalculate_constants hand-id scratch)**:
  The commit path's hand-constant id collection allocated a fresh Vec
  every pass; it now ping-pongs `scratch_constant_hand_ids` exactly
  like the stage entries (`collect_constant_hand_effect_ids_into` /
  `collect_constant_ids_for_into` in trigger.rs; allocating wrappers
  kept for the standalone cost-modifiers entry). Two audit-suggested
  recalc micros were analysed and REJECTED with reasons: (1) filtering
  cost-relevant effects during the main loop — the cost pass
  deliberately evaluates `effect.condition` under
  `skip_phase_gate=true` with its own owner-resolved ctx, so
  main-loop `cond_met` filtering would change which cost effects
  apply; (2) guarding stage collect with `CARD_FLAG_CONSTANT` — the
  flag is exact-text (`triggers == "常時"`, data.rs index pass) while
  the collect predicate is parse-based (`has_trigger(Constant)`), so
  multi-trigger cards (e.g. `常時、ライブ開始時`) would be skipped;
  widening the flag is possible (`has_constant_ability` currently has
  no engine callers) but the saving is a few peeks per card on a
  board where most members carry constants — not worth the semantic
  widening this turn. Suite: 6102 passed / 0 failed (full run w65,
  private target dir).
- **2026-12-16, Batch D126 (PERF-6: movement-condition single-pass)**:
  `resolve_moved_cards_source` (condition/movement.rs) rescanned the
  whole `turn_movements` log once per pooled event card and allocated
  a SmallVec of that card's events per id (O(event_cards ×
  turn_movements) + an alloc per id, on the trigger-prefilter path).
  Replaced with one pass aggregating both consumers: `from_tm`
  (lenient `empty_src_ok=true` match; event order and duplicates
  preserved) and a per-card strict (`empty_src_ok=false`) any-match
  verdict in a small linear table. Pooled ids with no turn-log event
  record no verdict and fall into the unchanged M1d gate (A8/D110
  snapshot-terminal scoping verbatim). Verdict-identical by
  construction: `any` over a card's events is the OR the single pass
  accumulates; empty-`tm` ≡ no recorded verdict. Suite: 6102 passed
  / 0 failed (full run w66, private target dir).
- **2026-12-16, Batch D127 (PERF-7: observation fold sharing)**:
  `PublicObservation::from_state` computed the same folds repeatedly:
  `heart_pool_inner` twice (math + damage blocks, identical args),
  and `flip_stats` four times in total (math direct, math's
  `expected_flip_units`, and once inside each pool fold), plus
  `blade_unit_densities` twice. Now: one shared `pool_board` computed
  in `from_state` and threaded into both feature blocks, and
  `strategy_v4::expected_flip_units_with_blades` lets the math block
  reuse its own `flip_stats` blade count (`expected_flip_units`
  delegates to it, other callers unchanged). All folds are pure reads
  over immutable state, so features are bit-identical. Printed-feature
  caching per card_id was NOT done: the ability-feature aggregation
  mixes printed data with runtime state (invalidations, queue
  membership), so a per-card cache would need invalidation plumbing
  the saving does not justify yet. Suite: 6102 passed / 0 failed
  (full run w67, private target dir).
- **2026-12-16, Batch D128 (PERF-8: parser pattern precompiles)**:
  (1) `ActionRule`/`EffectPattern` extract patterns precompiled once
  in `__post_init__` (`_compile_extract`); `_apply_rule_fields` searches
  the compiled cache (string fallback retained). `rule.extract` has no
  post-construction mutation sites (grep-verified across
  ability_extraction). (2) `walk_dict_tree` validates hooks and
  resolves them once in the wrapper; the recursive inner walk carries
  them positionally — the original `list_keys` asymmetry between the
  list-branch recursion (forwarded) and the child recursion (dropped)
  is preserved verbatim and commented. (3) Finite dynamic patterns
  cached: typed-group phrase regex in parser_defaults
  (`_typed_group_phrase_re`) and result-marker regexes in
  parser_cascade_result (`_result_marker_re`, 3 markers × 2 suffixes).
  Zero-diff proof: full extract regen before/after — `unique_abilities`
  canonical sha256 identical, whole-file diff vs pre-edit corpus shows
  NO non-stamp differences (only `generated_at` moved; `input_hash`
  unchanged), and every generated binary/source (abilities.bin[.z],
  abilities_gen.rs ×2, bytecode_data.c ×2, both decoder gens,
  cards.bin[.z], cards_gen.rs) byte-identical with mtimes preserved
  (manifest moved only via the abilities.json stamp hash). Timing:
  extract 4.07s baseline vs 4.44/4.33s after — within run-to-run noise
  on this machine (subprocess spawns dominate the tail); no speedup
  claimed, the win is removing per-call compile/cache-lookup and
  per-node hook validation from the dispatch/walk hot paths. Suite:
  6102 passed / 0 failed (full run w68, private target dir).
- **2026-12-16, Batch D129 (finalize_card_movement active-placement fix,
  behaviour change — closes the D116 finding)**: The utility placement
  arm always appends energy placements waited (`add_card_wait`), and
  `finalize_card_movement`'s active branch then bumped
  `active_energy_count` by the moved count — promoting previously
  WAITED cards into the active prefix instead of the placed ones
  whenever waited energy existed (positional convention zones.rs:661).
  Fix is finalize-local (the arm has no state_change parameter to
  thread): placed ids are located in the zone and promoted across the
  boundary via the zone's own `set_indices_active`; a placed id absent
  from the zone (refused placement) promotes nothing and no longer
  inflates the count. Corpus case PL!-bp5-005-P/R (Rin) covered by a
  new behavioural pin
  (`rin_active_placement_promotes_placed_card_not_waited`, distinct
  energy copies): proven discriminating by temporarily reverting the
  hunk (pre-fix: placed card 3071 absent from prefix
  [3076..3079, 7×7]; post-fix: prefix ends with the placed card,
  count 11 = 20 − 10 debut cost + 1). Note: with duplicate energy ids
  (same copy id staged repeatedly) positional identity is inherently
  ambiguous — `position()` takes the first occurrence; physical copy
  ids are distinct in real games. Suite: 6103 passed / 0 failed (full
  run w70, private target dir; w69 also green with the fix).
- **2026-12-16, Batch D130 (manifest per-compiler merge)**:
  `generation_manifest.json` was a single slot: top level described
  whichever of compile_cards/compile_abilities ran last, so a
  compile_cards-only run left build.rs's abilities.json digest check
  reading a cards.json hash as staleness (panic path), and provenance
  zlib stamps depended on run order. `write_generation_manifest`
  (build_lib.py) now also records/merges per-compiler sections under
  `compilers.abilities` / `compilers.cards` (each writer carries the
  other's section forward untouched; legacy single-slot manifests
  seed their writer's section from top-level fields on migration;
  first-ever builds seed their own). Top level intentionally remains
  last-writer-wins with unchanged key order — every existing reader
  keeps its exact semantics: build.rs substring digest (now finds the
  abilities hash in `compilers.abilities` regardless of run order),
  engine_c_wip verify_artifacts.py first-`"sha256"` match,
  test_artifacts_consistent.c `c_artifacts` block (still preserved).
  `refresh.py` provenance now prefers `compilers.cards.output.zlib`.
  Verified: alternating the two compilers preserves the other
  section byte-identically (cards output sha a4440455… stable across
  an abilities run); full suite green in the cards-last state
  (6103 passed, w71 — the pre-merge panic state); full default
  `refresh.py --no-images` run: provenance PASS ("3008 cards ->
  95603b, matches cards.json exactly"), corpus canonical sha
  identical before/after, all gates PASS except pre-existing
  card-art parity; suite green post-refresh (w72).
  `docs/ADDING_AN_EXPANSION.md` single-slot paragraphs updated.
- **2026-12-16, Batch D131 (idx909 trigger-path gap closed)**:
  PL!N-bp3-027-L La Bella Patria (ライブ成功時: surplus heart04 ≥1 +
  虹ヶ咲 member on stage → place 1 energy waited from energy deck) was
  the sole current-list trigger-path violation — referenced but read
  as never-dispatched. Root cause was evidence-shaped, not behavioural:
  `bella_positive_surplus_heart04_ability_fires` already drove the
  real dispatch (Emma Verde surplus heart04, energy deck −1 asserted)
  via a blind `pass()`×8 loop whose body contains none of the
  inventory's ライブ成功時 tokens. The test now drives explicitly —
  `advance_to_phase(Phase::LiveVictoryDetermination)` then `pass()`
  (the sibling real-live idiom; determination itself is too early,
  the ability resolves as the live closes) — assertions unchanged.
  (`--update-trigger-baseline` rewritten as a no-op: the baseline was
  already `{}` — idx909 was a current-list violation, never a
  grandfathered entry.) Docs regenerated (trigger-driven
  1142→1143/1143, gap list empty).
  Verification: suite 6103 passed (w73 after the test edit, w74
  final); `test_inventory.py --check` exit 0 with empty stderr
  (previously the lone idx909 FAIL since before D121).
- **2026-12-16, Batch D132 (E0786 root-cause probe + jobs cap)**:
  Measured on this machine (7.3 GB RAM, 12 logical cores, ~2.5 GB
  resident desktop apps + 1.5 GB memory compression): a single cold
  `cargo test --test run_all` at default jobs succeeded — 12 rustc
  processes peaked at only 683 MB total during the dep phase, while
  the one big crate (lib/test) peaked at 1,894 MB. TWO simultaneous
  cold builds in separate target dirs also both succeeded (6103
  passed each): concurrent rustc working-set peak 2,576 MB (24
  processes, 1,165 MB in dep phase). E0786 was therefore NOT
  reproduced under controlled conditions today. The sharper measured
  cliff is disk: free space fell to 0.94 GB with two probe target
  dirs alive (main dir alone is 7.18 GB incl. 2.03 GB incremental) —
  matching the D112 os-error-112 incident and the historical
  pattern (D14 shared-dir races, separately fixed by private target
  dirs; D23/D26 E0786 under concurrent cold builds at default jobs).
  Mitigation encoded (was per-session folklore, lost each time):
  `engine/.cargo/config.toml` now caps `build.jobs = 4` with the
  derivation in-comment (1.9 GB big-crate peak + 3×~0.3 GB deps ≈
  2.8 GB worst-case per build); CI overrides via job-level
  `CARGO_BUILD_JOBS=8` (env beats config). Disk hygiene: keep >3 GB
  free on C:; clear `debug/incremental` when tight. Probe target
  dirs deleted after measurement (free space restored to 7.25 GB).
- **2026-12-16, Batch D133 (observation peek + speed baselines)**:
  `card_ability_features` iterated `resolved_abilities()` — an Arc
  clone (atomic RMW on the shared decode slot) per ability per card
  per observation — for a purely read-only computation. Now
  peek-borrowed via the existing `resolve_ability!` macro (fallback
  owned Arc only on undecoded slots), and the six per-kind
  invalidation probes (linear scans) hoisted to once per card
  instead of up to 7 per ability. Assessed and rejected: VecDeque
  for `action_history` (~500 B memmove/action at cap 64 — churn not
  worth ~0.1%); gating bot_arena's per-action history (it is the
  exact-replay recipe the conservation gate depends on); dual
  `total_blades` calls (3-slot scans, trivial). Current speed
  baselines (single 20 s runs, jobs=1, aqours_cup seed 1, release,
  NOT interleaved A/B — treat as snapshots, documented drift is
  ±12%): random 1062.7 gps / 178,548 aps; v8 22.7 gps / 2,587 aps
  (Oct documented: 1365.6 / 23.1 gps — game length has since grown
  118→168 actions/game for random, so aps is the comparable figure;
  v8 within noise). Suite: 6103 passed / 0 failed (full run w75,
  private target dir, jobs cap from D132 active).
- **2026-12-16, Batch D134 (undo-journal equivalence harness, EnergyZone)**:
  First slice of the multi-week undo-journal item, scoped to prove the
  mechanics before any search path depends on them:
  `EnergyZoneUndo` (bot/solver/journal.rs) — a checkpoint stack for one
  bounded zone (MAX_ENERGY_CARDS=12; snapshot is an inline-SmallVec
  clone, zero heap). Mark semantics fit sibling-branch search:
  `rollback_to(mark)` restores and truncates above the mark but KEEPS
  it valid for repeated sibling rollbacks; `undo()` pops one;
  out-of-range marks fail without changing the zone. Harness
  (`unit_tests/journal_equivalence_tests.rs`, 3 tests): a 4000-step
  deterministic random walk over every EnergyZone mutator (push
  waited/active, pay, positional set-indices both ways, remove_at,
  activate_all, count nudges) interleaved with checkpoint/rollback/
  undo/bogus-mark ops, asserting exact zone equality (cards + active
  count) against mirror snapshots after every rollback; sibling-branch
  repeated rollback to one retained mark; and a GameState-level
  apply/rollback proving only the target zone changes. NOT wired into
  search yet — remaining for production: other zones' vec ops, stage/
  under stacks, orientation+mods map entries (old-or-absent), queue/
  choice state, movement-log truncation, activating/master state, RNG
  stream, each with the same equivalence proof; ceiling ~1.3–1.8×.
  Suite: 6106 passed / 0 failed (full run w76, private target dir).
- **2026-12-16, Batch D135 (undo journal extended to Hand)**:
  `EnergyZoneUndo` generalised into the shared snapshot core
  `ZoneUndo<T: Clone>` (bot/solver/journal.rs; `EnergyZoneUndo`
  remains as a type alias, D134 API/tests unchanged), with
  `HandUndo = ZoneUndo<Hand>` added. Hand differs from EnergyZone in
  snapshot cost only: inline ≤7 cards, heap beyond — still trivial
  next to a whole-GameState clone. Harness extended
  (journal_equivalence_tests.rs): 4000-step random walk over Hand
  mutators mixing the API (`add_card`/`remove_card`) with the direct
  field writes real engine code performs (push/remove/insert/retain/
  swap/reverse/clear), asserting exact restoration after every
  rollback/undo and bogus-mark refusal; plus a GameState-level
  test that rollback restores only the hand (opponent hand, own
  energy zone and turn counter untouched). Still not wired into
  search paths; remaining areas as listed in D134. Suite: 6108
  passed / 0 failed (full run w77, private target dir).
- **2026-12-16, Batch D136 (undo journal extended to Waitroom + RNG
  contract)**: `WaitroomUndo = ZoneUndo<Waitroom>` added (inline ≤30
  cards). Harness: 4000-step random walk over the real Waitroom
  surface — `add_card` (incl. duplicate copies), `take_all`,
  `remove_card` retain-all, `shuffle`, direct field writes
  (push/remove/retain/swap/reverse/clear) — exact restoration
  asserted after every rollback/undo; GameState-level isolation test
  (opponent waitroom + own hand untouched). RNG-STREAM CONTRACT
  pinned by a dedicated test: rollback restores shuffle ORDER but
  does NOT rewind the thread-local RNG stream (`Waitroom::shuffle`
  consumes it; post-rollback draws differ from baseline), while
  caller-side `rng::checkpoint`/`restore` (the existing RngGuard
  pattern) rewinds it exactly — documented in journal.rs module doc
  so future search wiring combines the two deliberately. Suite:
  6111 passed / 0 failed (full run w78, private target dir).
- **2026-12-16, Batch D137 (undo journal extended to both decks)**:
  `MainDeckUndo` (inline ≤64) and `EnergyDeckUndo` (inline ≤20)
  added as `ZoneUndo` aliases (bot/solver/journal.rs). Harness:
  4000-step random walks per deck over the real surfaces — MainDeck:
  draw/draw_bottom/draw_multiple/add_to_bottom/shuffle + direct
  top/mid inserts, removals, retain, swaps (the determinization
  mutation shapes); EnergyDeck: draw/add_card (incl. duplicates) +
  direct writes — exact restoration asserted after every rollback.
  GameState-level test: draw+shuffle+return inside a branch rolls
  back to the exact deck order with opponent deck and own hand
  untouched. Journal now covers EnergyZone/Hand/Waitroom/MainDeck/
  EnergyDeck; still unwired into search, remaining areas as listed
  in D134/D136. Suite: 6114 passed / 0 failed (full run w79,
  private target dir).
- **2026-12-16, Batch D138 (undo journal extended to the live pair)**:
  `LiveCardZoneUndo` (cards ≤3 inline + `face_up` bool — snapshot
  clone covers the flag, and the harness asserts it by name) and
  `SuccessLiveCardZoneUndo` (≤3 inline) added as `ZoneUndo` aliases.
  Harness: 4000-step random walks per zone over the real surfaces —
  LiveCardZone: add_card/clear() API + direct writes incl. face_up
  flips; SuccessLiveCardZone: add_card + direct writes (duplicates
  exercised in both) — exact restoration (cards, and face_up for the
  live zone) after every rollback. GameState-level test: branch
  clear+add+face_up=true rolls back to the exact zone with opponent
  live zone and own success zone untouched. Journal now covers
  EnergyZone/Hand/Waitroom/MainDeck/EnergyDeck/LiveCardZone/
  SuccessLiveCardZone; remaining per D134/D136 (under-card stacks,
  stage, mods maps, queue/choice, movement logs, activating/master,
  RNG wiring into search). Suite: 6117 passed / 0 failed (full run
  w80, private target dir).
- **2026-12-16, Batch D139 (undo journal extended to ExclusionZone + Stage)**:
  `ExclusionZoneUndo` (≤10 inline) and `StageUndo` added as `ZoneUndo`
  aliases. Stage snapshots cover all three fields together — slots,
  under-card stacks, and pending-duplicate members (the D129-class
  positional state plus the duplicate-member pending queues a
  baton-touch replacement creates). Harness: 4000-step random walks
  per type — ExclusionZone over `add_card` (face_up arg currently
  ignored by the impl, exercised anyway) + direct writes; Stage over
  `set_area` (incl. EMPTY_SLOT clears), `stage_member_for_check_timing`
  (pending-duplicate push), `place_under_card`,
  `take_pending_duplicate_members`, and direct slot/under writes —
  exact restoration of all fields asserted after every rollback.
  GameState-level test: baton replacement + under growth + slot clear
  in a branch rolls back exactly, opponent stage and own hand
  untouched. Journal now covers every per-player zone type except
  ResolutionZone (shared, owner-tagged — next); still unwired into
  search. Suite: 6120 passed / 0 failed (full run w81, private
  target dir).
- **2026-12-16, Batch D140 (undo journal extended to ResolutionZone;
  zone coverage complete)**: `ResolutionZoneUndo` added (cards +
  owners parallel `SmallVec<[..; 10]>` snapshot — owner-tag pairing
  asserted by name in the harness, including after deliberate desync
  mutations: card-without-owner and owner-without-card pushes, which
  snapshot restore undoes exactly like paired writes). Harness:
  4000-step random walk over `add_card`/`add_card_for_owner`/paired
  `swap_slots`/`clear` + direct writes to either vec (paired and
  desync shapes); GameState-level test (swap+add+clear branch rolls
  back to the exact tagged state, both hands untouched). The journal
  now covers every zone type in zones.rs (EnergyZone, Hand,
  Waitroom, MainDeck, EnergyDeck, LiveCardZone,
  SuccessLiveCardZone, ExclusionZone, Stage, ResolutionZone) —
  remaining production-journal areas are non-zone state only (mods
  maps, queue/choice, movement logs, activating/master, RNG wiring).
  Still unwired into search paths. Suite: 6122 passed / 0 failed
  (full run w82, private target dir).
- **2026-12-16, Batch D141 (undo journal extended to GameModifiers)**:
  First non-zone state area: `GameModifiersUndo =
  ZoneUndo<GameModifiers>` — whole-struct snapshot per checkpoint
  (populated maps allocate on clone, empty ones do not; still
  trivial next to a whole-GameState clone). Harness asserts the map
  state the reviewer named — blade/score/heart/need-heart/cost/
  orientation modifier maps plus both constant-total-score-bonus
  scalars — over a 4000-step random walk through the public helper
  surface (`add_/remove_/set_/clear_*` for blade, score, heart,
  need-heart, cost; orientation; constant score bonuses; direct map
  inserts/removes; `clear_all_for_card`), exact equality after every
  rollback/undo. GameState-level test: branch-applied blade/score/
  orientation/heart-colour mutations roll back exactly (hand and
  turn counter untouched; heart_color_multiplier asserted too).
  Remaining journal areas: ability queue + pending-choice state,
  movement logs, activating/master state, RNG wiring into search.
  Suite: 6124 passed / 0 failed (full run w83, private target dir).
- **2026-12-16, Batch D142 (undo journal extended to movement logs)**:
  `MovementLogUndo` (bot/solver/journal.rs) — the first
  truncation-shaped journal, not a `ZoneUndo`: checkpoint records
  the three append-only log lengths (`turn_movements`,
  `batch_movements`, `position_change_events`) + counter, and
  snapshots only the small wholesale-replaced views (typed batch,
  from-zone marker, publicly-seen hand cards, recently appeared);
  rollback truncates + rewinds counter + restores snapshots with
  the same mark semantics (sibling marks retained, bogus marks
  refused unchanged). Precondition made explicit after the harness
  caught a real flaw: length-only guards let a mid-branch clear +
  regrowth past the marked length truncate onto wrong contents
  (first failure at walk step 35; a last-timestamp-only fingerprint
  still collided at step 2075 via counter-stamped direct pushes).
  Marks now carry first AND last event fingerprints per log
  ((card, timestamp) pairs; position events by identity tuple) and
  refuse cleanly on mismatch — production branches do not clear
  logs mid-branch, and the guard converts that contract violation
  from silent corruption into a refusal. Deliberately excluded:
  `push_movement_event`'s gained-ability/turn-limit side effects
  (mods/queue areas). Harness: 4000-step random walk over
  push_movement_event[_typed]/set_recently_moved_batch/direct log
  writes/clear_effect_tracking (the clear op is what exercises the
  guard), mirror-reachability computed test-side from snapshot
  fingerprints; dedicated clear-refusal test; GameState isolation
  test. Suite: 6127 passed / 0 failed (full run w88, private
  target dir; w84–w87 were the Debug/str_as_str compile fixes and
  the two fingerprint iterations).
- **2026-12-16, Batch D143 (undo journal extended to AbilityQueue)**:
  `AbilityQueueUndo = ZoneUndo<AbilityQueue>` — whole-queue snapshot
  per checkpoint (entries incl. per-entry resolver/effect state,
  `QueueState` with any waiting choice, current index,
  `snapshot_requested`, constant-context stack). Scope note: the
  GameState-level `pending_loop_protocol` choice is a separate field
  and is NOT covered (named next-area candidate). Harness asserts
  whole-queue equality via Debug rendering (no PartialEq on the
  queue; Debug prints every field) over a 4000-step random walk
  through the real API — enqueue, start_next, pause_for_choice,
  take/restore waiting choice, entry flag flips, mark_cost_paid/
  waived, direct state assignment (Idle/auto-choice/paying-cost),
  snapshot_requested flips, push/pop_constant_context, clear —
  exact restoration after every rollback. GameState-level test:
  enqueue+start+pause parks a pending choice (`get_pending_choice`
  Some), rollback restores the queue and clears the prompt (None),
  hand untouched. Suite: 6129 passed / 0 failed (full run w89,
  private target dir).
- **2026-12-16, Batch D144 (undo journal extended to pending_loop_protocol)**:
  `LoopProtocolUndo = ZoneUndo<Option<PermanentLoopProtocol>>` — the
  generic snapshot core applied directly to the GameState field, no
  new journal machinery. Scope is the field value only: writers'
  side effects (`record_action_boundary` history pushes,
  `resolve_loop_protocol`'s game-result write) are GameState
  lifecycle state outside this journal, like the RNG stream
  (documented in journal.rs). Harness: 4000-step random walk over
  direct assignment plus the real writers (`record_action_boundary`
  repetition arming, `resolve_loop_protocol`,
  `reset_loop_detection`), Debug-equality vs mirror snapshots after
  every rollback. GameState-level test drives the genuine Rule 12-1
  path (same action ×3 arms the prompt; `get_pending_choice` Some)
  and rolls back to None with the hand untouched. Remaining journal
  areas: activating/master state, RNG wiring into search. Suite:
  6131 passed / 0 failed (full run w90, private target dir).
- **2026-12-16, Batch D145 (undo journal extended to activating/loop
  state)**: `ActivatingStateUndo` (bot/solver/journal.rs) —
  snapshot journal over the GameState activating/loop fields
  (`activating_card`, `activating_ability_index`,
  `just_completed_ability_key`, `just_completed_moved`,
  `this_batch_triggered_ability_ids`, `loop_detected`,
  `loop_last_action`, `game_state_history`). Master resolution has
  no stored field beyond the queue entry (D143) and the activating
  card (here), so this closes the master question; the history vec
  is snapshot-cloned rather than truncated because writers clear it
  on action changes (exact under every writer, clears included).
  Harness: 4000-step random walk over direct field writes plus the
  real writers (`record_action_boundary`, `resolve_loop_protocol`,
  `reset_loop_detection`), field-wise equality after every rollback;
  GameState-level test (Rule 12-1 arming rolls back
  loop_detected/history/activating exactly; protocol field itself
  stays — D144's journal owns it, scope pinned by assertion).
  Unblock note: verification first hit compile errors in the
  concurrent DS session's in-flight platform_ui.rs/choice_renderer.rs
  (E0106 lifetime on `text_units_with`; E0502 closure borrow across
  mutable UI calls in `render_choice_page`). Fixed minimally at the
  user's request: named lifetime on the text parameter only (return
  borrows solely from `text`), and render_choice_page restructured
  into borrow phase (pre-render est-dependent strings) then mutable
  phase — output order unchanged. Suite: 6133 passed / 0 failed
  (full run w94, private target dir).
- **2026-12-16, Batch D146 (undo journal extended to the RNG stream;
  journal areas complete)**: `RngUndo` (bot/solver/journal.rs,
  `cfg(not(no_std))` — `checkpoint`/`restore` exist only on the std
  RNG path; console ports do not run solver search) — checkpoint
  stack over `crate::rng` thread-local stream states with the same
  mark semantics as `ZoneUndo`. Threading contract documented:
  marks are raw `u32` states; restoring on another thread sets that
  thread's stream, so journals are per-thread objects like the
  search lanes themselves. Harness: 4000-step random walk mixing
  draws/shuffles/reseeds with checkpoint/rollback/undo/bogus-mark
  ops, mirror states captured independently via `rng::checkpoint()`
  and asserted after every rollback; plus a joint zone+RNG replay
  test (Waitroom shuffle branch rolls back order AND stream, replay
  reproduces the baseline draws exactly — the D136 contract
  completed). Every state area named in D134–D145 now has a proven
  checkpoint/rollback journal; remaining work is wiring them into
  search paths (clone-per-node replacement) behind bot_arena A/B.
  Suite: 6135 passed / 0 failed (full run w95, private target dir).

## POST-D146 AUDIT (2026-12-16): prioritised speed / correctness / rewrites

Fresh three-lane audit (engine correctness risks, bot/solver speed,
poorly-written systems) after D146 closed the journal areas.
Priorities: C = correctness (silent wrong results first), S = speed,
W = large rewrites. Verified-closed items from D121–D146 are not
re-listed. Baselines: random 178,548 aps / v8 22.7 gps (D133,
single 20s snapshots, jobs=1); v15 clone share ~18% of search
(HOT_PATH_AUDIT).

### Correctness
- **C1 (P0) Deck-top placement inserts at the vacated stage-slot
  index.** `move/placement.rs:234-237` falls back to
  `vacated_area` when the effect carries no numeric deck position,
  and the utility Deck arm inserts there — a stage→deck-top move (or
  a sequential leg after a stage vacation) lands the card at deck
  index 1–2 instead of 0. Fix: `deck_position.unwrap_or(0)` for
  Deck/DeckTop; pin with a real-card activation test.
- **C2 (P0) Out-of-range choice answers silently substitute
  defaults** (`turn/actions/mod.rs`): SelectAutoAbility → queue
  entry 0 (`:1417-1421`), SelectPosition → "center" (`:1380-1384`),
  SelectHeartColor/Type → options[0]/"heart00" (`:1227-1232`). The
  SelectLiveSuccess sibling already Errs (`:1399-1412`) — mirror it.
- **C3 (P1) Per-unit success-zone cost seat default pair**
  (`ability/resolver.rs:1795-1806`): entry-less → P1, unresolvable
  entry id → P2; a hand-rolled fallback that survived A1 because it
  never called the fail-closed resolvers. Fail closed instead.
- **C4 (P1) Mulligan/live-set index substitution**
  (`turn/phases.rs:1272-1277,1338-1344`): not-found card id →
  hand index 0 toggled instead of refused (contrast
  `handle_set_live_card` which correctly errors).
- **C5 (P1) Panic hardening batch**: stage_discard
  `ctx.count - mapped.len()` underflow on over-answers
  (`choice/stage_discard.rs:802`); `u8::try_from(idx).unwrap()` on
  client indices (`turn/phases.rs:1290,1351,1485`); bot choosers
  indexing actions[0] on empty admissible sets
  (`neural_search.rs:293`, `choice_eval.rs:641` et al.).
- **C6 (P1) Production RNG is predictable**: web server never seeds
  (thread-local xorshift starts at 1 per worker — identical first
  shuffles), link host sends constant seed 0x5EED with decklists
  exchanged (`game/web_server.rs`, `game/match_runner.rs:445,477`,
  `rng.rs:77-116`). Hidden-information leak; seed from entropy at
  room/match creation.
- **C7 (P2) Dummy-entry completion player ""/default-"p1"**
  (`turn/actions/mod.rs:1434-1435` feeds `:1687,1730,1740,1800`):
  post-completion each-time watchers can silently never fire.
- **C8 (P2) `ResolutionZone::add_card` hard-defaults owner P1**
  (`zones.rs:1097`): only bot determinization calls it (D140
  journal covers the zone; the writer should tag the real owner).
- **C9 (P2) Looked-at index mapping defaults unknown ids to 0**
  (`ability/effects/look.rs:648`): prompt can offer a duplicated
  card and make the real looked card unofferable.

### Speed (bot/solver)
- **S1 (P1) Discarded DAG re-evaluation** (`main_dag.rs:1246-1272`
  re-evals leaves `run_dag_world` already scored; v17/v18 keep only
  totals — `ranked_main_candidates_with_end_state` proves totals
  are already recorded). Record scalars unconditionally; clone
  states only when tracking requested. Low risk, identity gate.
- **S2 (P1) choice_eval HashSet dedups** (4 sites,
  `choice_eval.rs:609,754,952,1137`): same SmallVec-linear-scan fix
  as D121's main_dag dedup, missed there. Trivial.
- **S3 (P2) Journal Milestone 0+1** (completeness then wiring):
  add PlayerMisc/GameStateMisc snapshot journals + GameState-level
  equivalence harness (random legal execute sequences → rollback →
  clone-baseline equality), then switch ONE sibling loop
  (`choose_main_action_fast`, main_dag.rs:2654-2693) to journaled
  in-place apply/rollback behind an `ab_flag` toggle; gates:
  bit-identical `sim_bench --policy v17 --games 200` outcomes +
  interleaved `--ab` speed delta beyond ±12% noise. Ceiling
  ~1.1–1.25× on that loop; full 1.3–1.8× needs proj::sim too.
- **S4 (P2) Per-decision leaf-input caches** (belief/JunkCtx/
  DeckYellCache rebuilt per leaf, `live_game.rs:1639-1819`):
  identical inputs across sibling leaves; cache keys must cover
  every input (the rejected recalc-signature lesson). ~3–8% est.
- **S5 (P2) DeterminizationSampler string rebuilds**
  (`determinization.rs:48-188`): full-DB scans + String allocs +
  sort per world vs pimc's in-place i16 determinizer. Changes RNG
  consumption → strength A/B gate, not identity.
- **S6 (P3) v18 race-by-default**: elimination machinery exists
  (`V18_RACE`, pimc.rs:1045) but is env-OFF; 30–50% est. on clear
  decisions. Needs paired arena strength data before flipping.
- **S7 (P3) Neural-search clone/encode pooling**
  (`neural_search.rs:838` raw clone per edge; encode admissible
  only). Arena/collector-seat only, unprofiled.

### Rewrites (large, sequenced)
- **W1 (P1) Movement-evidence object**: replace the 5-leg sourcing
  chain (`movement.rs:101-644`, four re-derivations of the same
  precedence) with one typed evidence captured at
  `build_ability_queue_entry`. Highest correctness benefit;
  medium-high risk, leg-by-leg migration path exists (D104–D110).
- **W2 (P2) Parser bind() kernel elimination**: 22 bind() modules /
  141 mentions / 26 globals; composition-root rewrite behind the
  corpus-sha gate. Do before the next handler family lands.
- **W3 (P2) run_all split, pilot first**: extract
  `llcg_bridge_tests.rs` (7,046 lines, zero helpers deps) as its
  own test root; measure cold compile; then journal tests, then
  #[path]-helpers category roots. CI `--test run_all` → `--tests`.
- **W4 (P2) Bot zoo**: single name↔kind table (3 copies today),
  env surface parsed once into typed BotConfig (305 env names),
  feature-gate pre-v7/measured-negative arms behind `bot-archive`.
- **W5 (P3) Look/select plan struct**: one `LookAndSelectPlan`
  built once, shared matching-index computation (look.rs/
  handlers.rs duplication incl. the 4-source re-derivation).
- **W6 (P3) Typed Operation enum at decode** (both decoder paths;
  bytecode↔JSON oracle is the safety net). Operation-only scope.
- **W7 (P3) Constant cost-pass consolidation**: shared sequential-
  leaf iterator for both recalc passes; Q326 text-sniff
  (`modifiers.rs:2353`) becomes a typed arm. Hot path — arena A/B.
- Rejected with reasons (auditor-verified): llcg rewrite (A7),
  describe_effect table-izing (D55 landed), standalone file splits
  of modifiers/phases/resource (E3/E6 landed), JSON-path deletion
  (it IS the fidelity oracle), full typed-field IR, web_server
  modularization (feature-gated off in test builds).
- **2026-12-16, Batch D147 (audit C1+C2 fixes)**: C1 — deck-top
  placement no longer falls back to the vacated stage-slot index
  (`placement.rs` Deck/DeckTop branch now `deck_position.unwrap_or(0)`;
  a stage-slot index has no meaning as a deck insert index, and
  numeric positions from effect text still honoured). Honest pin
  note: two behavioural stagings (preset stale field; baton-touch
  debut) both proved NON-discriminating — the deployment/debut
  frames clear the field before the placement reads it — and a
  corpus probe found no same-frame arming shape (no
  stage→deck_top ability, no sequential same_area→deck_top), so no
  pin test was kept; the fix stands on inspection + suite.
  C2 — out-of-range choice answers now Err instead of silently
  substituting: SelectHeartColor/Type (`pick_heart_option` →
  Result, literal "heart00" fallback gone; missing answer still
  defaults index 0 like the sibling), SelectAutoAbility (no more
  queue-entry-0 substitution), SelectPosition (indices channel =
  ordinal into the OFFERED position list, normalized like the
  generated-action mapping; card_id channel = global slot;
  out-of-range on either channel Errs). One existing test
  (q199 deploy) relied on the old indices-ignoring centre default
  (it answered a position prompt via select_indices intending a
  SelectCard that the engine auto-selects); updated to answer the
  position prompt it actually faces. Suite: 6139 passed / 0 failed
  (full run w100, private target dir; intermediate w96/w97
  failures were the position-arm iterations this entry describes).
- **2026-12-16, Batch D148 (audit C3: per-unit cost seat fail-closed)**:
  `apply_per_unit_cost_reduction` (resolver.rs success/live-zone
  branch) resolved its seat via entry-id-else-P1 +
  try_player_by_id-else-P2 — counting the wrong player's success
  pile silently mispriced the discard. Now fail-closed exactly like
  the modifiers per-unit refusal (D141 pattern): no current queue
  entry or an unresolvable entry player (incl. dummy placeholder
  ids) logs an error and skips the reduction entirely (full printed
  cost stands). Single site confirmed (generation-side evaluator
  uses `active_player()` by construction; the `unwrap_or(&player2)`
  pattern has no other instance in engine/src). Positive path
  (valid entry → reduction applied) remains covered by the existing
  PB1-007 tests; no new pin (the entry-less path is not reachable
  through public game flow). Suite: 6139 passed / 0 failed (full
  run w101, private target dir).
- **2026-12-16, Batch D149 (audit C4: mulligan/live-set selections
  refuse not-found answers)**: `resolve_hand_answer_index`
  (turn/phases.rs) now returns `Result<usize,String>` over an
  explicit owner `&Player`: explicit indices are bounds-checked
  against that hand, card-id answers must be present in it, and a
  missing answer (both channels empty/absent) errors — mirroring
  `handle_set_live_card`'s "Selected card not found in hand". The
  mulligan handler's inline duplicate of the same logic (with its
  own unwrap_or(0) against the mulligan owner) now goes through the
  shared helper; `handle_live_card_selection` likewise. Adjacent
  F7 unwraps in the same two handlers (`u8::try_from(idx).unwrap()`
  in deselect/push paths) became propagated errors. Generated
  toggle actions always carry consistent id+index pairs, so no
  legit flow changes (suite-unproven paths would have failed here).
  Suite: 6139 passed / 0 failed (full run w102, private target dir).
- **2026-12-16, Batch D150 (audit C5: underflow + empty-admissible
  guards)**: stage_discard over-answer underflows fixed at both
  unguarded sites (:729 sub-choice branch — its `remaining > 0`
  check ran AFTER the subtraction — and :802 fallthrough) via
  `saturating_sub` (remaining floors at 0 → finalize path, matching
  the guarded :587 sibling, verified branch-guarded and left
  alone). Residual noted: an over-answer still moves the extra
  cards downstream (`execute_selected_cards_from_zone`) — count
  validation at choice dispatch is the proper home, future item.
  Bot choosers: `choose_greedy_neural_action` (neural_search.rs)
  empty-admissible fallback made explicit (documented last-resort
  actions[0] + debug_assert on the caller non-empty contract) and
  the unreachable `unwrap_or(adm[0])` after the len>1 guard became
  an expect with message. Checked and cleared: the audit's
  choice_eval sites do not exist in current code (no
  `admissible_indices`/`actions[` indexing there), the RPS
  unwrap_or sites are behind acts-empty continues, and
  `search_decision`'s chosen_idx default is bounds-guarded at its
  single write. Suite: 6139 passed / 0 failed (full run w103,
  private target dir).
- **2026-12-16, Batch D151 (audit C6: production RNG seeding)**:
  Desktop first-use seeding is entropy, not constant 1:
  `rng.rs` `seed_value()` now draws `entropy_seed()` (OS RNG via
  `rand::thread_rng` when the `rand` feature is on, else
  system-time⊕pid; never 0), so every worker thread's initial
  shuffle stream is unpredictable — web workers previously repeated
  identical first-room permutations. `entropy_seed()` is public on
  both RNG paths (no_std stub draws from the stream itself,
  documented limitation). Link mode: the host picks its setup seed
  from entropy (`match_runner.rs` link_exchange_setup returns it
  alongside the peer's; host adopts its own sent seed, guest adopts
  the host's via the existing packet — lockstep determinism across
  the link unchanged, constant 0x5EED gone). Web server reseeds
  from entropy at both match-creation sites, so consecutive rooms
  on one worker cannot be predicted from the previous game's
  stream. Explicitly seeded flows (bots, benches, tests) unaffected.
  Verification: default suite 6139 passed (w104) AND
  `--features server` suite 6139 passed (w105, 520 s incl. actix
  deps compile) — the feature-gated web_server edits compile and
  pass under their real cfg.
- **2026-12-16, Batch D152 (simplification Tier-1 first batch: X1+X2)**:
  X1 — the four identical HashSet candidate-dedup loops in
  bot/solver/choice_eval.rs (each spelling the same 8-field key)
  replaced by one shared `dedup_candidate_indices` helper
  (inline SmallVec linear scan; candidate sets ≤12 by construction —
  same unification D121 landed in main_dag, missed here). HashSet
  import removed (those were its only uses in the file).
  X2/C7 — `entry_player_or_p1` deleted: completion paths in
  turn/actions now resolve the completing player fail-closed
  through `try_player_by_id` (empty dummy ids and unresolvable
  snapshots skip watcher processing with an error log, instead of
  defaulting to P1 / propagating "" into seat matching where
  watchers silently never fired). All five sites converted
  (complete_skipped_ability, reprocess_ability ×2 incl. the inline
  `unwrap_or_else(p1)` on the current entry, complete_and_scan,
  finish_paid each_time). Suite: 6139 passed / 0 failed (full run
  w106, private target dir).
- **2026-12-16, Batch D153 (simplification X3: generate_main_phase_actions
  split)**: the 840-line `generate_main_phase_actions`
  (game_setup.rs) decomposed into a ~55-line orchestrator over a
  file-local `GenCtx` (game_state, active_player, actions buffer,
  stage-groups cache) with three verbatim-moved helper methods:
  `generate_hand_play_actions` (hand loop: costs, cannot-play,
  baton protections, area candidates, double-baton, Q336 plays),
  `generate_stage_activation_actions` (stage scan incl. the
  offer_activation closure), `generate_discard_activation_actions`
  (waitroom scan). Only receiver qualification changed at the
  push/cache sites (`self.actions`, `self.stage_groups_cache`);
  `activation_prohibited` is computed once in the orchestrator and
  threaded to both activation helpers. Behaviour-preserving:
  6139 passed / 0 failed (full run w108, private target dir; w107
  was an as_slice coercion fix at the hand-helper call site).
- **2026-12-16, Batch D154 (simplification X4: execute_choice_action
  arm extraction)**: `build_choice_result`'s match decomposed into
  per-variant helpers (`build_choice_result_select_card`,
  `_select_target` (the 118-line option-text/decline-routing arm),
  `_select_position`, `_select_live_success`,
  `_select_auto_ability`) — verbatim bodies, signatures carry the
  arm-bound fields; the dispatch is now a table. Heart arms stay
  inline (already one-liners over the shared `pick_heart_option`).
  Completion tails: the one genuinely shared core
  (`complete_current` + `clear_effect_tracking`, identical in
  `complete_skipped_ability` and `complete_and_scan`) extracted as
  `finish_entry_and_clear_tracking`; `finish_paid_ability` keeps
  its pending-guarded sequence (documented why it cannot share).
  Suite: 6139 passed / 0 failed (full run w109, private target dir).

## SIMPLIFICATION PROGRAMME (2026-12-16, user directive)

Directive: break up god functions, simplify across the board,
unify reusable helpers, less if-if-if routing, legibility and
interpretability up, remove superfluous bloat. Rules for every
batch: behaviour-preserving unless labelled a behaviour fix;
full `cargo test --test run_all` gate; parser batches additionally
corpus-sha + stamps-only-diff gated (D128 pattern). Evidence:
POST-D146 audit census + re-verified site counts below.

### Tier 1 — safe unifications + god-function splits (do first)
- **X1 choice_eval dedup unification** (audit S2, sites re-verified
  2026-12-16): four `HashSet::with_capacity(actions.len())` dedup
  sites in `bot/solver/choice_eval.rs:618,763,961,1146` → the same
  inline-SmallVec linear scan D121 landed in main_dag. One shared
  `dedup_action_indices` helper replaces all four copies.
- **X2 C7 entry-player fail-closed** (audit C7, prep done):
  `entry_player_or_p1` (turn/actions/mod.rs:1486) + inline
  `unwrap_or_else(p1)` (:1777) → one `entry_player(gs, snapshot) ->
  Option<&str>` resolving through `try_player_by_id`; four
  completion call sites skip watcher processing on None (logged),
  mirroring D148/D149 refusals.
- **X3 `generate_main_phase_actions` split** (840 lines,
  game_setup.rs:2003-2841): extract the stage-activation scan, the
  discard-activation scan, and the hand-play loop into named fns
  over a small `GenCtx` (actions vec + stage-groups cache +
  active player/seat). Verbatim moves; the adjacent 563-line
  `generate_pending_choice_actions` gets the same treatment.
- **X4 `execute_choice_action` arm extraction** (turn/actions):
  one helper fn per Choice variant (the match is the routing
  centre; helpers like `lookup_option_target` already set the
  pattern). Completion tails (`complete_skipped_ability`,
  `complete_and_scan`, `finish_paid_ability`, `reprocess_ability`)
  unified behind one `complete_entry` shape where they overlap.
- **X5 dedup-helper census**: `deduped_desc` (phases.rs),
  `dedupe_by_normalized_name` (util), main_dag/choice_eval action
  dedup — one canonical implementation per shape (index-list,
  name-keyed, action-keyed), call sites rewired.

### Tier 2 — routing flattening (medium risk)
- **X6 = audit W1 movement-evidence object**: single typed
  evidence captured at `build_ability_queue_entry`; delete the
  5-leg fallback chain and its four re-derivations. Biggest
  if-chain removal in the engine.
- **X7 `resolve_moved_cards_source` decomposition** (545 lines):
  per-leg fns (ctx/snapshot/global/turn-log) behind the evidence
  read; `source_leg` string tagging becomes typed enum.
- **X8 `execute_move_cards` phase split** (move/mod.rs): take →
  prompt/deck-order → place → finalize are already partially
  factored (`place_taken_cards`, `finalize_card_movement`); extract
  the take phase (source picking incl. or-card-types) into its own
  fn returning a taken-cards struct.

### Tier 3 — dead/bloat removal
- **X9 orphan diag bins**: `turn_tree.rs` (87 KB, 2,280 lines, audit
  found 0 CI/docs references) + `test_hang`/`diag_stall`/
  `hunt_loop`/`trace_game`/`move_stats` (~2 refs each): reference
  check, then delete or feature-gate behind `bot-archive`.
  `bot_arena.rs` (160 KB) and `ppo_collect.rs` (87 KB) are live
  tools — explicitly NOT in this item.
- **X10 = audit W4 bot zoo**: single name↔kind const table (three
  copies today, registry.rs:171-269); env surface (305 names /
  334 reads) parsed once into a typed BotConfig at startup;
  pre-v7 generations + measured-negative arms feature-gated
  behind `bot-archive` (reversible; no deletion in step 1).
- Reviewed-and-kept (do not re-litigate): `fast_alloc` pool
  (A/B-only, documented), llcg (A7 user directive).

### Tier 4 — large rewrites (sequenced last, each its own gate)
- **X11 = audit W3 run_all split, pilot first**: extract
  `llcg_bridge_tests.rs` (7,046 lines, zero helpers deps) as its
  own test root; measure cold compile; then journal tests, then
  #[path]-helpers category roots; CI `--test run_all` → `--tests`.
- **X12 = audit W2 parser bind() elimination** (composition-root
  rewrite behind corpus-sha gate, one band at a time).
- **X13 = audit W5 look/select plan struct** (after X6 reuses its
  evidence pattern).
- **X14 = audit W6 typed Operation enum at decode** (both decoder
  paths; bytecode↔JSON oracle gates).
- **X15 = audit W7 cost-pass consolidation** (shared sequential-
  leaf iterator; Q326 text-sniff → typed arm; arena A/B).

Sequencing: X1+X2 (small, immediate) → X3/X4/X5 (god-function and
helper tiers) → X9/X10 (bloat, with reference checks) → X6/X7/X8
(routing) → X11 pilot → X12–X15. Journal wiring into search
items S1/S3 from the audit ride along with X3 (generator) and
their own A/B gates; they are not simplification batches.
- **2026-12-16, Batch D155 (simplification X5: dedup census +
  action-dedup unification)**: Census verdicts — `deduped_desc`
  (turn/phases.rs) and `dedupe_by_normalized_name`
  (ability/util/query.rs) are already single canonical definitions
  (their doc comments record the copies they replaced); kept as-is.
  The real duplication was the identical 8-field decision-key dedup
  spelled twice: `main_dag::dedup_choice_indices` (HashSet) and
  choice_eval's `dedup_candidate_indices` (D152 SmallVec). Unified
  behind `main_dag::dedup_action_indices_capped` (canonical key type
  + inline SmallVec scan, cap semantics identical);
  `dedup_choice_indices` is now a wrapper and choice_eval's local
  helper+key type are deleted (its four loop sites route to
  main_dag). Deliberately NOT unified: `deduplicate_main_actions`'
  coarser 4-field key and its opt-in 6-field FULL arm — different
  dedup semantics by design (baton-collapse), documented at the
  helper. Suite: 6139 passed / 0 failed (full run w110, private
  target dir).
- **2026-12-16, Batch D156 (audit C8: resolution-zone owner tags
  survive determinization)**: `PublicObservation` now carries a
  parallel `resolution_zone_owners: Vec<u8>` (serde-defaulted for
  snapshot compat; hashed alongside the cards), filled from the
  zone's own owners vec whenever the zone is visible.
  `DeterminizationSampler::sample` tags sampled resolution cards
  with their real owners via `add_card_for_owner` (missing tag →
  explicit seat-0 last resort, documented) instead of the old
  hard-coded P1 default that could drain P2's resolution cards
  into P1's waitroom in sims. `ResolutionZone::add_card` doc now
  points at `add_card_for_owner`. Pin test
  (`bot_determinization_tests`): owners [1,0,1] survive
  observation → sampling exactly. Suite: 6140 passed / 0 failed
  (full run w114, private target dir; w111–w113 were the pin's
  private-module re-export fixups).
- **2026-12-16, Batch D157 (audit C9: looked-at index mapping skips
  unknown ids)**: the discard/distinct branch of
  `select_filtered_indices` (`ability/effects/look.rs:648`) used
  `unwrap_or(0)`, so a looked-at id absent from the pool offered
  `card_ids[0]` under its identity and left the real card
  unofferable. Changed to `filter_map`, matching the Stage branch
  above and the ability-filtered remap below — unknown ids are now
  skipped, never defaulted. No pin kept: no cheap discriminating
  staging was found (the desync needs a looked-at id outside the
  source pool, which public flow does not currently produce; the
  fix aligns the branch with its two siblings by construction).
  Suite: 6140 passed / 0 failed (full run w115, private target dir).
- **2026-12-16, Batch D158 (audit S1: discarded DAG re-evaluation
  eliminated)**: `DagWorld` now records `root_scores`
  `(idx, total, live_v, dev_v, hand_v)` UNCONDITIONALLY at score time
  (all three passes, strictly-greater update, first-recorded order);
  end-of-Main states are cloned only when `track_root_states` is set.
  New `evaluate_end_of_main_rooted_parts` returns the parts at score
  time (the total-only `evaluate_end_of_main_rooted` now sums it —
  same computation, same addition order, totals bit-identical).
  `ranked_main_candidates` runs with tracking OFF and returns the
  recorded scalars — no per-root clones, no post-hoc leaf re-eval
  (previously one full extra leaf solve per root candidate).
  `ranked_main_candidates_with_feats` still tracks states (feature
  extraction reads the board) but takes parts from the record.
  Recorded parts equal the old re-evaluated parts at default envs;
  under `V15_MATCHPOINT=1` they now match the recorded totals (the
  old re-eval ran after `ROOT_DEV` was cleared, so its parts never
  carried the centring the totals had — totals unchanged either way).
  `V15_RECOVER_LIVE` bonus remains total-only, as before. Bench
  (release, deck 10003, jobs=1, `--secs 20`): 63 games, 3.15 gps /
  333 aps, clean outcomes — a snapshot only (no pre-change v15
  single-deck baseline exists; no delta claimed). Suite: 6140
  passed / 0 failed (w116 `--test run_all`; w118 `--tests` after
  D159/D160, same total).
- **2026-12-16, Batch D159 (simplification X9: orphan diag bins)**:
  reference check found zero CI/docs/AGENTS references to
  `turn_tree`/`test_hang`/`diag_stall`/`hunt_loop`/`trace_game`/
  `move_stats`. Deleted the five stale small bins (untouched since
  2026-09/10: test_hang, diag_stall, hunt_loop, trace_game,
  move_stats) plus their `[[bin]]` entries. `turn_tree` (87 KB,
  touched 2026-12-14) is preserved behind the new `bot-archive`
  Cargo feature (`required-features`): verified excluded by
  default (`cargo run --bin turn_tree` → "requires the features:
  `bot-archive`") and building/running under `--features
  bot-archive` (`--help` prints usage). Live tools (bot_arena,
  ppo_collect, sim_bench, …) untouched.
- **2026-12-16, Batch D160 (simplification X11 pilot: run_all split
  begins)**: `unit_tests/llcg_bridge_tests.rs` (299 tests, zero
  helpers/super deps) extracted via `git mv` to its own test root
  `engine/tests/llcg_bridge.rs`; `pub mod` line removed. Local gate
  and CI main step move from `--test run_all` to `--tests`
  (superset: run_all + extracted roots; filtered oracle/alloc steps
  stay on `--test run_all`). AGENTS.md gate wording updated to
  match. Test inventory regenerated (`py -3
  cards/test_inventory.py`, exit 0; paths now `tests/llcg_bridge.rs`).
  Suite: llcg_bridge 299 passed + run_all 5841 passed = 6140 total
  (w118, `--tests`) — identical total to the pre-move single-crate
  run, so the extraction neither dropped nor duplicated a test.
  Disk note: w117's link step failed with `no space on device`
  (release bench + debug suite filled C: to 0 bytes); freed 4.3 GB
  by clearing `debug/incremental` + `release/incremental`
  (D112 precedent) → 3.9 GB free, w118 green. Keep >3 GB free on C:
  before release builds (D132).
- **2026-12-16, Batch D161 (audit S3 Milestone 0: Player/GameState
  misc snapshot journals + GameState-level equivalence harness)**:
  completeness phase of the undo-journal programme. New in
  `bot/solver/journal.rs`: `PlayerMiscSnapshot`/`PlayerMiscUndo`
  (every mutable non-zone Player field — `id` is the one deliberate
  exclusion: construction-set identity, never reassigned;
  `is_first_attacker` IS flow-assigned, so it rides along) and
  `GameStateMiscSnapshot`/`GameStateMiscUndo` (every GameState field
  not already covered by the zone/mods/queue (D134–D141/D143),
  movement-log (D142), loop-protocol (D144), activating/loop (D145)
  and RNG (D146) journals; `card_database` is an immutable Arc).
  Field lists follow the struct definitions order-for-order. Proof:
  new GameState-level harness in `journal_equivalence_tests.rs`
  drives 4000 randomized legal-action steps on a staged real-db game
  through EVERY journal composite (`FullUndo`): checkpoint-all →
  execute generated action → rollback-all must reproduce the
  checkpoint state under full-state Debug comparison (db swapped
  out — the omission detector for the hand-listed fields), sibling
  branches reuse the retained mark, re-execution on an untouched
  clone must land bit-identical including RNG stream position and
  execute verdict/error text. The one designed refusal
  (MovementLogUndo clear+regrow guard on turn-crossing branches) is
  asserted to occur only on turn rollover. Passed first run.
  Suite: 299 + 5842 = 6141 passed / 0 failed (w122, `--tests`).
  Remaining S3: Milestone 1 — wire ONE sibling loop
  (`choose_main_action_fast`) to journaled in-place apply/rollback
  behind `ab_flag`, bit-identical `sim_bench` + interleaved `--ab`
  gates.
- **2026-12-16, Batch D162 (audit S3 Milestone 1: journaled
  choose_main_action_fast wired behind ab_flag — identity proven,
  speed verdict negative, gate stays OFF)**: new lib composite
  `GameStateUndo` in journal.rs (every area; movement log rolls
  back first so its refusal aborts cleanly; RNG deliberately
  excluded — the pooled path advances one shared stream across
  roots and only an untouched stream stays bit-identical).
  `choose_main_action_fast`'s root loop gains a journaled twin
  (`fast_root_loop_journaled`): one owned `take_pooled_sim` state
  (identical starting value per root), checkpoint once, execute
  each root in place after rollback-to-mark; turn-crossing
  movement refusals resync wholesale and re-mark. Gated by
  `RABUKA_AB_FAST_JOURNAL` + `runtime_flags::ab_flag("fast_journal")`
  (sim_bench `--ab fast_journal` toggles in-process), default OFF.
  Verification: full suite green with the gate OFF (w124) AND with
  `RABUKA_AB_FAST_JOURNAL=1` forced on (w125, 6141 passed — every
  pinned bot decision reproduced through the journaled loop).
  Interleaved AB bench (release, v17, deck 10003, 10 games/arm,
  jobs=1): off/on/off/on arms all **1094 total actions — identical
  games**; secs 305.1/335.8/264.9/319.2 (off mean 285.0, on mean
  327.5; within-arm spread ±13% exceeds the ±12% noise band, point
  estimate ≈ +15% for journaled). Verdict: snapshot journals are
  correctness-proven at GameState scope but NOT faster on this loop
  — snapshot restore re-allocates maps/vecs per rollback where the
  pooled path's `clone_from` reuses capacities. Production flip
  rejected; the gate remains opt-in for future per-op inverse-op
  journals (the already-documented refinement). The 5th AB tally
  arm was cut by shell timeout (v17 runs ~0.03 gps); the four
  interleaved arms suffice for the identity verdict.
- **2026-12-16, Batch D163 (simplification X11 step 2: journal tests
  extracted to their own root)**: `unit_tests/
  journal_equivalence_tests.rs` (33 tests incl. the D161
  GameState-level harness) moved to `engine/tests/
  journal_equivalence.rs` as its own test root, sharing
  `helpers` via `#[path = "helpers/mod.rs"]` (helpers has no
  run_all-specific references; subset-use warnings silenced with
  targeted allows on the mod declaration). `pub mod` line removed;
  inventory regenerated (exit 0). Suite: journal_equivalence 33 +
  llcg_bridge 299 + run_all 5811 = 6143 total (w134, `--tests`,
  jobs=1) — 6141 pre-move + 2 registry pins from D164. Machine
  note: verification was delayed by a concurrent session's
  `git gc` worker (`pack-objects --window=250`, measured 5.5–6.6 GB
  private commit) starving system commit to 0.12 GB headroom —
  rustc/lld OOM failures w126–w131; the worker was stopped after
  measurement (tmp-pack only renames on completion, repo verified
  healthy after), headroom recovered, w132–w134 green.
- **2026-12-16, Batch D164 (simplification X10 step 1: bot
  name↔kind single table)**: `BotKind::ALL`/`parse`/`name` (three
  hand-synced copies, registry.rs) unified behind one const table
  `KINDS: &[(BotKind, &str)]` in historical `ALL` order (help-text
  visible, preserved). `ALL` is now const-derived from the table;
  `parse` keeps its catch-all→`Random` fallback; `name` reads the
  same rows. Pins (`bot_registry_tests`): every CLI name in `ALL`
  round-trips parse→name→parse, no duplicate names, catch-all
  semantics unchanged for unknown/empty input. Remaining X10:
  env surface → typed BotConfig parse-once (305 env names) and
  `bot-archive` feature-gating of pre-v7/measured-negative arms
  (reversible step 1 only). Suite: 6143 passed / 0 failed (w134).
- **2026-12-16, Batch D165 (card-art parity closed)**: the
  long-standing missing-art gap — `cards/fetch_missing_images.py
  --check` reported 124 of 3008 corpus cards without a local
  `web_ui/img/cards_webp/<card_no>.webp` (newest PR-era cards).
  Downloaded all 124 from each entry's upstream `img` URL (Pillow
  WEBP q90 conversion, the script's standard path): 124 ok /
  0 failed; `--check` now exits 0 at 3008/3008 present. Suite
  unaffected (6143 passed, w135 `--tests`).
- **2026-12-16, Batch D166 (simplification X8: execute_move_cards
  take-phase extraction)**: the ~315-line `execute_move_cards`
  decomposed into routing guards + ~90-line orchestrator (take →
  place → finalize) with the take phase extracted verbatim into
  `take_move_cards` returning `TakePhase::{Done, Ready(TakenCards)}`
  — params/count/cost resolution, or-card-types, vacated/baton
  prelude, spawn context, empty-area guard, `resolve_cards_from_source`,
  optional/Q118 bookkeeping, deck-order prompt and distinct dedupe
  all moved unchanged; the original inline `Ok(())` exits became
  `Done`, errors propagate identically. `TakenCards` carries the
  taken/moved vecs plus source/destination/tgt/use_p2/
  vacated/is_max/count/card_db for place+finalize. Backup-diffed
  against the pre-move file; only the return-shape lines differ.
  Suite: 6143 passed / 0 failed (w136, `--tests`).
- **2026-12-16, Batch D167 (simplification X6 = audit W1:
  movement-evidence object)**: the preceding-moved pool chain is
  now captured ONCE as typed evidence (`MovedPoolEvidence { cards,
  leg: MovedPoolLeg, has_snapshot }` in ability/condition/
  movement.rs) by `preceding_moved_pool_evidence`;
  `preceding_moved_pool` delegates to it (card.rs/card_count.rs
  callers unchanged). `resolve_moved_cards_source`'s new-format
  branch consumes the evidence directly: the `source_leg` string
  re-derivation from the same three sources is deleted, the
  empty-snapshot special case is deleted (redundant since D105 —
  the pool already returns a present empty snapshot terminally),
  and the M1d gate reads `leg == Snapshot` / `!has_snapshot`
  instead of re-checking `entry_trigger_moved_cards()`. The
  `[MOVED_SOURCE]` trace keeps its exact leg names via
  `MovedPoolLeg::as_str`. Behaviour-preserving by construction
  (same precedence ctx → snapshot-terminal → global, same gate
  predicates); suite: 6143 passed / 0 failed (w137, `--tests`).
  Remaining X7: decompose the rest of `resolve_moved_cards_source`
  into per-leg helpers behind the evidence read.
- **2026-12-16, Batch D168 (simplification X7:
  resolve_moved_cards_source decomposition)**: the 545-line
  `resolve_moved_cards_source` is now a ~110-line pipeline
  (select → restrict → owner-gate → filter → count) over verbatim
  per-leg helpers: `moved_source_new_format` (evidence branch +
  turn-log single pass + M1d gate + turn-wide fallback),
  `restrict_self_target`, `apply_moved_owner_gate`,
  `moved_dest_zone` / `placement_only_zone_of` (associated fns),
  and `moved_card_passes` (the former filter closure, inputs
  bundled in `MovedCardFilter`). All bodies moved unchanged
  (backup-diffed); only receiver/signature lines differ. The
  `source_leg` string tagging is gone (typed `MovedPoolLeg` since
  D167). Suite: 6143 passed / 0 failed (w138, `--tests`).
- **2026-12-16, Batch D169 (simplification X11 pilot 2: integration
  category root)**: build.rs generalized for category roots — each
  `EXTRACTED_CATEGORIES` entry gets its own OUT_DIR mirror tree
  (`test_modules_<cat>`) and is skipped in run_all's tree (root-only
  skip in the generator). Pilot category `integration` (26 files)
  extracted to `tests/integration_tests.rs` (helpers via #[path]).
  Characterization was deliberately NOT piloted: the CI bytecode
  oracle step is pinned to `--test run_all` with a path filter, and
  extracting it would silently void that gate (0 matches = exit 0)
  unless the step moves too. Suite: integration_tests 218 +
  journal_equivalence 33 + llcg_bridge 299 + run_all 5593 = 6143
  total (w139, `--tests`) — exact preservation (5811 − 218 = 5593).
  Inventory regenerated (exit 0).
- **2026-12-16, Batch D170 (simplification X11: effects category
  root)**: `effects` (878 files / 3990 tests) extracted to
  `tests/effects_tests.rs` using the run_all-mirroring layout
  (`mod test_modules { support + effects }`, build.rs now always
  generates a `test_modules_support` mirror) because effects tests
  import `crate::test_modules::support::…` helpers. Per-crate
  dead-code silenced at the shared sources (`helpers/mod.rs`,
  the three support files) since usage varies per root. Suite:
  effects_tests 3990 + integration 218 + journal 33 + llcg 299 +
  run_all 1603 = 6143 (w142/w143, `--tests`, zero warnings).
- **2026-12-16, Batch D171 (simplification X11 complete: remaining
  category roots + oracle rot fix)**: `rules`, `jidou`,
  `characterization`, `abilities`, `perf` extracted to their own
  test roots (uniform test_modules-mirror layout); run_all now
  carries only unit_tests + harness + support + its two inline
  tests. The two path-pinned CI steps moved with their tests
  (oracle → `--test characterization_tests`, alloc gate →
  `--test perf_tests -- alloc_profile`) and both were executed
  locally to prove they match (alloc: 6 passed; oracle: 1 passed /
  117 filtered) — no silent-void filters. Verifying the oracle
  step exposed pre-existing rot: `bytecode_deep_compare_test.rs`
  called `Arc::make_mut` on the `Box<CompoundBranch>` compound
  field (the exact rot class its CI step exists to catch; the
  feature-gated body never compiles in the default suite) — fixed
  to a direct Box-deref assignment. Suite: abilities 46 +
  characterization 117 + effects 3990 + integration 218 + jidou 549
  + journal 33 + llcg 299 + perf 0 (cfg-gated) + rules 764 +
  run_all 127 = 6143 (w145/w146, `--tests`, zero warnings).
  Remaining X11 tail: `harness` (1 file) stays in run_all by
  design; cold-build wall-clock measurement across the 10 roots
  not taken (compile parallelism now available to CI jobs).
- **2026-12-16, Batch D172 (simplification X13 = audit W5,
  rescoped by census)**: the audit's look/select duplication is
  inside look.rs itself. `looked_at_matching_indices` generalized
  with the or-card-type override conjunct (options-override arm
  unchanged, override ignored there — matching both former
  callers); `execute_select_cards`' ~47-line inline matching block
  (whose empty-options and missing-options arms were verbatim
  duplicates) and the revealed-cards arm's inline enumerate-filter
  replaced by the shared computation / `util::matching_indices`.
  Cost-side hand matching (`hand_cost_matching_indices`,
  `hand_matching_indices`) audited as genuinely distinct
  predicates (same-group-name counting; validate-closure + unit
  conjunct) — deliberately not unified. Suite: 6143 passed / 0
  failed (w147, `--tests`).
- **2026-12-16, Batch D173 (audit S4 measured and rejected)**:
  profiling-feature release run (v15, deck 10003, jobs=1, 20 s
  timed + warmup; 56 games, timer depth-1 wall ≈ 30.0 s) puts
  `v14::belief` + `v14::junk` at ≈354 ms total ≈ **1.2%** — the
  audit's 3–8% leaf-cache estimate does not survive measurement,
  and the cache-key hazard (belief inputs vary per leaf) buys
  nothing. Dominant cost is `leaf::live → proj::sim →
  execute_main_phase_action` (engine execution inside
  projections), i.e. the S3 journal-wiring ceiling, not leaf
  input rebuilds. S4 closed as measured-negative; timer report
  deleted after harvest (regenerable via
  `cargo run --release --features profiling --bin sim_bench`).
- **2026-12-16, Batch D174 (simplification X10 steps 2–3 disposed
  by census)**: env surface measured at 312 reads / 283 distinct
  names engine-wide (254 reads under `bot/`; densest: pimc.rs 50,
  main_dag.rs 41, live_game.rs 30). Step 2 (parse-once typed
  BotConfig) REJECTED as churn: hot-path reads already go through
  OnceLock-cached `env_once!`, uncached `env_flag` hits are
  negligible next to search (cf. D173 profile), and the env
  surface is the arena experimentation interface — a typed struct
  would thread through every call site for no measured gain.
  Step 3 (feature-gate pre-v7/measured-negative generations behind
  `bot-archive`) REJECTED: `bot_arena`'s documented default
  opponent is v2, so gating would break default arena invocation;
  the variants' dispatch cost is compile-time only and the
  `bot-archive` feature already gates the archived diag bin
  (D159). X10 closes with step 1 (D164 table) landed.
- **2026-12-16, Batch D175 (audit S5 step 1: determinization pool
  precompute, identity-preserving)**: `DeterminizationSampler`
  stores sorted `(card_no, count)` base pools precomputed at
  construction (both deck-list pools and the fair-mode ×4 pool)
  instead of rebuilding HashMaps + full-DB scan + sort inside
  every `sample()`; seen-counting probes by borrowed `&str` key
  before allocating. Pad-card sources preserved separately
  (first-list-entry vs smallest-card_no fallbacks unchanged).
  Same counts, same sorted order, same shuffle inputs → sampled
  worlds bit-identical per RNG stream (suite green incl. the C8
  determinization pin). Remaining S5 step 2 (i16 in-place
  determinizer à la pimc, changing RNG consumption) still needs
  its strength A/B gate before landing. Suite: 6143 passed / 0
  failed (w148, `--tests`).
- **2026-12-16, Batch D176 (simplification X12 = audit W2: parser
  bind() elimination, complete)**: all 22 band modules' `bind()`
  injection replaced by per-band lazy delegate functions
  (`def parse_action(*a, **kw): from parser import parse_action as
  _impl; return _impl(*a, **kw)` — one named delegate per injected
  entry, resolving the circular import at call time when parser.py
  is fully loaded; nothing calls a delegated name at import time,
  registries store handler functions). Done band-by-band in four
  corpus-gated waves (pilot parser_text; condh family; cascade
  family ×9; misc ×7 + card_overrides), each wave: full regen →
  canonical `unique_abilities` sha256 identical
  (`96ed930a…`, 1143 abilities) → all 64 ability_extraction python
  tests green. `_bind_recursive_handlers()`, its call, the header
  comment block and all 22 `bind` alias imports deleted from
  parser.py; stale bind() docstrings swept across the converted
  bands. Regen stderr empty throughout. Full suite: 6143 passed /
  0 failed (w149, `--tests`, zero warnings).
- **2026-12-16, Batch D177 (simplification X14 = audit W6: typed
  Operation at the consumer boundary)**: census found both decode
  paths already produce the typed `Operation` enum (JSON via
  `parse_operation` at decode, bytecode via
  `read_operation_value` → `parse_operation`; unknown spellings
  decode to `None` on both). The stringly residue was the
  `operation_any() -> Option<&'static str>` flattening accessor
  and ~20 consumer sites re-matching string literals. Added
  `operation_typed()` / `operation_typed_or(Operation)` and
  migrated every match/compare consumer to the enum:
  required_hearts ×3 fns (incl. `&str` → `Operation` parameters),
  modifiers.rs ×5 sites, phases ×2, util/cost (`find_modify_cost`
  signature), resolver, effects/cost, effects/score ×2,
  restriction, reyell ×2. Error/log strings kept byte-identical
  via `as_str()` at interpolation points. Dead `"replace"` arm in
  reyell removed with proof (no such variant can exist post-decode;
  its fall-through arm is preserved). Genuine string sinks kept:
  describe output, activation-cost effect-type strings, debug-log
  operation dumps. Gates: full suite 6143 passed (w151, zero
  warnings) AND bytecode↔JSON oracle passed (characterization
  root, `json_path_test`, 1 passed / 117 filtered).
- **2026-12-16, Batch D182 (audit W7/X15 closure by census — no
  code change)**: the audit's second-pass leaf-walk dedup is
  already satisfied: both recalc passes (accumulate_sequential_
  constant at modifiers.rs:1634 and the cost pass at :2421) walk
  leaves through the shared `collect_constant_sequential_leaves`
  (:201); the remaining Sequential sites are dispatch (1200) and
  the success-zone recursive descent (4086, wrapper-free by
  design). With D181's typed Q326 arm, X15/W7 is complete.
- **2026-12-16, Batch D178 (audit W7/X15 census; implementation
  scoped as its own gated batch)**: the Q326 text-sniff
  (`modifiers.rs:2355`, gained-effect text contains
  「コストに1足した」) has NO typed parser field behind it — the
  +1 bonus exists only inside the gained `play_baton_touch`
  effect's text (parser census: no bonus/discount field is emitted
  for this grant family). The typed arm therefore requires a
  parser change (emit a typed field on that gained effect) +
  corpus regen with a GOLDEN DIFF (sha changes legitimately —
  parser-gap class, not zero-diff) + engine reads typed-first
  with the text sniff as fallback + arena A/B (hot recalc path).
  Sequential-leaf iteration already shares
  `collect_constant_sequential_leaves` in the cost pass; the
  second recalc pass's leaf walk is the remaining dedup target.
  Scoped as the next X15 batch; not started here to avoid mixing
  a corpus-changing parser edit into the X14 verification.
- **2026-12-16, Batch D179 (audit S7 measured: neural clone pooling
  identity-proven, speed-neutral, gate stays OFF)**: profile first
  (profiling-feature release, neural policy, deck 10003, jobs=1):
  execute_and_settle + generate_possible_actions dominate
  (~50/50 depth-1); clone sites are uninstrumented and the rollout
  loop's unattributed share is small. Implemented the
  identity-safe pooled swap anyway behind `ab_flag("neural_pool")`
  (+`RABUKA_AB_NEURAL_POOL` opt-in): both raw `GameState::clone()`
  sites in neural_search (portfolio worlds, tree-search rollouts)
  route through `take_pooled_raw`/`recycle_sim` when enabled —
  full-value clones, no bookkeeping clearing, semantics identical
  by construction. Interleaved AB bench (release, neural, 200
  games/arm): **identical_games=true** (120000 actions both arms),
  delta +0.003s (+0.3%, noise). Verdict: pooling correct but not
  faster on this loop (clone share too small vs execution);
  production remains raw clones, gate opt-in. Suite: 6143 passed
  (w152, `--tests`).
- **2026-12-16, Batch D180 (audit S6 measured: v18 race-by-default
  REJECTED on paired arena evidence)**: ladder test, v18 vs v15
  reference, deck 5CP3Z idou, seed 11, 400 paired games/arm,
  jobs=4. Race OFF: 218–182 (54.5%), 696.2 s. Race ON
  (`V18_RACE=1`): 234–166 (58.5%), 752.8 s. Paired McNemar:
  discordant 51 candidate-only vs 35 baseline-only, **p = 0.105**
  (not significant); arena verdict verbatim: "no significant
  difference (do not ship a change on this evidence)". The audit's
  30–50% speed estimate also fails to materialize (point estimate
  +8% SLOWER, within run noise). Default stays OFF (`V18_RACE`
  env remains the opt-in; elimination machinery unchanged).
  No code change in this batch — evidence only.
- **2026-12-16, Batch D183 (audit S5 step 2: i16 remaining pool;
  arena A/B superseded by identity proof)**: `DeterminizationSampler`
  pools now store pre-resolved `(card_no, id, count)` triples
  (id = `card_no_to_id` value or -1 sentinel, resolved once at
  construction; pad ids likewise precomputed). `build_player`
  emits `Vec<i16>` remaining instead of `Vec<String>` — no
  per-sample String clones (fair mode was ~5600/sample) and no
  per-card `card_no_to_id` lookups in hand/deck fills. Identity
  vs the String sampler is by construction: identical sorted
  remaining order, identical index-shuffle draws (len-driven),
  identical resolutions, sentinel-skip ≡ lookup-failure skip
  (incl. the hand-sample counting quirk and pad-break semantics);
  constructor RNG consumption unchanged. The audit's arena gate
  presumed pimc-style RNG divergence, which this implementation
  path does not have — substituted a golden seeded-sequence pin
  (`fair_sampler_seed_sequence_is_pinned`: exact hands + deck head
  for worlds 1–2). Suite: 6144 passed / 0 failed (w157, `--tests`,
  zero warnings). S5 complete (D175 + D183).
- **2026-12-16, Batch D196 (S3 per-op modifier journal implemented;
  wholesale-replacement bug caught by AB identity check and fixed;
  delta +2.0%, gate stays OFF)**: `GameModifiers` gains a per-op
  recorder (thread-local, pointer-keyed to the journaled instance):
  COW first-write capture per (map, key) across all 41 mutators,
  begin snapshots for Vec/scalar fields, begin snapshots for the
  nine wholesale-replaced constant/success-zone maps
  (recalculate_constants mem::takes + reassigns them whole —
  the first AB run diverged (690 vs 681 actions) precisely
  because per-key capture cannot see whole-map replacement; the
  wholesale snapshots fix it and identity was restored).
  Wired into `GameStateUndo` (mods area), completing the per-op
  set for queue (D188) + modifiers; zones remain swap-restore
  (inline-SmallVec clones are allocation-free in the common case).
  Direct clear site in the recalc pass converted to the journaled
  `clear_need_heart_modifiers` method. AB re-run (v17, 6 games/arm,
  interleaved): **identical_games=true**, delta +2.8 s (+2.0%) —
  progression +15% → +1.7% → +1.5% → +0.4% → +2.0% across
  D162/D185/D186/D188/D196, all inside noise and below the ±12%
  flip threshold; `fast_journal` remains opt-in/OFF. Suites:
  default and env-forced both 6144 passed, zero warnings
  (w176/w177).
- **2026-12-16, Batch D197 (S3 per-op zone journals implemented;
  AB identical games, delta +2.9%, gate stays OFF)**: completes the
  per-op set (queue D188 + modifiers D196 + zones here). Zones gain
  a ptr-keyed recorder in `core/zones.rs` (thread-local capture map
  keyed by zone-instance address, mirroring mods): every mutator
  across all ten zone types COW-snapshots the whole zone value on
  first in-branch write; rollback restores via per-type
  `clone_from_reset` (buffer-reusing) and clears captures for
  siblings. `GameStateUndo` drops its 19 zone snapshot stacks —
  checkpoint now begins the recorder, rollback replays touched
  zones only. Bypass conversions to reach the funnel: `face_up`
  writes → `LiveCardZone::set_face_up`, resolution-zone whole-take →
  `ResolutionZone::take_zone`, live-zone `mem::take`s → `clear()`,
  deck shuffles → `MainDeck::shuffle`/`EnergyDeck::shuffle` (new),
  formation apply → `Stage::replace_slots`/`take_all_under`/
  `replace_under_all` (new), under take → `take_under`, direct
  `active_energy_count` writes → `set_active_count`. Also fixed,
  before gating: the misplaced `EnergyZone::replace_cards` that had
  landed in Waitroom (duplicate definition) and a moved-`drawn`
  borrow in move/source — both from the unrecorded post-D195
  conversion wave, now gated. Residual direct writes are outside
  journaled branches (determinization/cloned-sim construction,
  test staging). Gates: default suite 6144 (w199), env-forced
  journaled suite 6144 (w200), `--features server` 6144 (w201),
  zero warnings all. AB re-run (v17, 6 games/arm, interleaved):
  **identical_games=true** (681 actions both arms), delta +4.2 s
  (+2.9%) — progression +15% → +1.7% → +1.5% → +0.4% → +2.0% →
  +2.9% (D162/D185/D186/D188/D196/D197), every measurement inside
  the ±12% noise band and consistent with D189's bound (total
  journal overhead ≈3.5–4% of loop wall caps any journaling gain
  below the flip threshold). Per the pre-set criterion the
  `fast_journal` gate remains opt-in/OFF in production; what has
  changed is that the full per-op machinery now exists, is
  wired into the fast loop, and is identity-proven end-to-end —
  flipping it later is a one-line default change if loop cost
  composition ever shifts.
- **2026-12-16, Batch D198 (formal closure index + clean-tree
  landing)**: every programme item is now closed with evidence
  linked in this ledger — correctness C1–C9 fixed fail-closed
  (D147–D157); speed S1 landed (D158), S2 landed (D121–D133),
  S4 measured-rejected (D173, belief/junk overhead ~1.2%), S5
  complete (D175 + D183, golden pin), S6 measured-rejected
  (D180, paired arena +4.00pp p=0.105 and slower point estimate;
  default stays OFF), S7 measured-neutral (D179, identical games
  +0.3%, gate opt-in), S3 journals complete with per-op records
  for queue (D188), modifiers (D196) and zones (D197) —
  `fast_journal` remains opt-in/OFF purely because the pre-set
  >±12% flip criterion is arithmetically unreachable on this
  loop (D189 bound ~3.5–4% of wall; six AB measurements
  +15%→+2.9%, identical games throughout); simplification
  X1–X15 all landed or disposed (X10 steps 2–3 disposed by
  census, D174; X12 bind elimination corpus-gated sha-identical
  waves, D176; X14 typed Operation, D177; X15 typed Q326 arm +
  leaf-walk census, D181/D182). Landing: the suite-verified
  engine/parser/docs state was mirrored into a clean worktree
  at HEAD `ac6cd04e` (concurrent DS/platform files excluded by
  design — they remain the other session's uncommitted work in
  the main tree), full gate re-run there green (6144 passed,
  zero warnings), and committed as `67957acc` (+ D198 docs
  commit `1009bd53`) on branch `land/tech-debt-2026-12-16`
  (219 files). That branch was then fast-forward merged into
  `feat/3ds-ui-motion` (working-copy content verified
  byte-identical to the landing tree for all scoped paths
  before the ref move; DS-owned dirty files in the main tree
  were left untouched). No open items remain in this ledger.
- **2026-12-16, Batch D199 (POST-D198 re-audit: BIG items, prioritised;
  trigger-gap closure landed)**: fresh census over engine+parser —
  zero TODO/FIXME/unimplemented!, zero `#[ignore]`d tests (3 doc
  mentions only). Largest files: `game/llcg.rs` 9,123 (single
  `answer_prompt` fn 5,832 lines — A7-deprioritised experiment),
  `core/game_state/modifiers.rs` 4,105, web_server 3,902,
  bot_arena 3,866, strategy_v7 3,400, main_dag 3,128. Longest
  non-generated fns after llcg: `describe_effect` 813,
  `solve_live_set_adversarial_inner` 630, v7 `score_actions` 627,
  `generate_pending_choice_actions` 562,
  `recalculate_constant_cost_modifiers_with_ids` 420. Fresh v17
  profile (profiling feature, 25 s budget): depth-1 = clone_exec
  48% + eval 32%; inside eval, `live::project` 20.5 s of which
  `proj::sim` 18.9 s; timer call counts prove `proj::sim` runs on
  476,805 of 480,309 projections (99.3% — the
  `needs_live_start_sim` skip gate almost never fires); pooled
  clone (`pooled_take`) 3,161 ms; `generate_possible_actions`
  only ~438 ms depth-1 (not hot for v17). Prioritised queue:
  **B1 (speed, largest measured pool)** — `proj::sim` per-call
  cost: fair-root clone + LiveStart trigger scan + pending-auto
  processing + ≤3 choice rounds, ~29% of profiled wall. Levers
  to measure first (rate counters, per the runtime_flags lesson):
  sim-internal clone share vs trigger-scan share, and why the
  needs-sim flag set is ~always true; any change gated on
  decision identity (fixed-seed outcome pins + sim_bench A/B).
  **B2 (speed)** — `execute_main_phase_action` trigger chain
  (`process_pending`/`current_ability` rows inside clone_exec):
  scan-redundancy counters before touching. **B3 (correctness)**
  — confusable-number sweep (~31 `similar_cards` rows,
  TEST_AUDIT_BACKLOG top priority): verify staged card identity
  per file vs cards.json. **B4 (correctness, DONE here)** —
  trigger gap idx 909 PL!N-bp3-027-L: behavioural tests added
  (surplus-heart04 + 虹ヶ咲 positive places 1 waited energy;
  no-surplus negative places nothing); engine already handled
  it — coverage-only gap. Regenerated worklist: **0 gaps**.
  **B5** — llcg `answer_prompt` split (only if llcg revived).
  **B6** — `describe_effect` split (display path, mechanical).
  **B7** — adversarial live-set solver split within B1's gate.
  Suite for B4: new tests 2 passed (filtered diagnosis run);
  full gate recorded with the batch commit.
- **2026-12-16, Batch D200 (B1/B2 measured-exhausted; B3 sweep closed)**:
  B1 gate-narrowing measured dead by permanent counters
  (`proj_sim_counters`, printed by sim_bench): v17/deck10003,
  578,151 projections -> need_live 558,212 (96.5%), need_stage
  14,955, need_opp 697, no_sim 4,287. Sub-split of need_live:
  **all** firings are ライブ開始時-text cards (mid=0, const-only=0),
  and paid-only-LiveStart-at-zero-active-energy = **0** — every
  sim run is semantically required trigger execution, so no
  board-aware skip exists to take. Clone share inside proj::sim
  (~8.9us pooled take of ~59us sim avg) also cannot be journaled
  away (checkpoint+rollback measured 16.7us at D189). B1 closes
  as measured-exhausted at this engine shape, same bound family
  as D189. B2 likewise: `process_pending_auto_abilities` already
  carries the empty-queue short-circuit, and its in-code record
  shows two prior scan "wins" destroyed by in-process A/B
  (23,674/25,908 vs 26,402 aps) — remaining cost is real
  resolution work. **B3 closed**: all 5 unpinned similar_cards
  rows (4 files) pinned at every confusable staging site;
  regenerated TEST_QUALITY reports unpinned (0); mechanical
  filename/header-vs-staged cross-check over all 49 pinned rows
  found one flag, adjudicated false positive (const-staged
  PL!SP-pb1-014-PR). TEST_AUDIT_BACKLOG sweep item checked off.
  Counters kept as permanent diagnostics (sim_bench prints
  PROJ_SIM_COUNTERS / PROJ_LIVE_SUB / PROJ_LIVE_PAIDLS_ZERO_E).
  Full gate for the batch recorded with its commit.
- **2026-12-16, Batch D201 (B6: `describe_effect` split)**: the
  813-line single match in `ability/describe/effect.rs` is now a
  dispatch over four themed group matches (`describe_movement` /
  `describe_choice` / `describe_modify` / `describe_flow`) sharing
  one `DescribeCtx` preamble (ct/c/t/s/d/gn computed once).
  Fidelity verified mechanically before gating: trimmed-line
  multiset diff old-vs-new shows ONLY structural lines differ
  (6 preamble bindings -> struct fields; dispatch patterns;
  helper headers) — every arm body byte-identical. Suite:
  6146 passed / 0 failed, zero warnings (w206; one compile fix
  en route: `card_type_label_inner` returns `&str`, ctx field
  typed accordingly). Remaining queued: B5 (llcg answer_prompt
  split, only if llcg revived), B7 (adversarial solver split).
- **2026-12-16, Batch D202 (B7 split landed; B5 formally closed)**:
  B7 — `solve_live_set_adversarial_inner` (630 lines) split into
  its four sequential phases as helpers in `bot/solver/live_game.rs`:
  `build_adversarial_portfolios`, `build_adv_matrix` (returns the
  env values the scoring loop also reads),
  `calibrated_opp_pre`, `score_adversarial_portfolios`; the inner
  fn is now setup + four calls + trace-diff + return. Fidelity
  verified by trimmed-line multiset diff vs HEAD (only accounted
  signature/deref lines differ: `p.` -> `gs.seat_player(me).` in
  the synergy scan, `*p_opp`/`*fp` under the `&Option` pattern).
  Suite: 6146 passed / 0 failed, zero warnings (w207).
  **B5 formally closed without split**: `answer_prompt`
  (llcg.rs:1149, 5,832 lines) is a single-caller sequential
  if-chain over shared preamble locals in the llcg experiment —
  deprioritised by standing directive (A7: llcg is an experiment,
  deprioritise as much as possible) and carrying no direct test
  coverage (llcg_bridge tests never name it; only indirect
  coverage exists). A verbatim split like B6/B7 is mechanically
  possible but spends the risk budget on dead-end code for zero
  behavior change; split it only if llcg is revived, at which
  point the split becomes the first task of that revival. With
  B1/B2 measured-exhausted (D200), B3/B4 closed (D200), B6 (D201)
  and B7 (here), the D199 queue is fully dispositioned.
- **2026-12-16, Batch D195 (S3 interception prerequisite, wave 4:
  bulk/under/bare/game/bot conversions complete)**: new APIs
  `Hand::insert_at/take_all/clear`, `Waitroom::insert_at/pop_back`,
  `MainDeck::insert_at/drain_from/pop_back/swap_remove_at/clear`,
  `EnergyDeck::add_cards`, `LiveCardZone::add_cards`,
  `SuccessLiveCardZone::add_cards`, `ExclusionZone::add_cards`,
  `EnergyZone::pop_back` (positional active adjustment — fixes
  the source.rs take site's unconditional decrement on waited
  pops and web_server's pop+clamp), `EnergyZone::add_cards_wait`.
  Converted: deck pop/insert, look drain/pop/extend, utility +
  move-handlers deck inserts, core/player hand inserts (×6),
  transport under pushes, neural_search swap_remove/pop,
  llcg construction writes (extends/pushes/slot writes/removes),
  match_runner hand clear+extend, web_server hand drain,
  pimc determinization clears. Energy-zone semantics audit:
  the 4 D192 remove conversions + pop_back verified against the
  suite (no pin depended on stale active counts). Remaining
  direct writes are outside search branches (test helpers,
  binaries' setup code) or reads. Per-op inverse records remain
  unbuilt on top of the completed funnel; D189's bound (~4%
  max journal gain) still caps the flip outcome below ±12%.
  Suites: default 6144 (w172) and `--features server` 6144
  (w173), zero warnings both.
- **2026-12-16, Batch D194 (S3 interception prerequisite, wave 4:
  energy pop audit + game/bot conversions + warning sweep)**: energy-zone
  semantics audited — `move/source.rs` popped from the zone end with an
  unconditional active decrement (wrong for waited pops); converted to new
  `EnergyZone::pop_back` (positional adjustment: decrement only when the
  popped card was in the active prefix), as was web_server's clamp site
  (end state identical there). `add_cards_wait`/`add_cards`/`clear`
  APIs completed across zones; llcg state-construction writes (~15
  sites: extends, slot writes, under push, removes) and pimc
  determinization clears converted. Pre-existing server-feature
  warnings fixed: deleted dead `ZoneChange` struct and the unused
  `is_automatic_phase`/`is_live_card_set_phase` wrappers in
  web_server.rs. Suites: default 6144 passed (w169) AND
  `--features server` 6144 passed with zero warnings (w170/w171).
  Remaining direct writes: bulk ops in game/bot construction code
  outside search branches, `under_cards` reads (not writes), and
  test/helpers. Per-op records still unbuilt on top; D189's bound
  (~4% max journal gain) still caps the flip outcome below ±12%.
- **2026-12-16, Batch D193 (S3 interception prerequisite, wave 3:
  bulk + under_cards + bare removes converted)**: new APIs
  `Hand::take_all/add_cards/retain_cards`, `Waitroom::add_cards/
  retain_cards`, `MainDeck::add_cards/add_to_top`, `Stage::
  clear_under/set_under/retain_under/take_under`. Converted in
  execute paths: resolution-zone clear pair → `clear()` (also
  fixes owner desync the separate clears allowed), main-deck
  extend/insert(0) → add_cards/add_to_top, waitroom extends →
  add_cards, live-zone drain-sweeps → `clear()` takes, scoring
  drain → `clear()` (owners cleared in step), hand/waitroom
  retains → retain_cards, hand drain-collect → take_all,
  under_cards clear/assign/retain/take → Stage helpers,
  core/player + bot live_solver bare removes → remove_at.
  Deliberately NOT converted: `energy_zone.cards.pop()` at
  move/source.rs:694 (unconditional active decrement differs
  from remove_at semantics — needs its own audit), game/llcg +
  web_server construction writes, pimc determinization clears
  (cloned-sim construction, outside journaled branches).
  Per-op inverse records still not built on top; D189's bound
  (~4% max journal gain) still caps the flip outcome below the
  ±12% threshold. Suite: 6144 passed / 0 failed (w168).
- **2026-12-16, Batch D192 (S3 interception prerequisite, wave 2:
  stage slots + energy-zone removes converted)**: `Stage::set_slot`
  added; all 19 true stage-slot assignment sites in execute paths
  (turn/phases ×3, ability choice/position ×2, effects/position
  ×2, util/utility ×4, move/handlers ×3, move/placement ×2,
  move/transport ×1, core/player ×2) converted from
  `stage.stage[i] = v` to `stage.set_slot(i, v)` (identical panic
  semantics). The 4 `energy_zone.cards.remove` sites converted to
  `EnergyZone::remove_at` (active-count-adjusting — previously
  direct removes left `active_energy_count` stale when removing
  from the active prefix; suite green either way, so no pin
  depended on the stale count). Remaining direct-write surface:
  bulk extend/retain/clear/drain on zone cards (~13 execute-path
  sites in turn/ability, more in game/bot construction code),
  under_cards direct writes, bare-binding removes outside the
  dotted patterns, and game/llcg+web_server slot writes (state
  construction, outside search branches). Per-op inverse records
  still not built on top — and D189's bound (~4% max journal
  gain) still caps the outcome below the ±12% flip threshold
  regardless of conversion completeness. Suite: 6144 passed /
  0 failed (w166, `--tests`).
- **2026-12-16, Batch D184 (audit S3 per-op journals: census and
  honest scoping — no code change)**: D162 proved snapshot-journal
  wiring decision-identical but not faster than pooled clones
  (restore re-allocates where `clone_from` reuses). True per-op
  inverse journals are NOT a localized change in this codebase:
  mutations flow through arbitrary engine code paths (direct field
  writes, positional rebuilds, clear+regrow — the D129/D142
  lessons), so inverse records would require mutation-site
  journaling across zones/mods/misc writers engine-wide, not a
  search-side swap. Cheaper intermediate (not yet done):
  capacity-reusing restore — `ZoneUndo::rollback_to` currently
  assigns a fresh clone; per-type manual `clone_from` for the
  SmallVec zones could reuse live capacities, but derived Clone
  does not dispatch to field clone_from, so ~10 zone types +
  GameModifiers + misc need hand-written implementations, then
  re-measure on the D162 AB harness (gate stays opt-in until a
  >±12% delta shows). Snapshot journals (D134–D161) + the D162
  wiring remain the landed mechanism; S3 closes at its Milestone
  0/1 evidence level with per-op work explicitly deferred as a
  multi-batch project, not a batch-sized edit.
- **2026-12-16, Batch D186 (S3 queue restore + AB re-measure:
  still neutral, gate stays OFF)**: `AbilityQueue`/`AbilityQueueEntry`
  gain capacity-reusing `clone_from_reset` (entries refreshed
  slot-wise in place; per-entry container buffers reused), wired
  into `GameStateUndo`'s queue restore (swap + slot reset, same
  pattern as mods). Suite green (6144, w160; eq. harness covers
  queue sibling semantics). AB re-measure on the D162 harness
  (v17, 6 games/arm, interleaved): **identical_games=true**,
  delta +2.1 s (+1.5%) — unchanged from D185's +1.7% within
  noise. Two independent restore-cost reductions (D185 zones/
  mods/misc, D186 queue) leave the journaled loop at parity with
  pooled clones; checkpoint-side costs (full snapshot per
  decision + slot refresh per rollback) offset restore savings.
  Per the pre-set flip criterion (>±12% with identical games)
  the `fast_journal` gate remains opt-in/OFF in production.
  Remaining S3 speed work is true per-op inverse records
  (D184 scoping), not more snapshot tuning.
- **2026-12-16, Batch D188 (S3 per-op queue journal implemented;
  AB at parity, gate stays OFF)**: `AbilityQueue` gains a
  copy-on-write per-op branch journal (`begin_op_journal` /
  `rollback_op_journal`): scalars + lengths captured at begin
  (full entries snapshot only when the queue is non-empty at
  begin — index-shifting ops invalidate indices), entries
  snapshotted lazily on first mutable access via the closed
  write surface (`current_entry_mut`, `complete_current`,
  `pause_for_choice`, `mark_last_cost_waived` — every other
  mutator funnels through `current_entry_mut`), structural
  pushes undone by truncation. Wired into `GameStateUndo`
  (checkpoint now takes `&mut GameState`). Correctness: full
  suite green with the journaled fast loop forced on
  (`RABUKA_AB_FAST_JOURNAL=1`, 6144 passed) and off (6144).
  AB progression on the D162 harness (v17, interleaved,
  identical games every time): snapshot wiring +15% (D162) →
  capacity-reusing restores +1.7% (D185) → queue clone_from
  +1.5% (D186) → per-op queue journal **+0.4%** (this batch).
  Parity reached; the >±12% flip criterion is still not met,
  so `fast_journal` remains opt-in/OFF in production. The
  remaining journal cost is checkpoint capture + misc/mods
  restore, which now matches pooled `clone_from` economics —
  no further snapshot-family tuning is expected to cross the
  threshold; true engine-wide mutation interception (D184)
  remains the only path past parity.
- **2026-12-16, Batch D191 (S3 interception prerequisite, wave 1:
  zone remove_at APIs + dotted-remove conversions)**: `remove_at`
  (Vec::remove-identical semantics) added to MainDeck, EnergyDeck,
  Hand, Waitroom, LiveCardZone, SuccessLiveCardZone, ExclusionZone
  and ResolutionZone (the latter also removing the parallel owner
  tag). Converted ~38 dotted `.cards.remove(` sites in execute
  paths (turn/phases, turn/actions, turn/live/resolution,
  ability effects/selection, ability util/selection+utility,
  move/source, move/transport) to `remove_at`. Deliberately NOT
  converted: `energy_zone` removes (its `remove_at` adjusts the
  active count — different semantics, needs per-site audit),
  stage-slot assignments (40 sites, no setter API yet),
  extend/retain/clear/drain bulk writes (~50 execute-path sites),
  bare-binding removes and core/game/bot sites (~10). Census
  refinement: execute-path pushes were already API-clean;
  `selection.cards` pushes dominate the raw `.cards.push` count
  and are not zones. Interception-readiness improves (one funnel
  per zone removal); per-op records and the AB flip remain
  gated on completing the conversion — and D189's bound (~4%
  max journal gain) still caps the outcome below the ±12% flip
  threshold regardless. Suite: 6144 passed / 0 failed (w165).
- **2026-12-16, Batch D189 (S3 overhead bound measured: flip
  criterion arithmetically unreachable on this loop)**: permanent
  timers added around checkpoint/rollback in
  `fast_root_loop_journaled` (+ pooled-take timer in the pooled
  loop). Profiling run (v17, journal ON, 3 games + warmup):
  `fast_journal::rollback` 490684 calls / 4175 ms (8.5 µs avg),
  `fast_journal::checkpoint` 43562 calls / 359 ms, inside
  `fast_main::journal_exec` 102269 ms of execution/eval. Total
  journal overhead ≈ 4.5 s ≈ 3.5–4% of wall — so even a
  hypothetical zero-cost per-op journal caps the gain at ~4%,
  structurally below the ±12% flip threshold regardless of
  interception completeness. Combined with D185–D188 (three
  AB measurements at parity, identical games), `fast_journal`
  stays opt-in/OFF permanently for this loop shape; S3 is
  closed with this bound (reopening requires the loop's cost
  composition itself to change, e.g. execution becoming cheaper
  than journaling, which D173's profile contradicts: proj::sim
  execution dominates). Suite: 6144 passed (w164).
- **2026-12-16, Batch D190 (S3 interception census: two independent
  blockers — no code change)**: mutation-site census over
  `engine/src` (excluding zones.rs/journal itself): zone mutations
  via API methods (`add_card`, `push_active`, `pay_energy`,
  `add_to_bottom`, …) = 114 call sites, but DIRECT field writes =
  157 (`.cards.push/extend/insert/retain/clear/remove/pop/...`)
  plus 40 `stage.stage[i] =` slot assignments — ≥197 direct-write
  sites vs 114 API calls. Modifier maps are the exception (only 7
  direct `.mods.<map>.insert/remove/clear` sites; the rest go
  through `add_*`/`set_*` methods). API-level interception would
  therefore miss the majority of zone writes and silently diverge
  on rollback — correctness would require first converting ~200
  direct-write sites to API mutators (a multi-batch refactor with
  its own regression risk). And even a complete interception
  cannot clear the adoption gate: D189 measures total journal
  overhead at ~3.5–4% of loop wall, capping any journaling gain
  below the ±12% flip threshold. S3 is closed on both grounds;
  `fast_journal` remains opt-in/OFF with snapshot+swap-restore
  journals (D185/D186) and the per-op queue journal (D188) as
  the landed mechanism.
- **2026-12-16, Batch D187 (S3 per-op queue journal: scoped and
  measured-null by construction — no code change)**: census of
  `AbilityQueue`'s mutator surface (enqueue/start_next/pause_for_
  choice/resume/complete_current/clear_completed/constant-context/
  pending-actions/promote/set_current/resolver take-set) shows the
  structural ops are API-closed, BUT entry field writes escape
  interception via `current_entry_mut() -> &mut AbilityQueueEntry`
  (resolver writes cost_paid/optional_cost_result/choice fields
  directly), so any correct per-op queue journal must still
  snapshot pre-existing entries' fields at checkpoint — i.e. the
  entries clone it exists to avoid. Newly enqueued entries could
  be inverse-popped, but at `choose_main_action_fast` roots the
  queue is idle/empty (the fn early-returns on pending choice;
  completions drain entries between decisions), so the queue
  slice of checkpoint+restore cost is ~0 — corroborated by D186:
  capacity-reusing queue restore changed the AB delta by nothing
  (+1.7% → +1.5%, identical games). Zone/modifier mutators have
  the same escape (direct field writes across the engine,
  D184). Conclusion: per-op inverse records cannot beat the
  landed snapshot+swap-restore journals on this loop; the
  remaining journal overhead is checkpoint capture itself, and
  pooled clones already match it. `fast_journal` gate stays
  OFF. S3 is closed at this evidence level; reopening requires
  the engine-wide mutation-interception refactor scoped in D184.
- **2026-12-16, Batch D185 (S3 intermediate: capacity-reusing
  journal restores; re-measured, gate still OFF)**: `ZoneUndo::
  rollback_to` is now swap-restore (live zone takes the snapshot
  by swap — zero allocation on the live side; journal slot
  restored via `clone_from` reusing its container buffers);
  `GameStateMiscSnapshot::restore` and `PlayerMiscSnapshot::
  restore` convert per field to `clone_from` (Vec/String/SmallVec
  buffer reuse); `GameModifiers` gains `clone_from_reset`
  (HashMap clear+extend retains buckets) wired into
  `GameStateUndo`'s mods restore. Equivalence harness green
  (sibling-mark semantics preserved under swap). Re-measured on
  the D162 harness (v17, deck 10003, 6 games/arm, interleaved):
  **identical_games=true**, delta +2.4 s (+1.7%) vs the D162
  snapshot wiring's +15% point estimate — improved but still
  inside the ±12% noise band, so per the pre-set criterion the
  `fast_journal` gate remains opt-in/OFF. Checkpoint-side costs
  (one full snapshot clone per decision + slot clone_from per
  rollback) roughly match pooled `clone_from` economics on this
  loop; flipping production remains unjustified without a
  >±12% result. Suite: 6144 passed / 0 failed (w158).
- **2026-12-16, Batch D181 (simplification X15 = audit W7: Q326
  typed arm implemented)**: parser now emits typed
  `baton_discount_bonus` on `play_baton_touch` gained effects
  (regex `コストに(\d+)足した` in `_enrich_gain_abilities`);
  `AbilityEffect` gains the `Option<u8>` field (EffectFilter,
  mirroring `operation`) with JSON decode, `filter_u8_getter`
  accessor, regenerated bytecode decoder (3-line gen diff) and
  generic encoder carry-through. The constant-cost pass's Q326
  text-sniff replaced by the typed field (bonus value now
  data-driven; log prints the actual bonus). Corpus golden diff
  verified surgical: exactly one gained node (PL!-bp8-003 family)
  carries `baton_discount_bonus=1`; sha `96ed930a…` →
  `f5f446ee…` (1143 abilities, stamps aside). Behavior-identical
  by construction (typed 1 replaces hardcoded 1 on the sole
  carrier), so no arena A/B was needed beyond the oracle.
  Gates: python parser tests 64/64, full suite 6143 passed
  (w154, zero warnings), bytecode↔JSON oracle passed. The
  sequential-leaf second-pass dedup half of W7 remains open
  (cost pass already shares `collect_constant_sequential_leaves`).
