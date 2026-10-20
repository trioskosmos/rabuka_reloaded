# Findings ledger (canonical)

**This is the single place to record and track defects.** Do not start a new
numbered family (`D#`, `F#`, `A#`, `PE#`, edge-case handover numbers, …) — add a
row to the **OPEN** table below, or close one. Detail docs are history; **status
lives here.**

Conventions:
- One row per defect. `ID` keeps the legacy label so old references still resolve.
- `Status`: `OPEN` · `MITIGATED` (engine works around a parse/runtime artifact) ·
  `FIXED` (with date) · `NON-DEFECT`/`DATA`/`COVERED` (recorded negative).
- `Where` points at long-form detail when it still exists. Otherwise the write-up
  is in `git log` / the fixing commit.

---

## OPEN

| ID | Summary | Card / site | Status | Where |
|----|---------|-------------|--------|-------|
| **D10** | Value list 「10,20,30,40,50のいずれか」 narrowed to a scalar + `cost_total` | `PL!SP-bp1-003-*` 嵐千砂都 | **MITIGATED** — engine `values` path returns before `evaluate_cost_total`; tests pin 10/20 pass, 8/12 fail | §Open detail |
| **F2** | `sequential`: one concept, 37 producers. Highest regression risk; needs a golden diff before unifying | `parser.py` | **FIXED (2026-10-19)** — one assembly point: `make_sequential(result, legs, *, condition, extras)` is now the only place a `sequential` node is built (24 producers migrated; the parent-field policy is written there — structural fields + `extras`, and a parent `condition` owns the whole-sequence gate with duplicate leg gates dropped). Golden diff 0. The ordering invariant is checked, not assumed: `tests/test_rule_shadowing.py` instruments the real dispatch surface (1558 texts) and re-dispatches every multi-matched text with the tied rules rotated; on the one real overlap the raw rules disagree but the full pipeline equalizes them. The last deferred cleanup is closed: the build-time dedupe could not see `PL!SP-pb2-000-DUO` ab#1's duplicate parent+leg gate because `_try_per_unit` copies the wrapper condition into each leg AFTER the builder runs (to satisfy the per-unit contract). The policy is factored into `_dedupe_sequential_leg_conditions`, called by `make_sequential` AND by `_dedupe_sequential_leg_conditions_tree` over the finished tree in `_normalize_parsed_effect`; golden diff is exactly the two redundant leg gates (metadata aside), and the 'no baton touch → no draw' negative test pins that the parent gate alone gates the sequence | `PARSER_CONSOLIDATION_SWEEP.md` §F2 |
| **F3** | The reveal-and-take mechanic has four different output shapes | `parser.py` | **PARTIAL (2026-10-19)** — look_and_select family unified: one leg builder (`_build_reveal_leg`) + one filter extraction (`_extract_select_card_filters`); the reveal leg's private inline extraction (the A1 defect generator) is deleted; the two reveal-until sequentials share one rest-to-discard node (`_rest_to_discard_node`); an OR ability-filter pair now supersedes the single `ability_filter` (the engine ANDs them — util.rs — so PL!-bp6-002-P/R's 「か常時能力を持つ」 half was unreachable). Corpus diff: 0. Remaining: the two sequential shapes (1 card each) and the flag-vs-node encoding choice | `PARSER_CONSOLIDATION_SWEEP.md` §F3 |
| **F5** | Cost comparison: one concept, four implementations, two operator vocabularies. Latent (divergent forms appear on 0 cards) | `parser.py` | **FIXED** — one `extract_cost_comparison` (value/operator/is_original/range) now backs `extract_cost_limit`, `extract_cost_limit_with_operator`, `extract_cost_range` and the inline regex; vocab unified (`>= <= > <`, bare `コストN` = `=`). Corpus diff: 2 nodes, both benign (`==`→`=`, both decode to `Eq`; one redundant operator on a score comparison) | `PARSER_CONSOLIDATION_SWEEP.md` §F5 |
| **F6** | Count extraction: two implementations that disagree (`_count_from_cards` default `1` for 人-counts). Latent | `parser.py` | **FIXED** — `_count_from_cards` delegates to `extract_count` (preserves the historical default when unstated); duplicate `(\d+)枚` regex removed, output-neutral (corpus diff 0) | `PARSER_CONSOLIDATION_SWEEP.md` §F6 |
| **G1** | `group_names` set at 25 `extract_all_groups` call sites; fold into the F1 one-place treatment | `parser.py` | **FIXED (2026-10-19)** — select-pool legs now have ONE source: `_enrich_card_pool_filters` reads the leg's **own** text (own-text-only, because a group in an ancestor's prose can be the CONDITION's scope, not the take's filter — measured first: own-text reading reproduces all 33 builder-set values and adds none on group-less legs). `_enrich_from_text`'s group extraction deleted; the hand-built `sel` in `_try_heart_select_reveal` now carries its take-clause text so the central passes can reach it (this restored 『μ's』 on `PL!-bp6-006-P` 西木野真姫). Corpus diff 2 nodes, both toward-better: `PL!-bp6-002-P/R`'s duplicated `["μ's","μ's"]` deduped (same filter, and the context pass dedupes deliberately), and sel's sibling-stamped `text` replaced by its own clause. Condition-scoped extractors keep their own calls — they are not pool filters | `PARSER_CONSOLIDATION_SWEEP.md` ¶Still open |
| **HBH** | `Card::has_blade_heart()` read `blade_heart.is_some()`, so an **empty** `blade_heart: {}` counted as a blade heart. Four parallel live printings (`PL!HS-bp2-022-L＋`, `PL!HS-bp2-024-L＋`, `PL!SP-bp2-025-SRL`, `PL!SP-bp2-026-SRL`) carried `{}` where their `-L` base twins carry `{"b_all": 1}`; card images confirm the printed ALLブレード. So the predicate was *accidentally* right for them, and a naive `is_some()`→non-empty change would have **broken** them (that is the trap this entry hid) | `cards/cards.json`; `core/card/data.rs:1418` | **FIXED (2026-10-19, data)** — the 4 entries are corrected to `{"b_all": 1}` (matching their twins), `cards.bin.z` regenerated, and `yell_all_blade_parallel_live_blocks_the_no_blade_heart_watcher` pins that a yell revealing one is *not* 「ブレードハートを持たない」. `has_blade_heart()`/`has_blade_heart_strict()` deliberately keep `is_some()`: on the corrected corpus `{}` never occurs, and a non-empty test would have inverted these 4. The "true for every live" claim was inaccurate — `special_heart.hearts` is non-empty only for the score/draw lives (Q112) | `PARSER_CONSOLIDATION_SWEEP.md` ¶New open item |
| **H1** | What satisfies 「『R3BIRTH』のメンバーが3人以上いる場合」 | `PL!N-bp7-024-N` | **OPEN** | `EDGE_CASE_FINDINGS.md` handover #1 |
| **H2** | Q172 first half — possibly covered | `PL!-pb3-026-L` Oh,Love&Peace! | **OPEN?** | `EDGE_CASE_FINDINGS.md` handover #2 |
| **H7** | The inequality scan (assert exact printed amounts, not inequalities) — how to finish it | test corpus | **FIXED (2026-10-19)** — every remaining site the handover listed is now an exact assertion: 愛♡スクリ～ム！ option 2 (1 blade per member, both stages), 渡辺曜&鬼塚夏美&大沢瑠璃乃 ab#2 (1 blade per discarded named card — both tests discard exactly one), Rise Up High! (score exactly +1, 1 blade), 渡辺曜's constant blade (1), 徒町小鈴 (TWO printed icons → exactly 2), and the layer-characterization fixture (1 heart03). The two false-positive classes the handover named (a `>` inside a negation; a scaling amount) were left alone as documented | `EDGE_CASE_FINDINGS.md` handover #7 |
| **H8** | Cost ≤9 bound: harness-blocked | `PL!-bp5-333-P＋` | **OPEN** | `EDGE_CASE_FINDINGS.md` handover #8 |
| **T3** | Discarded `Result` from `try_*` APIs: mostly benign, one systematic risk | `engine/tests` | **FIXED (2026-10-19)** — every `let _ = game.try_*` site classified against the rule "a positive test asserts the Ok": **4 converted to `.expect(..)`** (two optional-cost DECLINES — the following assertions held whether or not the decline was honoured; two positive activations), and one test (`yoshi_no_other_aqours_no_target`) turned out to be **vacuous** — the card is CENTER-only, the test staged her at LEFT, activation was refused, and the only assertion was true regardless; rewritten to activate at center and pin the cost payment. The remainder are documented deliberate choices (smoke test; cost refusals asserted through observable state; an expected-refusal play whose neighbouring assertion pins the refusal) | `ENGINE_AUDIT_FINDINGS.md` §4.4 |
| **PEK** | `peek()` dangling-reference pattern is not made unrepresentable | engine | **OPEN (audit)** | `ENGINE_AUDIT_FINDINGS.md` §2.7, §5.6 |
| **PED** | Dead `GameState`/`AbilityQueueEntry` fields (`recently_moved_from_zone`, `trigger_type`/`player_id` strings, `entry_snapshot_last_energy_placed_by_player()`) need a reader audit before removal | engine | **FIXED (2026-10-20)** — reader audit done in the §1.2 order (serialised? iterated order-dependently? projected by display?): `entry_snapshot_last_energy_placed_by_player()` and its sibling `_by_effect()` had ZERO callers and were deleted. `recently_moved_from_zone` is projected by display (`GameStateModal.js:267/629` read the snapshot field), so it stays — its per-movement `String` allocation was already fixed by the compare-before-assign write pattern (EF6). `AbilityQueueEntry.trigger_type`/`player_id` are no longer `String` (typed `AbilityTrigger`/`PlayerId` with real readers: ability-id index, bot observation, debug JSON) — that part of the entry was stale | `ENGINE_AUDIT_FINDINGS.md` §5 |
| **PEP** | Perf gate lacks the two cheap preconditions (no commits since baseline; diff does not touch rules code) | CI | **OPEN (audit)** | `ENGINE_AUDIT_FINDINGS.md` §5.5 |
| **PE01–PE20** | Parser↔engine representation comparison (zone lossiness, unknown-value policy, alias→Custom, round-trip fidelity, …). Untriaged into this ledger | pipeline | **OPEN (see doc)** | `PARSER_ENGINE_COMPARISON.md` |

---

## CLOSED

`FIXED` means the parse/engine matches the printed text and a behavioural test
pins it; the write-up (if any) is in the named doc or the fixing commit.

| ID | Summary | Closure | Where |
|----|---------|---------|-------|
| D1 | 松浦果南 inverted restriction target | **FIXED** — parse `target: "self"`; Q274/Q275 Rust tests (re-verified 2026-10-19) | `forced_self_wait_excludes_immune_q275_test.rs` |
| D2 | 「すべて」 became a hard `count: 3` | **FIXED** — followup carries `all: true`, no stray `count` | git history |
| D3 | OR of two payment options as a mandatory sequence | **FIXED 2026-10-02** | `engine/.../pb2_kidou_additional_cost_..._test.rs` |
| D4 | Effect inherits its condition's area/characters | **FIXED** — no `position`/`characters` on the effect node | git history |
| D5 | Two card-property filters OR-ed into one node | **NON-DEFECT** — the single node is behaviourally two branches: `card_matches_heart_colors` uses `base_heart` for members / `need_heart` for lives, and `heart_count_for_threshold` uses `max(base, need)`; lives carry no `base_heart`, so the claimed cross-source pass is impossible. Pinned per branch (take + below-threshold) | `d5_diamond_heart04_two_branches_pl_s_pb1_013_n_test.rs` |
| D6 | `代わりに` alternative loses `card_property` | **FIXED** — carries `card_property: "has_score_icon"` | git history |
| D8 | Activation-cost reduction emitted as an effect step | **NON-DEFECT (representation)** — the engine deliberately reads the per-unit `modify_cost` node from the effect at cost time (`resolver.rs:1528`), and the leftover node is inert (`execute_modify_cost` reads `value`, absent → 0, `effects/cost.rs:103`). Reduction pinned by `strict_pb1007_*` | `strict_engine_bug_expected_fail_test.rs` |
| D7 | OR branches 2/3 lose zone/owner/card type | **FIXED** — all branches carry `location`/`target`/`card_type` | git history |
| D9 | Duplicated cost reduction | **FIXED** — single `cost_reduction_per_group` on cost | git history |
| D11 | left/right side string position | **NON-DEFECT (2026-10-17)** — every consumer splits on `,` | git history |
| D12 | SUNNY DAY SONG leaked duration | **FIXED 2026-10-17** | `test_d12_*` |
| D13 | Sayaka cap only on heart leg, not cost leg | **FIXED 2026-10-15** | `energy_and_member_under_test.rs` |
| D14 | cost-copy applies to every matching stage member | **FIXED 2026-10-15 (engine)** | `hard_tier_cards_cost_copy_..._test.rs` |
| D15 | conditional 常時 self-reductions paid unconditionally / double-counted | **FIXED 2026-10-16 (engine)** | `conditional_self_reduction_payment_test.rs` |
| D16 | success-zone cost INCREASE charged when deploying | **FIXED 2026-10-16 (engine)** | `success_zone_stage_cost_deploy_energy_test.rs` |
| D17 | 「1人」 cost boost hits the whole group | **FIXED 2026-10-17** | `test_d17_*`; `..._live_start_optional_unit_discard_draw_unit_cost_gain_test.rs` |
| D18 | 「グループ名が異なる」 read as card-name distinct | **FIXED 2026-10-17 (latent)** | `test_d18_*`; `mia_bp5_011_group_distinct_live_two_to_hand_test.rs` |
| D19 | 「AとBを加える」 split stamped `max` falsely | **FIXED 2026-10-17** | `test_d19_typed_card_split_inherits_parent_max_flag` |
| D20 | opponent-member wait by own effect not a state-change trigger | **FIXED 2026-10-19** | `opponent_effect_wait_places_bibi_under_self_pl_pb2_011_test.rs` |
| D21 | group-qualified own-effect cause read as a filter on the clause | **FIXED 2026-10-19** | `pb2_activate_bibi_or_two_energy_pl_pb2_015_p_plus_test.rs` |
| H4 | Declining the optional フォーメーションチェンジ destroyed the stage / was not offered | **FIXED (verified 2026-10-19)** — both faults were already repaired in the engine (empty answer on a skippable `position|destination` routed to the decline branch; `handle_general_skip` clears `carried.formation_plan`; `finalize_formation_change` no longer drops unassigned members), and the parse carries `optional: true` on all five cards. This entry stayed OPEN only because the docs were stale. **Decline coverage now exists for all five cards** (Jellyfish, 澁谷かのん, 嵐千砂都, Chance Day, 松浦果南), each asserting the board is byte-identical and `cards_moved_this_turn` is empty — and 果南's also pins that no blade is granted when nothing moved | `live_start_subunit_threshold_formation_test.rs`, `position_change_multi_test.rs`, `group_only_debut_formation_move_subunit_gain_blades_test.rs` |
| D22 | `PL!N-bp3-011-P/R` ミア・テイラー's three-gate blade gain was unconditional (both legs fired for every member, even with none on stage) | **FIXED 2026-10-19** — the gates parse as `comparison_condition` + `reference_card: previous_selected` + `comparison_target: self` (`hearts`/`cost`/`blade`); the engine evaluates them against the chosen card (`ComparisonType::Hearts/Blade` added — an unknown comparison_type silently decoded as `Score`, which is how this hid); sequential legs now receive the selection; the third leg's two alternatives are one `or_condition`; the gain is self-targeted; 「「X」以外」 now emits `exclude_characters` (the select had NO candidate). Four fixture-pinned tests assert the printed 1/1/0/0 | `mia_debut_three_gates_shared_heart_cost_blade_test.rs`, `parser_issues_e2e_part3_test.rs` |
| D23 | `PL!HS-pb1-005` 徒町小鈴 — the elliptical `選んだ数以下の場合` branch lost `comparison_type`/`location`/`card_type`, so a revealed **non-member** (ライブ) satisfied `cost(0) <= N` and wrongly granted 2 blades, violating the printed 「(公開したカードがメンバーカード以外の場合、何も起こらない。)」. First behavioural coverage of `select_number` | **FIXED (2026-10-19)** — new `_selected_number_condition` emits `{comparison_type: cost, location: revealed_cards, card_type: member_card, operator: <=/>=, no count}` (the compound `…で、かつ…` form stays with `_try_compound`); the engine's `cost`+`revealed_cards` path now falls back to `moved_cards` when a preceding branch already moved the card to hand (so the same card's cost is still read), and the existing revealed-cards guard (`comparison.rs:278`) fails the non-member case. 4 tests: ≥N→hand, <N→stays+2 blades, ==N→both, non-member→nothing | `kosuzu_select_number_reveal_pl_hs_pb1_005_test.rs` |
| A1 | 「heart04を2つ以上持つ」 count dropped | **FIXED (parser)** | git history |
| A2 | 「スコア6以上のライブカード」 filter dropped | **FIXED (parser)** | git history |
| B1 | A1's only test passed for the wrong reason | **FIXED** | git history |
| C1 | `PL!N-bp4-028-L` never pinned 5 distinct names | **FIXED** — engine already correct | git history |
| C2 | `PL!-pb2-038-L` non-stackable tested in one zone | **FIXED** — engine already correct | git history |
| C3 | `PL!S-bp3-008-R` bound never staged at 6 | **FIXED** — engine already correct | git history |
| AD1 | Formation-change area capacity | **MISDIAGNOSED** — enforced by `planned_zones`, already tested | git history |
| AD2 | `exclude_self: true` on 5 whole-stage formation changes | **FIXED (parser)** | git history |
| F1 | `exclude_self`: nine extraction sites, 5/7 disagreed | **FIXED** — one answer | `PARSER_CONSOLIDATION_SWEEP.md` §Done |
| F4 | Filter enrichment opt-in per builder | **FIXED** — one central enrichment walk | `PARSER_CONSOLIDATION_SWEEP.md` §Done |
| H3 | `PL!-bp4-018-N` `<=`→`<` rewrite | **COVERED — do not redo** | `EDGE_CASE_FINDINGS.md` handover #3 |
| H5 | `PL!S-bp7-003-P` inverted restriction target | **= D1, FIXED** (duplicate ID, collapsed) | see D1 |
| H6 | 13 phantom card entries (byte-exact `card_no` duplicates) | **DATA — recorded, not changed** | `EDGE_CASE_FINDINGS.md` handover #6 |
| EF4 | `available_areas` rebuilt per action | **FIXED** — one `Arc` per hand card | `ENGINE_AUDIT_FINDINGS.md` header |
| EF5 | build "does not compile" | **FIXED** (re-verified 2026-10-05) | `ENGINE_AUDIT_FINDINGS.md` header |
| EF6 | `recently_moved_from_zone` allocates per movement | **FIXED** — writers compare before assigning | `ENGINE_AUDIT_FINDINGS.md` header |
| ET1 | inverted guard, test cannot fail | **FIXED** — `drain_choices_strict` | `ENGINE_AUDIT_FINDINGS.md` header |
| ET2 | assertion restates a precondition | **FIXED** | `ENGINE_AUDIT_FINDINGS.md` header |

---

## Open detail

### D10 — a value list narrowed by a scalar
`PL!SP-bp1-003-*` 嵐千砂都: 「コストの合計が、**10、20、30、40、50のいずれか**の場合」 parses to
`values: [10,20,30,40,50]` **and** `count: 10, cost_total: 10`. The list is correct; the scalar
narrows it. **Mitigated**: an engine keying on `values` (not `cost_total`) returns first, so 10/20
pass and 8/12 fail (`comparison.rs:135-170`), pinned by tests. Parse artifact remains.
