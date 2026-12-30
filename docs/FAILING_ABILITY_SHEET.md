# Failing ability sheet — every DIVERGED trace

Generated from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_b8`: 99 traces. Each entry is self-contained: failing op, attributed ability + printed text, the full first diff block, and C handler hints. Verify a fix with the family trace list (`run_rust_trace_parity.py --trace-list ...`, seconds) before the full 5,741 replay.

## 1. `test_each_time_drains_between_live_starts_no_mix`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!-bp3-011-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: かかのうち、1つを選ぶ。ライブ終了時まで、自分の成功ライブカード置き場にあるカード1枚につき、選んだハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A resume 0 -
got only:      PD SelectAutoAbility:0
expected only: PD SelectHeartColor:0
expected only: PD SelectAutoAbility:0
got only:      PD none
```

## 2. `test_one_live_start_each_time_drains_no_choice`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!-bp3-012-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: かかのうち、1つを選ぶ。ライブ終了時まで、自分の成功ライブカード置き場にあるカード1枚につき、選んだハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A select 0
expected only: M heart 3906 7 1
got only:      PD SelectHeartColor:0
expected only: PD none
```

## 3. `discard_low_cost_group_member_trigger_debut_activate_discards_matching_card`

- op: `A activate` · class: `prompt_options_mismatch` · ability: `PL!SP-bp2-006-P#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: バトンタッチして登場した場合、このバトンタッチで控え室に置かれた『Liella!』のメンバーカードを1枚手札に加える。 手札のコスト4以下の『Liella!』のメンバーカードを1枚控え室に置く：これにより控え室に置いたメンバーカードの能力1つを発動させる。 (能力がコストを持つ場合、支払って発動させる。)
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A activate 25254 0 maps=25254:PL!SP-bp2-006-P
got only:      PF 0
```

## 4. `discard_low_cost_group_member_trigger_debut_non_center_cost_card_reaches_waitroom_q240`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!SP-bp2-006-P#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札のコスト4以下の『Liella!』のメンバーカードを1枚控え室に置く：これにより控え室に置いたメンバーカードの能力1つを発動させる。 (能力がコストを持つ場合、支払って発動させる。)
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A select 0
got only:      PD SelectCard:1
expected only: PD none
got only:      PF 0,1,2
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
```

## 5. `ai_grant_is_a_flat_bonus_past_its_two_debut_threshold`

- op: `A play` · class: `zone_transfer:missing_draw` · ability: `PL!N-bp3-005-R＋#1`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: このターン、自分のステージにメンバーが2回以上登場している場合、ライブ終了時まで、「ライブの合計スコアを＋１する。」を得る。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 8111 2 0
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 6. `bouken_gain_ability_draws_on_live_success`

- op: `A process_pending` · class: `zone_transfer:missing_deck_return` · ability: `PL!S-bp6-020-L#10000`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: 以下から1つを選ぶ。 ・このカードは「カードを1枚引く。」を得る。 ・ライブ終了時まで、このターンにバトンタッチして登場した『Aqours』のメンバー1人はを得る。 ・自分の成功ライブカード置き場にカードが2枚以上ある場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A process_pending 0 -1
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD
```

## 7. `daydream_mermaid_choice_selects_recover`

- op: `A select` · class: `reveal_mismatch` · ability: `PL!N-bp4-030-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/look.c, src/ability/util.c
- text: 以下から1つを選ぶ。自分の成功ライブカード置き場に『虹ヶ咲』のカードがある場合、代わりに1つ以上を選ぶ。 ・自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。 ・自分の控え室からメンバーカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=29) after A select 0
got only:      REV PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 8. `choosing_the_under_member_option_places_energy_under_a_niji_member`

- op: `A select` · class: `under_cards_mismatch` · ability: `PL!N-bp7-005-P#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージに名前の異なる『DiverDiva』のメンバーが2人いる場合、以下から1つを選ぶ。 ・エネルギーを2枚アクティブにする。 ・自分のエネルギーデッキから、エネルギーカード1枚を自分のステージにいる『虹ヶ咲』のメンバーの下に置く。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A select 0
expected only: U 1 0 LL-E-001-SD
expected only: Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
got only:      Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
```

## 9. `zero_match_look_discard_arms_the_any_zone_waitroom_watcher`

- op: `A play` · class: `prompt_mismatch` · ability: `PL!-sd1-004-SD#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のデッキの上からカードを5枚見る。その中から『μ's』のライブカードを1枚公開して手札に加えてもよい。残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 8046 0 0
expected only: PD SelectTarget:0
got only:      PD none
```

## 10. `pl_hs_pb1_004_r_declined_discard_skips_mill_and_live_recovery`

- op: `A resume` · class: `zone_transfer:multi_zone_transfer` · ability: `PL!HS-pb1-004-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 手札を1枚控え室に置いてもよい：自分のデッキの上からカードを3枚控え室に置く。その後、自分の控え室から『スリーズブーケ』のライブカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 1 -
got only:      Z 1 deck PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1
expected only: Z 1 deck PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1
expected only: Z 1 hand PL!N-sd1-010-SD
got only:      Z 1 hand PL!N-sd1-010-SD,PL!HS-PR-010-PR
expected only: Z 1 waitroom PL!HS-PR-010-PR
got only:      Z 1 waitroom PL!N-sd1-010-SD,PL!N-sd1-010-SD,PL!N-sd1-010-SD
```

## 11. `tote_mari_q68_live_performance_discards_live_card`

- op: `A pass` · class: `reveal_mismatch` · ability: `PL!HS-bp2-014-N#0`
- C hints: src/ability/effects/look.c, src/ability/util.c
- text: カードを1枚引く。ライブ終了時まで、自分はライブできない。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A pass 0
got only:      REV PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 waitroom LL-bp5-001-L
got only:      Z 1 waitroom LL-bp5-001-L,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 12. `debut_mill_two_live_fourth_q226_position_clamps_to_bottom`

- op: `A select` · class: `zone_order_diff` · ability: `PL!N-bp5-021-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 自分のデッキの上からカードを2枚控え室に置く。その後、自分の控え室からライブカード1枚を自分のデッキの一番上から4枚目に置いてもよい。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A select 0
got only:      Z 1 deck LL-bp5-001-L,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,LL-bp5-001-L
```

## 13. `live_phase_success_zone_replacement_filters_multiple_waitroom_targets`

- op: `A move_live_success` · class: `prompt_options_mismatch` · ability: `-#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A move_live_success 1 0
got only:      PF 0,1
```

## 14. `both_players_get_own_live_start_effects`

- op: `A select` · class: `mod_blade_mismatch` · ability: `PL!SP-pb1-001-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 支払わないかぎり、自分の手札を2枚控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A select 0
expected only: M blade 27641 2
```

## 15. `a_cost_two_arrival_does_not_fire_the_cost_ten_watcher`

- op: `A play` · class: `zone_transfer:missing_draw` · ability: `PL!SP-sd1-020-SD#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 2949 2 0
got only:      Z 1 deck PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,
expected only: Z 1 deck PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,PL!SP-sd1-020-SD,
expected only: Z 1 hand -
got only:      Z 1 hand PL!SP-sd1-020-SD
```

## 16. `invalid_resolution_card_returns_to_its_owner`

- op: `A check_timing` · class: `zone_transfer:zone_presence_only` · ability: `-#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A check_timing
got only:      Z 2 waitroom -
expected only: Z 2 waitroom PL!-sd1-010-SD
```

## 17. `rule_10_5_1_cleanup_is_skipped_in_main_and_live_phases`

- op: `A check_timing` · class: `zone_transfer:missing_live_discard` · ability: `-#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A check_timing
got only:      Z 1 live -
expected only: Z 1 live PL!-sd1-010-SD
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!-sd1-010-SD
got only:      Z 1 live -
expected only: Z 1 live PL!-sd1-010-SD
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!-sd1-010-SD
```

## 18. `q338_sayaka_deploys_hime_both_autos_pending_player_orders_them`

- op: `A resume` · class: `stage_mismatch` · ability: `PL!HS-bp1-002-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c, src/turn/phase.c
- text: 、このメンバーをステージから控え室に置く：自分の控え室からコスト15以下の『蓮ノ空』のメンバーカードを1枚、このメンバーがいたエリアに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 1 -
expected only: ST 1 - PL!HS-sd1-006-SD -
got only:      ST 1 PL!HS-bp8-005-R PL!HS-sd1-006-SD -
got only:      Z 1 waitroom PL!HS-bp1-002-R
expected only: Z 1 waitroom PL!HS-bp1-002-R,PL!HS-bp8-005-R
```

## 19. `q347_low_cost_originals_own_kidou_is_blocked`

- op: `A activate` · class: `stage_mismatch` · ability: `PL!SP-sd1-006-SD#-`
- C hints: src/ability/effects/state.c, src/turn/phase.c
- text: このメンバーをステージから控え室に置く：自分の控え室からライブカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A activate 29358 1
got only:      ST 2 - - -
expected only: ST 2 PL!SP-sd1-006-SD - -
expected only: Z 2 waitroom -
got only:      Z 2 waitroom PL!SP-sd1-006-SD
```

## 20. `q350_five_energy_cannot_pay_the_stacked_six`

- op: `A resume` · class: `mod_cost_mismatch` · ability: `PL!-bp8-003-R＋#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 自分のステージにいる『μ's』のメンバーは、「ウェイト状態のこのメンバーが『μ's』のメンバーとバトンタッチするときに減る値は、このメンバーのコストに1足した値に等しくなる。」を得る。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A resume - 0,1
expected only: M cost 7533 11
```

## 21. `two_hasunosora_baton_touches_reduce_required_heart04`

- op: `A pass` · class: `mod_need_mismatch` · ability: `PL!HS-sd1-005-SD#1`
- C hints: src/core/modifiers.c
- text: 自分のステージに「村野さやか」か「百生吟子」か「安養寺姫芽」がいるかぎり、を得る。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A pass 1
expected only: M need 9720 4 -1
```

## 22. `as_long_as_expiration_on_zone_exit`

- op: `R recalc` · class: `mod_need_mismatch` · ability: `PL!-bp6-022-L#0`
- C hints: src/core/modifiers.c
- text: このカードが自分の成功ライブカード置き場にあるかぎり、自分の元々のスコアが５以上の『μ's』のライブカードの必要ハートを減らす。この効果は重複しない。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after R recalc
got only:      M need 4050 0 -2
```

## 23. `riko_bp5_live_card_set_after_debut_is_the_one_modified`

- op: `A scan_live_start` · class: `mod_need_mismatch` · ability: `PL!S-bp5-011-N#0`
- C hints: src/core/modifiers.c
- text: 自分のステージにいるメンバーが持つハートにが合計5つ以上ある場合、相手のライブ開始時、相手のライブカード置き場にあるライブカード1枚は、成功させるための必要ハートが多くなる。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A scan_live_start 1
expected only: M need 8226 0 1
```

## 24. `kosuzu_with_a_two_card_deck_mills_what_there_is_and_draws_nothing`

- op: `A play` · class: `prompt_mismatch` · ability: `PL!HS-bp1-008-R#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のデッキの上からカードを3枚控え室に置く。それらがすべてメンバーカードの場合、カードを1枚引く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 9063 1 0
expected only: PD SelectAutoAbility:0
got only:      PD none
got only:      Z 1 deck -
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 25. `miyashita_ai_q160_displaced_debuts_still_count`

- op: `A play` · class: `zone_transfer:missing_deck_return` · ability: `PL!-sd1-010-SD#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 13770 2 0
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 26. `deploy_stage_full_graceful`

- op: `A select` · class: `prompt_options_mismatch` · ability: `PL!S-bp2-006-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 支払ってもよい：自分の控え室から、コストの合計が4以下になるようにメンバーカードを2枚までステージに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A select 0
expected only: PF 0,1
got only:      PF 0,2
got only:      Z 1 waitroom PL!-sd1-002-SD,PL!-sd1-001-SD,PL!-sd1-002-SD
expected only: Z 1 waitroom PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-001-SD
```

## 27. `q337_yoshiko_deploys_kosuzu_who_then_leaves_play_on_her_own`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!S-bp2-006-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 支払ってもよい：自分の控え室から、コストの合計が4以下になるようにメンバーカードを2枚までステージに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 0 -
got only:      PD SelectCard:0
expected only: PD none
expected only: ST 1 - PL!S-bp2-006-R -
got only:      ST 1 PL!HS-bp8-005-R PL!S-bp2-006-R -
got only:      Z 1 waitroom PL!-sd1-001-SD
expected only: Z 1 waitroom PL!-sd1-001-SD,PL!HS-bp8-005-R
```

## 28. `optional_two_energy_named_member_deploy_tracks_deployed_this_turn_q199`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!N-pb1-013-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 支払ってもよい：手札からコスト4以下の「上原歩夢」のメンバーカードを1枚ステージに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=27) after A resume 1 -
expected only: DR 1 0
expected only: PD SelectCard:1
got only:      PD none
expected only: PF 0,1
got only:      ST 1 - PL!N-pb1-013-R PL!N-sd1-013-SD
expected only: ST 1 - PL!N-sd1-013-SD -
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD,PL!N-pb1-013-R
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!-sd1-010-SD
```

## 29. `own_live_zone_discard_optional_deck_optional_skip_does_not_consume_turn_limit`

- op: `A process_pending` · class: `prompt_mismatch` · ability: `PL!S-bp6-002-SEC#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 『Aqours』のライブカードが自分のライブカード置き場から控え室に置かれたとき、そのライブカードをデッキの一番上か一番下に置いてもよい。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A process_pending 0 -1
expected only: PD SelectTarget:0
got only:      PD none
```

## 30. `kaguya_live_success_cheer_recover`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!-pb1-031-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置いてもよい：エールにより公開された自分のカードの中から、『μ's』のメンバーカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=29) after A select 0
got only:      PD SelectCard:1
expected only: PD none
got only:      REV PL!-sd1-001-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 hand PL!-sd1-010-SD
expected only: Z 1 hand PL!-sd1-010-SD,PL!-sd1-001-SD
got only:      Z 1 waitroom PL!-sd1-001-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 31. `debut_or_own_energy_return_empty_energy_deck_places_nothing`

- op: `A process_pending` · class: `other_delta` · ability: `PL!SP-bp7-005-R＋#0`
- C hints: -
- text: このメンバーが登場するか、自分のエネルギーがエネルギー置き場からエネルギーデッキに置かれたとき、自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。そのエネルギーカードは、次のターンのアクティブフェイズにアクティブしない。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A process_pending 0 -1
got only:      DA 27171 1
```

## 32. `hazuki_debut_energy_placement_triggers_energy_watchers`

- op: `A play` · class: `prompt_mismatch` · ability: `PL!SP-pb1-005-R#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=27) after A play 27711 2 0
expected only: M heart 26064 6 1
expected only: M heart 26514 2 1
got only:      PD SelectAutoAbility:0
expected only: PD none
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD
```

## 33. `revoking_the_gained_constant_withdraws_every_blade`

- op: `R recalc` · class: `mod_blade_mismatch` · ability: `PL!-pb2-005-PP#10000`
- C hints: src/core/modifiers.c
- text: 自分の成功ライブカード置き場にを持つ『μ's』のカードがある場合、ライブ終了時まで、「自分のステージにいる『μ's』のメンバーは、を得る。」を得る。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=29) after R recalc
got only:      M blade 5760 1
got only:      M blade 7398 1
```

## 34. `ayumu_energy_under_member_triggers_energy_deck_move`

- op: `A select` · class: `zone_transfer:energy->energy_deck` · ability: `PL!N-bp7-010-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: エネルギー置き場にあるエネルギー1枚をこのメンバーの下に置く：自分の控え室からコスト2以下の『虹ヶ咲』のメンバーカードを1枚、メンバーのいないエリアにウェイト状態で登場させる。（この効果で登場したメンバーのいるエリアには、このターンにメンバーは登場できない。）
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A select 0
got only:      Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
expected only: Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
expected only: Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
got only:      Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
```

## 35. `turn_cap_of_three_blocks_a_fourth_grant`

- op: `A select` · class: `orientation_mismatch` · ability: `PL!-PR-023-PR#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c, src/turn/phase.c
- text: メンバー1人をウェイトにし、手札を1枚控え室に置く：カードを1枚引く。
- first diff:
```
state MISMATCH block (exp_lines=34 got_lines=33) after A select 0
expected only: O 3600 wait
```

## 36. `q304_partner_cost_set_to_ten_does_not_draw`

- op: `A process_pending` · class: `zone_transfer:missing_draw` · ability: `PL!N-bp5-005-R＋#0`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: このメンバーがステージから控え室に置かれたとき、このメンバーがコスト10以上のブレードハートを持たない『虹ヶ咲』のメンバーとバトンタッチしていた場合、エネルギーを2枚アクティブにする。コスト15以上のブレードハートを持たない『虹ヶ咲』のメンバーの場合、さらにカードを1枚引く。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A process_pending 0 -1
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-010-SD
```

## 37. `pl_s_bp7_010_n_decline_keeps_bottom_card`

- op: `A select` · class: `zone_order_diff` · ability: `PL!S-bp7-010-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 自分のデッキの一番下のカードを見る。それをデッキの上から4番目に置いてもよい。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A select -
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!S-sd1-001-SD
got only:      Z 1 deck PL!S-sd1-001-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 38. `live_success_discard_4_from_deck_unconditionally`

- op: `A resume` · class: `reveal_mismatch` · ability: `PL!HS-pb1-027-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/look.c, src/ability/util.c
- text: 自分のステージに『スリーズブーケ』のメンバーがいる場合、自分のデッキの上からカードを4枚控え室に置いてもよい。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=28) after A resume 1 -
expected only: REV PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 39. `distortion_gate_counts_only_this_cards_own_heart02`

- op: `A pass` · class: `mod_score_mismatch` · ability: `PL!SP-pb2-048-L#0`
- C hints: src/core/modifiers.c
- text: 自分のステージにいる名前の異なる『CatChu!』のメンバー1人につき、このカードの必要ハートを減らし、増やす。その後、このカードの必要ハートに含まれるが9以上の場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A pass 1
got only:      M score 29088 1
```

## 40. `burn_moves_only_energy_member_card_stays_under`

- op: `A select` · class: `under_cards_mismatch` · ability: `PL!N-bp7-029-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいるメンバー1人の下にあるすべてのエネルギーカードを、自分のエネルギー置き場にウェイト状態で置いてもよい。これによりエネルギーカードを1枚以上置いており、かつ自分のエネルギーが10枚以上ある場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A select 0
expected only: U 1 1 PL!N-bp1-007-R
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!N-bp1-007-R
```

## 41. `tomari_discards_entire_hand_then_draws_6`

- op: `A resume` · class: `zone_order_diff` · ability: `PL!SP-bp7-011-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 手札をすべて控え室に置いてもよい：カードを6枚引く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 1 -
expected only: Z 1 waitroom PL!-sd1-011-SD,PL!-sd1-012-SD,PL!-sd1-013-SD
got only:      Z 1 waitroom PL!-sd1-013-SD,PL!-sd1-012-SD,PL!-sd1-011-SD
```

## 42. `kasumi_q76_cannot_target_locked_area`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!N-bp1-002-R＋#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置く：このカードを控え室からステージに登場させる。この能力は、このカードが控え室にある場合のみ起動できる。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A select 0
got only:      PD SelectPosition:0
expected only: PD none
got only:      Z 1 waitroom PL!-sd1-010-SD
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!N-bp1-002-R＋
```

## 43. `kanon_stage_full_falls_back_to_hand`

- op: `A resume` · class: `other_delta` · ability: `PL!SP-pb2-001-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置いてもよい：自分のデッキの上からカードを5枚見る。その中からコスト4以下の『Liella!』のメンバーカードを1枚まで公開する。そのカードを自分のステージのメンバーのいないエリアに登場させるか、手札に加える。残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 0 -
expected only: AP 24156,28476
got only:      AP 28476
got only:      AS 28476:hand
expected only: AS 28476:hand,24156:hand
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 hand PL!-sd1-010-SD
expected only: Z 1 hand PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 44. `live_success_revealed_total_score_applies_once_with_two_set_lives`

- op: `A pass` · class: `reveal_mismatch` · ability: `PL!-sd1-001-SD#1`
- C hints: src/ability/effects/look.c, src/ability/util.c
- text: 自分の成功ライブカード置き場にあるカード1枚につき、を得る。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=28) after A pass 0
expected only: REV PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd1-001-SD,PL!-sd
```

## 45. `hazuki_ren_bp5_005_optional_pay_recovery_triggers_once_from_look_and_select_discard`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!-sd1-011-SD#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置いてもよい：自分のデッキの上からカードを3枚見る。その中から1枚を手札に加え、残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A select 0
expected only: PD SelectAutoAbility:0
got only:      PD none
expected only: PD SelectTarget:0
got only:      PD none
```

## 46. `hazuki_ren_bp5_005_optional_pay_recovery_two_copies_both_trigger`

- op: `A activate` · class: `prompt_mismatch` · ability: `PL!SP-bp5-005-R＋#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: デッキの上からカードを3枚控え室に置く：ライブ終了時まで、これにより控え室に置いた『Liella!』のメンバーカード1枚につき、を得る。 自分のメインフェイズの間、自分のカードが1枚以上いずれかの領域から控え室に置かれるたび、支払ってもよい。そうした場合、それらのカードの中から1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A activate 26550 0 maps=26550:PL!SP-bp5-005-R＋
got only:      PD SelectAutoAbility:0
expected only: PD SelectTarget:0
```

## 47. `hazuki_ren_bp5_005_optional_pay_recovery_two_copies_one_pays_one_declines`

- op: `A activate` · class: `prompt_mismatch` · ability: `PL!SP-bp5-005-R＋#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: デッキの上からカードを3枚控え室に置く：ライブ終了時まで、これにより控え室に置いた『Liella!』のメンバーカード1枚につき、を得る。 自分のメインフェイズの間、自分のカードが1枚以上いずれかの領域から控え室に置かれるたび、支払ってもよい。そうした場合、それらのカードの中から1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A activate 26550 0 maps=26550:PL!SP-bp5-005-R＋
got only:      PD SelectAutoAbility:0
expected only: PD SelectTarget:0
```

## 48. `taking_one_still_places_it_on_deck_top`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!S-PR-048-PR#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分の控え室にあるカードが9枚以下の場合、自分の控え室にあるライブカードを3枚まで選び、自分のデッキの上に好きな順番で置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A select -
got only:      PD SelectCard:1
expected only: PD none
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!S-bp2-019-L,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 waitroom PL!S-bp2-019-L,PL!-sd1-010-SD
got only:      Z 1 waitroom PL!S-bp2-019-L,PL!S-bp2-019-L,PL!-sd1-010-SD
```

## 49. `q59_zone_return_resets_turn_limit`

- op: `A process_pending` · class: `mod_heart_mismatch` · ability: `PL!SP-sd2-012-SD2#0`
- C hints: src/core/modifiers.c
- text: このメンバーがエリアを移動したとき、ライブ終了時まで、を得る。 (対戦相手のカードの効果でも発動する。)
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A process_pending 0 -1
got only:      M heart 29898 2 1
expected only: M heart 29898 2 2
```

## 50. `discard_group_member_placed_under_self_on_live_success`

- op: `A pass` · class: `under_cards_mismatch` · ability: `PL!SP-pb2-006-R#0`
- C hints: -
- text: このメンバーの下にある『Liella!』のメンバーカード1枚につき、このメンバーのコストを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=30 got_lines=28) after A pass 0
expected only: M cost 28566 1
expected only: U 1 1 PL!SP-sd1-020-SD
expected only: Z 1 waitroom PL!-sd1-019-SD
got only:      Z 1 waitroom PL!SP-sd1-020-SD,PL!-sd1-019-SD
```

## 51. `pr037_eight_total_hearts_grants_no_blades`

- op: `A resume` · class: `mod_blade_mismatch` · ability: `PL!N-PR-037-PR#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 控え室にあるメンバーカード2枚を好きな順番でデッキの下に置いてもよい：これによりデッキの下に置いたメンバーカードが持つハートの総数が12以上の場合、ライブ終了時まで、を得る。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A resume 1 -
got only:      M blade 12951 3
```

## 52. `n_sd2_026_blade_four_member_gains_two_heart02`

- op: `A fire_idx` · class: `prompt_mismatch` · ability: `PL!N-sd2-026-P#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいるを4つ以上持つ『虹ヶ咲』のメンバー1人は、ライブ終了時まで、を得る。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A fire_idx PL!N-sd2-026-P@18765 0
expected only: M heart 13374 2 2
got only:      PD SelectCard:1
expected only: PD none
got only:      PF 0,2
```

## 53. `performance_pipeline_blade_yell_heart_score`

- op: `A pass` · class: `prompt_mismatch` · ability: `PL!-bp3-026-L#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいるメンバーが持つハートの総数が、相手のステージにいるメンバーが持つハートの総数より多い場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A pass 1
got only:      PD SelectCard:2
expected only: PD none
```

## 54. `a_decided_game_in_live_victory_determination_settles_without_spinning`

- op: `A advance_phase` · class: `phase_mismatch` · ability: `-#-`
- C hints: src/ability/effects/state.c, src/turn/phase.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=28) after A advance_phase
got only:      PH Active 2
expected only: PH Live Result 1
got only:      SH 1 0,0,0,0,0,0,0,0
got only:      SH 2 0,0,0,0,0,0,0,0
got only:      SU 1 0 0
```

## 55. `a_result_without_the_ended_flag_also_settles`

- op: `A advance_phase` · class: `phase_mismatch` · ability: `-#-`
- C hints: src/ability/effects/state.c, src/turn/phase.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=28) after A advance_phase
got only:      PH Active 2
expected only: PH Live Result 1
got only:      SH 1 0,0,0,0,0,0,0,0
got only:      SH 2 0,0,0,0,0,0,0,0
got only:      SU 1 0 0
```

## 56. `position_change_triggered_grant_blade_to_moved_members`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!S-bp5-111-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: ：このメンバーを『Aqours』か『Saint Snow』のメンバーがいるエリアにポジションチェンジする。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A resume 0 -
expected only: PD SelectAutoAbility:0
got only:      PD none
expected only: ST 1 PL!-sd1-010-SD PL!S-bp5-111-R PL!S-bp5-111-R
got only:      ST 1 PL!S-bp5-111-R PL!-sd1-010-SD PL!S-bp5-111-R
```

## 57. `cl1_011_non_aqours_revealed_cards_are_not_candidates`

- op: `A select` · class: `reveal_mismatch` · ability: `PL!S-cl1-011-CL#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/look.c, src/ability/util.c
- text: 自分のステージに『Aqours』のメンバーが3人以上おり、かつ、それらのメンバーが同じ色のハートを持つ場合、エールにより公開された自分のカードの中から、その色のハートを持つ『Aqours』のメンバーカード1枚を手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=29) after A select 0
got only:      REV PL!-sd1-010-SD,PL!S-PR-016-PR,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: REV PL!-sd1-010-SD,PL!S-PR-017-PR,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 hand PL!S-PR-016-PR
got only:      Z 1 hand PL!S-PR-017-PR
got only:      Z 1 waitroom PL!-sd1-010-SD,PL!S-PR-016-PR,PL!-sd1-010-SD,PL!-sd1-010-SD
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!S-PR-017-PR,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 58. `debut_declined_discard_two_preserves_hand_count_q209`

- op: `A resume` · class: `zone_transfer:missing_discard` · ability: `PL!HS-bp5-007-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 手札を2枚控え室に置いてもよい：自分の控え室から『Edel Note』のライブカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume -1 -
got only:      Z 1 hand PL!-sd1-010-SD
expected only: Z 1 hand PL!-sd1-010-SD,PL!HS-pb1-030-L
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!HS-pb1-030-L
```

## 59. `poppin_multiple_cards_lower_total_fails`

- op: `A pass` · class: `phase_mismatch` · ability: `-#-`
- C hints: src/ability/effects/state.c, src/turn/phase.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=28) after A pass 0
got only:      PH Done 1
expected only: PH Live Result 1
expected only: REV PL!N-pb1-005-R,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      SH 1 0,0,0,5,0,1,0,0
got only:      SH 2 0,0,0,2,0,0,0,0
got only:      SU 1 3 0
got only:      Z 1 live -
expected only: Z 1 live PL!N-bp1-026-L
expected only: Z 1 success PL!-sd1-019-SD
got only:      Z 1 success PL!-sd1-019-SD,PL!N-bp1-026-L
```

## 60. `ab1_two_multiname_stage_blocks_more_groups`

- op: `A process_pending` · class: `prompt_mismatch` · ability: `LL-bp2-001-R＋#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札にあるこのメンバーカードのコストは、このカード以外の自分の手札1枚につき、1少なくなる。 このメンバーはバトンタッチで控え室に置けない。 手札の「渡辺 曜」と「鬼塚夏美」と「大沢瑠璃乃」を、好きな枚数控え室に置いてもよい：ライブ終了時まで、これによって控え室に置いた枚数1枚につき、を得る。 （手札のこのカードもこの
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=27) after A process_pending 0 -1
got only:      PD SelectCard:1
expected only: PD none
got only:      PF 0,2
got only:      Z 1 hand -
expected only: Z 1 hand PL!-bp3-003-R
got only:      Z 1 waitroom PL!-bp3-003-R,PL!S-pb1-003-R,PL!N-pb1-001-R
expected only: Z 1 waitroom PL!S-pb1-003-R,PL!N-pb1-001-R
```

## 61. `q225_joint_cards_can_supply_distinct_groups`

- op: `A select` · class: `mod_heart_mismatch` · ability: `LL-bp2-001-R＋#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 手札にあるこのメンバーカードのコストは、このカード以外の自分の手札1枚につき、1少なくなる。 このメンバーはバトンタッチで控え室に置けない。 手札の「渡辺 曜」と「鬼塚夏美」と「大沢瑠璃乃」を、好きな枚数控え室に置いてもよい：ライブ終了時まで、これによって控え室に置いた枚数1枚につき、を得る。 （手札のこのカードもこの
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A select 0
expected only: M heart 3249 7 1
```

## 62. `live_recovery_is_mandatory_and_excludes_members_pl_s_bp3_008_r`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!S-bp3-008-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: このメンバーをステージから控え室に置く：自分の控え室からライブカードを1枚手札に加える。それがスコア6以上の『Aqours』のライブカードの場合、エネルギーを4枚アクティブにする。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A select 2
expected only: PD SelectCard:1
got only:      PD none
expected only: PF 0,1
```

## 63. `pl_hs_cl1_012_cl_tied_scores_retrieve_expensive_revealed_member_not_cheap_member`

- op: `A fire_idx` · class: `reveal_mismatch` · ability: `PL!HS-cl1-012-CL#0`
- C hints: src/ability/effects/look.c, src/ability/util.c
- text: 自分と相手のライブの合計スコアが同じ場合、エールにより公開された自分のカードの中から、コスト9以上のメンバーカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A fire_idx PL!HS-cl1-012-CL@11512 0
got only:      REV PL!HS-bp5-004-R,PL!SP-PR-003-PR
expected only: REV PL!SP-PR-003-PR
got only:      Z 1 hand -
expected only: Z 1 hand PL!HS-bp5-004-R
```

## 64. `love_u_q192_recolored_all_blade_does_not_score`

- op: `A process_pending` · class: `mod_score_mismatch` · ability: `PL!N-bp3-030-L#0`
- C hints: src/core/modifiers.c
- text: エールにより公開された自分のカードの中にを持つカードが1枚以上ある場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A process_pending 0 -1
got only:      M score 14139 1
```

## 65. `the_bot_declines_when_no_complete_block_is_reachable`

- op: `A record_boundary` · class: `prompt_mismatch` · ability: `PL!SP-bp5-025-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: を好きな数支払ってもよい：これにより支払った4つにつき、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=37 got_lines=37) after A record_boundary 20
got only:      PD Unknown:0
expected only: PD none
```

## 66. `the_bot_pays_for_blocks_that_decide_the_live`

- op: `A record_boundary` · class: `prompt_mismatch` · ability: `PL!SP-bp5-025-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: を好きな数支払ってもよい：これにより支払った4つにつき、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=37 got_lines=37) after A record_boundary 20
got only:      PD Unknown:0
expected only: PD none
got only:      PD Unknown:0
expected only: PD none
```

## 67. `mute_kibiriver_multiple_kasumi_in_revealed_select_one`

- op: `A select` · class: `zone_order_diff` · ability: `PL!N-bp5-029-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: 自分のステージに「中須かすみ」がいる場合、自分のデッキの上からカードを4枚公開する。自分はそれらの中から「中須かすみ」のカードを1枚選ぶ。ライブ終了時まで、自分のステージにいる「中須かすみ」1人は、これにより選んだカードが持つ色のハートを1つずつ得る。公開したカードをすべて控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=29) after A select 0
got only:      Z 1 waitroom PL!-sd1-010-SD,PL!-sd1-010-SD,PL!N-bp5-002-R,PL!N-bp5-002-R
expected only: Z 1 waitroom PL!N-bp5-002-R,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!N-bp5-002-R
```

## 68. `snow_halation_grant_then_six_orange_reveals_score_plus2`

- op: `A fire_idx` · class: `mod_score_mismatch` · ability: `PL!-bp8-023-L#1`
- C hints: src/core/modifiers.c
- text: エールにより公開された自分のカードの中にを持つカードが6枚以上ある場合、このカードのスコアを＋２する。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A fire_idx PL!-bp8-023-L@6273 1
expected only: M score 6273 2
```

## 69. `nico_blocks_kotori_activation`

- op: `A select` · class: `orientation_mismatch` · ability: `PL!-pb1-012-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c, src/turn/phase.c
- text: 自分のステージにいる『Printemps』のメンバーを1人までアクティブにする。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=29) after A select 0
got only:      AH 8109
got only:      O 8109 active
expected only: O 8109 wait
```

## 70. `ai_option_1_with_no_energy_cards_offers_no_target_resolution`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!N-bp7-005-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージに名前の異なる『DiverDiva』のメンバーが2人いる場合、以下から1つを選ぶ。 ・エネルギーを2枚アクティブにする。 ・自分のエネルギーデッキから、エネルギーカード1枚を自分のステージにいる『虹ヶ咲』のメンバーの下に置く。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A resume 1 -
got only:      PD SelectCard:1
expected only: PD none
```

## 71. `ayumu_waits_opp_low_blade_when_stage_only_nijigasaki`

- op: `A play` · class: `prompt_mismatch` · ability: `PL!N-sd2-013-SD2#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: /自分のステージにいるメンバーが『虹ヶ咲』のみの場合、相手のステージにいる元々持つの数が2つ以下のメンバー1人をウェイトにする。（ウェイト状態のメンバーが持つは、エールで公開する枚数を増やさない。）
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A play 18639 1 0
got only:      O 8109 wait
expected only: PD SelectAutoAbility:0
got only:      PD none
```

## 72. `mari_pb2_026_pay_bottoms_three_distinct_and_waits_boundary`

- op: `A resume` · class: `prompt_options_mismatch` · ability: `PL!S-pb2-026-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 控え室から名前の異なる『Guilty Kiss』のメンバーカード3枚を好きな順番でデッキの下に置いてもよい：相手のステージにいる元々持つの数が2つ以下のメンバー1人をウェイトにする。（ウェイト状態のメンバーが持つは、エールで公開する枚数を増やさない。）
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A resume 1 -
expected only: PF 0,1,2
got only:      PF 0,1,2,3
```

## 73. `ab0_triggers_for_p2_during_p2_main_phase`

- op: `A process_pending` · class: `prompt_mismatch` · ability: `PL!N-bp4-026-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のメインフェイズにこのカードが控え室から手札に加えられたとき、自分の手札からカード名が「DIVE!」のライブカード1枚を表向きでライブカード置き場に置いてもよい。そうした場合、次のライブカードセットフェイズで自分がライブカード置き場に置けるカード枚数の上限が1枚減る。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A process_pending 1 -1
expected only: PD SelectCard:1
got only:      PD none
expected only: PF 1
```

## 74. `cost10_baton_replacement_does_not_draw_from_departed_watcher_q197`

- op: `A play` · class: `energy_mismatch` · ability: `PL!N-pb1-005-R#-`
- C hints: src/ability/cost.c, src/ability/effects/ability_effects.c
- text: 自分のステージにコスト10のメンバーが登場したとき、カードを1枚引く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 4986 1 0
got only:      AP 16902
expected only: AP 4986,16902
got only:      AS 16902:hand
expected only: AS 16902:hand,4986:hand
got only:      E 1 13
expected only: E 1 5
expected only: ST 1 - PL!-bp5-005-R -
got only:      ST 1 - PL!N-pb1-005-R -
expected only: Z 1 hand -
got only:      Z 1 hand PL!-bp5-005-R
got only:      Z 1 waitroom -
expected only: Z 1 waitroom PL!N-pb1-005-R
```

## 75. `cost11_baton_replacement_moves_debut_watcher_to_waitroom_q198`

- op: `A play` · class: `stage_mismatch` · ability: `PL!N-pb1-012-R#-`
- C hints: src/ability/effects/state.c, src/turn/phase.c
- text: 自分のステージにこのメンバー以外のコスト11のメンバーが登場したとき、自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。 エールにより公開された自分のカードの中から、『虹ヶ咲』のメンバーカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A play 8019 1 0
got only:      AP 17028
expected only: AP 8019,17028
got only:      AS 17028:hand
expected only: AS 17028:hand,8019:hand
expected only: ST 1 - PL!-sd1-001-SD -
got only:      ST 1 - PL!N-pb1-012-R -
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-001-SD
got only:      Z 1 waitroom -
expected only: Z 1 waitroom PL!N-pb1-012-R
```

## 76. `bp5_020_live_start_reduces_required_hearts_from_center_heart03`

- op: `A fire_idx` · class: `mod_need_mismatch` · ability: `PL!-bp5-020-L#0`
- C hints: src/core/modifiers.c
- text: 自分のセンターエリアに『μ's』のメンバーがいる場合、そのメンバーが持つ2つにつき、このカードの必要ハートを減らす。この能力ではは3つまでしか減らない。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A fire_idx PL!-bp5-020-L@5202 0
got only:      M need 5202 0 -2
```

## 77. `pb2_017_live_start_moves_an_under_card_out_and_waits_a_printemps`

- op: `A fire_idx` · class: `prompt_mismatch` · ability: `PL!-pb2-017-R#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: このメンバーの下にあるカードを3枚まで控え室に置いてもよい。これにより控え室に置いたカード1枚につき、自分のステージにいる『Printemps』のメンバー1人をアクティブかウェイトにする。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A fire_idx PL!-pb2-017-R@7623 1
expected only: PD SelectCard:1
got only:      PD SelectCard:3
```

## 78. `pb2_018_live_start_discards_three_distinct_bibi_names_and_waits_a_foe`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!-pb2-018-R#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: /手札の名前の異なる『BiBi』のメンバーカードを3枚控え室に置いてもよい：自分のステージにいるメンバーが『BiBi』のみの場合、相手のステージにいるメンバー1人をウェイトにする。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A select 0
got only:      PD SelectAutoAbility:0
expected only: PD none
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD
```

## 79. `q159_debut_from_discard_self_cost_wait_not_payable`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!N-bp3-003-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分の控え室にあるコスト4以下の『虹ヶ咲』のメンバーカードを1枚選ぶ。そのカードの能力1つを発動させる。 （能力がコストを持つ場合、支払って発動させる。）
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=28) after A select 0
got only:      PD SelectCard:2
expected only: PD none
got only:      PF 0,1
got only:      Z 1 deck PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,P
expected only: Z 1 deck PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-002-SD,P
```

## 80. `q291_moving_the_first_players_revealed_live_does_not_erase_the_reveal_pool`

- op: `A process_pending` · class: `mod_score_mismatch` · ability: `PL!S-bp5-022-L#1`
- C hints: src/core/modifiers.c
- text: エールにより公開されている自分のライブカードの枚数が、エールにより公開されている相手のライブカードの枚数より多い場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=28) after A process_pending 1 -1
expected only: M score 20898 1
```

## 81. `q336_non_baton_occupied_play_still_blocked_on_deployed_this_turn_slot`

- op: `A play_nb` · class: `energy_mismatch` · ability: `PL!HS-bp2-004-R#-`
- C hints: src/ability/cost.c, src/ability/effects/ability_effects.c
- text: このメンバーをステージから控え室に置く：自分の控え室からライブカードを1枚手札に加える。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=27) after A play_nb 9468 1 0 maps=9468:PL!HS-bp2-004-R
got only:      AP 9468
got only:      AS 9468:hand
got only:      E 1 18
expected only: E 1 20
expected only: ST 1 PL!HS-bp8-005-R PL!HS-bp1-013-N -
got only:      ST 1 PL!HS-bp8-005-R PL!HS-bp2-004-R -
got only:      Z 1 hand -
expected only: Z 1 hand PL!HS-bp2-004-R
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!HS-bp1-013-N
```

## 82. `q351_with_another_miracula_her_cost_is_18_and_no_redeploy`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!HS-bp8-021-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいる『みらくらぱーく！』のメンバー1人を手札に戻してもよい。そうしたとき、自分の手札から、これにより手札に戻したメンバーと同じコストを持つ『みらくらぱーく！』のメンバーカード1枚を、自分のステージのメンバーのいないエリアに登場させる。これにより登場したメンバーの能力は発動しない。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=25) after A resume - 1
expected only: M cost 10558 -2
expected only: M cost 10559 -2
got only:      PD SelectPosition:0
expected only: PD none
got only:      Z 1 hand -
expected only: Z 1 hand PL!HS-bp6-006-R＋,PL!HS-bp6-006-R＋
expected only: Z 1 waitroom -
got only:      Z 1 waitroom PL!HS-bp6-006-R＋
```

## 83. `q357_baton_is_legal_after_the_deployment_window_clears`

- op: `A play` · class: `energy_mismatch` · ability: `PL!-sd1-006-SD#-`
- C hints: src/ability/cost.c, src/ability/effects/ability_effects.c
- text: 手札のライブカードを1枚公開してもよい：自分の成功ライブカード置き場にあるカードを1枚手札に加える。そうした場合、これにより公開したカードを自分の成功ライブカード置き場に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=25) after A play 8073 0 0
expected only: AP 8073
expected only: AS 8073:hand
expected only: E 1 15
got only:      E 1 20
expected only: ST 1 PL!-sd1-006-SD PL!HS-bp8-008-R＋ -
got only:      ST 1 PL!HS-bp5-008-P PL!HS-bp8-008-R＋ -
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-006-SD
got only:      Z 1 waitroom PL!-sd1-010-SD
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!HS-bp5-008-P
```

## 84. `hand_cost_adds_one_per_energy_deck_card`

- op: `R recalc` · class: `mod_cost_mismatch` · ability: `-#-`
- C hints: src/core/modifiers.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after R recalc
expected only: M cost 16335 3
expected only: M cost 16335 11
```

## 85. `aiishi_the_wait_cost_needs_two_members`

- op: `A fire_idx` · class: `prompt_mismatch` · ability: `PL!HS-bp8-020-L#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: メンバー2人をウェイトにしてもよい：このカードの必要ハートを減らす。これによりウェイトにしたメンバーは、次のターンのアクティブフェイズにアクティブしない。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A fire_idx PL!HS-bp8-020-L@11286 0
got only:      PD SelectTarget:0
expected only: PD none
```

## 86. `cost_four_start_abilities_are_locked_while_the_named_member_is_active`

- op: `A activate` · class: `energy_mismatch` · ability: `PL!HS-bp1-007-P#-`
- C hints: src/ability/cost.c, src/ability/effects/ability_effects.c
- text: ：カードを1枚引く。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A activate 9036 0
got only:      E 1 4
expected only: E 1 6
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-010-SD
```

## 87. `karaka_bp8_004_live_start_bottomdecks_the_revealed_card_and_gains_a_heart`

- op: `A resume` · class: `mod_heart_mismatch` · ability: `PL!N-bp8-004-P#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 手札の『虹ヶ咲』のメンバーカード1枚を公開してもよい：これにより公開したカードをデッキの一番上に置く。その後、好きなハートの色を1つ指定する。ライブ終了時まで、そのハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A resume 0 -
expected only: M heart 16299 1 1
```

## 88. `setsuna_bp8_007_grants_one_chosen_heart_only_to_the_member_holding_energy`

- op: `A resume` · class: `mod_heart_mismatch` · ability: `PL!N-bp8-007-P#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: かかのうち、1つを選ぶ。ライブ終了時まで、自分のステージにいるエネルギーカードが下にある『虹ヶ咲』のメンバー1人につき、選んだハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 1 -
got only:      M heart 13374 2 1
expected only: M heart 13410 2 1
```

## 89. `dress_code_gates_on_all_colours_not_a_partial_overlap`

- op: `A fire_idx` · class: `mod_need_mismatch` · ability: `PL!N-bp8-028-L#0`
- C hints: src/core/modifiers.c
- text: 自分のデッキの一番上のカードを控え室に置く。これにより控え室に置いたカードがメンバーカードの場合、そのメンバーカードが持つハートの色が、自分のステージにいるすべてのメンバーが持つハートの色の中にすべて含まれる場合、その含まれるハートの色1つにつき、このカードの必要ハートを減らす。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A fire_idx PL!N-bp8-028-L@16668 0
got only:      M need 16668 0 -1
```

## 90. `setsuna_bp8_019_grants_nothing_when_the_chosen_colour_is_present`

- op: `A resume` · class: `mod_heart_mismatch` · ability: `PL!N-bp8-019-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 好きなハートの色を1つ指定する。自分のステージに『虹ヶ咲』のメンバーが3人以上おり、かつ、それらのメンバーが持つハートの中にその色のハートがない場合、ライブ終了時まで、そのハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=26) after A resume 2 -
got only:      M heart 16569 3 1
```

## 91. `jimo_ai_draw_0_no_discard`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!S-sd1-020-SD#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいる『Aqours』のメンバー1人につき、カードを1枚引く。その後、これにより引いた枚数と同じ枚数を手札から控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=25) after A select -
expected only: PD SelectCard:0
got only:      PD none
expected only: PF 0,1,2,3,4
```

## 92. `dia_re_yell_saves_failed_live_and_preserves_stage_modifiers`

- op: `A select` · class: `zone_transfer:missing_live_discard` · ability: `PL!S-bp2-004-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: ［ターン1回］エールにより公開された自分のカードの中にライブカードがないとき、それらのカードをすべて控え室に置いてもよい。これにより1枚以上のカードが控え室に置かれた場合、そのエールで得たブレードハートを失い、もう一度エールを行う。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A select 0,1,2,3,4
got only:      Z 1 live -
expected only: Z 1 live PL!-sd1-020-SD
expected only: Z 1 waitroom LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-
got only:      Z 1 waitroom LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,PL!-sd1-020-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-
```

## 93. `empty_energy_deck_player2_continues_game`

- op: `A advance_phase` · class: `energy_mismatch` · ability: `-#-`
- C hints: src/ability/cost.c, src/ability/effects/ability_effects.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A advance_phase
expected only: E 1 5
got only:      E 1 6
expected only: Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
got only:      Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
got only:      Z 1 energy_deck -
expected only: Z 1 energy_deck LL-E-001-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
expected only: Z 1 hand -
got only:      Z 1 hand PL!-sd1-010-SD
expected only: Z 2 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 2 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 2 hand -
expected only: Z 2 hand PL!-sd1-010-SD
got only:      PH Active 3
expected only: PH LiveCardSet (1st) 3
```

## 94. `rule_10_4_keeps_newest_member_and_routes_older_stacks`

- op: `A check_timing` · class: `zone_transfer:zone_presence_only` · ability: `-#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=25 got_lines=25) after A check_timing
got only:      Z 1 energy_deck -
expected only: Z 1 energy_deck LL-E-001-SD
got only:      Z 1 waitroom -
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 95. `reorder_prompt_preserves_the_looked_order`

- op: `A play` · class: `sync_roundtrip_fail` · ability: `PL!N-bp1-002-P#-`
- C hints: -
- text: 自分のデッキの上からカードを3枚見る。その中から好きな枚数を好きな順番でデッキの上に置き、残りを控え室に置く。 手札を1枚控え室に置く：このカードを控え室からステージに登場させる。この能力は、このカードが控え室にある場合のみ起動できる。
- first diff:
```
SYNC round-trip FAIL block (exp_lines=26 got_lines=26) after A play 13023 1 0
got only:      Z 2 deck -
expected only: Z 2 deck -,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-,-
```

## 96. `bot_converts_member_with_most_non_pink_hearts_under_josho`

- op: `A advance_phase` · class: `zone_transfer:missing_live_discard` · ability: `PL!HS-bp6-006-P#1`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: このメンバーは『みらくらぱーく！』以外のメンバーカードとのバトンタッチで控え室に置けない。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=29) after A advance_phase
got only:      Z 1 live -
expected only: Z 1 live PL!HS-bp5-021-L
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N
got only:      Z 1 waitroom PL!HS-bp5-021-L,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N
```

## 97. `leaf_prices_two_baton_discount_for_kokon`

- op: `A process_pending` · class: `mod_need_mismatch` · ability: `PL!HS-bp2-025-L#0`
- C hints: src/core/modifiers.c
- text: 自分のステージに、このターン中にバトンタッチして登場した『蓮ノ空』のメンバーが2人以上いる場合、このカードを成功させるための必要ハートを減らす。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A process_pending 0 -1
expected only: M need 9774 1 -1
```

## 98. `deck_reveal_prunes_stale_other_ability_reveals_without_touching_p1_hand`

- op: `A resume` · class: `prompt_options_mismatch` · ability: `PL!-bp6-006-R＋#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置く：好きなハートの色を1つ指定する。その後、自分のデッキの上からカードを5枚公開する。公開されたカードの中に指定した色のハートを持つメンバーカードと必要ハートに指定した色を含むライブカードが合計5枚含まれる場合、その中から『μ's』のカードを1枚手札に加え、ライブ終了時まで、を得る。公開した残りのカ
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A resume 0 -
expected only: PF 0,1,2,3,4,5
expected only: REV PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      REV PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 99. `unknown`

- op: `A drain` · class: `prompt_mismatch` · ability: `PL!N-bp8-014-N#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 控え室にあるブレードハートを持たないメンバーカードを1枚デッキの一番下に置いてもよい：ライブ終了時まで、を得る。
- first diff:
```
state MISMATCH block (exp_lines=8 got_lines=25) after A drain
got only:      AI -
got only:      E 2 0
got only:      FA 0
got only:      PD none
got only:      PH Main 1
got only:      RC -
got only:      ST 1 - - -
got only:      ST 2 - - -
got only:      WI C -
got only:      WI T -
got only:      Z 2 deck -
got only:      Z 2 energy -
```
