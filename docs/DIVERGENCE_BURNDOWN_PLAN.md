# Divergence burndown plan (Stage 3)

> **Owner directive (2026-12-29):** this file is a **diagnostic atlas**, not a
> work queue. Do not inspect individual abilities or apply per-card patches
> from its clusters. [C_PORT_MASTER_PLAN.md §1.0](C_PORT_MASTER_PLAN.md) binds
> the active work to the big C rewrite (one owned serializable continuation
> value per resolution; delete the raw-pointer keepalive/pin/GC machinery).
> Divergences are the ratchet measured *after* each rewrite slice, not the
> driver of it.

Measured snapshot: `traces_pass9` (5,999 traces), C host AST replay `report_dyn2`
on HEAD `cc3c6e8c` (dynamic state-ledger refactor `0f4ec81d` + `cc3c6e8c`,
PR023 yell-gate fix included):

| Status | Traces |
|---|---:|
| PASS | 5,106 |
| DIVERGED | 199 |
| PARTIAL | 217 |
| SETUP_ONLY | 477 |

Metric totals: `actions_fail` 288, `ar_mismatch` 16, `sync_bad` 16,
`checks_fail` 6, `blocked_steps` 440, `resyncs` 730. Wave 1 flipped 34 traces
DIVERGED→PASS with 0 regressions (`report_wave1_main`: 5,102 / 203 / 217 / 477);
`5d7f15ee` flipped 3 more (two `kidou_bp5_111_sunny...`, one
`tomari_sp_bp7_022...`); `0f4ec81d` flipped PR023, all with 0 regressions.
Baseline `report_trackF`: 5,068 / 237 / 217 / 477, `actions_fail` 372,
`ar_mismatch` 18, `resyncs` 814.

**Hidden-state gap in trace v2:** 40 of the 199 DIVERGED traces contain a
`SYNC` after a traced action. Several are not engine bugs: `SYNC` imports
visible state but not hidden ledgers (`temp_effects`, `mods.recolour`,
per-colour performance snapshots, `yell_occurred`), so expiry/recolour/surplus
effects cannot be replayed (q353 x3, Chisato blade expiry, Circle of Love x4).
These belong to trace-contract v3 export/import, not per-card C branches. See
[ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md).

This plan joins the 237 DIVERGED traces in
`.../rb_trace_parity/report_trackD/semantic_analysis.json` (`card_ability_clusters`,
`top_problems`, `feature_fail_rates`) with `cards/abilities.json`
(`unique_abilities[*].cards` -> `card_no` + `ab#N` -> unique ability `uid`).

## 1. What the 237 divergences are

- **235/237 traces attribute to 117 distinct `abilities.json` unique abilities**
  across 153 card/ability clusters after the Wave 0 attribution fix
  (`report_wave0`: failing-block breadcrumbs, op-line card ids, and nearest
  `# RESOLVE` fallback). The original `report_trackD` attribution left 53/237
  traces without an ability because `A select`/`A pass`/`A play` breadcrumbs use
  `card=-`; those now join through the nearest preceding `# RESOLVE` or the op
  card id. Average ~2.0 diverged traces per unique ability; many abilities print
  on several cards, so fixing one unique ability pays across all its printings.
- **32 clusters / 43 traces still have `ab_idx=None`** (mostly `A play` /
  `A activate` where only the played card id is available, and the card's
  ability index cannot be recovered from the op line), and **2/237 traces remain
  truly unattributed** (a phase-mismatch after `A pass` with no resolve lines,
  and an `R recalc` cost mismatch with no resolve lines). Remaining recalcs and
  constant-ability failures now attach to their constant ability (e.g.
  `PL!N-bp7-007-R＋` ab#1, 3 `R recalc` heart-recolour traces).
- **Prompt/answer boundary dominates:** first failing op is `A select` (104) or
  `A resume` (31) = 135/237 (57%). Keyed semantic classes are
  `prompt_mismatch` 76 + `prompt_options_mismatch` 41 = 117/237 (49%), followed by
  `reveal_mismatch` 11, `mod_score_mismatch` 11, `mod_blade_mismatch` 10,
  `energy_mismatch` 10, `mod_heart_mismatch` 9, `orientation_mismatch` 8.
- **The AST shape is mostly one-off; capability templates repeat.** The largest
  identical action-tree groups are small (4-5 abilities / 7-8 traces), so work
  packages are defined by shared capability/filter/answer mechanics, not by exact
  tree equality.

Highest-impact single unique abilities (attributed diverged traces):

| uid | Cards / printings | Diverged | Mechanism |
|---:|---|---:|---|
| 125 | `PL!N-bp8-009-R＋` ab#1 (4), `PL!N-bp8-009-P` ab#1 (2) | 6 | live-start: optional deck-bottom->discard, conditional live placement/return |
| 706 | `LL-bp1-001-R＋` ab#1 | 7 | live-start: discard named `characters` hand cards -> `gain_ability` live-total +3 |
| 112 | `PL!N-bp7-007-R＋` ab#1 | 3 | `R recalc`: constant heart-recolour conversion (Q353 family) |
| 908 | `PL!N-bp3-025-L` ab#0 | 4 | live-start: `place_energy_under_member` any-number -> per-unit heart gain |
| 306 | `PL!-bp5-111-R` ab#1 | 4 | activate: discard 1 -> `conditional_on_result` on opponent active -> recover live |
| 568 | `PL!S-bp7-004-P` ab#0 | 4 | debut baton-touch: both players `keep_shuffle_under` select 3 + draw 3 |
| 839 | `PL!HS-bp6-027-L` ab#0 | 4 | auto yell: discard revealed non-blade-heart -> dynamic-count extra yell |
| 957 | `PL!N-bp8-029-L` ab#0 | 4 | live-success: surplus heart02 score per-unit, cap 3, spend all surplus |

Top trace-level feature lift from `feature_fail_rates` (features shared by more
than one ability are the strongest candidate families):

| Feature (abilities.json) | Diverged / traces | Lift | Abilities with it |
|---|---:|---:|---:|
| `extra_key=keep_shuffle_under` | 5 / 10 | 12.66 | 2 |
| `cost:path=deck_bottom->discard` | 7 / 15 | 11.81 | 4 |
| `extra_key=all_moved_heart_colors_included` | 2 / 5 | 10.12 | 1 |
| `cost:path=hand->deck_bottom` | 7 / 18 | 9.84 | 5 |
| `dynamic_count=own_waited_side_blade_total` | 8 / 21 | 9.64 | 2 |
| `extra_key=blade_limit_from_activating_member` | 8 / 21 | 9.64 | 2 |
| `action=transform_heart_colors` | 4 / 12 | 8.44 | 2 |
| `action=grant_blade_heart` | 2 / 6 | 8.44 | 2 |
| `extra_key=min_count` | 6 / 19 | 7.99 | 4 |
| `condition=no_excess_heart` / `extra_key=cost_total_operator` | 3 / 10 | 7.59 | 2 / 2 |
| `extra_key=appearance_source` | 9 / 31 | 7.35 | 9 |
| `extra_key=position_compare` | 12 / 57 | 5.33 | 16 |
| `extra_key=requires_under_card` | 4 / 19 | 5.33 | 4 |
| `action=reduce_live_card_set_limit` | 6 / 29 | 5.24 | 3 |
| `extra_key=need_heart_color` | 6 / 30 | 5.06 | 5 |
| `extra_key=sign` | 8 / 51 | 3.97 | 10 |
| `extra_key=per_unit_heart_colors` | 6 / 39 | 3.89 | 5 |
| `action=restriction` / `extra_key=restriction_type` | 33 / 228 | 3.66 | 51 |

## 2. Similarity families (from `abilities.json` AST + features)

### A. Prompt / selection + filter (largest; ~40-60 traces)

Exact shared trees and near-identical filter variants:

- `move_cards + cost:move_cards` (activate): uid724 `PL!-PR-004-PR` (3),
  uid723 `PL!-PR-003-PR` (1), uid196 `PL!-bp4-002-R＋` (2),
  uid649 `PL!SP-bp5-111-P＋` (2) = 4 abilities / 8 traces. PR-003/PR-004 are the
  same discard-2 -> live-card fetch with a different `need_heart_color` operand.
- `gain_resource + cost:move_cards` (live-start): uid709 `LL-bp2-001-R＋` (3),
  uid717 `LL-bp6-001-R＋` (1), uid383 `PL!N-PR-037-PR` (1),
  uid194 `PL!-bp3-026-L` (1), uid948 `PL!N-bp8-014-N` (1) = 5 abilities / 7 traces.
- `gain_ability + cost:move_cards`: uid706 `LL-bp1-001-R＋` (6) uses the same
  exact-name `characters` + `any_number` hand-discard selection as uid709/uid717.
- `characters` exact-name + `any_number`/discard: uid706 (6), uid709 (3),
  uid717 (1) together 10 traces; `PL!-PR-014-PR` uid725 (3) is the `blind` +
  `picker` opponent-hand variant.
- `max` / `any_number` multi-pick cost+fetch: uid312 `PL!-bp6-005-R` (3),
  uid57 `PL!HS-bp2-002-R＋` (2), uid541 `PL!S-bp2-006-R` (2),
  uid205 `PL!-pb1-031-L` (2), uid834 `PL!HS-bp6-017-N` (2), etc.;
  feature `extra_key=max` covers 7 clusters / 12 diverged.

Shared engine capability: candidate-set generation/filtering (`need_heart_color`,
`cost_limit`/`cost_total`, `characters`, `max`, `any_number`, `blind`/`picker`) plus
typed option emission and answer-time mapping into the continuation.

### B. Look / reveal / ordering + appearance conditions (~30-40 traces)

- `look_and_select`: uid1001 `PL!S-bp6-016-N` (2), uid10 `PL!N-bp1-002-R＋` (1),
  uid608 `PL!S-pb2-015-P＋` (1); broad family 19 abilities / 31 diverged.
- Nested look/reveal: uid463 `PL!N-bp3-028-L` (3), uid207 `PL!-sd1-019-SD` (3;
  40 pass / 8 partial, boundary-sensitive), uid146 `PL!S-bp7-003-R＋` (3),
  uid721 `LL-bp8-001-R＋` (2), uid790 `PL!-sd1-006-SD` (2),
  uid883 `PL!HS-sd1-002-SD` (2).
- Deck-entry appearance (`appearance_source=discard`): uid559 `PL!S-bp6-001-P` (2),
  uid999 `PL!S-bp6-011-N` (2), uid1001 `PL!S-bp6-016-N` (2) = same S-bp6 template;
  feature family 9 abilities / 9 diverged / 31 traces.
- `keep_shuffle_under`: uid568 `PL!S-bp7-004-P` (4), feature 5/10 lift 12.66.

Shared engine capability: look/reveal candidate representation and ordering
(`placement_order=any_order`, `discard_remaining`, `reveal`, `under_member`,
`deck_top`/`deck_bottom`), look continuation, and appearance/deck-entry condition
evaluation.

### C. Conditional-result / optional continuation chains (~25-35 traces)

- `conditional_on_result` / `conditional_on_optional`: 13 abilities / 24 diverged.
- uid125 `PL!N-bp8-009-R＋`/`P` (6): optional deck-bottom discard -> result condition
  on the moved card type -> sequential live-card placement/return.
- uid306 `PL!-bp5-111-R` (4): `change_state` opponent member -> `location_condition`
  result -> recover live.
- uid177 `PL!SP-bp5-005-R＋` (3): main-phase temporal/compound each-time optional
  pay energy -> recover one of the moved cards.
- uid48 `PL!-bp8-005-P` (2), uid883 `PL!HS-sd1-002-SD` (2),
  uid374 `PL!-pb2-018-P＋` (2), uid834 `PL!HS-bp6-017-N` (2),
  uid725 `PL!-PR-014-PR` (3).

Shared engine capability: result-condition evaluation against actually-moved /
selected cards, optional pay/decline handling, and resuming the nested follow-up
without stale route/scratch state.

### D. Modifiers / dynamic counts / per-unit values (~30-45 traces)

- Score/per-unit: uid957 `PL!N-bp8-029-L` (4; `sign`, surplus `heart_02` /2 capped
  at +3, spend all surplus), uid496 `PL!N-bp8-026-L` (3;
  `transform_heart_colors`, `changed_hearts_from_recolour`), uid820
  `PL!HS-bp5-017-L` (2; distinct unit names + pay energy), uid587 `PL!S-pb1-021-L`
  (1; opponent live success), uid323 `PL!-bp8-023-L` (1; reveal `grant_blade_heart`).
- Dynamic counts: uid839 `PL!HS-bp6-027-L` (4; `these_waitroom_placed_count` +
  additional yell), uid603 `PL!S-pb2-011-P＋` (3 attributed / 8 trace-level;
  `own_waited_side_blade_total` + `blade_limit_from_activating_member`).
- Per-unit/heart energy: uid908 `PL!N-bp3-025-L` (4; energy under member -> per
  unit heart gain), uid855 `PL!HS-bp8-020-L` (2; need-heart reduction + restriction
  `anaphora`), uid1054 `PL!S-pb2-042-L` (2; name-distinct wait + activate ability).
- Broad shared condition surface: `restriction_type` 33/228 traces across 51
  abilities; `role/per_unit` and compound/temporal conditions recur across the
  per-unit group.

Shared engine capability: `per_unit.c` / `dynamic_count.c` count resolution (C still
consumes string descriptors while Rust has typed counts), modifier recalculation
and expiry (`R recalc`), restriction registration/invalidation.

### E. Change-state / target filtering / position (~15-25 traces)

- `change_state` exact tree: uid603 `PL!S-pb2-011-P＋` (3), uid559
  `PL!S-bp6-001-P` (2), uid338 `PL!-pb1-012-R` (1); broad family 17 abilities / 30.
- Cost/position/blade filters: uid18 `PL!-bp3-002-R` (2; cost <=4 -> wait),
  uid308 `PL!-bp5-333-R` (2; self wait cost -> opponent cost <=9 wait),
  uid559 (appearance + `position_compare` + cost >=13), uid374 (active up to 3 ->
  draw per active), uid855, uid1054.
- Feature `position_compare` 12/57 (16 abilities), `blade_limit_offset` 9/53
  (6 abilities), `play_baton_touch` 9/51 (10 abilities).

Shared engine capability: target-candidate filter parity (cost/blade/original value/
position/distinct/exclude-self) and orientation transition + delayed restrictions.

### F. Residual / engine-level (2 unattributed + 43 `ab#None` + check/sync/AR)

After Wave 0, 2 traces have no ability attribution at all (phase mismatch after
`A pass`, `R recalc` cost mismatch), and 32 clusters / 43 traces attach to a played
or activated card but have no `ab_idx` (mostly `A play`/`A activate` id-token
fallback, including `PL!-sd1-010-SD` 4, `PL!-pb2-000-DUO` 2, `PL!HS-bp2-004-R` 2,
`PL!N-bp1-002-P` 2, `PL!SP-bp5-111-P＋` 2, `PL!SP-bp7-010-R` 2). Pending-choice
CHECKs (`c_actual=none expected=SelectCard`), sync round-trip failures and AR
mismatches remain represented across these rows and the attributed clusters.
Triage them in Wave 5 after prompt/answer waves 1-3 and modifier Wave 4.

**Known trace-protocol gap (not a card bug):** the 3 `R recalc` traces in
`q353_solitude_rain_constant_hearts_recolour_test` (`q353_later_constant_increase_*`,
`q353_live_end_unwinds_*`, `q353_zero_hearts_at_resolution_*`) fail because the
trace SYNC carries visible `M heart`/`CL` lines but not the hidden
`mods.recolour` conversion ledger (snapshot/shifted source colours). C replay
starts with `n_recolour = 0`, so after the fixture's `add_energy_under` +
`R recalc` the constant-pass shift cannot convert the new `heart02` into
`heart06`. This belongs to the trace-contract v3 hidden/paused-state export and
import (Stage 1/DoD), not a per-card C branch.

## 3. Wave plan

Expected trace counts are **upper-bound estimates and overlap** (one trace may
exercise several families). Recompute the semantic breakdown after each landed
wave; drive on measured `DIVERGED`, `actions_fail`, and `PARTIAL` deltas rather
than adding wave numbers.

| Wave | Package | Target families | Estimated traces | Main C areas |
|---|---|---|---:|---|
| **0** | Attribution + baseline tooling | **Landed in `tools/trace_parity_analysis.py`**: failing-block attribution includes op-line card ids + nearest `# RESOLVE` fallback, and DIVERGED clusters/features use the attributed ability instead of the last trace breadcrumb (`report_wave0`: 235/237 attributed, 153 clusters, 117 unique abilities) | reclassified 53 traces | trace analysis tooling only |
| **1** | Prompt option/candidate contract | **Landed (`ecb1c02b` + `2292bda7`, `report_wave1_main`)**: 34 traces flipped DIVERGED→PASS, 0 regressions (5,102 PASS / 203 DIVERGED / 217 PARTIAL / 477 SETUP_ONLY). Inline activation hand-cost routing, discard partial-repick matching set, reveal/blind reprompt, any_number hand-cost cap/empty-hand/full card filter, partial selection duplicate exclusion. Left open after `5d7f15ee` (which landed the activation energy-cost routing): `PL!S-bp2-006-R` `cost_total` deploy full-stage/auto-leave; `PL!S-PR-048-PR` select-action max reprompt. | 34 landed (was ~40-60) | `src/ability/choice/**`, `cost.c`, `effects/move.c` |
| **2** | Look/reveal/order + appearance | Family B: `look_and_select` placement/discard/under-member, reveal continuation, `appearance_source` deck entry, `keep_shuffle_under` | ~25-35 | `effects/look.c`, `effects/draw.c`, `effects/move.c`, `condition.c`, `choice/choice_reveal.c` |
| **3** | Conditional result/optional chains | Family C: result-condition after move/choice, optional result, nested resume without stale route | ~20-30 | `compound.c`, `choice/choice_resume.c`, `cost.c`, `effects/move.c` |
| **4** | Modifiers / per-unit / dynamic counts | Family D: `per_unit`/`dynamic_count` count resolution, `sign`, heart recolour, restrictions, modifier recalc/expiry | ~25-40 | `per_unit.c`, `dynamic_count.c`, `modifiers.c`, `condition.c`, `effects/score.c`, `effects/state.c` |
| **5** | Change-state/target filters + residual engine | Family E plus remaining `R recalc`/CHECK/sync/AR | remainder | `choice/choice_position.c`, `effects/state.c`, `turn/live.c`, `core/game_state_abilities.c` |

Sequencing constraints:

- **Track F (dynamic selection/continuation storage) landed at `985a3a5d`**
  (`0e6b98e6` + `985a3a5d`, `report_trackF` parity unchanged, C gate 60/0).
  Wave 0 attribution tooling landed at `5ab77283`; Wave 1 landed at `2292bda7`
  (`report_wave1_main`, full C gate 60/0, regen-check PASSED). Wave 2 starts from
  `2292bda7`. Keep each wave incremental and gate it with full parity.
- Within a wave, one work package fixes a shared capability and adds
  behavioural tests covering every filter operand in that family. No per-card
  branches, no test weakening, no `SYNC`/queue-import-to-PASS shortcuts.
- Files overlap across waves (`choice/**`, `effects/move.c`, `condition.c`);
  land waves sequentially or split a wave into a subagent track with a disjoint
  file footprint (for example Wave 4's `per_unit.c`/`modifiers.c`/`condition.c`
  can run separately from Wave 1's `choice/**`/`cost.c` once shared header edits
  are settled).

## 4. Verification protocol per package

1. Run the failing package tests first (targeted trace replay/test subset is for
   diagnosis only); read the full diff before changing code.
2. Fix the shared Rust-aligned rule in C; port branch order from the owning Rust
   module; delete any superseded C approximation.
3. Full C host gate in devkitPro MSYS2 with 4 workers (fresh cache after header
   edits), **60 PASSED / 0 RED**, then `make regen-check` PASSED.
4. Full parity sweep against `traces_pass9`; compare `PASS / DIVERGED / PARTIAL /
   SETUP_ONLY` and every metric (`actions_fail`, `ar_mismatch`, `sync_bad`,
   `checks_fail`, `blocked_steps`). No regressions; record the delta.
5. If Rust changed: full `cargo test --tests` (`6,531/0` baseline), regenerate
   traces only when Rust trace output changed.
6. Commit each verified milestone; update this plan and the baseline in
   `docs/C_PORT_MASTER_PLAN.md` with the measured `report_*` name.

Target progression (ratchet, not a promise): first remove prompt/answer and
look/reveal families (Waves 1-2), then conditional and modifier families
(Waves 3-4), then clear residual/attributed traces to reach Stage 4's
0 `DIVERGED`, 0 real-step `PARTIAL`, 0 `actions_fail`, 0 `ar_mismatch`, 0
`sync_bad`, 0 `checks_fail`.
