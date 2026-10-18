# Parser defects — printed clause vs. `abilities.json`

Found by auditing `cards/cards.json` (printed text, ground truth) against
`cards/abilities.json` (parser output), effect family by effect family. Companion to
`docs/ABILITY_AUDIT_2026-09-30.md` and `docs/EDGE_CASE_FINDINGS.md`.

**Status pass 2026-10-15** (each re-verified against the current `abilities.json` and the
engine paths that consume it). Card names in this table are ASCII transliterations to avoid
encoding damage in the table cells; the body sections below carry the real Japanese names.

| | Status |
|---|---|
| D1 Kanan inverted restriction target | **FIXED** — node now `target: "self"`; `test_d1_cannot_wait_by_effect_targets_self` + Q274/Q275 Rust tests pin it |
| D2 Ayumu Eli followup all/count | **FIXED** — followup carries `all: true`, no stray `count` |
| D3 Kotori OR-payment as sequence | **FIXED 2026-10-02** (see below) |
| D4 PSYCHIC FIRE effect inherits condition context | **FIXED** — effect node no longer carries `position`/`characters` |
| D5 Dia per-branch filter collapse | **OPEN (S2)** — still one node; engine mitigates via `heart_count_for_threshold` = max(base, need), but the *per-branch* split (member=owned, live=required) is still not represented; a live with 2 owned heart04 and 0 required would wrongly pass |
| D6 Umi alternative loses `card_property` | **FIXED** — `alternative_condition` now carries `card_property: "has_score_icon"` |
| D7 Shangri-La Shower OR branches 2/3 lose context | **FIXED** — all three branches carry `location`/`target`/`card_type` |
| D8 Toujo cost reduction as effect step | **MITIGATED** — engine applies it at cost time via `find_modify_cost`/`apply_per_unit_cost_reduction`; the leftover step is inert (reads `value`, absent → 0-delta). Parse artifact remains |
| D9 Umi duplicated reduction | **FIXED** — single `cost_reduction_per_group` on cost, no duplicate step |
| D10 Chisato value list + narrowing scalar | **MITIGATED** — engine's `values` path (`comparison.rs:135-170`) returns before `evaluate_cost_total`; tests pin 10/20 pass, 8/12 fail. Parse artifact (`count: 10`, `cost_total: 10`) remains |
| D11 left/right side string position | **NON-DEFECT (verified 2026-10-17)** — `activation_position: "left_side,right_side"` stays a joined string, but every consumer splits on `,`: `check_effect_position` (`core/zones.rs`), `condition/mod.rs`, `resolver.rs`, `appearance.rs`, `core/game_state/modifiers.rs`. The nested `trigger_event.position` (`"left_side"` only) is not consumed. No behavior bug. |
| D12 SUNNY DAY SONG leaked duration | **FIXED 2026-10-17** — the third tier 「さらにこのカードのスコアを＋１する」 carried `duration: "live_end"` that only the previous sentence printed. Root cause is `_stamp_mid_sentence_duration` (`parser.py`), **not** `_propagate_effect_duration` as first recorded there: it read a duration off the whole-effect root text and stamped every `TEMP` sibling. Now a duration is carried across a 「。」 boundary only onto siblings whose `action` matches the clause that printed it (`PL!-bp4-021`-style alignment). Regression: `test_d12_score_tier_does_not_inherit_duration` + `test_d12_same_action_repeat_keeps_duration` (the latter pins that the 「同じことを行う」 repeat *does* keep the scope, so a blanket drop would fail too). |
| D13 Sayaka P+ 「この能力では…3枚までしか数えない」 only caps the heart leg, not the cost leg | **FIXED 2026-10-15** — the cap was extracted per-action from whichever leg's sub-text carried the phrase, so with 4+ under-cards the cost leg over-applied (+16 vs printed +12). New `_propagate_ability_cap` in `parser.py` re-anchors the cap onto every per-unit sibling in the sequential. Regression: `sayaka_p_plus_over_cap_four_under_cards_cost_capped_at_12` + `…_five_under_cards…` in `energy_and_member_under_test.rs`. |
| D14 「このメンバーのコストは、選んだメンバーが元々持つコストより1低い値に等しくなる」 (徒町 小鈴 PL!HS-bp5-005-AR/P/R) copies cost onto every matching stage member, not just the holder | **FIXED 2026-10-15 (engine)** — the `set_from_reference` copy node carries structured `target: "self"` but no legacy `self_target` boolean, so `execute_modify_cost`'s holder-restriction (`is_self_target()`) never fired and the SET applied to every DOLLCHESTRA member on stage; the 「これにより…10以上になった場合」 gate then also flipped on cards the copy never touched. Fix in `engine/src/ability/effects/cost.rs`: restrict to activating card when `is_self_target()` OR (`target_any() == "self"` AND `operation == "set_from_reference"`); plain `add` + `target: "self"` (村野さやか bp6-010-R chosen-member +5) was deliberately left unrestricted here and is scoped to the pick by D17 instead. Regression: `kokoro_second_copy_still_reads_printed_cost_after_reference_was_raised` + `kokoro_copy_ignores_reference_cost_lowered_by_other_ability` in `hard_tier_cards_cost_copy_discount_mill_and_dual_retrieve_test.rs`. |
| D15 conditional 常時 self-reductions 「…かぎり、手札にあるこのメンバーカードのコストは２減る」 paid unconditionally, and double-counted through a staged copy | **FIXED 2026-10-16 (engine)** — the payment path (`calculate_play_cost_reduction` §1, `engine/src/ability/util.rs`) matched only `action/op/location` and never evaluated `effect.condition`, so 桜坂しずく PL!N-sd2-003-SD2 (success-zone 『虹ヶ咲』), 星空 凛 PL!-pb1-014-R (success-zone 『lilywhite』), エマ PL!N-pb1-008-R (wait-state 『虹ヶ咲』 on stage) and 桜小路きな子 PL!SP-bp5-017-N (『Liella!』 moved this turn) each charged −2 even when the clause was false. §2 additionally read a STAGED copy's own `source: "hand"` self-text as an unconditional aura onto the card being played (double −2: e.g. emma + wait nijigasaki paid 13, not 15), because `hand_condition_guard` keys only on `condition.location`. Fixes: §1/§2/§3 now evaluate `effect.condition` through a `ConditionContext` (skipping the phase gate, activating as the scanned carrier so `check_self` 「このカードが…」 judges the right card); a `self_target && source != owner_zone` gate kills the aura misread in both payment and the `recalculate_constants` display scan; §3's `if cost_reduction == 0` mask (which hid a qualifying success-zone reduction behind any §1/§2 hit) removed. Regression: 11 payment-exact tests in `conditional_self_reduction_payment_test.rs` (8 were RED pre-fix); `q206_waited_emma_reduces_baton_cost_to_fifteen` rewritten from a vacuous `waited == normal − 2` delta to the FAQ's exact 15 + a payment assertion. |
| D16 success-zone cost INCREASE charged when deploying (国木田花丸 PL!S-bp3-016-N), contradicting official Q155 | **FIXED 2026-10-16 (engine)** — `compute_play_cost` added `+ success_zone count` to the played card's deploy cost, and `success_zone_stage_cost_ability_deploy_spends_at_least_base_plus_one` pinned that behaviour. Official Q155: 「いいえ、されません。この能力はステージにいる場合、コストが＋１されます。」 — the printed 「ステージにいるこのメンバーのコストを＋１する」 raises the STAGED member's own cost only (read via `mods.get_cost_modifier` when that member is the baton-touch replacement). Fixes: the increase loop deleted from `compute_play_cost` (now `base − reductions`, then set-override, one source of truth shared by `move_card_from_hand_to_stage`/`play_double_baton`/generation); an owner-zone gate added to `recalculate_constant_cost_modifiers_with_ids` so an in-hand copy no longer displays/carries the stage-only +1 (and vice versa for `source: "hand"` self-reductions on staged copies). Regression: `q155_deploy_pays_exact_base_success_zone_increase_does_not_apply` + `q155_staged_cost_increases_baton_replacement_credit` in `success_zone_stage_cost_deploy_energy_test.rs` (the old test asserted the contradicted behaviour and was rewritten). |
| D17 「…メンバー1人のコストを＋Nする」 boosts every group member (村野さやか PL!HS-bp6-010-R) | **FIXED 2026-10-17** — the printed 「1人」 makes the player choose ONE stage member, but the clause has no 「選ぶ」 verb, so the parser emitted only the `modify_cost` and `execute_modify_cost`'s `add` path added +5 to EVERY 『DOLLCHESTRA』 member on stage (the D14 fix had deliberately left plain `add` + `target: "self"` unrestricted). Fix: parser `_insert_implicit_single_member_cost_pick` inserts the pick the 「1人」 requires (`select`, count 1, same group/card_type/source/target) immediately before the boost; `execute_modify_cost` restricts the `add`/`subtract` delta to that stored selection for the shape `target: "self"` + group/character filter + neither `self_target` nor `per_unit`. Regression: `test_d17_single_member_cost_emits_its_pick` + `test_d17_no_pick_inserted_for_self_target_cost_boost` (parser) and `…_modify_cost_pick_applies_to_chosen_member_only` + `…_pick_can_choose_activating_card` (engine). |
| D18 「グループ名が異なる」 read as a card-name distinct (ミア・テイラー PL!N-bp5-011-AR) | **FIXED 2026-10-17 (latent)** — `_post_fix_cost_and_select` matched the bare 「名が異なる」 inside 「グルー**プ名が異なる**」 and stamped `distinct: card_name` on option 2's retrieval (「…ライブカードを2枚手札に加える」), a name restriction the printed text never states; the group-distinct reading already lives on the option's own `condition` (`group_reference: different_group_names`). No observable change today (the retrieval is a `SelectCard` prompt whose answer path places directly and bypasses `move`'s dedupe), so this removes a wrong field before it can bite. Regression: `test_d18_group_distinct_option_does_not_set_card_name_distinct` + `test_d18_no_group_distinct_clause_ever_sets_card_name_distinct` (parser) and `mia_group_distinct_option_adds_two_same_named_lives` (engine, pins that the group branch adds BOTH same-named lives). |
| D19 「AとBを加える」 split stamped `max` even with no 「まで」 (百生吟子 PL!HS-pb1-020-N) | **FIXED 2026-10-17** — `_expand_typed_card_move` split the 「『X』のメンバーカード1枚と『Y』のライブカード1枚を手札に加える」 move into one move per card type and **hard-coded `max: true`** on every sub instead of inheriting the parent's flag. The print carries no 「まで」, so both recoveries were marked up-to/optional; the engine reads `max` as a skippable ceiling (`source.rs` `can_skip = is_max || optional`) and offered a "take fewer than printed" prompt (RED: `allow_skip=true`). The split now propagates `action.get("max")`; the only other user of the group-typed branch, 日野下花帆 PL!HS-bp6-017-N, prints 「それぞれ1枚まで」 and correctly keeps it. Net corpus change: 2 nodes (the two `max` removals). Regression: `test_d19_typed_card_split_inherits_parent_max_flag` (parser) + `ginko_recovery_is_mandatory_not_up_to` (engine, pins `allow_skip == false`). |
| D20 opponent-member wait caused by your own effect was not a state-change trigger (絢瀬絵里 PL!-pb2-011-P＋) | **FIXED 2026-10-19** — see the D20 section below. |
| D21 group-qualified own-effect cause read as a filter on the clause (西木野真姫 PL!-pb2-015-P＋) | **FIXED 2026-10-19** — see the D21 section below. |

Impact is graded: **S1** the engine will do the *opposite* of the printed text · **S2** a clause
is dropped or broadened, so the effect fires in cases it should not or misses cases it should
· **S3** lossy but not currently wrong.

---

## D1 — S1, VERIFIED: a restriction's target is inverted

**Card** `PL!S-bp7-003-P` / `-P＋` / `-R＋` / `-SEC` 松浦果南 (ab#1)

**Printed** (bullet 1 of 「以下から1つを選ぶ」):

> ライブ終了時まで、**自分のステージにいる**元々持つ{{icon_blade}}の数が3つ以下の『Aqours』の
> メンバーは、**相手の効果によっては**ウェイトしない。

**Parsed** (`unique_abilities` node for this clause):

```json
{ "text": "…自分のステージにいる…『Aqours』のメンバーは、相手の効果によってはウェイトしない。",
  "source": "stage", "count": 3, "target": "opponent",
  "group_names": ["Aqours"], "blade_limit": 3, "blade_limit_operator": "<=",
  "action": "restriction", "restriction_type": "cannot_wait_by_effect" }
```

`target: "opponent"` is the **exact inverse** of the printed text. The immunity should apply to
**my own** Aqours members; the parse grants it to the **opponent's**. `相手の効果によっては`
modifies the *verb* — "does not wait **because of** the opponent's effects" — and is not a
target at all.

I confirmed this by reading the card text and the emitted node directly (see the two blocks
above); it is not an inference.

**Correction to the original report:** it also claimed `count: 3` was a mis-pickup from
「ブレードが3つ以下」. That is wrong — `blade_limit: 3, blade_limit_operator: "<="` is present
and agrees with it, so the clause is represented twice consistently. The **only** defect on
this node is the inverted target.

**Suspected cause.** Two rules disagree on 「相手の」 vs 「自分」: `_set_action_023`
(`parser.py:1986-2014`) tests 相手 first, while `_set_restriction_fields`
(`parser.py:10589-10594`) orders 自分 first. One of them is wrong for this input.

**Next step:** confirm the engine actually honours `target` for `cannot_wait_by_effect` — if it
does, this is a live gameplay bug, not just a bad parse — then fix the rule ordering and add a
Rust test that stages an Aqours member on each side and asserts who is protected.

---

## S1 — reported, needs confirmation

### D2 — 「すべて」 becomes a hard `count: 3`
**Card** `LL-bp4-001-R＋` 絢瀬絵里&朝香果林&葉月恋 (ab#0)
**Printed:** 「…相手のステージにいる、これにより公開したカードのコスト以下で、かつ元々持つブレードが
3つ以下のメンバーを**すべて**ウェイトにする。」
**Parsed:** `followup_action` carries `state_change: "wait"`, `count: 3`,
`blade_limit: 3, blade_limit_operator: "<="` — and **no `all: true`**.
The `3` is not in the printed clause as a *count*; it is the blade bound, already correctly
captured. The identical wording parses correctly elsewhere (`PL!HS-pb1-008` → `"all": true`,
no `count`), so the quantifier is lost on the 「その後」 follow-up path specifically.
Effect: taps 3 members instead of all of them.

### D3 — an OR of two payment options parsed as a mandatory two-step sequence — **FIXED 2026-10-02**
**Card** `PL!-pb2-012-P＋` / `-R` 南ことり (ab#1)
**Printed:** 「このメンバーをウェイトにする：この能力を起動するための**追加コストとして、手札を2枚控え室に置くか**、**『Printemps』のメンバーを2人ウェイトにする**。自分の控え室から『Printemps』のライブカードを1枚手札に加える。」
**Was parsed as:** a `sequential` whose legs are discard-2 **then** wait-2 — so the player
had to do *both*. It had also fallen out of the `cost` object entirely, so it was
modelled as an effect step *after* the card's own cost rather than as a cost.
**Now:** `cost` is a `sequential_cost` of two steps — the declared
「このメンバーをウェイトにする」 self-wait, then a `choice_condition` with the two
printed payments as options. The effect is the recover step alone.

Two changes made this possible:
* `parser.py::split_cost_effect` now pulls a 「追加コストとして、」 clause out of the
  effect side and into the cost, ending the clause at the first depth-0 「。」. Without
  this the 「：」 convention sent the whole sentence to `parse_effect`.
* `cost_parser.py::_cost_additional_clause` builds the two-step cost. It runs ahead of
  `_cost_verb_choice`, which could not have repaired it: `_cost_verb_choice` reads the
  whole cost text, and at that point the text still begins with the declared
  「このメンバーをウェイトにする」, so its 「か」 is never a joiner.

**This exposed a matching engine gap, also fixed.** `ChoiceRoute::ChoiceCost` was written
by the cost handler but read nowhere, so answering the cost-option prompt resolved the
selection against the **cost root** — the self-wait step — and failed with "No matching
members on stage to change state". `handle_choice_condition` now locates the actual
`ChoiceCondition` step (`pending_choice_cost_options`) instead of assuming the root is
the choice, which is what nested-in-a-`sequential` costs require.

Tests: `engine/tests/.../cost/additional_cost_choice/pb2_kidou_additional_cost_discard_two_or_wait_two_printemps_pl_pb2_012_p_plus_test.rs`
(5 tests) and `cards/ability_extraction/tests/test_parser_defects.py::test_d3_additional_cost_choice_is_a_cost_not_effect_steps`.

Still open on this card: the recover step needs a `『Printemps』のライブカード`, and the
card pool has none — every `-SRL` live card is μ's or Liella!, so that step cannot be
exercised and the tests assert nothing about it.


### D4 — an effect inherits its own condition's area and character names
**Card** `PL!-pb2-042-L` PSYCHIC FIRE
**Printed effect:** 「**相手のステージにいる**元々持つハートの数が**4つ以下のメンバー1人**をウェイトに
する。」 — no position, no character names.
**Parsed:** that node also carries `position: "center"` and
`characters: ["矢澤にこ","西木野真姫","絢瀬絵里"]`, both inherited from the *preceding
condition* (「自分の**センターエリア**にコスト11以上の『BiBi』のメンバーがいる場合」).
Effect: can only tap a centre-area member, and only those three characters.

---

## S2 — reported

### D5 — two different card-property filters OR-ed into one; the live branch loses 必要ハート
**Card** `PL!S-pb1-013-N` 黒澤ダイヤ
**Printed:** 「ハートにheart04を2個以上持つ**メンバーカードか**、**必要ハートにheart04を2以上含む
ライブカード**を1枚…」
**Parsed:** one node with `heart_colors: ["heart04"]`, `heart_color_count: 2`,
`or_card_types: ["live_card","member_card"]`, and a **dangling
`cost_limit_operator: ">="` with no `cost_limit`**.
The two branches test *different properties* (owned vs required hearts), so a live with 2 owned
heart04 but 0 required passes. The `か` collapses to a bare type list, losing the per-branch
filters. This is the same card whose 個/つ threshold gap was A1 in the ability audit — the
*count* is now right, the *per-branch property* is still not.

### D6 — `代わりに` alternative condition loses the filter defining its card set
**Card** `PL!-pb1-004-P＋` / `-R` 園田海未
**Printed:** 「自分の成功ライブカード置き場に{{icon_score}}を持つ『μ's』のカードが1枚ある場合、…+1を
得る。**2枚以上ある場合、代わりに**+2」
**Parsed:** the `alternative_condition` copies `location`, `group_names`, `position`, `target`
but **not `card_property: has_score_icon`**. Two μ's cards *without* a score icon wrongly
grant +2.
Cause: `_ALT_INHERITED_KEYS` (`parser.py:7836-7843`) omits `card_property` (and `negation`,
`ability_filter`, `cost_limit`).

### D7 — OR branches 2 and 3 lose zone, owner and card type
**Card** `PL!-pb2-037-L` Shangri-La Shower
**Printed:** 「エールにより公開された自分のメンバーカードが**すべて『Printemps』か**、**すべて『lily
white』か**、**すべて『BiBi』のいずれかの場合**」
**Parsed:** branch 1 has `location: revealed_cards`, `target: self`, `card_type: member_card`;
branches 2 and 3 have none of those, so 「すべて『BiBi』」 becomes "a BiBi exists anywhere"
rather than "all revealed member cards are BiBi".

### D8 / D9 — activation-cost reductions demoted (and once duplicated) as post-effect steps
- `PL!-pb1-007-P＋` / `-R` 東條希: 「この能力を起動するためのコストは、自分の成功ライブカード置き場にある
  カード1枚につき、控え室に置く手札の数が1枚減る」 becomes step 2 of the **effect**, so it
  fires after the ability resolves rather than while its cost is paid. It also inherits
  `group_names` and `exclude_self` from the effect's gate.
- `PL!-bp5-004-AR` / `-P` / `-R＋` / `-SEC` 園田海未: the reduction is emitted **twice** —
  correctly on `cost` (`cost_reduction_per_group: 1`) **and** again as an effect step. The
  action cost can be paid at full 4 E by leaving step 2 until last.

---

## S3 — lossy but not currently wrong

### D10 — a value list narrowed by a scalar
`PL!SP-bp1-003-*` 嵐千砂都: 「コストの合計が、**10、20、30、40、50のいずれか**の場合」 parses to
`values: [10,20,30,40,50]` **and** `count: 10, cost_total: 10`. The list is correct; the
scalar narrows it. An engine keying on `cost_total` silently drops 20–50.

### D11 — an OR of two areas kept only as a joined string
`PL!SP-bp4-003-P` / `-R`: 「（この能力は**左サイドエリアか右サイドエリア**に登場した場合のみ発動する。）」
→ `activation_position: "left_side,right_side"` (a string, not a list) and a nested
`trigger_event.position` of only `"left_side"`. `is_zone_disjunction` (`parser.py:428`)
exists but was not consulted.

### D12 — a duration propagated onto a step that never printed it  —  FIXED 2026-10-17
`PL!-bp5-021-L` / `-SRL`: the third tier 「…さらにこのカードのスコアを＋１する」 printed no
「ライブ終了時まで」 — only the second tier did — yet the step carried `duration: "live_end"`.
The structurally identical sibling `PL!-bp4-021` emitted no duration, so this was an artifact of
sibling order.

**Corrected root cause.** The first write-up blamed `_propagate_effect_duration`
(`parser.py:1360`, formerly cited as 1343–1367). That function is *not* the culprit. The leak is
in **`_stamp_mid_sentence_duration`** (`parser.py`), which stamps a duration onto a `TEMP`
node from `prop = node.get("duration") or local` where `local = detect_duration_code(node.text)`.
At the root of the sequential, `node.text` is the WHOLE effect string, so a duration phrase in
any one clause leaked to *every* `TEMP` sibling lacking one.

**Fix.** A `local` read off the node's own text (i.e. the phrase is not attributed to a child
clause) is propagated across a 「。」 sentence boundary only to siblings whose `action` matches
the clause that actually printed the phrase. When a child clause is the one that printed it, the
existing propagation is untouched. Net corpus change: 2 nodes — this `modify_score` (now
correct) and `PL!SP-bp5-002` 唐可可's `change_state`, whose dropped duration is inert
(`execute_change_state` reads no `duration`). The 「代わりに」/alternative case (`PL!-pb1-004`
園田海未) and the 「同じことを行う」 repeat (`PL!N-bp3-011` ミア・テイラー) both keep their
inherited scope — which is correct, and why a blanket "drop every cross-sentence duration" was
rejected.

### D17 — a single-member cost boost with no pick hits the whole group  —  FIXED 2026-10-17
`PL!HS-bp6-010-R` 村野さやか: 「カードを1枚引き、ライブ終了時まで、自分のステージにいる
『DOLLCHESTRA』のメンバー1人のコストを＋５する。」 The printed 「1人」 is a *choice* — the
player names ONE stage member. But the clause has no 「選ぶ」 verb, so the parser emitted only
`[draw_card, modify_cost{operation: add, value: 5, target: "self", group_names:
["DOLLCHESTRA"]}]` and `execute_modify_cost`'s `add` path applied the delta to **every** card
in `card_ids` (all own-stage 『DOLLCHESTRA』 members). The sibling `PL!HS-bp5-005-*` 徒町小鈴
prints the pick explicitly (「…メンバー1人を選ぶ。…」) and parses a `select` before its
`modify_cost`, which is exactly why only the no-「選ぶ」 form leaked.

**Fix (parser + engine).** `_insert_implicit_single_member_cost_pick` (`parser.py`) inserts the
pick the 「1人」 demands — a `select` node (`count: 1`, copying `card_type`/`source`/`target`/
group filters off the `modify_cost`) immediately before it — for the shape the engine keys on:
`add`/`subtract`, `count: 1`, `target: "self"`, `card_type: "member_card"`, a group/character
filter, and neither `self_target` (this card) nor `per_unit` (N per copy). `execute_modify_cost`
(`engine/src/ability/effects/cost.rs`) now retains only the ids in the stored selection for that
same shape, mirroring the `set_from_reference` path. Net corpus change: 1 node (the inserted
`select`); a corpus probe confirms `PL!HS-bp6-010-R` is the *only* match.

**Tests.** `test_d17_single_member_cost_emits_its_pick` (the pick precedes and filters like the
boost's own group) and `test_d17_no_pick_inserted_for_self_target_cost_boost` (a `self_target`
「このメンバーのコストを＋N」 gains no pick — guards over-firing) in the parser suite; the
engine test `live_start_optional_unit_discard_draw_unit_cost_gain_test.rs` was rewritten from
`…_only_applies_to_dollchestra` (which pinned the wrong all-members behaviour) to
`…_modify_cost_pick_applies_to_chosen_member_only` (exactly the chosen member gets +5) plus
`…_pick_can_choose_activating_card` (the pick decides; choosing the activating card works too).

---

### D18 — 「グループ名が異なる」 read as a card-name distinct  —  FIXED 2026-10-17 (latent)
`PL!N-bp5-011-AR` ミア・テイラー 登場: 「…・自分の控え室に**グループ名が異なる**ライブカードが
3枚以上ある場合、自分の控え室からライブカードを**2枚**手札に加える。」 The group-distinct clause is
the *condition*; the retrieval prints no name restriction. `_post_fix_cost_and_select` (`parser.py`,
added for the 「名前の異なる」 cost/select cases) tests `"名が異なる" in text`, which also matches the
substring inside 「グルー**プ名が異なる**」, so it stamped `distinct: card_name` on the `move_cards`
option. The engine's `move` path (`engine/src/ability/effects/move/mod.rs:656`) dedupes the retrieved
cards by normalized name and **clears the whole move** if the deduped count drops below `count`.

**Why latent.** The retrieval is a `SelectCard` prompt (`filtered_indices` offers every matching life);
the answer is placed by `move_cards::handlers` directly, bypassing the `move` dedupe — a debug trace
shows both same-named lives moving either way. So today the spurious field changes only *which* pair a
hypothetical auto-take would pick, never the outcome. It is fixed because the emitted field is simply
wrong, and because any future change that routes the prompted answer through the dedupe would then
silently drop one of two same-named lives.

**Fix.** `_post_fix_cost_and_select` now excludes a `グループ名(が|の)異なる` clause from the
card-name branch. A corpus prefix probe shows `名が(の)異なる` is preceded only by `カード` or
`グループ` across all 996 abilities, so the exclusion is exact. Net corpus change: 1 node (the
`distinct` removed from option 2).

**Tests.** `test_d18_group_distinct_option_does_not_set_card_name_distinct` (option 2 is not
name-distinct; its condition keeps `group_reference: different_group_names`; option 1 「カード名が
異なる」 still is) and `test_d18_no_group_distinct_clause_ever_sets_card_name_distinct` (corpus-wide
guard) in the parser suite; the engine test `mia_bp5_011_group_distinct_live_two_to_hand_test.rs`
pins the printed outcome (the group branch adds BOTH chosen same-named lives).

---

### D19 — an 「AとB」 move split stamped `max` regardless of 「まで」  —  FIXED 2026-10-17
`PL!HS-pb1-020-N` 百生吟子 登場: 「…そうした場合、自分の控え室から**『スリーズブーケ』のメンバー
カード1枚と『蓮ノ空』のライブカード1枚を手札に加える**。」 The 「AとB」 move is split into one
`move_cards` per card type by `_expand_typed_card_move` (`parser.py`). That builder built each sub with
a literal `"max": True` — it never consulted the print. `max` is the 「まで」/up-to flag: the engine
sets `can_skip = is_max || optional` (`engine/src/ability/effects/move/source.rs`, `Zone::Discard`
arm) and turns the pick into a skippable ceiling (`allow_skip`), so a mandatory 「1枚と1枚」 let the
player take fewer than the print requires.

**Why it stayed hid.** Across the whole corpus only one card takes the group-typed branch of this
splitter, and the other user of the `AとB` shape, 日野下花帆 `PL!HS-bp6-017-N`, prints
「ライブカードとメンバーカードを**それぞれ1枚まで**手札に加える」 — there the literal happened to
match the print. A probe over every split's `(parent まで, sub max)` pair shows 百生吟子 as the *only*
mismatch.

**Fix.** `_expand_typed_card_move` now propagates `max` from the move it split
(`if action.get("max"): sub["max"] = True`). Net corpus change: 2 nodes — the `max` removed from
百生吟子's member and live sub-moves; 日野下花帆 is unchanged (both its sub-moves keep `max`).

**Tests.** `test_d19_typed_card_split_inherits_parent_max_flag` (parser: 百生吟子's split carries no
`max`, 日野下花帆's keeps it) and `ginko_recovery_is_mandatory_not_up_to` (engine: after paying the two
hand cards the 『スリーズブーケ』 recovery prompt is `allow_skip == false`; RED before the fix, where a
lone candidate still prompted because `max` made it skippable).

---

### D20 — an opponent-member wait caused by your own effect was not a state-change trigger  —  FIXED 2026-10-19
`PL!-pb2-011-P＋` 絢瀬絵里 ab#1 (自動・ターン1回): 「**相手のステージにいるメンバーが自分のカードの
効果によってウェイト状態になるたび**、このメンバーの下に置かれているカードが2枚以下の場合、自分の
控え室にある『BiBi』のメンバーカード1枚をこのメンバーの下に置く。」 Two independent slips:

1. `_try_state_change` (`parser.py`) bailed out of ANY `…効果によってウェイト状態にな…` clause unless
   アクティブ状態 was named, deferring to `_try_self_became_wait` — but that rule only owns the
   **self-card** subject (「このメンバーが…ウェイト状態になった」). An opponent member waited by the
   plain 「自分のカードの効果」 fell through to a bare `location_condition`, so the ability stopped
   watching a transition and fired on every scan. The bail now keeps only its self-subject case and
   additionally proceeds for the plain own-card cause it can scope with `self_effect_only`.
2. 「このメンバーの下に置かれているカードが2枚以下」 parsed with no `target`, so
   `_propagate_compound_branch_context` stamped the sibling trigger's `target: opponent` onto it. The
   engine reads an `under_member` count off the resolved seat's stage (`card_count.rs`), so the gate
   counted the *opponent's* under-cards — always 0 — and `0 <= 2` never closed. The under-member count
   is now explicitly `target: self` at its producer (`_enrich_card_count_condition`, and the generic
   `_extract_target_location` for the `group_condition` shape of `PL!SP-bp7-001`).

**Fix.** `_try_state_change` (self-subject bail + plain-own-cause proceed) and the `under_member` →
`target: self` defaults. Net corpus change: 4 abilities — pb2-011 ab#1, plus `target: self` made
explicit on three already-self `under_member` counts (`PL!SP-bp7-001`, `PL!SP-bp7-003`, `PL!N-pb1-002`;
all no-ops, where the engine already defaulted `None` → self).

**Tests.** `test_d20_own_effect_wait_of_opponent_member_is_state_change` (parser) and
`opponent_effect_wait_places_bibi_under_self_pl_pb2_011_test.rs` (engine: own-effect wait places the
discard BiBi member under Eri; with three already under, the ≤2 gate **blocks** the fourth; and a scan
with no wait transition places nothing — the last two RED before the fix).

**Follow-up (now fixed).** The same trigger shape qualified by a *group* causer — `PL!-pb2-015-P＋`
西木野真姫 ab#0 「自分の『BiBi』のカードの効果によって、相手のステージにいるメンバーがウェイト状態に
なったとき」 — is a distinct `…』のカードの効果…` form. It needed engine-level group scoping and is
addressed in **D21** below.

---

### D21 — a group-qualified own-effect cause was read as a filter on the clause  —  FIXED 2026-10-19
`PL!-pb2-015-P＋` 西木野真姫 ab#0 (自動・ターン1回): 「**自分の『BiBi』のカードの効果によって、相手の
ステージにいるメンバーがウェイト状態になったとき**、以下から1つを選ぶ。・自分のステージにいる『BiBi』の
メンバー1人をアクティブにする。・エネルギーを2枚アクティブにする。」 The 『BiBi』 in 「自分の『BiBi』の
カードの効果によって」 names the **causing** card's group. Two defects, one parser and one engine:

1. **Parser.** `_try_state_change` bailed on any `…効果によって…` clause it could not scope with the
   seat-based `self_effect_only`, so this fell through to a bare `group_condition` reading *every*
   「ウェイト状態になったとき」 as its own trigger. Worse, `_group_names_from_context` (the
   `_walk` text-context propagation) re-derived `group_names: ['BiBi']` from the cause phrase and
   stamped it on the condition, so the engine filtered the **waited** opponent member by BiBi. The bail
   now proceeds for a group-qualified cause, emitting `cause_group_names: [<group>]`; a new
   `_strip_own_card_effect_cause` removes 「自分の(『X』の)?カードの効果」 before any group-name
   extraction, so the causer's group can never leak onto the clause.
2. **Engine.** `self_effect_only` only keyed scoping to the seat, not to a card *group*. The
   state-change window (`recently_state_changed`) recorded only the causing *player*, so a group check
   was impossible. The window is now a 5-tuple carrying the causing **card** id (`i16`, -1 when
   unknown, sourced from `self.activating_card`), and `TriggerEvent` gained
   `cause_group_names: Option<Vec<String>>` (read by `vm.rs::read_trigger_event_value`).
   `evaluate_state_change_condition` rejects a window entry unless its cause card
   `card_matches_group_str` one of `cause_group_names`.

**Fix.** `parser.py` (`_try_state_change` cause-group capture + `_strip_own_card_effect_cause` in
`_group_names_from_context`), `condition.rs` (`TriggerEvent.cause_group_names`), `vm.rs`
(`read_trigger_event_value`), `game_state/mod.rs` + `state_changes.rs` (5-tuple window),
`condition/state.rs` (cause-group filter). Net corpus change: 3 abilities — pb2-015 ab#0, plus the
same cause-phrase strip removing a leaked effect-level `group_names` from `PL!-pb2-040-L` and
`PL!N-pb1-037-L` (both already carried the group on the condition).

**Tests.** `test_d21_group_cause_is_trigger_scoped_not_a_target_filter` (parser) and
`pb2_activate_bibi_or_two_energy_pl_pb2_015_p_plus_test.rs` (engine: a BiBi-caused wait fires the
branch choice; a non-BiBi own card's wait does **not**; both branch outcomes pinned).

---

## Checked and found clean (so the negative is on record)

`set_blade_count` / blade-heart filters across `PL!SP-bp4-025`, `PL!N-bp7-004`,
`PL!SP-pb2-009`, `PL!HS-bp6-013` — value and direction preserved throughout;
`cost_from_revealed` conjunction on `LL-bp4-001`; `set_cost` on play (`LL-bp7-001`);
`cost_total` on appearance (`PL!S-bp2-006`); per-unit heart-colour negation
(`PL!-bp5-023` → `exclude_heart_colors`); the 3-way OR score gate (`LL-bp5-001`); the
「ないかぎり」 negation gates (`PL!-pb2-023`, `PL!HS-pb1-015`); and the 「いずれも」 value list
in D10.

---

## The pattern across D5–D9

Six of the nine S1/S2 findings are the same shape: **context that lives on one node is not
propagated to a sibling that needs it.** `_ALT_INHERITED_KEYS`, `_try_or`'s per-fragment
`parse_condition`, `_enrich_characters` applied to a node's inherited full text, the
follow-up builder not calling the `all`-detector. Each is a *different* missing key in a
*different* function, which is why the sweep's earlier F1/F4 lesson applies directly: these
are candidates for one shared "inherit the context this node's text did not print" pass,
rather than nine separate patches. Fixing them individually is the same mistake as the
nine `exclude_self` sites.
