# Failing ability sheet — every DIVERGED trace

Generated from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_dp14`: 22 traces. Each entry is self-contained: failing op, attributed ability + printed text, the full first diff block, and C handler hints. Verify a fix with the family trace list (`run_rust_trace_parity.py --trace-list ...`, seconds) before the full 5,745 replay.

## 1. `zero_match_look_discard_arms_the_any_zone_waitroom_watcher`

- op: `A play` · class: `prompt_mismatch` · ability: `PL!-sd1-004-SD#-`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のデッキの上からカードを5枚見る。その中から『μ's』のライブカードを1枚公開して手札に加えてもよい。残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A play 8046 0 0
expected only: PD SelectTarget:0
got only:      PD none
```

## 2. `both_players_get_own_live_start_effects`

- op: `A resume` · class: `mod_blade_mismatch` · ability: `PL!SP-pb1-001-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 支払わないかぎり、自分の手札を2枚控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=27) after A resume 0 -
expected only: M blade 27641 2
```

## 3. `q338_sayaka_deploys_hime_both_autos_pending_player_orders_them`

- op: `A resume` · class: `stage_mismatch` · ability: `PL!HS-bp1-002-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c, src/turn/phase.c
- text: 、このメンバーをステージから控え室に置く：自分の控え室からコスト15以下の『蓮ノ空』のメンバーカードを1枚、このメンバーがいたエリアに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A resume 1 -
expected only: ST 1 - PL!HS-sd1-006-SD -
got only:      ST 1 PL!HS-bp8-005-R PL!HS-sd1-006-SD -
got only:      Z 1 waitroom PL!HS-bp1-002-R
expected only: Z 1 waitroom PL!HS-bp1-002-R,PL!HS-bp8-005-R
```

## 4. `miyashita_ai_q160_displaced_debuts_still_count`

- op: `A play` · class: `zone_transfer:missing_deck_return` · ability: `PL!-sd1-010-SD#-`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: -
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A play 13770 2 0
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 5. `deploy_stage_full_graceful`

- op: `A select` · class: `prompt_options_mismatch` · ability: `PL!S-bp2-006-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 支払ってもよい：自分の控え室から、コストの合計が4以下になるようにメンバーカードを2枚までステージに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=29) after A select 0
expected only: PF 0,1
got only:      PF 0,2
got only:      Z 1 waitroom PL!-sd1-002-SD,PL!-sd1-001-SD,PL!-sd1-002-SD
expected only: Z 1 waitroom PL!-sd1-002-SD,PL!-sd1-002-SD,PL!-sd1-001-SD
```

## 6. `optional_two_energy_named_member_deploy_tracks_deployed_this_turn_q199`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!N-pb1-013-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 支払ってもよい：手札からコスト4以下の「上原歩夢」のメンバーカードを1枚ステージに登場させる。
- first diff:
```
state MISMATCH block (exp_lines=30 got_lines=28) after A resume 1 -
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

## 7. `own_live_zone_discard_optional_deck_optional_skip_does_not_consume_turn_limit`

- op: `A process_pending` · class: `prompt_mismatch` · ability: `PL!S-bp6-002-SEC#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 『Aqours』のライブカードが自分のライブカード置き場から控え室に置かれたとき、そのライブカードをデッキの一番上か一番下に置いてもよい。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A process_pending 0 -1
expected only: PD SelectTarget:0
got only:      PD none
```

## 8. `debut_or_own_energy_return_empty_energy_deck_places_nothing`

- op: `A process_pending` · class: `other_delta` · ability: `PL!SP-bp7-005-R＋#0`
- C hints: -
- text: このメンバーが登場するか、自分のエネルギーがエネルギー置き場からエネルギーデッキに置かれたとき、自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。そのエネルギーカードは、次のターンのアクティブフェイズにアクティブしない。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=27) after A process_pending 0 -1
got only:      DA 27171 1
```

## 9. `ayumu_energy_under_member_triggers_energy_deck_move`

- op: `A select` · class: `zone_transfer:energy->energy_deck` · ability: `PL!N-bp7-010-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: エネルギー置き場にあるエネルギー1枚をこのメンバーの下に置く：自分の控え室からコスト2以下の『虹ヶ咲』のメンバーカードを1枚、メンバーのいないエリアにウェイト状態で登場させる。（この効果で登場したメンバーのいるエリアには、このターンにメンバーは登場できない。）
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A select 0
got only:      Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
expected only: Z 1 energy LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
expected only: Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
got only:      Z 1 energy_deck LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD
```

## 10. `kanon_stage_full_falls_back_to_hand`

- op: `A resume` · class: `other_delta` · ability: `PL!SP-pb2-001-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 手札を1枚控え室に置いてもよい：自分のデッキの上からカードを5枚見る。その中からコスト4以下の『Liella!』のメンバーカードを1枚まで公開する。そのカードを自分のステージのメンバーのいないエリアに登場させるか、手札に加える。残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A resume 0 -
expected only: AP 24156,28476
got only:      AP 28476
got only:      AS 28476:hand
expected only: AS 28476:hand,24156:hand
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD
got only:      Z 1 hand PL!-sd1-010-SD
expected only: Z 1 hand PL!-sd1-010-SD,PL!-sd1-010-SD
```

## 11. `izumi_debut_pay_looks_five_takes_cost15_hasunosora_revealed`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!HS-bp5-008-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: このメンバーをウェイトにし、手札を1枚控え室に置いてもよい：自分のデッキの上からカードを5枚見る。その中からコスト9以上の『蓮ノ空』のメンバーカードを1枚公開して手札に加えてもよい。残りを控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=30 got_lines=30) after A select 0
got only:      PD SelectTarget:0
expected only: PD none
```

## 12. `discard_group_member_placed_under_self_on_live_success`

- op: `A pass` · class: `under_cards_mismatch` · ability: `PL!SP-pb2-006-R#0`
- C hints: -
- text: このメンバーの下にある『Liella!』のメンバーカード1枚につき、このメンバーのコストを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=31 got_lines=29) after A pass 0
expected only: M cost 28566 1
expected only: U 1 1 PL!SP-sd1-020-SD
expected only: Z 1 waitroom PL!-sd1-019-SD
got only:      Z 1 waitroom PL!SP-sd1-020-SD,PL!-sd1-019-SD
```

## 13. `live_recovery_is_mandatory_and_excludes_members_pl_s_bp3_008_r`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!S-bp3-008-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: このメンバーをステージから控え室に置く：自分の控え室からライブカードを1枚手札に加える。それがスコア6以上の『Aqours』のライブカードの場合、エネルギーを4枚アクティブにする。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A select 2
expected only: PD SelectCard:1
got only:      PD none
expected only: PF 0,1
```

## 14. `ai_option_1_with_no_energy_cards_offers_no_target_resolution`

- op: `A resume` · class: `prompt_mismatch` · ability: `PL!N-bp7-005-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージに名前の異なる『DiverDiva』のメンバーが2人いる場合、以下から1つを選ぶ。 ・エネルギーを2枚アクティブにする。 ・自分のエネルギーデッキから、エネルギーカード1枚を自分のステージにいる『虹ヶ咲』のメンバーの下に置く。
- first diff:
```
state MISMATCH block (exp_lines=26 got_lines=26) after A resume 1 -
got only:      PD SelectCard:1
expected only: PD none
```

## 15. `mari_pb2_026_pay_bottoms_three_distinct_and_waits_boundary`

- op: `A resume` · class: `prompt_options_mismatch` · ability: `PL!S-pb2-026-N#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 控え室から名前の異なる『Guilty Kiss』のメンバーカード3枚を好きな順番でデッキの下に置いてもよい：相手のステージにいる元々持つの数が2つ以下のメンバー1人をウェイトにする。（ウェイト状態のメンバーが持つは、エールで公開する枚数を増やさない。）
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A resume 1 -
expected only: PF 0,1,2
got only:      PF 0,1,2,3
```

## 16. `pb2_017_live_start_moves_an_under_card_out_and_waits_a_printemps`

- op: `A fire_idx` · class: `prompt_mismatch` · ability: `PL!-pb2-017-R#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: このメンバーの下にあるカードを3枚まで控え室に置いてもよい。これにより控え室に置いたカード1枚につき、自分のステージにいる『Printemps』のメンバー1人をアクティブかウェイトにする。
- first diff:
```
state MISMATCH block (exp_lines=28 got_lines=28) after A fire_idx PL!-pb2-017-R@7623 1
expected only: PD SelectCard:1
got only:      PD SelectCard:3
```

## 17. `pb2_018_live_start_discards_three_distinct_bibi_names_and_waits_a_foe`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!-pb2-018-R#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: /手札の名前の異なる『BiBi』のメンバーカードを3枚控え室に置いてもよい：自分のステージにいるメンバーが『BiBi』のみの場合、相手のステージにいるメンバー1人をウェイトにする。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=27) after A select 0
got only:      PD SelectAutoAbility:0
expected only: PD none
expected only: Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 deck PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,P
got only:      Z 1 hand -
expected only: Z 1 hand PL!-sd1-010-SD
```

## 18. `q291_moving_the_first_players_revealed_live_does_not_erase_the_reveal_pool`

- op: `A process_pending` · class: `mod_score_mismatch` · ability: `PL!S-bp5-022-L#1`
- C hints: src/core/modifiers.c
- text: エールにより公開されている自分のライブカードの枚数が、エールにより公開されている相手のライブカードの枚数より多い場合、このカードのスコアを＋１する。
- first diff:
```
state MISMATCH block (exp_lines=30 got_lines=29) after A process_pending 1 -1
expected only: M score 20898 1
```

## 19. `karaka_bp8_004_live_start_bottomdecks_the_revealed_card_and_gains_a_heart`

- op: `A resume` · class: `mod_heart_mismatch` · ability: `PL!N-bp8-004-P#1`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c
- text: 手札の『虹ヶ咲』のメンバーカード1枚を公開してもよい：これにより公開したカードをデッキの一番上に置く。その後、好きなハートの色を1つ指定する。ライブ終了時まで、そのハートを1つ得る。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A resume 0 -
expected only: M heart 16299 1 1
```

## 20. `jimo_ai_draw_0_no_discard`

- op: `A select` · class: `prompt_mismatch` · ability: `PL!S-sd1-020-SD#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c
- text: 自分のステージにいる『Aqours』のメンバー1人につき、カードを1枚引く。その後、これにより引いた枚数と同じ枚数を手札から控え室に置く。
- first diff:
```
state MISMATCH block (exp_lines=27 got_lines=26) after A select -
expected only: PD SelectCard:0
got only:      PD none
expected only: PF 0,1,2,3,4
```

## 21. `dia_re_yell_saves_failed_live_and_preserves_stage_modifiers`

- op: `A select` · class: `zone_transfer:missing_live_discard` · ability: `PL!S-bp2-004-R#0`
- C hints: src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c, src/ability/effects/draw.c
- text: ［ターン1回］エールにより公開された自分のカードの中にライブカードがないとき、それらのカードをすべて控え室に置いてもよい。これにより1枚以上のカードが控え室に置かれた場合、そのエールで得たブレードハートを失い、もう一度エールを行う。
- first diff:
```
state MISMATCH block (exp_lines=29 got_lines=29) after A select 0,1,2,3,4
got only:      Z 1 live -
expected only: Z 1 live PL!-sd1-020-SD
expected only: Z 1 waitroom LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-
got only:      Z 1 waitroom LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,LL-E-001-SD,PL!-sd1-020-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-SD,PL!-sd1-010-
```

## 22. `bot_converts_member_with_most_non_pink_hearts_under_josho`

- op: `A advance_phase` · class: `zone_transfer:missing_live_discard` · ability: `PL!HS-bp6-006-P#1`
- C hints: src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c
- text: このメンバーは『みらくらぱーく！』以外のメンバーカードとのバトンタッチで控え室に置けない。
- first diff:
```
state MISMATCH block (exp_lines=30 got_lines=30) after A advance_phase
got only:      Z 1 live -
expected only: Z 1 live PL!HS-bp5-021-L
expected only: Z 1 waitroom PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N
got only:      Z 1 waitroom PL!HS-bp5-021-L,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N,PL!-sd1-010-SD,PL!N-bp3-016-N
```
