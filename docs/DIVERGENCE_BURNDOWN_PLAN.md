# Divergence diagnostic atlas

> **Diagnostic atlas only — NOT a card work queue.** Do not inspect individual
> abilities or apply per-card patches from these clusters. The active work
> order is [C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md); behavioural work
> targets only shared root causes hitting **≥3 DIVERGED traces** (current
> ranked clusters: master plan §3 P3). Divergences are the ratchet measured
> after each structural slice, not the driver of it.

Current measured snapshot (2026-12-29, HEAD `ddbcd67d`, corpus `traces_p313`,
`report_draw_look_prompt` == `report_actor_clean2` `summary.json`):

| Status | Traces |
|---|---:|
| PASS | 5,250 |
| DIVERGED | 136 |
| PARTIAL | 146 |
| SETUP_ONLY | 467 |

- `DIVERGED` 136 = genuine C behavioural differences; includes **4 tracked
  PASS→DIVERGED regressions** accepted when removing
  `RbResolverSession.actor` (`eb35653d`), to fix through the shared seat
  mechanism, never per-card branches.
- `PARTIAL` 146 = **all trace v3-B harness gaps** (trace v3-A hidden ledgers are
  already exported/imported): `SYNC` does not serialize paused ability queue /
  open prompt / resolver state. Not card bugs. See
  [ENGINE_COMPLEXITY_REMAINING.md](ENGINE_COMPLEXITY_REMAINING.md) P2.
- `SETUP_ONLY` 467 = setup-only fixtures with zero engine transitions
  (non-coverage).

The cluster tables below (`#1`, `#2`) are a **historical attribution snapshot**
taken when `DIVERGED` was 237 (`report_trackD` / `report_wave0` on
`traces_pass9`). They are kept for cluster shape and shared-mechanism
vocabulary, **not** as current counts or a priority ordering. Current block
notation and ranked families are in master plan §3 P3; do not derive work
priorities from the old wave table.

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
These are diagnostic buckets, not a card work queue; classify them against the
shared mechanisms in master plan §3 P3.

## 3. How to use this atlas

- The active sequencing and acceptance criteria are in
  [C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md); the ranked current clusters
  there (prompt/phase/resume, modifier windows, zone-transfer ledger, reveal
  provenance) supersede the old wave ordering.
- Use the similarity families A–F as **shared-capability vocabulary**: when a
  new divergence appears, find its family and check whether it belongs to an
  existing shared-mechanism cluster rather than fixing the card.
- Only root causes shared by **≥3 DIVERGED traces** are eligible for
  behavioural work. No per-card branches, no restored deleted bad code, no
  `SYNC` queue-import-for-PASS shortcuts.
- After each landed structural slice, rerun the full parity sweep and update the
  measured baseline in `docs/C_PORT_MASTER_PLAN.md` §2 (and the snapshot table
  at the top of this file). Verification recipe: master plan §4.
