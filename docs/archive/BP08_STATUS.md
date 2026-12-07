# BP08 / ver.1.09 — implementation status

Single source of truth for **what has and has not been worked on in BP08**.

* Latest expansion in this tree: **BP08** (`cards/cards.json` holds 2872 cards, of
  which **169** are `-bp8-`; there are **no** `bp9` entries).
* 169 BP08 cards: 6 `LL!` (5 energy + 1 member), 48 `PL!` (μ's), 49 `PL!HS`
  (蓮ノ空), 66 `PL!N` (虹ヶ咲) — counting every art/rarity variant and energy
  reprint. Collapsing art/rarity variants (same name + same ability signature)
  leaves **100 print groups**: 76 covered, 0 with no card-specific test,
  24 vanilla — plus the energy cards (§3.1/§3.2 were reconciled in wave 7,
  again after wave 9, again after wave 10, again after wave 11, and again after
  wave 12; waves 5 and 6 added rows to §2.1b without moving them out of §3.2;
  waves 13, 14 and 15 added no new print group, only sensitivity).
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
| Full Rust suite | `cd engine && cargo test --test run_all` | **4856 passed; 0 failed; 0 ignored** |
| Parser round-trip + semantic baseline | `py -3 cards/ability_extraction/extract_card_abilities.py --validate-only` | 0 mismatches, 0 issues |
| Artifact freshness (6 gates) | `python cards/refresh.py --check` | PASS ×6, `clean` |
| Inventory + quality ratchets | `python cards/test_inventory.py --check --check-json` | PASS; 1093/1093 abilities referenced, 4862 parsed tests, 345 baselined BLIND drain loops across 154 files |
| Pipeline dashboard | `py -3 cards/pipeline_report.py` | `semantic issues: 0`; `custom/do_nothing: 0`; `untested: 0 / 936` |
| Group-filter validator | inside the extractor | “All bracketed names have matching filter fields.” |

`cargo check` / `cargo build` are **not** used in this project (see `AGENTS.md`).

**Note on the drain-loop ratchet (2026-11-22).** The counter used to match every
`while …has_pending_choice()` loop, which reported 629 sites of which 276 were already
correct — loops that match on `Choice`, check `pending_choice_type`, assert the kind, or
delegate to a strict helper. A metric that includes the correct sites cannot reach zero, and
a ratchet that cannot reach zero can never become a ban. It now counts only **blind** bodies
(no dispatch, no kind check, no assertion, no strict helper): **345 sites in 154 files**, the
number that actually has to go down.

The adjacent tier — loops that *do* dispatch but whose catch-all answers instead of stopping —
was closed on 2026-11-22 by the panic-probe method (`FINDINGS.md` DRN-1): **98 arms, 76 of which
never fired** and are now `panic!` tripwires, 22 named. It does not move the 345, which are the
loops that never look at the prompt at all.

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

### 2.1b Cards covered in the second, third and fourth waves

These needed no new parser shape — the handler already existed — but their
printed **bound** was being dropped between parser and engine, so the card
either did nothing or did it too broadly. Each row names the mechanic it most
closely compares to.

The fourth wave (rows after 日野下花帆) is the one that matters
methodologically: every freshness gate was **clean** while these cards were
still wrong. `refresh.py --check` proves the generated artifacts agree with each
other; it cannot prove the printed text was encoded. Those rows are the evidence.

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
| **PL!HS-bp8-002-P** 村野さやか | 常時: 「このメンバーのコスト５につき、ブレードを得る」 | cost-keyed per-unit constant (compare PL!-bp6-003-R) | The bare-keyword fallback in `_per_unit_count_type` ran **after** the `コストNにつき` branch and overwrote `per_unit_type: "cost"` with `"member"`, so the engine counted stage members instead of dividing the host's cost. | The explicit `コストNにつき` branch now owns the field; `constant_per_unit_units` takes the host's effective cost (`constant_host_cost`, base + modifier, floored). | `saya_aura_scales_with_her_own_cost`, `saya_aura_ignores_the_rest_of_the_stage`, `saya_aura_follows_a_cost_boost` |
| **PL!N-bp8-031-L** Eutopia | ライブ成功時: 自分と相手のステージで**ほかのすべてのメンバーより多くのハート**を持つメンバーは「常時 ライブの合計スコア＋１」を得る | `gain_ability` with a superlative picker (compare PL!N-bp4-010-L's most-hearts condition) | The superlative was dropped entirely: the encoding was `all: true` + `target: "both"`, which the generic both-targets path executed **twice** (once per side) over every member. | `picker: "most_hearts"` on the gain_ability node (existing free-form field, no new wire type); `ConditionContext::most_hearts_recipients` selects the unique winner across both stages; `handle_both_targets` skips the duplication for that picker. | `only_the_member_with_the_most_hearts_gains_the_score`, `a_tie_for_most_hearts_grants_nothing`, `the_bonus_does_not_fire_without_a_live_success`, `the_gain_is_scoped_to_one_member_not_every_member` |
| **PL!N-bp8-029-L** Circle of Love | ライブ成功時: 自分の余剰ハート heart02 **2つにつき**スコア＋1、**＋3まで**。その後、余剰ハートをすべて失う | surplus-heart resource (`resource: "surplus_heart"`) + per-unit score cap | Two holes: the 「2つにつき」 counter was decoded as `paid_energy` (the wire alias maps `つ` to it), so it counted the energy paid for the ability's cost; and the printed 「＋3までしか増えない」 cap landed on the surplus-**loss** leg instead of the score leg. | `_fix_surplus_heart_per_unit` retypes the counter to `surplus_heart`; `_fix_score_increase_cap` moves `max_repeats` onto the `modify_score` leg; `surplus_heart_count_for` reads the per-colour snapshot (`PerformanceSnapshot::surplus_hearts`) so the score is computed **before** the loss zeroes it. | `circle_of_love_scores_one_per_two_surplus_hearts`, `circle_of_love_caps_at_three`, `circle_of_love_loses_every_surplus_heart_after_scoring`, `circle_of_love_ignores_hearts_of_other_colours`, `circle_of_love_scores_nothing_without_surplus` |
| **PL!-bp8-007-P** 東條 希 | 登場: デッキ上4枚を控え室へ。それらの中に『μ's』のライブカードがあれば、ライブ終了時までブレードを得る | `sequential` + `card_count_condition` over `preceding_moved` (compare PL!HS-bp8-001-P) | Nothing card-specific; the 「それらの中に」 gate had never been driven on a **group + card-type** pair. | Behavioural pins: a μ's live among the four grants a blade; another group's live, and a μ's **member**, do not. | `nozomi_mills_exactly_four_and_gains_a_blade_for_a_muse_live`, `nozomi_gains_no_blade_without_a_muse_live_among_the_four`, `nozomi_gate_rejects_a_live_card_of_another_group` |
| **PL!-bp8-009-P** 矢澤にこ | 常時: このメンバーの下の**コストの異なる**メンバーカード1枚につき、コスト＋2 し heart01 とブレードを得る／起動 ターン2回: 手札のメンバーカード1枚をこのメンバーの下に置く | cost aura + `per_unit` under-member counter (compare PL!HS-bp6-005-R) | Two holes: 「コストの異なる」 was read as a plain card tally (three cards sharing one cost counted three times); and the whole 常時 aura lived inside a **nested `sequential`**, which the constant pass never descended into, so nothing was applied at all. | `per_unit_aggregate: "distinct_cost"` (existing free-form field) + `distinct_cost_units` counting distinct **effective** costs; both constant passes now walk `sequential` roots and nested wrappers (`collect_constant_sequential_leaves`). | `nico_with_an_empty_stack_has_no_aura`, `nico_scales_one_step_per_distinct_cost`, `nico_duplicate_costs_count_once_not_once_per_card`, `nico_ignores_non_members_under_her`, `nico_counts_only_the_cards_under_herself` |
| **PL!HS-bp8-020-L** アイシイ | ライブ開始時: メンバー**2人**をウェイトにしてもよい：必要ハート heart00 ×3 減らす。**これによりウェイトにしたメンバー**は次のターンのアクティブフェイズにアクティブしない／ライブ開始時: 『DOLLCHESTRA』のメンバー**1人**のコスト＋5。その後、自分の『蓮ノ空』メンバーのコスト合計が**30以上**ならスコア＋1 | optional `change_state` cost + delayed `cannot_activate` keyed on the cost's victims; cost boost gating a total-cost condition | Three holes: (a) the anaphora 「これによりウェイトにしたメンバーは」 was materialised as a **second** `change_state`, waiting a *third* member and locking that one; (b) the 「1人」 cost boost carried no `target`, so the implicit single-member pick was never inserted and +5 hit **every** 『DOLLCHESTRA』 member; (c) the exact count 「2人」 was treated as a ceiling, so one member could pay it. | `_fix_cost_waited_delayed_restriction` collapses the wrapper to one `restriction` with `anaphora: "cost_waited"`, which `execute_restriction` keys on `last_cost_waited_members`; `_fix_single_member_cost_pick_without_target` fills the implied target and re-runs the pick insertion; both cost-payment paths now reject an exact count that cannot be met (and decline the offer instead of running the effect for free). | `aiishi_paying_the_wait_cost_reduces_required_hearts_and_locks_the_waited_members`, `aiishi_declining_the_wait_cost_changes_nothing`, `aiishi_the_wait_cost_needs_two_members`, `aiishi_the_cost_boost_is_evaluated_before_the_thirty_cost_gate`, `aiishi_the_thirty_cost_gate_stays_closed_below_the_threshold`, `aiishi_non_rennosora_members_do_not_count_toward_the_total`, `aiishi_offers_only_dollchestra_members_for_the_cost_boost` |
| **PL!N-bp8-030-L** Stay | ライブ成功時: 自分のデッキの上からカードを5枚控え室に置く。それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』のメンバーカードがある場合、このカードのスコアを＋１する | `sequential` + `card_count_condition` over `preceding_moved` (compare PL!-bp8-007-P) | **Three** drops, all in the condition: it was a `comparison_condition` (a cost TOTAL, not an existence test), it had **no** `source: preceding_moved` (so it read the wrong zone), and the engine's moved-set filter only understood `HasBladeHeart` — `cost_limit` and `NoBladeHeart` were ignored, while `route_location_condition` sent every `NoBladeHeart` condition to the location evaluator, which has no moved path at all. | Parser's `_walk_propagate_sequential_links` converts this shape to `card_count_condition` + `preceding_moved` and normalises `has_blade_heart` + `negation` to `no_blade_heart`; `resolve_moved_cards_source` now applies the printed cost bound and the `NoBladeHeart` property; `route_location_condition` keeps moved-source `NoBladeHeart` on the count path. | `stay_mills_five_and_scores_for_a_qualifying_nijigasaki_member`, `stay_does_not_score_when_the_nijigasaki_member_has_a_blade_heart`, `stay_does_not_score_when_the_nijigasaki_member_costs_less_than_nine`, `stay_does_not_score_for_a_member_of_another_group`, `stay_ignores_a_qualifying_card_below_the_top_five` |
| **PL!-bp8-022-L** Hello,星を数えて | ライブ成功時: エールにより公開された自分のカードの中に **b_heart05 を持つカードが5枚以上**ある場合、このカードのスコアを＋１する | revealed-cards blade-heart count (compare PL!-bp8-023-SECL ab#1, which is the same shape for the ORANGE heart) | The blade-heart icon was recognised only for **orange** (`if "{{blade_heart08.png" in text`), so `b_heart05` fell through and the condition came out as a bare 「5枚以上」 over the **entire reveal buffer** — no colour, no blade heart, no filter at all. A second pass (`_fix_leaked_condition_heart_colors`) would have stripped a correct filter too: its exemption named `{{blade_heart08.png` alone. The engine had the matching hole — the revealed-cards blade branch required the colour to be Orange, and every other colour fell into `count_filtered`, whose `card_matches_heart_colors` reads **`base_heart`**, not `blade_heart`. | The icon rule is now general and anchored on 「…を持つ」 (`re.search(r"\{\{blade_heart0(\d)\.png\|b_heart0(\d)\}\}を持つ")`), so `set_blade_type` lists cannot reach it; the stripper exempts any blade-heart icon; the engine branch counts every blade colour through one predicate, `card_holds_blade_heart_color` (`card_has_orange_blade_heart` is now a thin wrapper over it). | `hello_counts_five_cards_holding_the_blue_blade_heart`, `hello_does_not_count_cards_with_a_different_blade_heart`, `hello_counts_only_the_matching_reveals_out_of_a_larger_pool`, `hello_needs_five_not_four`, `hello_scores_nothing_on_an_empty_reveal_buffer` |
| **PL!N-bp8-010-P** 三船栞子 | ライブ成功時: エールにより公開された自分のカードの中に**ブレードハートを持たない『虹ヶ咲』のメンバーカードが3枚以上**ある場合、ライブの合計スコアを＋１する | revealed-cards count with a property + group filter (compare PL!SP-pb2-008-R) | **Nothing** — this row is coverage, not a fix. Verified by reverting the wave's changes and re-running: all four tests pass on the pre-fix build too. It is listed because the group filter only survives when the count goes through `matching_card_ids`, and nothing pinned that for a `revealed_cards` count before. | Behavioural pins only, including the blade-heart and wrong-group boundaries. | `shioriko_scores_three_bladeless_nijigasaki_members`, `shioriko_needs_three_not_two`, `shioriko_excludes_nijigasaki_members_that_have_a_blade_heart`, `shioriko_excludes_bladeless_members_of_another_group`, `shioriko_scores_nothing_on_an_empty_reveal_buffer` |
| **PL!N-bp8-025-L** 虹色Passions！ | ライブ成功時: 自分のステージにいる**エネルギーカードが下にある『虹ヶ咲』のメンバー1人につき**、カードを1枚引く | per-unit draw (compare PL!-pb2-018-P＋, the `change_state`-scoped draw) | The unit is a **member holding an energy card under it** — not a member, and not an energy card. It parsed as `per_unit_type: "member"` **plus** `card_type: "energy_card"`: `member` counts every staged member and ignores the stack, while `card_type` is read by the draw path as a filter on the cards **being drawn**, so the effect would have drawn only energy cards. Once the unit existed, a second drop surfaced: `group_names` never reached the multiplier, so a Liella! member with an energy under it still drew. | New `per_unit_type: "member_with_energy_under"` walks `stage.under_cards` by slot and admits a slot only when something under it `is_energy()`; the parser retypes the clause and **drops** the `card_type`; `calculate_per_unit_multiplier` now takes `card_db` + `group_names` and applies the group to this unit only (the bare `member` arm is left alone — 29 cards depend on their group being filtered elsewhere). | `nijiiro_draws_one_for_a_member_holding_an_energy_card`, `nijiiro_draws_one_per_qualifying_member`, `nijiiro_draws_nothing_for_a_member_with_an_empty_stack`, `nijiiro_draws_nothing_when_the_card_under_is_not_an_energy_card`, `nijiiro_ignores_members_of_another_group`, `nijiiro_counts_only_the_qualifying_member_among_several` |
| **PL!HS-bp8-009-N** 日野下花帆 | 登場: 自分の控え室から**コスト9以下のメンバーカード1枚**をデッキの一番上に置いてもよい | optional `move_cards` discard → deck_top (compare PL!-bp8-003-P) | **Nothing** — the parse is already right (`cost_limit: 9` `<=`, `count: 1`, `card_type: member_card`, `optional: true`). Listed as coverage: the bound case puts the EXCLUDED card first in the discard, so an unfiltered candidate list hands back index 0 and moves it. | Behavioural pins only. | `hanaho_puts_a_cost_nine_member_from_the_discard_on_top_of_the_deck`, `hanaho_may_decline_and_nothing_moves`, `hanaho_offers_only_members_of_cost_nine_or_less`, `hanaho_cannot_take_a_live_card_from_the_discard` |

### 2.1c Wave 7 — the `move_cards` cluster and the last two yell/reveal payoffs

Seven print groups pinned end-to-end in sections 29–35 (34 tests). **No parser
change was needed** — the encodings were already right. Two real engine gaps
were found and closed; the other five cards are coverage only. Every fix was
proved by reverting `engine/src/ability/effects/move/source.rs` to HEAD and
re-running: 3 tests fail on the unfixed build with the printed clause in the
panic message, and all 4703 pass with it restored.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!-bp8-006-P / -R** 西木野真姫 (+ sibling **PL!N-bp8-002-P / -R** 中須かすみ) | 起動: 「E E／このカードを控え室からデッキの一番下に置く：自分の控え室から『μ's』のライブカードを1枚手札に加える」 | `sequential_cost` leg 2 is `move_cards { source: discard, destination: deck_bottom, self_cost: true }`. `resolve_from_standard_zone` special-cased `self_cost` **only for `Zone::Hand`**. Discard self-cost raised a bogus `SelectCard { zone: "discard", count: 0 }`, left the move unresolved, and the ability's EFFECT then overwrote the shared `spawn_context.destination` — so the paid card landed in **hand** instead of the deck bottom. Measured: `deck_bottom` held a filler, not Maki. | A `self_cost && src_zone == Some(Zone::Discard)` arm removes the activating card from `waitroom` and returns it directly. Only four printed cards use this shape (the two BP08 `-P`/`-R` pairs). | `maki_cost_puts_the_activating_card_on_the_deck_bottom` (**discriminator**), `maki_recovers_a_mus_live_card_from_the_discard`, `maki_recovers_only_a_mus_live_card`, `maki_cannot_recover_a_member_card`, `maki_activation_is_gated_on_being_in_the_discard`, `the_sibling_discard_self_cost_also_reaches_the_deck_bottom` |
| **PL!-bp8-008-P** 小泉花陽 | ライブ成功時: 手札1枚を控え室に置いてもよい：「エールにより公開された**自分の**カード」から『μ's』のカード1枚を手札に加える | The **condition/count** side has long scoped reveals by seat (`revealed_cards_scoped_to` → `util::revealed_cards_for_seat`), but the **move** side `resolve_from_revealed_cards` scanned the entire global `gs.revealed_cards`. An opponent-owned μ's reveal at index 0 was handed back. Measured with the opponent's reveal first: `opp_mus in hand=true, own_mus in hand=false`. | Build the eligible reveal-index set from `revealed_card_meta.owner` when `target` is `"self"` / `"opponent"`, using the **same fail-open policy as the helper**: an untracked reveal (`owner: None`, which legacy paths and most fixtures produce) stays eligible, so no existing card's count can be zeroed. | `hanayo_never_takes_an_opponents_yell_reveal` (**discriminator**), `hanayo_takes_nothing_when_only_opponent_cards_were_revealed` (**discriminator**), `hanayo_takes_one_mus_card_from_her_own_yell_reveals`, `hanayo_takes_exactly_one_of_two_own_reveals`, `hanayo_declining_the_optional_cost_leaves_every_reveal_alone` |
| **PL!-bp8-012-N** 南ことり | 起動: ウェイト＋手札2枚控え室 → 『μ's』ライブ1枚回収 | Coverage only. | Pins wait state, the exact 2-card hand cost, the group/live-card filter and the decline path. | 3 tests, §31 |
| **PL!HS-bp8-010-N** 村野さやか | ライブ開始時: 蓮ノ空 stage コスト合計 **25以上** → DOLLCHESTRA ライブ回収 | Coverage only. `evaluate_cost_total` reads `cost_total` (not `count`); the first fixture summed to 22 and correctly did nothing until it was rebuilt as 4 + 11 + 15 = 30. | Pins the ≥25 boundary, group-scoped total, live filter, optional decline. | 5 tests, §32 |
| **PL!HS-bp8-011-N** 大沢瑠璃乃 | 登場: **より低いコスト**のメンバーからバトンタッチ → みらくらぱーく！ライブ回収 | Coverage only. `evaluate_baton_touch_condition` compares `baton_touch_replaced_member_cost` to the activating card; `relative_to: activating` is decoded but not consumed — harmless. | Pins cheaper / higher-cost / wrong-group / member-card boundaries. | 4 tests, §33 |
| **PL!HS-bp8-016-N** 桂城 泉 | ライブ成功時: 「**スコア3以下**の『蓮ノ空』のライブカード」回収 | Coverage only. `cost_limit: 3` / `<=` looks like a cost/score mix-up, but `card_matches_cost_limit_op_for` uses `c.cost.or(c.score)` — live cards have `score` and no `cost`, so the bound is on score as printed. | Pins score 3 vs 4 boundary, group filter, live-card filter, optional decline. | 5 tests, §34 |
| **PL!N-bp8-003-P** 桜坂しずく | ライブ成功時: デッキ上5枚を見て、**ブレードハートを持たない『虹ヶ咲』メンバー**1枚を公開して手札へ、残りは控え室 | Coverage only. `execute_look_and_select` → `offer_looked_at_selection`; candidate count must be read with `pending_choice_option_count()` (filtered indices), **not** `pending_choice_count()` (the selection's `count`). | Pins the 5-card look, the bladeless+group filter, discard-remaining, reveal, decline and the exactly-one-of-two bound. | 6 tests, §35 |

Test-harness note: `w7_drain` uses `drain_choices_strict` and `w7_pay_hand_cost`
dispatches on the live `Choice` variant with a loud fallback, so this wave adds
**zero** `while has_pending_choice()` drain loops to the C9 ratchet. The cost
helper counts *original hand ids that left the hand* rather than net hand
length: resolving the cost selection also runs the effect, which adds the
recovered card back into the same hand (`-(cost) + 1`), so a length check would
report an underpaid cost.

### 2.1d Wave 8 — the 蓮ノ空 lives, part 1

Two of the six lives are pinned (sections 36–37, 11 tests). One needed a
parser fix; the other was coverage only.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!HS-bp8-019-L** 不思議と君とライブラリー | ab#0 ライブ開始時: `E` 支払ってもよい：控え室の**すべてのコスト9以下メンバーカード**をシャッフルしてデッキの下へ／ab#1 ライブ開始時: ステージに『スリーズブーケ』がおり、**かつデッキにカードが35枚以上**なら＋２ | ab#0 was already right (`all`, `cost_limit: 9` `<=`, `card_type: member_card`). **ab#1's deck count was wrong**: `_propagate_compound_branch_context` copied the sibling leg's `card_type: member_card` into 「デッキに**カード**が35枚以上」, so it counted member cards only. Measured with a 35-card deck of 30 members + 5 lives: **0** before the fix, **2** after. | Parser guard now treats a bare 「カード」 as the any-card case (§2.2). Corpus diff: exactly 2 nodes — this one, plus a `card_type: live_card` on 「自分のライブ中のカードが3枚以上」 whose zone already contains only live cards, so it is behaviourally inert. | `library_recycles_every_member_at_or_below_cost_nine`, `library_leaves_a_cost_ten_member_behind`, `library_leaves_live_cards_in_the_discard`, `library_declining_the_energy_cost_recycles_nothing`, `library_scores_two_at_thirty_five_deck_cards` (**discriminator**), `library_needs_thirty_five_not_thirty_four`, `library_needs_a_slice_member_on_stage` |
| **PL!HS-bp8-023-L** EdelinieN | ライブ開始時: 成功ライブカード置き場の『Edel Note』のカード**1枚につき**、スコア＋３し、必要ハートを heart06×3 heart00×3 増やす | Coverage only — the encoding is right, including the two-colour heart leg. `modify_required_hearts` treats `value` as **per colour**, so `value: 3` over `[heart00, heart06]` is the printed 3+3, not 3 split. Pinned because that per-colour rule is easy to "fix" into a total. | Behavioural pins: 1 card → +3 / +3 / +3, 2 cards → +6, empty zone → 0. | `edel_scores_three_per_edel_note_card`, `edel_adds_three_hearts_of_each_printed_colour_per_card`, `edel_scales_with_every_edel_note_card`, `edel_scores_nothing_without_an_edel_note_card` |

Still unpinned in this group: `PL!HS-bp8-017-L`, `-018-L`, `-021-L`, `-022-L` —
see §3.3 for the specific encoding gaps each one has.

### 2.1e Wave 9 — 「置いてもよい」 as a real gate, plus the last single-action members

Five sections (38–42, **19 tests**) pin seven print groups. Six were fresh
coverage; `PL!-bp8-005-P` was already in §3.1 for its yell recolour and now also
has its leave-stage ab#0 pinned. Two defects were real parser/engine holes; the
other five rows are coverage-only. The printed optional clause is never treated
as a forced cost: positive tests answer `conditional_optional` or
`pay_optional_cost:skip_optional_cost` first, acceptance actually moves the
printed cards, and negative tests either decline or prove the printed bound
rejects the target.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!-bp8-002-P / -R** 絢瀬絵里 | ステージから控え室に置かれたとき、このカードをデッキの一番下に置いてもよい。そうしたとき、相手の元々4ハート以下のメンバー1人をウェイト | The parser dropped the 「置いてもよい」 offer entirely and kept only the wait consequence. The deck-bottom clause did not exist in `abilities.json`, so the wait fired for free. | Narrow `_try_self_to_deck_bottom_optional` emits `conditional_on_optional`: optional `move_cards { source: discard, destination: deck_bottom, self_cost: true }`, with `_on_accept` repeating that paid move before parsing the consequence. This reuses the discard `self_cost` shape from `PL!-bp8-006-P / -R` and `PL!N-bp8-002-P / -R`; no new engine action was needed. | `eri_bp8_002_pays_deck_bottom_then_waits_a_four_heart_member`<br>`eri_bp8_002_declining_the_offer_waits_nobody`<br>`eri_bp8_002_five_printed_hearts_is_not_waited` |
| **PL!-bp8-005-P / -P＋ / -R＋ / -SEC** 星空 凛 ab#0 | Same optional self-to-deck-bottom offer. そうしたとき、控え室から heart03 を含むライブ1枚を手札に加え、手札1枚を控え室へ | Same dropped offer; the recover-and-discard consequence was unconditional and free. | The same `conditional_on_optional` handler; corpus diff is exactly these two ability groups (six prints). Acceptance pins the self-card at the deck bottom, then the heart03 live filter and the mandatory one-hand discard. | `rin_bp8_005_pays_deck_bottom_then_recovers_a_heart03_live_and_discards`<br>`rin_bp8_005_declining_the_offer_changes_nothing`<br>`rin_bp8_005_a_live_without_heart03_is_not_recoverable` |
| **PL!-bp8-011-N** 絢瀬絵里 | ライブ開始時: 成功ライブ置き場のスコア合計が6以上なら、相手の元々ブレード3つ以下のメンバー1人をウェイト | Coverage only. | Pins the exact ≥6 sum, the two-score-three-lives route to six, the score-five negative, and the blade-four target negative. | `eri_bp8_011_score_exactly_six_waits_a_blade_three_member`<br>`eri_bp8_011_two_score_three_lives_also_reach_six`<br>`eri_bp8_011_score_five_does_not_trigger`<br>`eri_bp8_011_blade_four_is_not_a_legal_target` |
| **PL!-bp8-014-N** 星空 凛 | 登場: 控え室のブレードハートを持たない『μ's』メンバー2枚を好きな順番でデッキの下に置いてもよい：カードを1枚引く | The optional gate knew only `Zone::Stage`, so a discard-sourced cost was never offered. After adding the gate, the accept path still ran only stage and energy moves: answering “pay” left both members in the 控え室 while the gated draw fired. | `gate_optional_stage_cost` became `gate_optional_zone_cost` and accepts `Zone::Stage` or `Zone::Discard`, counting candidates through `cost.filter_subset()`. `handle_optional_cost_payment` gained `from_discard` and calls `accept_optional_move_cost`. The measured trace is `[OPT_ZONE_COST_GATE] zone=Discard count=2 matching=2 source=discard dest=Some("deck_bottom")`; the move then asks `SelectTarget { target: "order" }` for 「好きな順番で」. | `rin_bp8_014_offers_pay_or_skip_for_a_waitroom_cost`<br>`rin_bp8_014_paying_moves_two_to_the_deck_bottom_and_draws`<br>`rin_bp8_014_declining_skips_the_draw`<br>`rin_bp8_014_a_blade_heart_member_cannot_pay_the_cost` |
| **PL!N-bp8-012-P** 鐘 嵐珠 | ライブ成功時: カードを1枚引く | Coverage only. | One real live-success trigger; asserts exactly one card drawn. | `ranju_bp8_012_live_success_draws_exactly_one` |
| **PL!N-bp8-016-N** 朝香果林 | 登場: 相手の元々ブレード2つ以下のメンバー1人をウェイト | Coverage only. | Pins the blade-two boundary and rejects a blade-three member. | `karin_bp8_016_debut_waits_a_blade_two_member`<br>`karin_bp8_016_blade_three_is_not_waited` |
| **PL!HS-bp8-014-N** 安養寺姫芽 | 登場: ほかの『蓮ノ空』メンバーがいれば1枚引く／ステージから控え室へ置かれたとき、手札2枚を控え室へ | Coverage only. | Pins the same-group draw gate and that the leave-stage discard is exactly two and is **not** skippable (`allow_skip == false`). | `hime_bp8_014_debut_draws_only_with_another_ren_member`<br>`hime_bp8_014_leaving_the_stage_discards_exactly_two` |

**Old tests corrected, not engine regressions.** Six legacy tests — three
`PL!N-bp3-009-R＋` cost-total branch tests, Q164's own-discard test, and the two
Rina parser-e2e Issue 2 tests — assumed the optional 「置いてもよい」 cost was
forced. Their old loops expected a second discard selection that the now-correct
pay/skip gate never raises. They were rewritten as strict prompt chains in
`live_start_own_discard_two_member_bottomdeck_hearts_q164_test.rs`,
`live_start_cost_total_8_and_25_branches_test.rs` and
`parser_issues_e2e_test.rs`: every chain asserts `saw_gate`, paying asserts
`saw_order`, unexpected prompts panic with the live choice, and a `SelectCard`
arm remains only for boards with more than two eligible discard cards. With
exactly two eligible cards the engine auto-picks them (`Exact([0, 1])`) and asks
only for the deck-bottom order. This removed four
`while …has_pending_choice()` sites; `DRAIN_LOOP_BASELINE.json` was regenerated
from 291 files / 653 sites to **289 files / 649 sites**, never weakened by hand.
(The wave-17 rename tightened it once more to the current **288 / 648**.)

Wave-9 freshness was restored the same way as the code: `cards/test_inventory.py`
regenerated `TEST_COVERAGE.md`, `ABILITY_FAMILIES.md`, `TEST_QUALITY.md`,
`ABILITY_MATRIX.md`, `TEST_INVENTORY.md` and `TEST_INVENTORY.json`;
`--update-drain-loop-baseline` regenerated the ratchet. The generated reports
now record **1064/1093 unique abilities referenced** (29 untested), **900 cards**
and **~4729 parsed test functions**. That ~4729 is the inventory parser's
estimate; **4722** is the real executed `cargo test --test run_all` total.

### 2.1f Wave 10 — nine fresh print groups, the four parser-blocked 蓮ノ空 lives, and two real engine gaps

Eleven sections (43–53, **31 tests**) move **nine** print groups from §3.2 to
§3.1: `PL!-bp8-004-P`, `PL!-bp8-010-N`, `PL!HS-bp8-017-L`, `-018-L`, `-021-L`,
`-022-L`, `PL!N-bp8-014-N`, `-022-N`, `-023-N`. `PL!N-bp8-009-P` ab#0 is
pinned in §48; ab#1 is deliberately **left** in §3.2 because its parsed tree
still has a separate encoding gap (§48 comment records this — a test would only
freeze a wrong encoding). `PL!HS-bp8-022-L` needed two sections: §49 pins ab#1
and §53 pins the newly-parseable ab#0.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!N-bp8-014-N / -022-N / -023-N**, **PL!-bp8-004-P**, **PL!-bp8-010-N** (§§43–47) | かすみ / 栞子 / ミア `gain_resource`, 海未 `modify_cost`, 穂乃果 `move_cards` | Coverage only — the parser encoding and Rust handlers were already correct. | Strict behavioural pins on the printed bound, the exact counter, and the negative path for each. No engine change. | 17 tests across §§43–49 |
| **PL!N-bp8-009-P ab#0** (§48) | 起動/ターン1回: 手札1枚をデッキの一番下に置く：カードを2枚引く | Coverage only for ab#0; ab#1 still has an encoding gap and is not pinned. | Pins the bottom-deck placement, exactly two draws, and the once-per-turn limit. | `rina_bp8_009_start_bottomdecks_one_and_draws_two`, `rina_bp8_009_start_is_limited_to_once_per_turn` |
| **PL!HS-bp8-017-L** Bloom the smile, Bloom the dream! (§50) | ライブ開始時: ライブカード置き場に『蓮ノ空』のライブが2枚以上ある場合、**このカードを手札に戻し、手札を1枚控え室に置く**。そうしたとき、ライブカード置き場のカード1枚のスコアを＋１し、必要ハートを heart00 ×2 増やす | The whole 「このカードを手札に戻し、手札を1枚控え室に置く」 first half was **absent** from the encoding; only the two payoff legs survived, read over a zone that should no longer contain this live. | `_try_bp8_live_return_then_discard_then_score` emits a `conditional: true` `sequential` of live→hand `self_target` move, hand→控え室 move, then the nested payoff `sequential`. Reuses the live→hand shape already present in `PL!N-bp7-030-L` (Cheer Mode). A separate engine fix (below) was needed before its score leg ran. | `bloom_bp8_017_returns_the_live_discards_a_hand_card_and_pays_off`, `bloom_bp8_017_does_nothing_with_only_one_live_card`, `bloom_bp8_017_does_nothing_when_a_non_hasunosora_live_is_present` |
| **PL!HS-bp8-018-L** Holiday∞Holiday (§51) | エールによって公開された自分のカードが**自分のカードの効果で別のエリアに移動したとき**、このカードのスコアを＋１（ターン1回） | Parsed as `movement: "position_change"` over `location: "revealed_cards"`; the `position_change` evaluator ignores `location`, so ANY position change scored. | `_try_yell_revealed_area_move` (registered first in `_CONDITION_DISPATCH_ORDER`) emits `movement: "moves"` + `location: "revealed_cards"`. New `evaluate_revealed_card_moved` reads all four reveal buffers (`initial_yell_revealed_cards`, `re_yell_revealed_cards`, `revealed_cards`, per-player cheer reveals) and requires a `MovementEvent` that is `effect_only`, changes zone, belongs to the current batch, and is caused by THIS player. | 5 tests: own revealed move scores; never-revealed card, opponent-caused move, same-zone position change and once-per-turn all score 0 |
| **PL!HS-bp8-021-L** みらくりえーしょん (§52) | ライブ開始時: ステージの『みらくらぱーく！』メンバー1人を**手札に戻してもよい**。そうしたとき、手札から**それと同じコスト**のメンバー1人をメンバーのいないエリアに置く。**これにより登場したメンバーの登場能力は発動しない** | The optional return was absent, the deploy was `hand → hand` (a no-op), the same-cost bound had no wire field, and the debut-suppression clause had no representation at all. | `_try_bp8_return_member_deploy_same_cost` emits `conditional_on_optional`: stage→hand return, then a hand→`empty_area` deploy with `cost_reference: "previous_moved_card"`, `cost_offset: 0`, `cost_limit_operator: "="` (from `PL!S-bp3-006-P`) and the group filter. A new top-level `AbilityEffect.suppress_debut_ability` field is decoded and read by `fire_debut_side_effects`, which skips enqueuing the placed member's own 登場 abilities while still preserving appearance tracking and the "when an ally debuts" cascade. | `mirakuri_bp8_021_deploys_a_same_cost_member_and_suppresses_its_debut`, `mirakuri_bp8_021_declining_returns_nothing`, `mirakuri_bp8_021_never_deploys_a_different_cost_member` |
| **PL!HS-bp8-022-L** トモダチになれる場所 (§§49, 53) | ab#0: ライブ開始時: 自分は、**相手がカードを1枚引くことを選んでもよい**。そうしたとき、ライブ終了時までコスト10以上の『みらくらぱーく！』メンバー1人は heart01 を得る / ab#1: 既存の `move_cards` | ab#0 was encoded as a meaningless `comparison_condition { count: 1, ">=" }`; the opponent's draw did not exist, and the printed choice sits on the player, not on a cost. | `_try_bp8_opponent_draw_choice` emits `conditional_on_optional` whose `optional_action` is `draw_card { target: opponent, action_by: opponent }` (shape from `PL!SP-bp5-027-L`) and whose accepted consequence is the heart01 grant. Negative tests prove declining grants nothing and that accepting still draws even without a qualifying member. | `tomodachi_bp8_022_accepting_draws_for_the_opponent_and_grants_heart01`, `tomodachi_bp8_022_declining_draws_nothing_and_grants_no_heart`, `tomodachi_bp8_022_accepting_still_draws_with_no_qualifying_member`, plus two §49 ab#1 tests |

**Two real engine gaps surfaced while making these work as written.**

1. *Discard-sourced mandatory costs were not validated up front.*
   `validate_leaf_cost_for` whitelisted `Hand`, `Stage`, `Waitroom` and `Energy`
   but **not** `Discard`, so `try_activate_ability` returned `Ok(())` for an
   unpayable exact discard cost and the resolver refused only later, inside the
   queue. `Zone::Discard` was added with permanent `[COST_VALIDATE]` tracing.
   One legacy `LL-bp3-001-R+` joint-cost test had asserted the old silent
   success; it now asserts the refusal and checks that the error names
   `discard` and `need 6`.
2. *A choice-delayed move never upgraded its 「…したとき」 flag.*
   `execute_move_cards` records `last_move_moved_any = Some(false)` when it
   raises a selection prompt (because `taken` is still empty). The commit
   happens later in `execute_selected_cards_from_zone`, which never updated the
   flag. 017-L's hand→控え室 move therefore really moved a card while the
   payoff `sequential` still saw `Some(false)` and skipped its `ModifyScore`
   leg (`[SEQUENCE] … action=modify_score skipped: preceding move moved no
   cards`). The commit path now upgrades the flag to `Some(true)` **only** when
   cards actually moved; rejections and further prompts keep their existing
   "no move" verdict. This is a shared fix, not a 017-L special case.

**Generated artifacts.** `extract_card_abilities.py` regenerated
`abilities.json`, both bytecode blobs, the manifest, `abilities_gen.rs`,
`effect_decoder_gen.rs` (`EffectFilter: 161 fields`, new
`suppress_debut_ability`) and `condition_decoder_gen.rs`. A record-by-record
comparison against `HEAD` showed **exactly four changed ability records**
(017-L, 018-L, 021-L, 022-L ab#0) out of 1093 — no collateral corpus damage.
`test_inventory.py` regenerated the six coverage views. `DRAIN_LOOP_BASELINE.json`
was **not** touched: three new wave-10 helpers initially used
`while …has_pending_choice()` and the ratchet correctly failed; they were
rewritten as strict `loop { let Some(choice) = … else break }` chains with
per-type arms, loud fallbacks, and a `saw_hand_discard` assertion. The baseline
stayed at 289 files / 649 sites at that point (154 / 345 today) with
`ver109_bp08_test.rs` still at zero.

### 2.1g Wave 11 — the last twelve print groups, six wrong encodings, and five shared engine gaps

The remaining sixteen rows of §3.2 were audited against their printed text.
Twelve of them are now pinned end-to-end (**19 tests** in
`engine/tests/test_modules/rules/ver109_bp08_wave11_test.rs`), moving the
coverage split to **72 covered / 4 uncovered / 24 vanilla**. Six encodings were
wrong while every freshness gate was clean; the other six rows were coverage
only. `PL!N-bp8-026-L` (SOR) and `PL!N-bp8-028-L` (DRE) remain OPEN by design
(§3.3), and `PL!-bp8-025-L` / `PL!N-bp8-019-N` remain unpinned.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!HS-bp8-003-P / -R** 大沢瑠璃乃 | 登場: 自分と相手はそれぞれ6枚になるまで手札を控え室へ／常時: 手札が7枚より少ないかぎり、その差に等しいブレード | hand-shortfall `dynamic_count` | ab#1's 「その差」 was retagged by `_mark_success_pile_difference` as the **success-pile** difference, so the aura granted the wrong number of blades. `_fix_bp8_hand_shortfall_blades` restores `reference: hand_size_below_base` with `base_reference: "7"` and drops the stray `count`. ab#0 was already correct (`discard_until_count`, `target: both`, `target_count: 6`). | `ruiriko_bp8_003_gains_three_blades_at_four_cards_in_hand`, `…_gains_four_blades_at_three_cards_in_hand`, `…_gains_nothing_at_seven_or_more_cards`, `…_debut_trims_both_hands_to_six` |
| **PL!N-bp8-007-P / -R** 優木せつ菜 | ライブ開始時: heart01/02/03 のうち1つを選ぶ。エネルギーカードが下にある『虹ヶ咲』のメンバー1人につき、そのハートを1つ得る | `per_unit_type: member_with_energy_under` | 「自分のステージにいる」 was encoded as `location`, and `calculate_gain_multiplier` prefers `location` over the printed unit — so it counted every staged member. The gain path also had no `member_with_energy_under` arm and never filtered its recipients. `_fix_bp8_energy_under_gain_not_location` drops the location; `resource.rs` gains the multiplier arm and a stage-slot/`under_cards` recipient filter. | `setsuna_bp8_007_grants_one_chosen_heart_only_to_the_member_holding_energy`, `…_grants_nothing_without_an_energy_card_under_any_member` |
| **PL!HS-bp8-006-P / -R** 安養寺姫芽 | 登場: 手札の『蓮ノ空』1枚を控え室に置いてもよい：以下から1つを選ぶ（heart 1つ／好きな枚数をデッキ上に） | `choice` | The two printed options were merged into one `look_and_select` carrying a stray `heart_colors`, so both halves ran at once and nothing was chosen. `_fix_bp8_hime_two_options` emits a real `choice` of `[select→gain_resource, look_and_select]`. | `hime_bp8_006_offers_the_two_printed_options_and_grants_only_the_picked_heart` |
| **PL!-bp8-017-N** 小泉花陽 | 登場: ブレードハートを持たないメンバー1枚を公開してもよい：そのカードをデッキの一番下へ。その後5枚見て『μ's』1枚を手札に | `sequential` + `look_and_select` | The generic rule fused 「これにより公開したカードを…一番下に置く」 into the `look_action`, so the five **looked-at** cards were physically reordered and the select saw an empty `looked_at` pool. `_fix_bp8_reveal_to_bottom_then_look` splits it into `selected_cards → deck_bottom`, then a plain `look_at` plus the shipped select. | `hanayo_bp8_017_bottomdecks_the_revealed_card_then_looks_at_five` |
| **PL!N-bp8-009-P / -P＋ / -R＋ / -SEC** 天王寺璃奈 ab#1 | ライブ開始時: デッキの一番下を控え室に置いてもよい：それがライブカードなら、ライブ置き場のスコア2以下『虹ヶ咲』ライブ1枚をデッキの上へ。そうしたとき、控え室のライブ1枚を表向きでライブ置き場へ | `sequential` + `preceding_moved` gate | Two holes: the single collapsed move carried a discard-wide `location_condition` instead of checking the card the COST moved, and the optional cost carried **no `count`**, so accepting it milled zero cards and the gate could never open. `_fix_bp8_rina_live_start_two_legs` emits the two legs and sets `cost["count"] = 1`; `handlers.rs` now accepts `Zone::DeckBottom` in the optional-cost gate. | `rina_bp8_009_live_start_moves_the_live_card_then_a_discard_live`, `…_does_nothing_when_the_milled_card_is_not_a_live` |
| **PL!-bp8-024-L / -SECL** SUNNY DAY SONG | ライブ開始時: 『μ's』1人を選ぶ。そのメンバーと名前の異なる相手メンバー1人につき、そのメンバーはブレードを得る | `target_from_selection` + `exclude_by_name_source` | 「そのメンバーと名前の異なる」 was encoded as `distinct: card_name`, which deduped the **opponent's** members and left the blades on the opponent's side. `_fix_bp8_sunny_day_different_name` sets `exclude_by_name_source: "selected"` + `target_from_selection: true`; `util::resolve_excluded_names_with_selection` implements the new `"selected"` source. | `sunny_day_song_bp8_024_grants_blades_to_the_selected_member_only` |
| **PL!N-bp8-004-P** 朝香果林 | ab#0 起動: E E＋このカードを手札から控え室へ：ブレードハートを持つメンバー1枚を回収／ab#1 ライブ開始時: 『虹ヶ咲』メンバー1枚を公開してもよい：デッキの上へ。その後ハートを1つ指定 | recipient selection | The revealed-and-topdecked card stayed in the resolver's selection set, so the following bare 「そのハートを1つ得る」 granted the heart to a deck card instead of the activating member. `resource.rs` now ignores a raw selection whose cards a prior step actually **moved** (`selection.moved_cards`), while a plain `select` (三船栞子's live pick) stays a valid recipient. | `karaka_bp8_004_start_recovers_only_a_blade_heart_member`, `…_live_start_bottomdecks_the_revealed_card_and_gains_a_heart` |
| **PL!N-bp8-006-P** 近江彼方 | 登場: 手札1枚を控え室に置いてもよい：5枚見て『虹ヶ咲』メンバー1枚を手札に | coverage only | The looked-at prompt is **filtered**, so the test must answer option 0 (the card's absolute position in `looked_at_cards` is not a valid option). | `karin_bp8_006_debut_takes_one_nijigasaki_card_from_the_five_looked_at` |
| **PL!N-bp8-008-P** エマ・ヴェルデ | 起動 (手札にある場合のみ): このカードを手札から公開する：このカードをデッキの一番下へ。その後『虹ヶ咲』がステージにいれば相手のコスト2以下1人をウェイト | self-referential reveal cost | Two holes: the reveal-cost handler ignored `self_cost` and tried to pick an arbitrary hand card, failing with `No cards to reveal`; and hand activation discarded the card to the 控え室 **before** cost resolution because the deferral check only recognised self-**move** costs. `handlers.rs` gains a `self_cost` arm; `turn/actions/mod.rs` recognises `ActionType::Reveal` as a hand self-action. | `emma_bp8_008_start_reveals_self_and_waits_a_cost_two_opponent` |
| **PL!N-bp8-011-P / -R** ミア・テイラー | ab#0 自動/ターン1回: リフレッシュしたとき2枚引き1枚捨てる／ab#1 ライブ成功時: デッキ上5枚を控え室に置いてもよい | coverage only | Both abilities are already encoded correctly. The mill test marks the exact five deck-top cards by identity instead of comparing net deck length, because the refresh auto also fires in the same fixture. | `mia_bp8_011_live_success_may_mill_five_from_the_deck_top`, `mia_bp8_011_refresh_draws_two_and_discards_one` |
| **PL!N-bp8-018-N** 近江彼方 | ライブ開始時: コスト11以上のブレードハートを持たない『虹ヶ咲』メンバー1枚を公開してもよい：デッキの一番下へ。その後相手のコスト11以下1人をウェイト | coverage only | Pins the printed cost-11 bound on both halves (reveal and wait target) and the optional decline. | `kotori_bp8_018_live_start_reveals_a_cost_11_bladeless_member_and_waits` |
| **PL!N-bp8-021-N** 天王寺璃奈 | 起動/ターン1回: 手札2枚を控え室へ：ライブ置き場が空なら控え室の『虹ヶ咲』ライブ1枚を表向きで置く。次のセットフェイズの上限−1 | coverage only | Pins the exact two-card cost, the empty-live-zone gate and the next-set limit reduction. | `rina_bp8_021_start_recovers_a_nijigasaki_live_and_cuts_the_next_set_limit` |

**Shared engine gaps closed (not card-specific).**

1. *A self-referential reveal cost was not payable.* `ActionType::Reveal` filtered
   the hand by type/group and ignored `self_cost`, so 「このカードを手札から
   公開する」 found no candidate and aborted the whole ability. The handler now
   resolves the activating card directly and forces `count = 1`.
2. *Hand activation discarded the card before cost resolution.* The deferral
   check was `cost_has_hand_self_move`, which only understood `MoveCards`; a
   self-**reveal** cost has the same printed meaning, so the card was already in
   the 控え室 when the reveal ran. Renamed to `cost_has_hand_self_action` and
   extended to `ActionType::Reveal`.
3. *Optional costs never covered the deck bottom.* `gate_optional_zone_cost`
   accepted `Stage` and `Discard` only, so 「デッキの一番下のカードを控え室に
   置いてもよい」 asked and then moved nothing. `Zone::DeckBottom` was added,
   with `[OPT_ZONE_COST_GATE]` tracing.
4. *`member_with_energy_under` was draw-only.* The gain-resource path neither
   multiplied by it nor filtered its recipients, so a heart grant fell through to
   a plain stage tally and landed on the first staged group member. Both the
   count and the recipient set now use the printed unit.
5. *`exclude_by_name_source` had no `"selected"` source.* `resolve_excluded_names`
   understood `preceding_moved` and `activating_card`; 「そのメンバーと名前の
   異なる」 names the member chosen earlier in the same ability. A
   `_with_selection` entry point was added so the three existing callers stay
   unchanged.

**Generated artifacts.** `extract_card_abilities.py` regenerated
`abilities.json`, both bytecode blobs, the manifest, `abilities_gen.rs` and the
decoders. A record-by-record comparison against `HEAD` showed **exactly six
changed ability records** (13 print numbers, all art/rarity variants of the six
rows above) out of 1093 — no collateral corpus damage.
`test_inventory.py` regenerated the six coverage views and
`DRAIN_LOOP_BASELINE.json` was **not** touched: every new chain is a strict
`loop { if !has_pending_choice() { break } … }` dispatch with a loud `panic!`
fallback, so the file contributes zero drain loops and the baseline stayed at
289 files / 649 sites at that point (154 / 345 today).

**Test-harness corrections (not engine defects).** Two of the four failures in
the first run were fixtures, not behaviour: the looked-at prompt is already
filtered (answer `0`, not the absolute index), and `TestGame::new_id` aliases the
shared template id once a single card number's copy pool is exhausted, which
made eight opponent hand cards share one id and turned a "discard 2" into
"discard 8". The 瑠璃乃 fixture now alternates two card numbers.

### 2.1h Wave 12 — the final four print groups (100/100 covered)

The last four rows of §3.2 are pinned end-to-end by **17 tests** in
`engine/tests/test_modules/rules/ver109_bp08_wave12_test.rs`. All four were
mis-encoded; SOR and DRE had been deliberately OPEN because the engine lacked
their mechanics, and both are now implemented (FINDINGS `SOR` / `DRE` closed).
Coverage reaches **76 covered / 0 uncovered / 24 vanilla** of 100.

| Card | Printed ability (abridged) | What was wrong | Fix / evidence | Tests |
|---|---|---|---|---|
| **PL!-bp8-025-L / -SECL** にこぷり♡女子道 | ライブ開始時: 矢澤にこ1人を選ぶ。自分と相手のステージのメンバーと比較し、ハート／ブレード／コストで勝っていればこのカードのスコア＋１ | The three superlatives were encoded against the **activating live card** (which has no hearts) and against a board position; the reward was also a blade resource instead of score. | `_fix_bp8_nico_superlative` emits selected-member comparisons; the engine adds `evaluate_selected_stat_greater_than_all` for the heart and cost legs (a member with no printed heart entry counts as zero). All three legs are strict — a tie grants nothing. | `nico_bp8_025_*` (5 tests, including both stages and the two 矢澤にこ prints) |
| **PL!N-bp8-019-N / -P** 優木せつ菜 | ライブ開始時: 好きなハートの色を1つ指定。『虹ヶ咲』が3人以上で、その色を持つメンバーがいなければ、ライブ終了までそのハートを1つ得る | The runtime-chosen colour's absence was not a resolvable condition; the `ない場合` phrase also tripped the `conditional_alt` semantic rule as a false regression. | `_fix_bp8_setsuna_chosen_colour_absence` emits `no_heart_color_from_choice` on a nested compound condition; the evaluator reads the colour from the runtime choice and the members' **current** hearts, ignoring the bookkeeping heart override. The semantic rule now recognises nested negation evidence instead of only top-level `condition.operator`. | `setsuna_bp8_019_*` (4 tests: gate open, colour present, under 3 members, outsiders) |
| **PL!N-bp8-026-L / -SECL** Solitude Rain | ライブ開始時: 『虹ヶ咲』1人を選ぶ。ライブ終了まで heart02 と heart05 をすべて heart06 にする。これにより5つ以上変化したらスコア＋１ | The recolour clause was **absent**: `conditional_on_result.primary_effect` was a bare `select` with `heart_colors`, and there was no wire action or changed-heart counter. | `_fix_bp8_solitude_rain_recolour` emits a `transform_heart_colors` leg (source colours + destination) in a plain `sequential` so a suspended select does not drop the primary; `execute_transform_heart_colors` models the recolour as opposing additive heart modifiers (so expiry reverts it) and records `last_recolour_changed_count`; `changed_hearts_from_recolour` gates the score on hearts **changed**, not hearts already of that colour. | `solitude_rain_*` (4 tests: 6/4 changed hearts, current-heart threshold, unselected member and other colours untouched) |
| **PL!N-bp8-028-L / -SECL** Dress Code | ライブ成功時: デッキの上を控え室へ。そのメンバーのハートの色がステージのメンバーのハートに**すべて**含まれる場合、含まれる色1つにつき必要ハート−１ | The set intersection was encoded as `per_unit_type: "paid_energy"` and the inclusion gate as `all: true` on a location condition — neither has colour semantics. | `_fix_bp8_dress_code_intersection` emits an intersection unit; `moved_member_included_colours` returns `(all_included, included_count)` from the moved card's printed colours against the union of the stage's printed colours. The empty source set closes the gate (no vacuous truth). | `dress_code_*` (4 tests: three colours, one colour, partial overlap, colourless member) |

**Shared engine gaps closed (wave 12).** A selected member's heart/cost
superlative had no evaluator (the heart one read the live card); the colour
chosen at runtime by `specify_heart_color` had no absence predicate; there was
no source-selective heart recolour with a changed-heart count; and no per-unit
heart-colour intersection. The four new condition flags are
`heart_greater_than_all`, `cost_greater_than_all`, `no_heart_color_from_choice`
and `changed_hearts_from_recolour`; the recolour is a new `AbilityEffect`
action, decoded by regenerating the decoders. `transform_heart_colors` also
needed EN/JA describe templates — the describe-parity gate caught the missing
fallback and `ability/describe/effect.rs` now renders the source→destination
transformation in both languages.

**Generated artifacts.** Exactly **4 of 1093** ability records changed (5 print
numbers, all art/rarity variants of the four rows above). All bytecode, decoder
and coverage views were regenerated. `DRAIN_LOOP_BASELINE.json` was **not**
touched: 289 files / 649 sites at that point (154 / 345 today), with the wave-12
file contributing none — every
prompt chain is a strict `loop { if !has_pending_choice() { break } … }`
dispatch with a `panic!` fallback.

**Mari group-filter "defect" was a false alarm.** A characterization test for
`PL!S-bp6-008-R` 小原鞠莉 claimed the printed 『Aqours』 filter was dropped for
cost-17 recovery. The trace disproved it: waiting room
`ids=[22732 Yoshiko/Aqours, 3432 Maki/μ's, 22772 Mari/Aqours]`,
`matching=[0, 2]` — Maki was already rejected; the two options were Yoshiko and
Mari herself (she lands in the waitroom as her own cost). The old count-only
assertion could not tell those apart. It is now a membership assertion
(`mari_cost_17_filters_out_muse_members`) and a permanent `[MOVE_GROUP_FILTER]`
diagnostic in `move/source.rs` records the effect/context/filter groups. No
engine behaviour changed for this card and no finding was opened.

### 2.1i Wave 13 — boundary/tie/isolation sensitivity and report integrity

Wave 13 added **no print group**: 76/0/24 is unchanged. It worked the remaining
weak-assertion backlog in `docs/EDGE_CASE_FINDINGS.md` and one tooling defect in
the coverage dashboard. All new discriminators passed against the existing
engine, so the correct conclusion is **test blindness, not gameplay defects**:
no parser encoding, condition evaluator, or card data was changed.

| Finding | Printed clause isolated | New case | Result |
|---|---|---|---|
| G2 | 「このメンバー以外の『A-RISE』のメンバー1人につき」 | A Printemps outsider beside `PL!-bp5-111-R`; then the outsider plus one A-RISE member | 0, then 1 heart05 — the unit has a real group filter |
| G3 | 「自分の成功ライブ置き場のカードが0枚で、かつ相手…1枚以上」 | Both success zones contain a live | 0 blades — the AND's own-zone clause is live |
| G6 | required-heart heart02 total ≥ 4 | A live contributing exactly 2 heart02 | 0 — the one-short boundary is now staged |
| G7 | success-zone score total ≥ 6 | Scores 3 + 1 + 1 = exactly 5 | 0 — a `>= 5` implementation no longer passes |
| G9 | 「相手より多い」 | 1 vs 2 energy → exactly 1 heart02; 2 vs 2 → 0 blades | Strict `>`, not a two-card lead or `>=` |
| G11 | 「自分のエネルギーが相手より多い」 and its opponent-side / stage-cost mirrors | 2 vs 2 energy for both cards, equal stage-cost totals of 9, and the old no-assert “negative” now asserts 0 | Equal totals grant nothing |
| S3 | 「ブレードの合計が10以上」 | Blade 6 + blade 4 with an empty third slot → exactly 10 | +1 score — the exact threshold is staged |
| S3 tooling | Wien's printed −8 yell reduction | The Q116 test's stall-satisfiable `initial_yell_revealed_cards.len() <= 9` was replaced with `cheer_checks_required == 2` from a base of 10 | Reduction is proven at the observable the engine actually writes |

`cards/pipeline_report.py` §6 had reported **18 abilities whose cards appear in
NO rust test**. Those were print-variant artifacts: card data uses `＋` while
Rust source can contain either `＋` or the escape `\u{ff0b}`. The new
`normalize_card_id()` folds all three spellings to ASCII `+` before collecting
test strings and ability card ids. The report now prints `0 / 936`; the manual
normalized triage from the start of the wave was correct and no test was added
to chase the phantom list.

C7 was already closed in the tree (`distortion_two_distinct_catchu_is_just_below_the_threshold`
stages heart02 = 8 and asserts `score == 0`); the finding text was stale.

### 2.1j Wave 14 — exact bounds, selection identity, and a dead negative

Wave 14 also added no print group. It closed six more weak-assertion rows and
marked three more findings stale: G1, G16 and S1 already had correct exact
tests in the tree (centre `== 2` / off-centre `== 0`, Wakana's middle option,
and the exactly-11 heart total). No parser encoding, engine rule, or card data
changed — every new discriminator passed once staged correctly.

| Finding | Printed clause isolated | New case | Result |
|---|---|---|---|
| G14 | 「自分のエネルギーが10枚以上あるかぎり」 | The old dead negative now removes five **cards** and lowers the active marker | 0 heart06 — the first attempt changed only the active count, left 12 cards, and correctly kept the grant; the print counts cards |
| G8 | 「コスト13以上のメンバー1人につき」 | `PL!-bp5-008-R` at exactly cost 13 | Exactly 1 heart03 — the printed inclusive bound is staged |
| G15 | 『Aqours』メンバー**1人** | Two Aqours members on stage, strict prompt chain, unselected one asserted | Only the selected member is heart04 — a “recolour all” implementation fails |
| G10 | 「成功ライブ置き場のカード1枚につき」 + 3-way choice | One success card with option 0, and one with option 1 | Exactly one heart04 / heart05 respectively, with the other two colours at 0 |
| S2 | 「heart04が合計10個以上」 | 5 + 2 + 2 = exactly 9 Aqours heart04 | 0 score — the one-short boundary is now staged |
| C9 ratchet | Strict prompt handling | The new single-member-cap test uses `drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0])` | No new catch-all loop; the baseline was 649 sites at that point and is 648 today |

The first full run of this wave failed only the G14 negative, and that failure
was the test's fault: `sub_active(5)` decreases the active-energy marker but
does not remove cards from the energy zone. The printed condition is about the
number of energy cards, so the grant staying at 2 was correct. The revised
fixture truncates the zone to seven cards and sets the active count to seven,
matching the sibling boundary test.

### 2.1k Wave 15 — group/colour isolation and a real collective-colour defect

Wave 15 again added no print group. Two rows were genuinely stale (G5, C8's
filename), two were open isolation gaps (G4), and one was a real defect (S7):
`location_condition` carrying three `heart_colors` answered "one card matches
ANY colour", while 恋になりたいAQUARIUM prints 「heart02、heart04、heart05を
持つ …メンバーカードが**それぞれ**ある場合」. The old positive revealed one
member holding all three, so both readings passed.

| Finding | Printed clause isolated | New case | Result |
|---|---|---|---|
| G4 | 『Aqours』のみ + h02/h04/h05 合計12以上 | Two non-Aqours lives with target sum 14; 3× `PL!S-bp5-022-L` with h02/h04/h05 sum 6 but all-colour sum 12 | 0 all-hearts in both — a dropped group filter or an all-colour sum fails one case |
| C8 | 「すべて持つ」 + base-heart-only filter | `PL!S-sd1-003-SD` at 1/2/1; `PL!S-bp7-003-P` with h05 base + b_heart04 blade | The first is offered; the second is not — ≥1 per colour, blade hearts excluded |
| S7 | 「それぞれある」 across independent cards | `PL!S-PR-015-PR` (h02+h04) + `PL!S-sd1-011-SD` (h05); same first card alone | +1 split across two members; 0 with only two colours |
| G5 | Own-stage count, exact grant | Existing file already pinned `count: 1`, `unit: R3BIRTH`, and 2-on-p1 + 1-on-p2 → 0 | Stale row; the "4 ⇒ 0" half was retracted because printed counts are floors |

The S7 fix is end-to-end. `ConditionCommon.all_heart_colors_present` is a new
wire flag, emitted by `_fix_collective_heart_color_presence` for 「それぞれある
場合」; `evaluate_location_condition` requires at least one group/type-filtered
card per named colour, and colours may be split across different cards. It is
deliberately **not** `require_all_heart_colors`, which stays a per-card AND for
select filters. `cards/abilities.json` and both decoders were regenerated; the
parser validation reports 0 issues and the freshness gates are clean.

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
| `_per_unit_count_type` | `コストNにつき` now **owns** `per_unit_type: "cost"`; the bare-keyword loop is a fallback that only runs when that pattern is absent. Previously 「メンバー」 in the same clause overwrote it (PL!HS-bp8-002-P). |
| `_fix_surplus_heart_per_unit` / `_fix_score_increase_cap` | Retag a 「余剰ハートの{heart}Nつにつき」 counter from the `つ → paid_energy` wire alias to `surplus_heart`, and move a trailing 「＋Nまでしか増えない」 cap from whichever leg carried the sentence onto the `modify_score` leg (PL!N-bp8-029-L). |
| `_fix_distinct_cost_per_unit` | 「コストの異なる…1枚につき」 emits `per_unit_aggregate: "distinct_cost"`. `distinct` on an **effect** only decodes `card_name`/`true`/`distinct`, so the condition-side `distinct: "cost"` value cannot be reused (PL!-bp8-009-P). |
| `_fix_cost_waited_delayed_restriction` | Collapses a bogus `sequential[change_state, restriction]` produced by 「これによりウェイトにしたメンバーは」 into the single delayed `restriction` every other card with that sentence already emits, tagged `anaphora: "cost_waited"` (PL!HS-bp8-020-L). |
| `_fix_single_member_cost_pick_without_target` | A 「…メンバー1人のコストを＋N」 boost with no printed 「自分の」 has no `target`, and the implicit pick requires `target: "self"`. Fills the implied target and re-runs `_insert_implicit_single_member_cost_pick` (idempotent) so the delta lands on ONE member (PL!HS-bp8-020-L). |
| `_check_ability_gain_from_text` | Emits `picker: "most_hearts"` for 「ほかのすべてのメンバーより多くのハートを持つメンバーは…を得る」, using the effect's existing picker field rather than a new wire type (PL!N-bp8-031-L). |
| `_walk_propagate_sequential_links` | 「それらの中に…がある場合」 whose condition is a `comparison_condition` carrying `card_property` is converted to a `card_count_condition` (count 1, `>=`) over `preceding_moved`, and `has_blade_heart` + `negation` is normalised to `no_blade_heart`. The comparison form is a cost TOTAL and never reads `card_property` at all (PL!N-bp8-030-L). |
| `_propagate_compound_branch_context` | The `card_type` inheritance guard listed the SUFFIXED type nouns (メンバーカード / ライブカード / エネルギーカード) but not the bare 「カード」, so a leg reading 「自分のデッキにカードが35枚以上」 inherited the sibling leg's `card_type: member_card` and counted only the member cards. A 35-card deck of 30 members + 5 lives scored 0 instead of 2 (PL!HS-bp8-019-L ab#1). A clause that names only 「カード」 is the ANY-card case and is not elliptical. |
| `_try_self_to_deck_bottom_optional` (wave 9) | Narrow structural handler for 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」. Registered before `_try_discard_hand_recover_self_optional` in `_STRUCTURAL_EFFECT_RULES`; `_split_optional_offer` separates the offer from the consequence and `make_conditional_on_optional` gates the consequence behind the paid `self_cost` move. Before this, two ver.1.09 BP08 ability groups lost the offer completely (FINDINGS `OSO`). |
| Wave-10 蓮ノ空 handlers | `_try_bp8_live_return_then_discard_then_score`, `_try_bp8_opponent_draw_choice` and `_try_bp8_return_member_deploy_same_cost` registered in `_EFFECT_DISPATCH_ORDER`; `_try_yell_revealed_area_move` inserted at the FRONT of `_CONDITION_DISPATCH_ORDER` so the generic `position_change` rule cannot swallow 「エールによって公開された…別のエリアに移動したとき」. Each is anchored to its exact printed clause; the `sequential` / `conditional_on_optional` / `cost_reference` / `empty_area` shapes are all reused from existing cards rather than invented. |
| `AbilityEffect.suppress_debut_ability` (wave 10) | New `Option<bool>` wire field for 「これにより登場したメンバーの登場能力は発動しない」 (`PL!HS-bp8-021-L`). It is a property of the WHOLE ability — the deploy lives in a nested `conditional_action`, so a per-leg flag would be invisible to the debut path. Decoder regeneration reported `EffectFilter: 161 fields` and "Every ability/effect/condition key is recognised by the Rust decoder." |
| `_fix_bp8_hand_shortfall_blades` (wave 11) | 「手札が7枚より少ないかぎり、その差に等しい数」 retags the `dynamic_count` from the success-pile reference to `hand_size_below_base` / `base_reference: "7"` and drops the stray `count` (`PL!HS-bp8-003-P` ab#1). |
| `_fix_bp8_reveal_to_bottom_then_look` (wave 11) | Splits the fused `look_and_select` whose `look_action` moved the five **looked-at** cards into `selected_cards → deck_bottom`, then `look_at` + the shipped select (`PL!-bp8-017-N`). |
| `_fix_bp8_energy_under_gain_not_location` (wave 11) | Drops `location` from a `gain_resource` carrying `per_unit_type: member_with_energy_under`, because `calculate_gain_multiplier` prefers `location` and the printed unit would otherwise be replaced by a stage tally (`PL!N-bp8-007-P`). |
| `_fix_bp8_hime_two_options` (wave 11) | Rebuilds a merged `look_and_select` with a leaked `heart_colors` into a real `choice` of `[select→gain, look_and_select]` (`PL!HS-bp8-006-P`). |
| `_fix_bp8_rina_live_start_two_legs` (wave 11) | Emits the two printed legs (live-zone score≤2 虹ヶ咲 live → deck top, gated on the card the COST moved; then discard live → live zone) and sets the optional deck-bottom cost's missing `count` to 1 (`PL!N-bp8-009-P` ab#1). |
| `_fix_bp8_sunny_day_different_name` (wave 11) | Replaces `distinct: card_name` with `exclude_by_name_source: "selected"` + `target_from_selection: true` for 「そのメンバーと名前の異なるメンバー1人につき」 (`PL!-bp8-024-L`). |
| Wave-12 final four | `_fix_bp8_nico_superlative` emits selected-member heart/cost superlatives (`PL!-bp8-025-L`); `_fix_bp8_setsuna_chosen_colour_absence` emits `no_heart_color_from_choice` in the nested group/count condition (`PL!N-bp8-019-N`); `_fix_bp8_solitude_rain_recolour` replaces the empty `conditional_on_result.primary_effect` with `sequential[select, transform_heart_colors, gated modify_score]` and a `changed_hearts_from_recolour` condition (`PL!N-bp8-026-L`); `_fix_bp8_dress_code_intersection` emits the heart-colour intersection unit and `all_included` gate (`PL!N-bp8-028-L`). `transform_heart_colors` was added to the action whitelist. |
| `conditional_alt` semantic rule (wave 12) | The rule accepted top-level `condition.operator` as proof of a negation but did not walk nested sequential legs, so 優木せつ菜's `no_heart_color_from_choice` inside a compound condition was reported as a phantom `conditional_alternative` regression. The predicate now also recognises nested `no_heart_color_from_choice` / `conditional_negation` — no encoding was weakened or rewritten to silence the gate. |
| `_fix_collective_heart_color_presence` (wave 15) | 「heart02、heart04、heart05を持つ …メンバーカードがそれぞれある場合」 is a collective existence clause over the matching set, not a per-card AND and not an ANY-colour filter. Emits `all_heart_colors_present: true` on the `location_condition`; regenerated `abilities.json`, bytecode and both decoders. This fixed a real wrong score for 恋になりたいAQUARIUM (FINDINGS `COL`). |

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
| `core/game_state/modifiers.rs` constant pass (wave 4) | Both the resource and the cost passes now descend into `sequential` roots **and nested `sequential` wrappers** (`collect_constant_sequential_leaves`). A 常時 printed as 「コスト＋2し、heart01 とブレードを得る」 lives entirely inside that wrapper, and the root-level passes silently dropped the whole aura (PL!-bp8-009-P). |
| `ability/util/hearts.rs::constant_per_unit_units` | Takes the host's effective cost (`constant_host_cost`) for `per_unit_type: "cost"`, and dispatches `per_unit_aggregate: "distinct_cost"` to `distinct_cost_units`, which counts distinct **effective** costs under the host. |
| `ability/effects/score.rs` | `surplus_heart_count_for` reads per-colour surplus from `PerformanceSnapshot::surplus_hearts` (the same source `count_surplus_heart` already used), so a 「余剰ハートの{heart}Nつにつき」 score is computed before the follow-up loss zeroes the counters. `capped_units` applies `repeat_limit` to that count. |
| `ability/condition/comparison.rs` + `ability_ops.rs` | `ConditionContext::most_hearts_recipients` / `most_hearts_on_both_stages` select the unique member with strictly more hearts than every other member on both stages; `execute_gain_ability_effect` reads `picker: "most_hearts"` as that selector. |
| `ability/effects/target.rs` | `handle_both_targets` returns early for `picker: "most_hearts"`. 「自分と相手のステージの中で」 describes ONE combined search space, not one effect per side, so the generic duplication would have granted the ability twice. |
| `ability/effects/restriction.rs` | The delayed `cannot_activate` arm now consults `last_cost_waited_members` when the effect carries `anaphora: "cost_waited"`, taking precedence over `changed_state_members` (empty for an effect that no longer changes state) and `recently_moved_cards`. |
| `ability/cost/handlers.rs` | An exact wait cost (`count: N` with neither `max` nor `any_number`) can no longer be paid short: the optional gate is not offered, the payment paths reject an under-count, and an unpayable optional cost is resolved as a DECLINE (including any 「unless you pay」 alternative) instead of letting the effect run for free. 「N人まで」 keeps its ceiling semantics. |
| `ability/condition/movement.rs::resolve_moved_cards_source` | The moved-set filter now understands `CardProperty::NoBladeHeart` (it only knew `HasBladeHeart`, so 「ブレードハートを持たない」 rejected nothing) and applies `cost_limit` / `cost_limit_operator`. |
| `ability/condition/mod.rs::route_location_condition` | The `NoBladeHeart → location evaluator` exception no longer swallows a `preceding_moved` source. That evaluator has no moved path, so the condition returned false unconditionally; moved-source `NoBladeHeart` now stays on the count path. |
| `ability/condition/card_count.rs::get_group_card_count` | The preceding-moved branch now counts with `matching_card_ids` (the full `CardFilter`) instead of group + card-type only, so `cost_limit` and `card_property` are honoured for `group_condition` nodes too. |
| `ability/cost/handlers.rs` (wave 9) | `gate_optional_stage_cost` became `gate_optional_zone_cost`: the pay/skip offer now covers both `Zone::Stage` and `Zone::Discard`, with candidate counts taken through `cost.filter_subset()` and `[OPT_ZONE_COST_GATE]` debug tracing. `handle_optional_cost_payment` gained `from_discard` and now calls `accept_optional_move_cost`, so accepting a waitroom-sourced optional cost really moves the cards and raises the 「好きな順番で」 order prompt. Before this the gate did not ask, and its first fix asked but left the cards in the 控え室 while the consequence ran (FINDINGS `OZC`). |
| `ability/cost/handlers.rs::validate_leaf_cost_for` (wave 10) | Added `Zone::Discard` to the upfront source whitelist plus permanent `[COST_VALIDATE]` tracing. An unpayable exact discard cost used to pass `try_activate_ability` and fail later inside the resolver, so callers could not observe the refusal. One legacy joint-cost test now asserts the refusal instead of the silent success. |
| `ability/effects/move/handlers.rs::execute_selected_cards_from_zone` (wave 10) | After a choice-delayed move really commits, `carried.last_move_moved_any` is upgraded to `Some(true)` (with `[MOVE_CHOICE_COMMIT]` tracing). Only false→true upgrades are made, so rejections and further prompts keep their "no move" verdict. Closes the shared hole behind 017-L's skipped `ModifyScore` payoff (FINDINGS `CMC`). |
| `ability/effects/move/mod.rs::fire_debut_side_effects` (wave 10) | Reads `suppress_debut_ability` off the queue entry's TOP-LEVEL effect and skips enqueuing the placed member's own 登場 abilities. Appearance tracking, `debut_count_this_turn` and the "when an ally debuts" cascade are preserved; only the placed card's own abilities are suppressed. |
| `ability/condition/movement.rs::evaluate_revealed_card_moved` (wave 10) | New evaluator for `movement: "moves"` + `location: "revealed_cards"`. Combines the four reveal buffers and requires an `effect_only` `MovementEvent` that changes zone, is in the current batch, and was caused by this player. `[REVEALED_MOVE]` traces the snapshot, batch, turn and verdict. |
| `ability/cost/handlers.rs::ActionType::Reveal` (wave 11) | A `self_cost` reveal (「このカードを手札から公開する」) now resolves the activating card directly and forces `count = 1`. Previously it ran the generic hand filter, found no candidate, and aborted the ability with `No cards to reveal` (`PL!N-bp8-008-P`). |
| `turn/actions/mod.rs::cost_has_hand_self_action` (wave 11) | Renamed from `cost_has_hand_self_move` and extended to `ActionType::Reveal`, so hand activation defers the generic discard for a self-**reveal** cost exactly as it already did for a self-**move** cost. Without it the card was in the 控え室 before its own cost resolved. |
| `ability/cost/handlers.rs::gate_optional_zone_cost` (wave 11) | Accepts `Zone::DeckBottom`, so 「デッキの一番下のカードを控え室に置いてもよい」 actually mills the bottom card; `[OPT_ZONE_COST_GATE]` traces source/destination (`PL!N-bp8-009-P` ab#1). |
| `ability/effects/resource.rs` gain path (wave 11) | Added the `member_with_energy_under` multiplier arm and a recipient filter that keeps only stage slots holding an energy card under them, so 「エネルギーカードが下にある…1人につき、選んだハートを1つ得る」 counts and targets the same members (`PL!N-bp8-007-P`). |
| `ability/effects/resource.rs` recipient guard (wave 11) | A raw selection is no longer a heart recipient when `selection.moved_cards` contains one of its cards that is no longer in the stage / live-card / success zones. A plain `select` removes its card into selection limbo but never records it as moved, so live-card picks stay valid (`PL!N-bp8-004-P` vs 三船栞子). |
| `ability/util.rs::resolve_excluded_names_with_selection` (wave 11) | New `"selected"` source for `exclude_by_name_source`, resolved from the resolver's current selection. `resolve_excluded_names` is kept as a thin wrapper so the three existing callers are unchanged (`PL!-bp8-024-L`). |
| `ability/condition/comparison.rs::evaluate_selected_stat_greater_than_all` (wave 12) | New strict superlative over the member selected earlier in the ability, counting a missing printed heart entry as zero. Dispatched before the generic `all=true` heart branch, which read the activating card and decided にこぷり♡女子道 from a live card with no hearts. Covers the heart and cost legs; blade already had a selected-reference evaluator. |
| `ability/condition/mod.rs::evaluate_no_heart_color_from_choice` (wave 12) | Resolves the colour picked by `specify_heart_color` and checks the named group's members' **current** hearts. The activating card's `heart_override` is bookkeeping for the later gain and must not count as a held heart. |
| `ability/effects/heart.rs::execute_transform_heart_colors` (wave 12) | Source-selective recolour: subtract each source colour's current count, add their sum to the destination, and record the amount actually moved for 「これにより5つ以上…」. Modelled as additive heart modifiers so the printed live-end expiry reverts it through the existing pipeline. |
| `ability/util.rs::moved_member_included_colours` (wave 12) | Returns `(all_included, included_count)` for the moved member's printed heart colours against the union of the target stage's printed colours. Drives both Dress Code's 「すべて含まれる場合」 gate and its per-colour required-heart reduction; an empty source set returns false. |
| `ability/describe/effect.rs` (wave 12) | EN/JA templates for `transform_heart_colors`; without them the describe-parity gate saw both languages falling back to the raw Japanese node text. |
| `ability/condition/location.rs::evaluate_location_condition` (wave 15) | New `all_heart_colors_present` branch: every named colour must have at least one card in the clause's zone that passes the printed card type/group filter. Colours may come from different cards. This is stricter than the old ANY-colour count and deliberately separate from `require_all_heart_colors`; closes FINDINGS `COL`. |
| `core/card/condition.rs::ConditionCommon` (wave 15) | Added the `Option<bool> all_heart_colors_present` wire field and `get_all_heart_colors_present()`; the generated condition decoder gained the matching arm during the full refresh. |

---

## 3. What has NOT been worked on

“No coverage” means: the ability **parses** to a known action and the generic
Rust handler exists, but **no test drives this specific card**. It is not a
claim that the card is broken — it is a claim that its printed text is not yet
proven end-to-end.

**`pipeline_report.py` reporting 0 semantic issues does NOT mean there is no
parser hole.** Wave 4 disproved that reading: 村野さやか, Eutopia, Circle of
Love, 矢澤にこ and アイシイ all reported clean while their encodings were wrong.
Wave 9 did it again: `PL!-bp8-002-*` and `PL!-bp8-005-*` encoded only the
consequence of 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」;
the entire optional offer was absent, yet every vocabulary/freshness gate was
clean. The dashboard checks that each ability maps to a *known action with known
fields*; it cannot check that those fields mean what the card says. Only a
behavioural test can. Treat a clean dashboard as "no unknown vocabulary", never
as "the card works".

Current split of the 100 BP08 print groups (a print group is one name+type with
one ability signature, so art/rarity variants collapse into one row):

| Status | Count |
|---|---|
| Fully covered (every ability has a test) | **76** |
| Has abilities, **no** card-specific test | **0** |
| Vanilla (no ability) | **24** |

### 3.1 Covered print groups (76)

`LL-bp8-001-R＋`, `PL!-bp8-001-P`, `PL!-bp8-002-P`, `PL!-bp8-003-P`,
`PL!-bp8-004-P`, `PL!-bp8-005-P`, `PL!-bp8-006-P`, `PL!-bp8-007-P`,
`PL!-bp8-008-P`, `PL!-bp8-009-P`, `PL!-bp8-010-N`, `PL!-bp8-011-N`,
`PL!-bp8-012-N`, `PL!-bp8-013-N`, `PL!-bp8-014-N`, `PL!-bp8-015-N`,
`PL!-bp8-018-N`, `PL!-bp8-019-L`, `PL!-bp8-020-L`, `PL!-bp8-021-L`,
`PL!-bp8-022-L`, `PL!-bp8-023-L`,
`PL!HS-bp8-001-P`, `PL!HS-bp8-002-P`, `PL!HS-bp8-004-P`, `PL!HS-bp8-005-P`,
`PL!HS-bp8-007-P`, `PL!HS-bp8-008-P`, `PL!HS-bp8-009-N`, `PL!HS-bp8-010-N`,
`PL!HS-bp8-011-N`, `PL!HS-bp8-012-N`, `PL!HS-bp8-013-N`, `PL!HS-bp8-014-N`,
`PL!HS-bp8-015-N`, `PL!HS-bp8-016-N`, `PL!HS-bp8-017-L`, `PL!HS-bp8-018-L`,
`PL!HS-bp8-019-L`, `PL!HS-bp8-020-L`, `PL!HS-bp8-021-L`, `PL!HS-bp8-022-L`,
`PL!HS-bp8-023-L`, `PL!N-bp8-001-P`, `PL!N-bp8-002-P`, `PL!N-bp8-003-P`,
`PL!N-bp8-005-P`, `PL!N-bp8-010-P`, `PL!N-bp8-012-P`, `PL!N-bp8-014-N`,
`PL!N-bp8-016-N`, `PL!N-bp8-017-N`, `PL!N-bp8-022-N`, `PL!N-bp8-023-N`,
`PL!N-bp8-024-N`, `PL!N-bp8-025-L`, `PL!N-bp8-027-L`,
`PL!N-bp8-029-L`, `PL!N-bp8-030-L`, `PL!N-bp8-031-L`,
`PL!-bp8-017-N`, `PL!-bp8-024-L`, `PL!HS-bp8-003-P`, `PL!HS-bp8-006-P`,
`PL!N-bp8-004-P`, `PL!N-bp8-006-P`, `PL!N-bp8-007-P`, `PL!N-bp8-008-P`,
`PL!N-bp8-009-P`, `PL!N-bp8-011-P`, `PL!N-bp8-018-N`, `PL!N-bp8-021-N`,
`PL!-bp8-025-L`, `PL!N-bp8-019-N`, `PL!N-bp8-026-L`, `PL!N-bp8-028-L`.

`PL!N-bp8-002-P` is pinned on its `sequential_cost` self-leg (§29, shared with
`PL!-bp8-006-P`); its `gain_resource` payoff itself still has no dedicated
assertion — listed as covered because the card now drives real gameplay.

### 3.2 Not covered (0) — no behavioural test yet

None. The final four rows (`PL!-bp8-025-L`, `PL!N-bp8-019-N`,
`PL!N-bp8-026-L`, `PL!N-bp8-028-L`) were pinned in wave 12 (§2.1h); the two
that were OPEN in `docs/FINDINGS.md`, SOR and DRE, are now CLOSED because their
missing engine surface was built rather than worked around.

Every `-P＋ / -R＋ / -SEC / -SECL / -SECE / -PE` art or rarity variant of a row
shares that row's parsed ability set, so a test written for the base print
covers the variants too.

### 3.3 What still needs to be ADDED (ranked)

1. **Behavioural tests for the 4 rows above — DONE in wave 12.** All four are
   now pinned in `ver109_bp08_wave12_test.rs` (17 tests, §2.1h); the 100 print
   groups are fully covered. The history is kept below because it records why
   the "cheap" rows and the two OPEN rows all needed real work:
   * ~~The remaining `move_cards` cluster~~ — **DONE in wave 7** (§29–§33, §35).
     Six cards pinned and two real engine gaps closed (§2.1c). Prediction from
     the previous wave held: five of the six needed no engine change at all.
   * ~~`PL!HS-bp8-019-L`, `-023-L`~~ — **DONE in wave 8** (§36–§37). The other
     four 蓮ノ空 lives are NOT cheap coverage; each has a specific encoding gap,
     measured, and needs a new parser handler before a test is meaningful.
     **All four DONE in wave 10 (§§50–53)** — the measured gaps are kept below
     as the record of what had to be built:
     * `PL!HS-bp8-017-L` Bloom the smile, Bloom the dream! — the printed
       「**このカードを手札に戻し、手札を1枚控え室に置く**。そうしたとき、…」
       is **absent from the encoding**. There is no 「このカードを手札に戻」
       rule in the parser at all, so the live card never leaves the live zone
       and the follow-up 「ライブカード置き場にあるカード1枚」 is read over a
       zone that should no longer contain it.
     * `PL!HS-bp8-021-L` みらくりえーしょん — the optional 「ステージの
       『みらくらぱーく！』のメンバー1人を**手札に戻す**」 cost is missing
       entirely, and the second leg is encoded as
       `move_cards { source: hand, destination: hand }` — a no-op — instead of
       hand → stage into an empty area. 「これにより手札に戻したメンバーと
       **同じコスト**」 has no wire field either.
     * `PL!HS-bp8-022-L` トモダチになれる場所 — 「自分は、**相手がカードを1枚
       引くことを選んでもよい**」 is encoded as a meaningless
       `comparison_condition { count: 1, operator: ">=" }`; the opponent's draw
       is not encoded at all, and `validate_cost` accepts only
       `PayEnergy`/`ChangeState`/`SequentialCost`, so this cannot ride the cost
       path as written.
     * `PL!HS-bp8-018-L` Holiday∞Holiday — the encoding is
       `movement: "position_change"` over `location: "revealed_cards"`, but the
       `position_change` evaluator never reads `location`: any position change
       satisfies 「エールによって公開された自分のカードが…移動したとき」. The
       printed event is an AREA move of a REVEALED card, which needs the
       `moves` path plus a reveal-origin test.
   * ~~`PL!-bp8-002-P`, `-011-N`, `-014-N`, `PL!HS-bp8-014-N`,
     `PL!N-bp8-012-P`, `-016-N`~~ — **DONE in wave 9** (§38–§42). Six fresh
     print groups are now covered; `PL!-bp8-005-P` ab#0 was pinned on an
     already-covered group. The wave also closed the dropped optional
     self-to-deck-bottom offer and the discard-sourced optional-cost accept path
     (§2.1e), and corrected six old forced-payment tests.
   * ~~`PL!-bp8-004-P`, `-010-N`, `PL!N-bp8-014-N`, `-022-N`, `-023-N`~~ —
     **DONE in wave 10** (§§43–47): coverage-only, no engine change. §§48–53
     added the four lives plus `PL!N-bp8-009-P` ab#0 and
     `PL!HS-bp8-022-L` ab#1. Nine print groups moved to §3.1 (§2.1f).
   * ~~The remaining twelve of the sixteen §3.2 rows~~ — **DONE in wave 11**
     (`ver109_bp08_wave11_test.rs`, 19 tests, §2.1g). Six of them needed a parser
     fix (the encoding was wrong while every freshness gate was clean) and five
     shared engine gaps were closed; the other six were coverage only. Twelve
     print groups moved to §3.1, leaving four.
   * ~~The four remaining rows: `PL!-bp8-025-L`, `PL!N-bp8-019-N`, SOR, DRE~~ —
     **DONE in wave 12** (`ver109_bp08_wave12_test.rs`, §2.1h). にこぷり needed a
     selected-member heart/cost superlative across both stages; せつ菜 needed a
     runtime-chosen-colour absence predicate; SOR needed a source-selective
     recolour plus a changed-heart counter; DRE needed a heart-colour
     intersection unit. The last two were OPEN findings SOR / DRE in
     `docs/FINDINGS.md` and are now CLOSED — the engine surface was built, not
     worked around. The earlier note that these were "not testable yet" was
     correct at the time: pinning them then would only have frozen a wrong
     encoding.
2. **Yell / `revealed_cards` coverage — DONE.** `PL!-bp8-022-L` and
   `PL!N-bp8-010-P` were the ranked targets (§26); the two remaining payoffs
   reading “エールにより公開された自分のカード” — `PL!-bp8-008-P` (§30) and
   `PL!N-bp8-003-P` (§35) — are now pinned too. §30's owner-scoping fix closed
   the last asymmetry between the condition/count side and the move side.
3. **Multi-copy / variant parity.** Tests use one print per group. A cheap
   ratchet would assert each variant resolves to the same ability set (already
   guaranteed by `abilities.json` dedup, but not asserted in Rust).
4. **FAQ rulings for BP08.** `cards.json` `faq` arrays are empty for every BP08
   card; no Q-ruling has been encoded. If official Q&A lands, it needs the
   usual `qa_data.json` treatment.

### 3.4 Structural debt this work exposed (not yet paid down)

These are the reasons each wave-4 card needed a bespoke fix instead of a
one-line change. They are worth paying down before the next expansion, because
every one of them silently accepts a wrong encoding:

* **`AbilityEffect` is stringly typed.** `per_unit_type`, `resource`, `target`,
  `duration`, `sign`, `picker` and `condition` are free-form strings read
  independently by a dozen evaluators. A typo or an alias collision
  (`つ → paid_energy`) is invisible until a card misbehaves. A single typed
  `PerUnit` discriminator with a closed enum would have caught Circle of Love
  and 村野さやか at parse time.
* **Several passes write `per_unit_type`.** The explicit-clause branch and the
  bare-keyword fallback both assign it, with last-writer-wins semantics. The
  fallback should only run when no explicit branch matched — that is now true
  for `コストNにつき`, but the same hazard exists for the other units.
* **Constant evaluation has two independent walkers.** `recalculate_constants`
  and `recalculate_constant_cost_modifiers_with_ids` each had their own
  leaf-walking logic, and both only looked at root-level effects. A 常時 nested
  inside a `sequential` was invisible to both. They now share
  `collect_constant_sequential_leaves`, but the duplication is still a standing
  risk.
* **The bytecode decoder silently falls back.** `read_distinct_value` maps any
  unknown string to `CardName` and only logs. That is how a `distinct: "cost"`
  on an effect would have become "distinct card names" without an error. Unknown
  enum values on the wire should be hard errors.
* **No semantic gate exists.** `refresh.py --check` proves the generated
  artifacts agree with each other, and `pipeline_report.py` proves the
  vocabulary is known. Neither proves the printed text is encoded. A
  `card_encoding("PL!N-bp8-029-L")` dev command that prints the decoded tree
  next to the printed text would make every future card review mechanical.
  `cards/ability_extraction/show_ability.py` (added with §26) is the first half
  of that: it prints the printed text next to the parsed tree for any card
  number.
* **Two heart pools, one field name.** `heart_colors` on a condition is read by
  `card_matches_heart_colors`, which looks at **`base_heart`** — but the same
  field is also used for **blade** hearts (`heart_source: "blade"`,
  `b_heartNN`). Nothing in the type system distinguishes them, so a blade-heart
  filter is only correct if every evaluator on the path happens to special-case
  it: `b_heart05` parses to `Heart05` and a missing special case silently
  counts printed base hearts instead (FINDINGS BHI). The fix used a second
  predicate rather than a second field, so the hazard remains — a `HeartPool`
  discriminator on the wire would remove it.
* **Parser sanitisers run after enrichment and can undo it.** A filter emitted
  by `_enrich_card_count_condition` was stripped back out by
  `_fix_leaked_condition_heart_colors`, whose exemption list had been written
  against one card. Passes that DELETE a field are the most dangerous kind:
  they fail open, and the resulting encoding still looks plausible.
* **Optional costs are split across offer, acceptance and move.** Wave 9 found
  a gate that only knew `Zone::Stage`, then an accept path that only ran stage
  and energy moves. The printed 「置いてもよい」 could therefore be dropped
  entirely, ask without moving the cards, or move without asking — and all
  three states still looked like known actions to the vocabulary/freshness
  gates. A single typed `OptionalMoveCost` resolved from the cost's source and
  destination would make the pay/skip gate, payment and 「好きな順番で」 order
  prompt one contract instead of three drift-prone branches.

---

## 4. Shared-evaluator fix that is NOT BP08 (but landed with this work)

| Card | Issue | Fix | Test |
|---|---|---|---|
| PL!HS-sd1-005-SD 徒町小鈴 | 「「徒町小鈴」以外の『蓮ノ空』のメンバーからバトンタッチして登場した場合」 — `exclude_characters` was parsed but ignored by `evaluate_baton_touch_condition`, so a baton touch FROM 徒町小鈴 still fired. | Evaluator now rejects a replaced member that matches `exclude_characters`. | `baton_from_another_ren_member_recovers_a_live_card`, `baton_from_the_excluded_character_does_not_recover_a_live_card` |

---

## 5. Where the tests live

| File | Contents |
|---|---|
| `engine/tests/test_modules/rules/ver109_bp08_test.rs` | Sections 1–53: every BP08 card with a behavioural pin (**200 tests**). Sections 19–28 are the fourth to sixth waves — cards whose encoding was still wrong (or unpinned) while every freshness gate reported clean. Sections 29–35 are wave 7 (the `move_cards` cluster plus the last two yell/reveal payoffs); sections 36–37 are wave 8's first two 蓮ノ空 lives; sections 38–42 are wave 9's 19 optional-cost and single-action pins; sections 43–49 are wave 10's 17 coverage-only pins; sections 50–53 are wave 10's 14 pins for the four parser-blocked 蓮ノ空 lives. All wave-10 prompt chains are strict `loop { let Some(choice) = … else break }` dispatch with loud fallbacks. |
| `engine/tests/test_modules/rules/ver109_bp08_wave11_test.rs` | Wave 11: **19 tests** pinning the last twelve §3.2 print groups, including the six wrong encodings and the five shared engine fixes of §2.1g. Strict `loop { if !has_pending_choice() { break } … }` chains with per-type arms and loud `panic!` fallbacks; contributes zero drain loops. |
| `engine/tests/test_modules/rules/ver109_bp08_wave12_test.rs` | Wave 12: **17 tests** pinning the final four print groups (§2.1h): five にこぷり superlatives, four せつ菜 colour-absence gates, four Solitude Rain recolour cases, four Dress Code intersection cases. Same strict prompt-chain rule; contributes zero drain loops. |
| `engine/tests/test_modules/effects/compound/per_card/debut_blade_lifecycle_and_cost17_aqours_placement_edges_test.rs` | 鞠莉's Aqours filter is enforced: `mari_cost_17_filters_out_muse_members` asserts the cost-17 μ's member is **not** among the recovery candidates (the old count-only assertion mistook 鞠莉 herself for it). |
| Wave-13 sensitivity files (`effects/gain/hearts/constants/{other_subunit_member_heart05_constant_test,opponent_energy_ahead_constant_heart_test,success_score_sum_constant_heart_test}.rs`, `effects/gain/blades/constants/{own_empty_opponent_nonempty_success_constant_blades,own_energy_ahead_constant_blade,opponent_energy_ahead_constant_blades,energy_count_and_stage_cost_constant_blade}_test.rs`, `effects/gain/hearts/live_start/live_start_four_heart02_required_gain_heart02_test.rs`, `effects/score/card_score/live_start_total_blade_threshold_live_score_q116_test.rs`) | Nine new discriminators plus one replaced assertion: A-RISE outsider, both-success-zones AND negative, heart02/score one-short boundaries, one-energy lead and four tie cases, exact blade total 10, and the real Wien yell-reduction observable. All use real cards and exact values; no drain loops added. |
| `cards/pipeline_report.py` | `normalize_card_id()` folds `＋`, full-width `＋`, and Rust `\u{ff0b}` before test/card-id comparison, so §6 reports genuine coverage (`0 / 936`) instead of 18 print-variant false positives. |
| Wave-14 sensitivity files (`effects/gain/hearts/constants/{ten_energy_constant_heart06,ten_energy_constant_heart06_threshold_boundary,stage_member_cost_gated_constant_heart}_test.rs`, `effects/gain/hearts/live_start/live_start_lone_group_member_hearts_become_heart04_test.rs`, `jidou/debut_watch/three_way_choices_and_look_at_three_test.rs`, `effects/score/card_score/aqours_heart04_threshold_score_pl_s_pb1_020_l_test.rs`) | One dead negative completed, exact cost-13 and heart04-total-9 boundaries, first/middle 3-way option pins at multiplier 1, and the one-of-two Aqours cap with a strict prompt chain and an explicit untouched-member assertion. |
| `engine/tests/test_modules/effects/compound/sequential_effects/live_start_own_discard_two_member_bottomdeck_hearts_q164_test.rs` | Q164's own-discard, two-member, 「好きな順番で」 strict prompt chain. |
| `engine/tests/test_modules/effects/compound/sequential_effects/live_start_cost_total_8_and_25_branches_test.rs` | Q164 cost-total 6/8/25 and decline branches, with pay/skip and order prompts. |
| `engine/tests/test_modules/integration/parser_e2e/parser_issues_e2e_test.rs` | The two Rina Issue 2 tests now pay the optional cost instead of assuming forced payment. |
| `engine/tests/test_modules/rules/baton/baton_touch_excluded_character_source_test.rs` | The `exclude_characters` baton fix (2 tests). |
| `engine/tests/test_modules/effects/conditional/joint/joint_six_discard_mixed_name_cost_test.rs` | Wave 10: asserts the now-correct upfront refusal for an unpayable exact six-card discard cost (with the `discard` / `need 6` error text). |
| `engine/tests/DRAIN_LOOP_BASELINE.json` | Wave-9 ratchet, since tightened by the wave-17 rename: **154 files / 345 BLIND sites**, down from 291 / 653 raw (see the note: the metric now counts blind loops only). `ver109_bp08_test.rs` is still baselined at 0 drain loops; new tests must use strict drains, not catch-all loops. |
| `engine/tests/TEST_COVERAGE.md`, `TEST_INVENTORY.{json,md}`, `TEST_QUALITY.md`, `docs/ABILITY_MATRIX.md`, `docs/ABILITY_FAMILIES.md` | Generated coverage views; regenerate, never hand-edit. |

---

## 6. Reproducing

```bash
# regenerate every artifact from cards/cards.json
py -3 cards/refresh.py --no-images

# parser semantics + freshness / round-trip / provenance / art parity /
# the Python wire-contract tests (use plain `python`, not `py -3` — see the
# interpreter note under §1)
python cards/ability_extraction/extract_card_abilities.py --validate-only
python cards/refresh.py --check

# regenerate inventory and coverage views after adding/removing tests
py -3 cards/test_inventory.py
# ONLY after intentionally deleting drain loops, re-record the ratchet
py -3 cards/test_inventory.py --update-drain-loop-baseline
# verify generated docs, JSON, soft guards and drain loops
py -3 cards/test_inventory.py --check --check-json

# wider diagnostics (action/condition histograms, uncovered abilities)
py -3 cards/pipeline_report.py

# the only full behavioural verification gate
cd engine && cargo test --test run_all
```

Expected: `extract --validate-only` reports 0 mismatches / 0 issues;
`refresh.py --check` prints `PASS` on all five gates and `clean`;
`test_inventory.py --check --check-json` exits 0; `pipeline_report.py` reports
`semantic issues: 0`; the Rust suite is fully green. Never refresh the drain
loop baseline merely to hide a newly added catch-all loop.

Last verified committed baseline (2026-11-22):

```
extract --validate-only  →  1093 abilities checked; 0 mismatches; 0 issues
refresh.py --check       →  PASS build provenance / parser round-trip /
                            inventory freshness / name_key freshness /
                            card art parity / wire contract  →  clean
test_inventory.py --check --check-json
                         →  PASS; 1093/1093 abilities referenced
                            (0 untested), 900 cards, 4862 parsed tests,
                            345 baselined BLIND drain loops across 154 files
cargo test --test run_all
                         →  4856 passed; 0 failed; 0 ignored;
                            0 measured; 0 filtered out
pipeline_report.py       →  semantic issues: 0 across 0 rules;
                            custom/do_nothing: 0;
                            NO rust test: 0 / 936
git diff --check         →  clean
```

Note: `refresh.py --check` is interpreter-sensitive — the committed blobs were
compressed with plain zlib 1.3.1, which the default `python` / `python3` (3.13)
on PATH uses. `py -3` resolves to Python 3.14 with zlib 1.3.1.zlib-ng and reports a
spurious `build provenance` drift; do NOT recompress the committed blob just to
make that check pass.

`4860` is `test_inventory.py`'s parsed test-function estimate; **4853** is the
number of tests actually executed by the Rust suite. They are different metrics
and are both intentional. The inventory scanner walks the working tree with
`rglob`, so a test file that exists but is not yet committed is counted in the
`4860` estimate while contributing nothing to the executed `4853` until it is
tracked — expect the two numbers to drift by the size of any in-flight test file.

BP08 print groups: **76 covered / 0 uncovered / 24 vanilla** of 100.
(The §3.1/§3.2 lists were reconciled after wave 7, after wave 9, after wave 10,
after wave 11 and again after wave 12: waves 5 and 6 pinned four print groups
but left them in the "not covered" table; wave 7 added seven more plus the
`PL!N-bp8-002-P` self-cost pin; wave 9 moved `PL!-bp8-002-P`, `PL!-bp8-011-N`,
`PL!-bp8-014-N`, `PL!HS-bp8-014-N`, `PL!N-bp8-012-P` and `PL!N-bp8-016-N` into
§3.1; wave 10 moved `PL!-bp8-004-P`, `PL!-bp8-010-N`, `PL!HS-bp8-017-L`,
`-018-L`, `-021-L`, `-022-L`, `PL!N-bp8-014-N`, `-022-N` and `-023-N`; wave 11
moved `PL!-bp8-017-N`, `-024-L`, `PL!HS-bp8-003-P`, `-006-P`, `PL!N-bp8-004-P`,
`-006-P`, `-007-P`, `-008-P`, `-009-P`, `-011-P`, `-018-N` and `-021-N`; wave 12
moved the final four `PL!-bp8-025-L`, `PL!N-bp8-019-N`, `-026-L` and `-028-L`.
`PL!-bp8-005-P` ab#0 added coverage in wave 9 without changing the group count,
and `PL!N-bp8-009-P`'s ab#1 was pinned in wave 11, which is what finally moved
it out of §3.2.)

`test_output/` is git-ignored and never committed.
