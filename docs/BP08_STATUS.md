# BP08 / ver.1.09 — implementation status

Single source of truth for **what has and has not been worked on in BP08**.

* Latest expansion in this tree: **BP08** (`cards/cards.json` holds 2872 cards, of
  which **169** are `-bp8-`; there are **no** `bp9` entries).
* 169 BP08 cards: 6 `LL!` (5 energy + 1 member), 48 `PL!` (μ's), 49 `PL!HS`
  (蓮ノ空), 66 `PL!N` (虹ヶ咲) — counting every art/rarity variant and energy
  reprint. Collapsing art/rarity variants (same name + same ability signature)
  leaves **100 print groups**: 23 fully covered, 53 with no card-specific test,
  24 vanilla — plus the energy cards.
* Source of truth for card text: `cards/cards.json`.
  Generated artifacts (`cards/abilities.json`, bytecode, `*_decoder_gen.rs`,
  `docs/ABILITY_MATRIX.md`, `engine/tests/TEST_INVENTORY.*`) are **generated** —
  never hand-edited.

“Worked on” below means **end-to-end**: the parser emits an encoding, the Rust
engine executes it, and a behavioural test drives real gameplay and asserts the
printed outcome (no `#[ignore]`, no JSON-reading tests, no weakened asserts).

---

## 1. Verification gates (what “green” means here)

Run from the repository root / `engine`:

| Gate | Command | Current result |
|---|---|---|
| Full Rust suite | `cd engine && cargo test --test run_all` | **4605 passed; 0 failed; 0 ignored** |
| Parser round-trip + semantic baseline | `py -3 cards/ability_extraction/extract_card_abilities.py --validate-only` | 0 mismatches, 0 issues |
| Artifact freshness (5 gates) | `py -3 cards/refresh.py --check` | PASS ×5, `clean` |
| Pipeline dashboard | `py -3 cards/pipeline_report.py` | `semantic issues: 0` |
| Group-filter validator | inside the extractor | “All bracketed names have matching filter fields.” |

`cargo check` / `cargo build` are **not** used in this project (see `AGENTS.md`).

---

## 2. What HAS been worked on

### 2.1 Cards fixed end-to-end, with the mechanic they most resemble

| Card | Printed ability (abridged) | Closest existing mechanic | What was wrong | What was added | Tests |
|---|---|---|---|---|---|
| **PL!HS-bp8-005-P / -R** 徒町小鈴 | 常時: 「自分のステージに『DOLLCHESTRA』のメンバーがいないかぎり、このカードをプレイできない」 | existing `cannot_play` 常時 family (`is_constant_cannot_play`) | The constant-registration pass only scanned **stage** slots, so a `cannot_play` printed on a **hand** card never reached `constant_cannot_play_members`. | `is_constant_cannot_play` now reads the card's own printed 常時 with a live `ConditionContext`; play-time filter in `game_setup.rs` + hard gate in `turns/phases.rs`. | `cannot_play_without_dollchestra_on_stage`, `playable_once_a_dollchestra_member_is_staged`, `cannot_play_gate_reopens_when_dollchestra_leaves` |
| **PL!N-bp8-005-P / -P＋ / -R＋ / -SEC** 宮下 愛 | 常時: 手札のこのカードのコストは、エネルギーデッキのカード1枚につき1増える | per-unit cost aura 「〜1枚につき」, but scaled by the **energy deck** and only **in hand** | Parser produced a `modify_cost` the engine ignored for `per_unit_location = energy_deck`; validator flagged it. | `per_unit_location: energy_deck` accepted by the semantic rule; `compute_play_cost` reads it; hand-only scope enforced. | `hand_cost_adds_one_per_energy_deck_card`, `energy_deck_cost_add_stays_in_hand_only`, `energy_deck_cost_add_is_per_player` |
| **PL!-bp8-023-L / -SECL** Snow halation | ライブ開始時: エール公開のコスト4以下・ブレードハート無しメンバーは `b_heart08` を持つ／ライブ成功時: それが6枚以上なら +2 | blade-heart grant (`grant_blade_heart`), nearest to existing blade-colour grants | `grant_blade_heart` was missing from the parser's action whitelist and `blade_type` was rejected by the `card_property` rule. | Whitelist + `blade_type` acceptance; engine `execute_grant_blade_heart` consumes it at yell time. | `orange_grant_applies_to_low_cost_bladeless_members`, `printed_b_heart08_is_independent_of_the_grant`, `grant_marker_is_per_player_and_expires_cleanly` |
| **PL!-bp8-013-N** 園田海未 | 常時: 成功ライブ置き場のスコア合計を参照するとき、そこにカードがあれば +2 | score-total **reference** modifier (compare PL!-bp4-008-R 小泉花陽's threshold aura) | A plain `modify_score` would have added 2 unconditionally instead of only at the point of reference. | `target: success_zone_score_ref` + `execute_*` applies the bonus inside `card_count.rs` when a condition references the total; zero when the zone is empty. | `success_zone_reference_bonus_is_staged_and_per_player`, `no_reference_bonus_without_the_member_on_stage`, `success_zone_reference_bonus_changes_a_real_score_threshold` |
| **LL-bp8-001-R＋** 矢澤にこ&宮下 愛&セラス 柳田 リリエンフェルト | 登場/ライブ成功時: デッキ上6枚を見てメンバー1枚を**このメンバーの下**に／常時: 下の**3名**のメンバーカードが持つ起動・ライブ開始時能力をすべて得る | `gain_ability_from_source` (compare PL!N-PR-026-PR 天王寺璃奈) + `look_and_select` | (a) the select destination fell through to `discard`; (b) the trigger filter kept only the FIRST icon, dropping ライブ開始時; (c) the engine copied from **any** under-card, ignoring the three names. | `under_member` select destination + `reveal`; `_trigger_filter_labels` collects every icon; `execute_gain_ability_from_source` applies `characters`. | `baton_touch_*` unaffected; `the_copy_takes_abilities_from_the_three_named_characters`, `the_copy_ignores_a_member_of_an_unnamed_character` |
| **PL!N-bp8-001-P / -P＋ / -R＋ / -SEC** 上原歩夢 | 登場: このメンバーと**ほかの『虹ヶ咲』1人**の下に、エネルギーを**それぞれ1枚まで**／ライブ成功時: 下のエネルギー1枚をウェイトで戻してもよい。そうしたとき1枚引き1枚捨てる | `place_energy_under_member` (compare PL!N-bp8-005-P ab#2, PL!N-bp8-024-N) + `sequential.conditional` | The generic parse kept the targets and dropped the destination (no energy moved); the return leg became a meaningless comparison condition with an unconditional draw. | `multiple_targets` distribution (one per host, no stacking); conditional sequential `move → draw → discard`. | `debut_places_one_energy_under_this_member_and_one_under_another`, `without_a_second_nijigasaki_member_the_extra_energy_returns_to_the_deck` |
| **PL!HS-bp8-007-P / -P＋ / -R＋ / -SEC** セラス 柳田 リリエンフェルト | 常時: 自分のステージに**アクティブ状態の「桂城 泉」**がいるかぎり、**自分と相手**のステージの**コスト4以下**メンバーの**起動能力**は起動できない | `cannot_activate` (AUTO-activation ban) — but this is manual, cost-bounded, both-stage, live | The generic rule parsed it as `activate_ability` — the literal **opposite** — and dropped 「桂城 泉」. | New `restriction_type: block_start_abilities`; `start_ability_activation_suppressed()` re-evaluates the printed condition live; gates at action generation **and** execution. | `cost_four_start_abilities_are_locked_while_the_named_member_is_active`, `waiting_the_named_member_reopens_start_abilities`, `the_lock_is_cost_bounded_and_covers_both_stages` |
| **PL!HS-bp8-004-P / -P＋ / -R＋ / -SEC** 百生吟子 | 登場: 1枚引く。**「日野下花帆」とバトンタッチして登場した場合**、さらに1枚引く | から-form `baton_touch_source` | The と-form clause was not recognised as a baton source (`sep` was guessed from the clause ending), so the extra draw fired after a baton with **anyone**. | Separator read from the printed particle; `source_character` + `characters` emitted. | `baton_touch_with_the_named_character_draws_the_extra_card`, `baton_touch_with_another_character_draws_only_the_base_card` |
| **PL!-bp8-020-L** ぶる～べりぃ♡とれいん | ライブ開始時: ウェイト状態の**「南 ことり」**1人をアクティブにする。**そうしたとき**、相手のコスト4以下1人をウェイトに | `sequential` + `conditional` “そうしたとき” (compare PL!N-bp3-008 エマ live-start activate-then-grant) | Collapsed into ONE `change_state` gated by a characterless `state_condition`: any waited member passed, and the opponent wait fired unconditionally. | Narrow handler → `sequential` of two `change_state` legs with `characters` and `conditional: true`; the second leg is skipped when the first changed nothing. | `live_start_activates_the_named_waited_kotori_then_waits_an_opponent_member`, `no_opponent_wait_when_the_named_member_is_not_waited`, `a_waited_member_with_another_name_is_not_activated` |

### 2.1b Cards covered in the second and third waves

These needed no new parser shape — the handler already existed — but their
printed **bound** was being dropped between parser and engine, so the card
either did nothing or did it too broadly. Each row names the mechanic it most
closely compares to.

| Card | Printed ability (abridged) | Closest existing mechanic | What was wrong | What was added | Tests |
|---|---|---|---|---|---|
| **PL!-bp8-003-P** 南ことり | 常時: 自分の『μ's』メンバーは「ウェイト状態のこのメンバーが『μ's』とバトンタッチするときに減る値は、このメンバーのコスト＋1に等しい」を得る／起動 ターン1回: このメンバーをウェイトにし手札1枚を控え室へ：デッキ上2枚を見て1枚手札・残り控え室 | `gain_ability` grant (compare PL!HS-bp5-022-L) + `look_and_select` | Nothing card-specific; it had simply never been driven. | Behavioural pins only. | `start_ability_pays_both_costs_then_takes_one_of_the_two_looked_at_cards`, `start_ability_is_rejected_without_a_hand_card_to_discard`, `start_ability_cannot_be_used_twice_in_one_turn` |
| **PL!-bp8-005-P** 星空 凛 | ライブ開始時: エールで公開された自分のカードの色つきブレードハートはすべて黄になる | `set_blade_type` recolour (compare PL!S-bp6-018-L) | Nothing card-specific; it had never been driven. | Behavioural pins only, including the per-player and on-stage boundaries. | `live_start_recolours_yell_blade_hearts_to_yellow`, `the_yell_recolour_does_not_reach_the_opponent`, `the_yell_recolour_needs_the_member_on_stage` |
| **PL!HS-bp8-012-N** 百生吟子 | 登場: 控え室のメンバーカードをすべてデッキの一番下へ。**3枚以上**なら heart04 ×2 | `conditional_on_result` (compare PL!S-bp7-012-L) | Nothing card-specific; it had never been driven. | Behavioural pins only, including the two-of-three negative. | `debut_moves_every_discard_member_card_to_the_deck_bottom`, `three_group_members_moved_grant_two_heart04`, `two_group_members_moved_grant_no_heart` |
| **PL!HS-bp8-008-P** 桂城 泉 | 常時: 「セラス 柳田 リリエンフェルト」がいるかぎり相手の効果ではウェイトしない／起動 ターン1回: 手札1枚を控え室に置く：**ほかの『Edel Note』1人**を控え室に置く。**そうしたとき**、これにより置いたカードを**そのメンバーがいたエリアに**登場させる | `cannot_wait_by_effect` 常時 + `preceding_moved` return (compare PL!HS-bp1-002-RM) | (a) the constant pass recorded `cannot_wait_by_effect` as a string that **nothing consulted** — only `wait_immune_members` was read, so the clause never protected anything; (b) the sacrifice leg parsed as a *condition*, so the card could revive a discard member for free, and `preceding_moved` then picked the card the **cost** discarded. | New `GameState::is_wait_immune` + `constant_wait_immune_members`, rebuilt every pass; parser emits a two-leg `sequential` with `source: preceding_moved` / `destination: same_area`; `preceding_moved` now applies the effect's full filter, not just characters. | `the_named_partner_makes_this_member_wait_immune`, `the_wait_immunity_lapses_when_the_named_partner_leaves`, `an_opponent_effect_really_cannot_wait_the_protected_member`, `the_same_opponent_effect_does_wait_the_member_without_the_partner`, `the_sacrifice_ability_cannot_revive_a_member_from_the_discard`, `the_sacrifice_ability_returns_the_sacrificed_member_to_its_own_area` |
| **PL!N-bp8-027-L** 約束になれ僕らの歌 | ライブ成功時: 以下から1つ — 控え室の『虹ヶ咲』1枚をデッキの一番上へ／エネルギーデッキから1枚を『虹ヶ咲』メンバーの下へ | `choice` with two `options` (compare PL!-pb2-015-P＋) | Nothing card-specific; the fork had never been driven on a live. | Behavioural pins on both branches plus the no-host boundary. | `live_success_offers_the_two_printed_branches`, `option_one_returns_a_nijigasaki_card_to_the_top_of_the_deck`, `option_two_places_an_energy_card_under_the_nijigasaki_member`, `option_two_does_nothing_without_a_nijigasaki_member_on_stage` |
| **PL!-bp8-001-P** 高坂穂乃果 | 常時: 成功ライブ置き場のスコア合計が**6以上**であるかぎり、ライブ置き場の**元々のスコアが4以下**の『μ's』ライブの必要ハートを heart0 −1 | `modify_required_hearts` bounded by a PRINTED score (compare PL!-bp6-022-L, which is the ≥ form) | Two holes: (a) the constant pass had **no arm** for a stage-printed `modify_required_hearts` (only the `…Global` form and the success-zone path existed), so the effect never ran; (b) the parser emitted `original_operator` but **no `original_count`**, because `_COUNT_PATTERNS` knows `N以上` but not `N以下` — and the engine treats a missing threshold as "accept every card". | New constant arm + `mods.constant_stage_need_heart` subtract/re-add bookkeeping; parser reads the 「元々のスコアがN…」 bound directly. | `only_lives_whose_printed_score_is_four_or_less_lose_a_heart`, `below_six_points_in_the_success_zone_nothing_is_reduced`, `exactly_six_points_is_enough` |
| **PL!HS-bp8-013-N** 徒町小鈴 | ライブ開始時: ライブ置き場に『DOLLCHESTRA』のカードがあればブレード×3 | `gain_resource(blade)` behind a `group_condition` on the live zone | Nothing card-specific; it had never been driven. | Behavioural pins including the wrong-group and empty-zone boundaries. | `a_dollchestra_live_in_the_live_zone_grants_three_blades`, `a_live_of_another_group_grants_no_blade`, `an_empty_live_zone_grants_no_blade` |
| **PL!HS-bp8-001-P** 日野下花帆 | 登場: デッキ上3枚を控え室へ。それらが**すべて**『スリーズブーケ』ならエネルギー2枚をアクティブに | `sequential` + `card_count_condition` over `preceding_moved` (compare PL!HS-bp2-011-R) | Nothing card-specific; the 「すべて」 gate had never been driven. | Behavioural pins: all-three passes, two-of-three fails, and the mill happens either way. | `three_song_for_sugar_members_activate_two_energy`, `two_song_for_sugar_and_one_other_card_activate_nothing` |

### 2.2 Parser-wide fixes (not card-specific)

| Area | Change |
|---|---|
| Action whitelist | `grant_blade_heart` added (it was implemented in Rust but flagged “Unknown action type” on every extraction). |
| Semantic rule: energy | `per_unit_location = energy_deck` / `energy_zone` now counts as an energy-zone operation (per-card cost auras). |
| Semantic rule: card property | `blade_type` now counts as a card-property encoding (blade-heart **grants**). |
| `_SELECT_DESTINATION_PHRASES` | `このメンバーの下に置` → `destination: under_member`; `reveal` scoped to that leg so other select legs keep their historical encoding. |
| `_trigger_filter_labels` | Collects **every** trigger icon between 「持つ」 and the grant verb (was: only the first), so 「起動能力とライブ開始時能力をすべて得る」 keeps both. |
| `_try_baton_touch` | Reads the particle actually printed after the quoted name (`と` / `から`) instead of inferring it from the clause ending. |
| BP08 custom handlers | `_try_bp8_start_ability_lock`, `_try_bp8_energy_under_two_members`, `_try_bp8_energy_return_then_draw`, `_try_bp8_activate_named_then_wait`, `_try_bp8_sacrifice_then_return` — each anchored to its exact printed clause, registered narrowest-first. |
| `_fill_defaults` original-value block | Reads a printed SCORE bound of the 「元々のスコアがN以下」 form directly. `extract_count` only knows `N以上` (there is no `N以下` pattern), so `original_count` was silently omitted and the engine's `OriginalScoreFilter` — which treats a missing threshold as "accept" — reduced **every** 『μ's』 live instead of only the ≤4 ones (PL!-bp8-001-P). |

### 2.3 Engine-wide fixes (shared by many cards)

| Function | Change |
|---|---|
| `ability/condition/card_count.rs::card_matches_count_filters` | Now starts from `condition.filter_subset()`, so `characters`, `exclude_characters`, `exclude_group_names` and `card_names` actually reject cards. Previously a `state_condition` naming a character matched **any** member in that state — this affected the 桂城 泉 lock and 南 ことり gate. |
| `ability/condition/movement.rs::evaluate_baton_touch_condition` | Now applies `exclude_characters` for 「「X」以外の…からバトンタッチして登場した場合」 (PL!HS-sd1-005-SD 徒町小鈴 used to fire when baton-touched FROM 徒町小鈴). |
| `ability/effects/ability_ops.rs::execute_gain_ability_from_source` | Applies `characters` to the under-card donors. |
| `ability/effects/move/handlers.rs` | (a) `under_member` select places under the **activating** member; (b) `multiple_targets` energy placement distributes one per host and returns overflow to the energy deck instead of stacking. |
| `ability/util.rs::start_ability_activation_suppressed` | New live, conditional, cost-bounded, both-stage 起動 lock evaluator. |
| `core/game_state/mod.rs::is_wait_immune` | New shared predicate replacing three hand-rolled copies of the `wait_immune_members` scan. Reads the trigger-registered list **and** the constant `cannot_wait_by_effect` protection, and takes the *acting* player so the owner's own effects are never blocked by 「相手の効果によっては」. |
| `core/game_state/modifiers.rs` constant pass | Two new arms: (a) `cannot_wait_by_effect` now registers into `constant_wait_immune_members`, rebuilt on every pass (nothing used to read the recorded string at all); (b) `ModifyRequiredHearts` printed on a **stage** card, targeting the live zone — previously only `ModifyRequiredHeartsGlobal` and the success-zone path existed, so PL!-bp8-001-P never ran. Bookkeeping lives in `mods.constant_stage_need_heart` (subtract-then-re-add, same contract as the global list). |
| `ability/effects/move/source.rs` | `source: "preceding_moved"` now applies the effect's **full** filter via `matching_ids_filtered`, not only `characters`. `selection.moved_cards` is shared with the COST phase, so without the filter the return leg picked the card the cost discarded and deployed it (PL!HS-bp8-008-P). |
| `core/game_state/modifiers.rs` | `block_start_abilities` is excluded from the standing-prohibition accumulator (it is evaluated live, not parked). |

---

## 3. What has NOT been worked on

“No coverage” means: the ability **parses** to a known action and the generic
Rust handler exists, but **no test drives this specific card**. It is not a
claim that the card is broken — it is a claim that its printed text is not yet
proven end-to-end. `cards/pipeline_report.py` reports **0** semantic issues and
**0** custom/do-nothing effects, so there is no known parser hole; the gap is
behavioural proof.

Current split of the 100 BP08 print groups (a print group is one name+type with
one ability signature, so art/rarity variants collapse into one row):

| Status | Count |
|---|---|
| Fully covered (every ability has a test) | **23** |
| Has abilities, **no** card-specific test | **53** |
| Vanilla (no ability) | **24** |

### 3.1 Covered print groups (23)

`LL-bp8-001-R＋`, `PL!-bp8-001-P`, `PL!-bp8-003-P`, `PL!-bp8-005-P`,
`PL!-bp8-013-N`, `PL!-bp8-015-N`, `PL!-bp8-018-N`, `PL!-bp8-019-L`,
`PL!-bp8-020-L`, `PL!-bp8-023-L`, `PL!HS-bp8-001-P`, `PL!HS-bp8-004-P`,
`PL!HS-bp8-005-P`, `PL!HS-bp8-007-P`, `PL!HS-bp8-008-P`, `PL!HS-bp8-012-N`,
`PL!HS-bp8-013-N`, `PL!HS-bp8-015-N`, `PL!N-bp8-001-P`, `PL!N-bp8-005-P`,
`PL!N-bp8-017-N`, `PL!N-bp8-024-N`, `PL!N-bp8-027-L`.

### 3.2 Not covered (53) — no behavioural test yet

| Card | Name | Type | Parsed actions |
|---|---|---|---|
| PL!-bp8-002-P | 絢瀬絵里 | メンバー | change_state |
| PL!-bp8-004-P | 園田海未 | メンバー | modify_cost |
| PL!-bp8-006-P | 西木野真姫 | メンバー | move_cards |
| PL!-bp8-007-P | 東條 希 | メンバー | sequential |
| PL!-bp8-008-P | 小泉花陽 | メンバー | move_cards |
| PL!-bp8-009-P | 矢澤にこ | メンバー | sequential, move_cards |
| PL!-bp8-010-N | 高坂穂乃果 | メンバー | move_cards |
| PL!-bp8-011-N | 絢瀬絵里 | メンバー | change_state |
| PL!-bp8-012-N | 南ことり | メンバー | move_cards |
| PL!-bp8-014-N | 星空 凛 | メンバー | draw_card |
| PL!-bp8-017-N | 小泉花陽 | メンバー | look_and_select |
| PL!-bp8-021-L | それは僕たちの奇跡 | ライブ | look_and_select |
| PL!-bp8-022-L | Hello,星を数えて | ライブ | modify_score |
| PL!-bp8-024-L | SUNNY DAY SONG | ライブ | sequential |
| PL!-bp8-025-L | にこぷり♡女子道 | ライブ | sequential |
| PL!HS-bp8-002-P | 村野さやか | メンバー | gain_resource, sequential |
| PL!HS-bp8-003-P | 大沢瑠璃乃 | メンバー | discard_until_count, gain_resource |
| PL!HS-bp8-006-P | 安養寺姫芽 | メンバー | look_and_select |
| PL!HS-bp8-009-N | 日野下花帆 | メンバー | move_cards |
| PL!HS-bp8-010-N | 村野さやか | メンバー | move_cards |
| PL!HS-bp8-011-N | 大沢瑠璃乃 | メンバー | move_cards |
| PL!HS-bp8-014-N | 安養寺姫芽 | メンバー | draw_card, move_cards |
| PL!HS-bp8-016-N | 桂城 泉 | メンバー | move_cards |
| PL!HS-bp8-017-L | Bloom the smile, Bloom the dream! | ライブ | sequential |
| PL!HS-bp8-018-L | Holiday∞Holiday | ライブ | modify_score |
| PL!HS-bp8-019-L | 不思議と君とライブラリー | ライブ | sequential, modify_score |
| PL!HS-bp8-020-L | アイシイ | ライブ | sequential |
| PL!HS-bp8-021-L | みらくりえーしょん | ライブ | sequential |
| PL!HS-bp8-022-L | トモダチになれる場所 | ライブ | gain_resource, move_cards |
| PL!HS-bp8-023-L | EdelinieN | ライブ | sequential |
| PL!N-bp8-002-P | 中須かすみ | メンバー | gain_resource |
| PL!N-bp8-003-P | 桜坂しずく | メンバー | look_and_select |
| PL!N-bp8-004-P | 朝香果林 | メンバー | move_cards, sequential |
| PL!N-bp8-006-P | 近江彼方 | メンバー | look_and_select |
| PL!N-bp8-007-P | 優木せつ菜 | メンバー | sequential |
| PL!N-bp8-008-P | エマ・ヴェルデ | メンバー | sequential |
| PL!N-bp8-009-P | 天王寺璃奈 | メンバー | draw_card, move_cards |
| PL!N-bp8-010-P | 三船栞子 | メンバー | modify_score |
| PL!N-bp8-011-P | ミア・テイラー | メンバー | sequential, move_cards |
| PL!N-bp8-012-P | 鐘 嵐珠 | メンバー | draw_card |
| PL!N-bp8-014-N | 中須かすみ | メンバー | gain_resource |
| PL!N-bp8-016-N | 朝香果林 | メンバー | change_state |
| PL!N-bp8-018-N | 近江彼方 | メンバー | sequential |
| PL!N-bp8-019-N | 優木せつ菜 | メンバー | sequential |
| PL!N-bp8-021-N | 天王寺璃奈 | メンバー | sequential |
| PL!N-bp8-022-N | 三船栞子 | メンバー | gain_resource |
| PL!N-bp8-023-N | ミア・テイラー | メンバー | gain_resource |
| PL!N-bp8-025-L | 虹色Passions！ | ライブ | draw_card |
| PL!N-bp8-026-L | Solitude Rain | ライブ | conditional_on_result |
| PL!N-bp8-028-L | Dress Code | ライブ | conditional_on_result |
| PL!N-bp8-029-L | Circle of Love | ライブ | sequential |
| PL!N-bp8-030-L | Stay | ライブ | modify_required_hearts, sequential |
| PL!N-bp8-031-L | Eutopia | ライブ | gain_ability |

Every `-P＋ / -R＋ / -SEC / -SECL / -SECE / -PE` art or rarity variant of a row
shares that row's parsed ability set, so a test written for the base print
covers the variants too.

### 3.3 What still needs to be ADDED (ranked)

1. **Behavioural tests for the 53 rows above.** Highest-value first, because the
   generic handler has never been driven with these shapes:
   * `PL!N-bp8-029-L` Circle of Love — surplus-heart consumption (`余剰ハート`),
     which no BP08 test currently exercises.
   * `PL!-bp8-009-P` 矢澤にこ / `PL!-bp8-007-P` 東條 希 — multi-leg
     `sequential` with `move_cards`, the shape most likely to hide an ordering
     bug.
   * `PL!HS-bp8-020-L` アイシイ — a `sequential` **inside** a `sequential`
     (nested compound), which no BP08 test covers.
   * `PL!N-bp8-031-L` Eutopia — live-card `gain_ability` (granting an ability to
     a live card rather than to a member).
   * `PL!HS-bp8-002-P` 村野さやか — `per_unit` blade aura keyed on cost, plus a
     live-start cost +5 that gates a ≥20 follow-up. Note the follow-up needs a
     second cost raiser on stage to ever fire, so the test has to build one.
2. **Yell / `revealed_cards` coverage.** Several BP08 payoffs read
   “エールにより公開された自分のカード” (`PL!-bp8-022-L`, `PL!N-bp8-010-P`,
   `PL!-bp8-008-P`, `PL!N-bp8-003-P`). Only the Snow halation grant and the
   星空 凛 recolour are tested; the others need a live-resolution harness.
3. **Multi-copy / variant parity.** Tests use one print per group. A cheap
   ratchet would assert each variant resolves to the same ability set (already
   guaranteed by `abilities.json` dedup, but not asserted in Rust).
4. **FAQ rulings for BP08.** `cards.json` `faq` arrays are empty for every BP08
   card; no Q-ruling has been encoded. If official Q&A lands, it needs the
   usual `qa_data.json` treatment.

---

## 4. Shared-evaluator fix that is NOT BP08 (but landed with this work)

| Card | Issue | Fix | Test |
|---|---|---|---|
| PL!HS-sd1-005-SD 徒町小鈴 | 「「徒町小鈴」以外の『蓮ノ空』のメンバーからバトンタッチして登場した場合」 — `exclude_characters` was parsed but ignored by `evaluate_baton_touch_condition`, so a baton touch FROM 徒町小鈴 still fired. | Evaluator now rejects a replaced member that matches `exclude_characters`. | `baton_from_another_ren_member_recovers_a_live_card`, `baton_from_the_excluded_character_does_not_recover_a_live_card` |

---

## 5. Where the tests live

| File | Contents |
|---|---|
| `engine/tests/test_modules/rules/ver109_bp08_test.rs` | Sections 1–18: every BP08 card with a behavioural pin (52 tests). |
| `engine/tests/test_modules/rules/baton/baton_touch_excluded_character_source_test.rs` | The `exclude_characters` baton fix (2 tests). |
| `engine/tests/TEST_COVERAGE.md`, `TEST_INVENTORY.{json,md}`, `docs/ABILITY_MATRIX.md` | Generated coverage views; regenerate, never hand-edit. |

---

## 6. Reproducing

```bash
# regenerate every artifact from cards/cards.json
py -3 cards/refresh.py --no-images

# verify freshness + parser round-trip + provenance + art parity
py -3 cards/refresh.py --check

# wider diagnostics (action/condition histograms, uncovered abilities)
py -3 cards/pipeline_report.py

# the only verification gate
cd engine && cargo test --test run_all
```

Expected: `refresh.py --check` prints `PASS` on all five gates and `clean`;
`pipeline_report.py` reports `semantic issues: 0`; the Rust suite is fully green.

Last verified state of this tree:

```
refresh.py --check   →  PASS build provenance / parser round-trip /
                        inventory freshness / name_key freshness /
                        card art parity        →  clean
cargo test --test run_all  →  4605 passed; 0 failed; 0 ignored
test_inventory.py    →  1029/1093 unique abilities referenced by a test
                        (64 untested), 900 cards, ~4612 tests
```

`test_output/` is git-ignored and never committed.
