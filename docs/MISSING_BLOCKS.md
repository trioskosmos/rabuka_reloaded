# Missing-block board (all DIVERGED traces at once)

Generated from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_dp3`: 34 DIVERGED of 5745 traces, grouped into **33 blocks** by (diff class, symptom, trigger, effect actions, condition types).

Read this as the shared-mechanism map: rows with the same trigger/action/condition shape are one C block to implement, not one card to patch.

| # | Traces | Class | Symptom | Trigger | Actions | Conditions | C hints | Cards |
|---:|---:|---|---|---|---|---|---|---|
| 1 | 2 | `stage_mismatch` | `ST:N` | `activate` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp1-002-R#0, PL!SP-sd1-006-SD#- |
| 2 | 1 | `energy_mismatch` | `E N N -> E N N` | `activate` | `draw_card` | `-` | src/ability/cost.c, src/ability/effects/ability_effects.c | PL!HS-bp1-007-P#- |
| 3 | 1 | `mod_blade_mismatch` | `(absent) -> M blade N N` | `-` | `-` | `-` | src/core/modifiers.c | PL!-pb2-005-PP#10000 |
| 4 | 1 | `mod_blade_mismatch` | `(absent) -> M blade N N` | `ライブ開始時` | `gain_resource` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-PR-037-PR#0 |
| 5 | 1 | `mod_blade_mismatch` | `M blade N N -> (absent)` | `ライブ開始時` | `conditional_on_optional, pay_energy, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb1-001-R#0 |
| 6 | 1 | `mod_cost_mismatch` | `M cost N N -> (absent)` | `常時` | `gain_ability, play_baton_touch` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp8-003-R＋#0 |
| 7 | 1 | `mod_cost_mismatch` | `M cost N N -> (absent)` | `-` | `-` | `-` | src/core/modifiers.c | - |
| 8 | 1 | `mod_heart_mismatch` | `(absent) -> M heart N N N` | `auto` | `gain_resource` | `movement_condition, area_move` | src/core/modifiers.c | PL!SP-sd2-012-SD2#0 |
| 9 | 1 | `mod_heart_mismatch` | `M heart N N N -> (absent)` | `-` | `-` | `-` | src/ability/choice.c, src/ability/ability_queue.c | LL-bp2-001-R＋#1 |
| 10 | 1 | `mod_heart_mismatch` | `M heart N N N -> (absent)` | `ライブ開始時` | `sequential, move_cards, specify_heart_color` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp8-004-P#1 |
| 11 | 1 | `mod_score_mismatch` | `(absent) -> M score N N` | `ライブ成功時` | `modify_score` | `card_count_condition` | src/core/modifiers.c | PL!N-bp3-030-L#0 |
| 12 | 1 | `mod_score_mismatch` | `M score N N -> (absent)` | `ライブ成功時` | `modify_score` | `comparison_condition` | src/core/modifiers.c | PL!S-bp5-022-L#1 |
| 13 | 1 | `orientation_mismatch` | `AH` | `登場` | `change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb1-012-R#0 |
| 14 | 1 | `other_delta` | `AP` | `登場` | `look_and_select, choice, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb2-001-R#0 |
| 15 | 1 | `other_delta` | `DA` | `auto` | `sequential, move_cards, restriction` | `or_condition, appearance_condition` | - | PL!SP-bp7-005-R＋#0 |
| 16 | 1 | `prompt_mismatch` | `DR N N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-pb1-013-R#0 |
| 17 | 1 | `prompt_mismatch` | `PD SelectAutoAbility:N -> none` | `activate` | `position_change` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp5-111-R#0 |
| 18 | 1 | `prompt_mismatch` | `PD SelectCard:N -> SelectCard:N` | `ライブ開始時` | `sequential, place_energy_under_member, change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-017-R#1 |
| 19 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `activate` | `sequential, move_cards, change_state` | `comparison_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp3-008-R#0 |
| 20 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `ライブ成功時` | `sequential, draw_card, move_cards` | `drawn_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-sd1-020-SD#0 |
| 21 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-sd1-004-SD#- |
| 22 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `auto` | `move_cards` | `card_count_condition, zone_change` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp6-002-SEC#0 |
| 23 | 1 | `prompt_mismatch` | `PD none -> SelectAutoAbility:N` | `ライブ開始時, 登場` | `change_state` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-018-R#1 |
| 24 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `登場` | `choice, change_state, place_energy_under_member` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-005-R#0 |
| 25 | 1 | `prompt_mismatch` | `PD none -> SelectTarget:N` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp5-008-R#0 |
| 26 | 1 | `prompt_options_mismatch` | `PF N,N -> N,N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-006-R#0 |
| 27 | 1 | `prompt_options_mismatch` | `PF N,N,N -> N,N,N,N` | `登場` | `change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-pb2-026-N#0 |
| 28 | 1 | `under_cards_mismatch` | `M cost N N -> (absent)` | `常時` | `modify_cost` | `-` | - | PL!SP-pb2-006-R#0 |
| 29 | 1 | `under_cards_mismatch` | `U:N:N` | `ライブ成功時` | `conditional_on_result, modify_score, move_cards` | `compound, card_count_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-029-L#0 |
| 30 | 1 | `zone_transfer:energy->energy_deck` | `pN:energy->pN:energy_deck (N card delta)` | `activate` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-010-R#0 |
| 31 | 1 | `zone_transfer:missing_deck_return` | `pN:hand->pN:deck (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!-sd1-010-SD#- |
| 32 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `auto` | `conditional_on_result, sequential, re_yell` | `location_condition, revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-004-R#0 |
| 33 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `常時` | `restriction` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!HS-bp6-006-P#1 |

## Blocks touching >= 3 traces (0 of 33)
