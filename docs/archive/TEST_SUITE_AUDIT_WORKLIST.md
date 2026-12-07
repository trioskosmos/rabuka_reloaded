# Rust test suite audit — working checklist

Source: data-backed audit of `engine/tests/` (987 files, ~4,928 `#[test]` fns, ~213k LOC).
Mark items off **only after** the full gate is green (`cargo test --test run_all` +
`py -3 cards/refresh.py --check`). Every completed item names its commit.

## Baseline (measured)
- [x] 900/900 cards referenced, 1093/1093 abilities referenced (L0 saturated)
- [x] 0 `no_assert`, `no_drive`, `placeholder`, `blind_phase_stepping`,
      `duplicate_stage_id`, `unpinned_similar_cards`
- NOTE: "347/347 QA rulings covered" counts incidental mentions — real ruling
  status is in `docs/QA_TRIAGE_Q283_Q347.md` (several remain partial/open).

## 3. Test quality debt — quick wins
- [x] `unresolvable_card_id`: `PL!S-bp7-005-R` → real `PL!S-bp7-005-R＋` + identity pin
- [x] `drain_zero_may_decline` unstated (`promo_and_bp_edges_test.rs`, bp3-010)
- [x] `pendency_only` ×2 (`chosen_color_transform_live_start_test.rs`,
      `s_cl1_005_look_top_optional_deck_bottom_test.rs`) — both now state prompt kind
- [x] `assert_only_negative` (`ver109_bp08_test.rs` maki gate) — added positive control
- [x] `count_inequality_only` ×2 (`performance_snapshot_audit_test.rs` exact effect text,
      `ability_vm_tests.rs` exact table coverage)
- [x] `SOFT_GUARD_BASELINE.json` → **0 sites** (both guards replaced with strict dispatch;
      baseline emptied)
- [x] `NAME_MISMATCH_BASELINE.json` → **0 sites** — detector fixed (it only looked
      at the first assertion; a precondition denial followed by a positive assert
      was a false positive). The 3 genuine survivors got positive restatements.
- [x] `DEFECT_NAME_BASELINE.json` → **0 sites** — 2 "vacuous" names renamed to
      describe their actual boundary test; one band assertion pinned to its exact value.
- [x] `WRITING_TESTS.md` stale `cargo test --lib` guidance fixed

## Detectors
- [x] Soft-guard/drain-loop ratchets converted from per-file COUNTS to SITE IDENTITIES
      (a fixed site + a new one in the same file no longer cancels out). Verified by
      injecting a guard and observing a `NEW soft guard` failure.
- [x] Site identity uses CONTENT, not line number — an edit above a site used to
      shift its line and make an unchanged site look newly added. And fixed a
      detector flaw where a DENYING first assertion followed by a positive assert
      was flagged as a name mismatch (13 false positives → 3 genuine → 0).
- [x] Stale hardcoded `SMELL_DOCS` prose ("work list is now EMPTY / shrank 61→56")
      removed; live heading count is authoritative.
- [x] Absence-assert detector credited `assert_eq!(x, 0)` but not the same
      assertion with an explanation message. Fixed in `Q_ABSENCE_ASSERT_RE`;
      12 abilities with real negative tests moved off the inflated L1 backlog
      (108→96). Example: `PL!SP-pb2-035` was L1 despite explicitly asserting
      that center/right grant zero blades.

## 4. Prune / deduplicate / merge
- [ ] Hoist duplicated local helpers — **partially done**: the 11 identical
      `fill_decks(game)` bodies (40 fillers per deck) now delegate to
      `helpers::fill_decks_default`. The remaining duplicates are non-identical
      fixtures (10/12/20/30/60-card decks, per-player variants) and need
      case-by-case review rather than a blind replacement.
- [ ] Split mega files — **in progress**: twelve sections of `ver109_bp08_test.rs`
      moved into the sorted `rules/bp08_sections/` directory: Stay, 東條 希,
      矢澤にこ (DISTINCT cost), 日野下花帆, 虹色Passions, 西木野真姫 (self-cost),
      小泉花陽 (own-yell scope), 南ことり (wait self), 村野さやか (cost ≥25),
      大沢瑠璃乃 (cheaper baton touch), 桜坂しずく (look 5 / bladeless filter),
      桂城 泉 (score≤3 live recovery). All of wave 7 (29–35) is now out.
      Shared wave-7 fixtures now live in `bp08_sections/common.rs`. Split files
      that reach their card through `super::common::*` need a literal identity
      pin in the helper body or the inventory loses direct attribution.
      Remaining: sections 36–37 of `ver109_bp08_test.rs`,
      `real_card_phase_walkthrough…`, and `parser_issues_e2e{,_part2,_part3}`.
- [x] Merged both remaining `_test`/`_edges_test` pairs (heart03 cost boundary,
      Yoshiko cost+2 deploy) into their base files; build.rs regenerated the
      module tree and all gates stay green.
- [x] Retired the `abilities/{unreferenced,bp08_ungated,fuzz_gap}` buckets —
      their remaining files moved into `abilities/per_card/` and `abilities/bp08/`;
      `build.rs` regenerated the module tree and the suite stays green.
      (The bulk of the original 130 moves happened in earlier batches.)
- [x] Pruned the remaining per-rarity loops: bp5-003 P/AR, bp6-008 R/P,
      bp5-010 P/AR, pb2-002 PP/R, sd1-026 SD/SRL, and the interleaved deck
      cycle that used two printings of bp3-012 as "different" cards. All now
      drive one base number; print resolution stays in
      `card_id_lookup_determinism_test.rs`.

## 5. Real coverage gaps
- [x] **0 L1/L1+choice abilities remain** (down from 108): all 1097 abilities
      are now L2 or L2+choice — referenced, asserting, with a credited negative.
      A detector fix credits helpers that reach a card
      through a file-level `const ...: &str = "..."` binding — the docstring
      already promised this, but the helper check only looked for literals.
      43 abilities (e.g. `PL!-bp8-004`, whose test literally is named
      `..._a_blade_heart_member_is_not_a_legal_cost`) were being undercounted.
      Earlier fixes (message-bearing and nested-comma
      absence assertions), identity pins for `PL!S-bp5-002` / `PL!SP-bp4-006`
      whose negatives were two helpers deep, explicit zero assertions for
      bp8-007, N-bp8-025, HS-bp8-002, N-bp7-025, an empty-deck boundary for
      N-bp8-012, and if/else-shaped gate pins in `gate_boundaries_test.rs`.
      The last nine gained real tests: a COMPASS cost-floor negative, direct
      identity pins for pb2-029 / bp8-030 / b9-014, and 8 tests in
      `abilities/per_card/per_card_boundaries_test.rs` for the three abilities
      that had only been "covered" as fuzz-test discard fodder plus Keke's
      cost-11 look gate. 1097/1097 abilities are referenced.
- [x] 0 abilities with `direct_test_count == 0` (was 45; 30 were buried in
      `ver109_bp08_test.rs`). The const-bound-helper attribution fix credits
      tests that reach their card through a file-level `const` binding.
- [x] `PL!-bp8-003` gain_ability lifecycle revocation — covered by Q326 baton-price tests
      (the +1 grant is withdrawn when the source stops being waited)
- [x] 9 `look_and_select` + `discard_remaining` `heart_colors` stranding risks —
      inventory now reports `specific_requirements.thin_idxs == []` (0/167 thin).
- [x] Multi-ability combo coverage — added `multi_ability_force_chain_test.rs`
      (7 tests): ONE recorded cause fans out to every watcher it satisfies and
      to none it does not. Covers a BiBi-caused opponent wait → Maki's draw +
      pb2-011's under-placement + pb2-015's choice (and the non-BiBi cause that
      fires only the two own-effect watchers); effect-placed energy → three
      energy watchers, split by own-/opponent-effect scope; and an effect-driven
      area move firing only the watcher on the card that actually moved.
      Not exhaustive across all 37 multi-ability cards, but the force-chain
      pattern is now pinned and no gate remains open here.
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. First mega-file split:
  Stay section moved to `ver109_bp08_stay_test.rs`.
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Sorted four BP08 sections
  into `rules/bp08_sections/` (stay, nozomi, nico, hanaho); no test lost.
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Fifth sorted section:
  虹色Passions (nijiiro_test.rs) moved out of the BP08 mega-file.
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Two more sorted sections:
  西木野真姫 self-cost (maki_test.rs) and 小泉花陽 own-yell scope
  (hanayo_yell_test.rs).
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Two more sorted sections
  (南ことり + 村野さやか) with shared `bp08_sections/common.rs`; literal identity
  pins restored direct attribution so L1/L1+choice stayed 0.
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Tenth sorted section:
  大沢瑠璃乃 cheaper-baton recovery (rurino_test.rs).
- 2026-11-26: 5009 passed / 0 failed; 7/7 gates PASS. Eleventh sorted section:
  桜坂しずく bladeless-filter look (shizuku_test.rs).
- 2026-11-26: 5009 passed / 0 failed; 7/7 gates PASS. Twelfth sorted section:
  桂城 泉 score≤3 recovery (izumi_test.rs); wave 7 fully extracted.
- [x] Non-ability subsystem unit tests: `turn/` already had choice-resume and
      mulligan tests; added `replay_observer_tests` (3), `choice_renderer_tests`
      (4, with a mock `PlatformUi`) and `subsystem_alloc_timer_tests` (2, pool
      allocator bin boundaries + timer scope). Bot tests were REMOVED in a prior
      pruning pass per user.
- [x] Lifecycle coverage: 0/19 stateful-registration abilities missing a transition
      (was 4/19). Added revocation tests for bp8-003, pb2-005, N-bp8-031 and
      LL-bp8-001 (registration + generated-action surface); the detector now
      recognises the real `clear_gained_abilities_for_card` API name.

## 6. Drain-loop burn-down
- [x] `DRAIN_LOOP_BASELINE.json`: **0 sites / 0 files** (from 345/154) — all 345
      blind drains cleared. Replaced `while has_pending_choice() { select([0]) }`
      with `drain_choices_strict` (no prompt expected), `drain_choices_taking`
      (named allow-list, first option per prompt kind), or the `assert_choice_kind`
      gate inside guard-based loops. The empty baseline now acts as a ban: any
      new blind drain is a ratchet violation.

## Verification log
- 2026-11-25: 4920 passed / 0 failed; 7/7 gates PASS. All 7 quick-win smells cleared;
  SOFT_GUARD / NAME_MISMATCH / DEFECT_NAME / DEFERRAL baselines all at 0.
- 2026-11-25: 4924 passed / 0 failed; 7/7 gates PASS. 4 more L1→L2 boundary pins.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 3 more BP08 boundary pins
  (hs-bp8-013, hs-bp8-016, pb8-008). All added under abilities/bp08_ungated/.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 27 blind-drain sites cleared
  (17 in q236/q237 file, 10 in umi reveal file) by strict no-prompt assertions.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 19 more blind-drain sites
  (10 debut-group-live, 9 hard-tier per-card) via strict dispatch; baseline 318→299.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 15 more blind-drain sites
  (8+7 paired center-wait-discard files) via strict SelectCard dispatch; baseline 299→284.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 16 more blind-drain sites
  (8 double-baton, 8 mebius) via strict Choice dispatch; baseline 284→268.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 11 more blind-drain sites
  (6 Edelied, 5 Q203/Q204/Q218) via strict Choice dispatch; baseline 268→257.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 5 more blind-drain sites
  (SUNNY DAY SONG branch file) via strict Choice dispatch; baseline 257→252.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 22 more blind-drain sites
  (positionability 5, abilityless-cost 5, zone-change-gate 4, wait-activation 4,
  energy-return-score 4) via strict Choice dispatch; baseline 252→230.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 66 more blind-drain sites
  (29 files, uniform `[0]` bodies) via evidence-based `drain_choices_taking`
  / `drain_choices_strict`; baseline 230→164.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. 75 more blind-drain sites
  (51 files) — guard-based loops gained the new `assert_choice_kind` gate and
  uniform loops moved to named strict drains; baseline 164→89.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. Final 89 blind-drain sites
  cleared (guard loops + one-line loops + a doc-comment false positive);
  DRAIN_LOOP_BASELINE.json is empty — the ratchet is now a ban.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. Fixed the message-bearing
  absence-assert detector; L1 backlog 108→96 with no test edits.
- 2026-11-25: 4927 passed / 0 failed; 7/7 gates PASS. Fixed nested-comma absence
  assertions and pinned four real negative boundaries; backlog 96→76, pure
  L1 count 2→0.
- 2026-11-25: 4928 passed / 0 failed; 7/7 gates PASS. Added the N-bp8-012
  empty-deck negative and explicit if/else gate assertions; L1+choice 76→74.
- 2026-11-25: 4930 passed / 0 failed; 7/7 gates PASS. Added declined-reveal and
  occupied-live-zone negatives for N-bp8-018 / N-bp8-021; L1+choice 74→72.
- 2026-11-25: 4930 passed / 0 failed; 7/7 gates PASS. Fixed const-bound helper
  attribution (the documented promise) — L1+choice 72→29 without test edits.
- 2026-11-25: 4931 passed / 0 failed; 7/7 gates PASS. Added the non-虹ヶ咲
  baton-arriver negative for N-bp7-019; L1+choice 29→28.
- 2026-11-25: 4940 passed / 0 failed; 7/7 gates PASS. **Engine fix:**
  `ability/effects/look.rs` now applies the effect-level `ability_filter`
  (parsed as `no_ability_type` on 黒澤ダイヤ ab#0) to the candidate pool and
  to the choice's `filtered_indices`; previously the printed 「能力を持たない」
  clause was silently ignored and the first live in the zone was offered.
  Also added declined-cost / wrong-character / pay-nothing negatives and two
  more absence-detector span fixes; L1+choice 28→13.
- 2026-11-26: 4952 passed / 0 failed; 7/7 gates PASS. **New PR cards:** 12 new
  cards (4 with new abilities) added to `cards.json`; regenerated the card blob
  and abilities bytecode, fetched 12 missing images, and added 8 behavioral
  tests (both sides of every printed gate) in
  `abilities/new_pr_cards/promo_pr_abilities_test.rs`. **Engine/parser fix:**
  PL!N-PR-037's 「ハートの総数が12以上」 was parsed as a deck CARD count — the
  parser now marks it `aggregate=total` and `location.rs` sums the base_heart
  of `moved_cards` (the two cards placed by the optional cost). Coverage is
  1097/1097 abilities, L1+choice 13→9.
- 2026-11-26: 4963 passed / 0 failed; 7/7 gates PASS. Replaced fuzz-only
  "coverage" with 8 real boundary tests, pinned the last three direct=0
  abilities, and added the COMPASS cost-floor negative. **L1 and L1+choice
  are both 0** — 998 L2+choice + 98 L2, 1097/1097 referenced.
- 2026-11-26: 4966 passed / 0 failed; 7/7 gates PASS. Added revocation and
  action-surface tests for the last four lifecycle gaps; 0/19 missing transitions.
- 2026-11-26: 4966 passed / 0 failed; 7/7 gates PASS. Retired the last three
  catch-all test buckets into the mechanic taxonomy; no coverage lost.
- 2026-11-26: 4965 passed / 0 failed; 7/7 gates PASS. Pruned the last redundant
  rarity-print loops and one interleaved deck that counted two printings as
  distinct cards; 1097/1097 abilities still referenced.
- 2026-11-26: 4992 passed / 0 failed; 7/7 gates PASS (after the QA final wave
  and engine refactors in 2e16d75b..5d3c2b19). Synced
  `docs/QA_TRIAGE_Q283_Q347.md`: Q330/Q336/Q341 are HARD (behavioral tests +
  engine fixes), Q287 remains PARTIAL; corrected the moved fuzz-gap test path.
- 2026-11-26: 5001 passed / 0 failed; 7/7 gates PASS. Hoisted 11 duplicate
  `fill_decks` bodies, merged the last two `_test`/`_edges_test` pairs, and
  added 9 subsystem unit tests (replay, choice renderer, pool allocator, timer).
- 2026-11-26: 5008 passed / 0 failed; 7/7 gates PASS. Added 7 multi-ability
  force-chain tests: one cause, every dependent watcher, with cause-scope
  negatives.
- 2026-11-26: 4992 passed / 0 failed; 7/7 gates PASS. Merged the last two
  `_test`/`_edges_test` pairs; no test lost.
