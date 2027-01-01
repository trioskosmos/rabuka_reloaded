# Missing-block board (all DIVERGED traces at once)

Generated from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_dp17`: 19 DIVERGED of 5745 traces, grouped into **19 blocks** by (diff class, symptom, trigger, effect actions, condition types).

Read this as the shared-mechanism map: rows with the same trigger/action/condition shape are one C block to implement, not one card to patch.

| # | Traces | Class | Symptom | Trigger | Actions | Conditions | C hints | Cards |
|---:|---:|---|---|---|---|---|---|---|
| 1 | 1 | `mod_blade_mismatch` | `M blade N N -> (absent)` | `ライブ開始時` | `conditional_on_optional, pay_energy, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb1-001-R#0 |
| 2 | 1 | `other_delta` | `AP` | `登場` | `look_and_select, choice, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb2-001-R#0 |
| 3 | 1 | `other_delta` | `DA` | `auto` | `sequential, move_cards, restriction` | `or_condition, appearance_condition` | - | PL!SP-bp7-005-R＋#0 |
| 4 | 1 | `prompt_mismatch` | `DR N N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-pb1-013-R#0 |
| 5 | 1 | `prompt_mismatch` | `PD SelectCard:N -> SelectCard:N` | `ライブ開始時` | `sequential, place_energy_under_member, change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-017-R#1 |
| 6 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `activate` | `sequential, move_cards, change_state` | `comparison_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp3-008-R#0 |
| 7 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `ライブ成功時` | `sequential, draw_card, move_cards` | `drawn_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-sd1-020-SD#0 |
| 8 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-sd1-004-SD#- |
| 9 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `auto` | `move_cards` | `card_count_condition, zone_change` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp6-002-SEC#0 |
| 10 | 1 | `prompt_mismatch` | `PD none -> SelectAutoAbility:N` | `ライブ開始時, 登場` | `change_state` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-018-R#1 |
| 11 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `登場` | `choice, change_state, place_energy_under_member` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-005-R#0 |
| 12 | 1 | `prompt_mismatch` | `PD none -> SelectTarget:N` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp5-008-R#0 |
| 13 | 1 | `prompt_options_mismatch` | `PF N,N -> N,N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-006-R#0 |
| 14 | 1 | `prompt_options_mismatch` | `PF N,N,N -> N,N,N,N` | `登場` | `change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-pb2-026-N#0 |
| 15 | 1 | `stage_mismatch` | `ST:N` | `activate` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp1-002-R#0 |
| 16 | 1 | `under_cards_mismatch` | `M cost N N -> (absent)` | `常時` | `modify_cost` | `-` | - | PL!SP-pb2-006-R#0 |
| 17 | 1 | `zone_transfer:missing_deck_return` | `pN:hand->pN:deck (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!-sd1-010-SD#- |
| 18 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `auto` | `conditional_on_result, sequential, re_yell` | `location_condition, revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-004-R#0 |
| 19 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `常時` | `restriction` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!HS-bp6-006-P#1 |

## Blocks touching >= 3 traces (0 of 19)
