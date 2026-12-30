# Missing-block board (all DIVERGED traces at once)

Generated 2026-12-31 01:15:00 from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_b8`: 99 DIVERGED of 5741 traces, grouped into **94 blocks** by (diff class, symptom, trigger, effect actions, condition types).

Read this as the shared-mechanism map: rows with the same trigger/action/condition shape are one C block to implement, not one card to patch.

| # | Traces | Class | Symptom | Trigger | Actions | Conditions | C hints | Cards |
|---:|---:|---|---|---|---|---|---|---|
| 1 | 2 | `phase_mismatch` | `PH Live Result N -> Active N` | `-` | `-` | `-` | src/ability/effects/state.c, src/turn/phase.c | - |
| 2 | 2 | `prompt_mismatch` | `PD SelectTarget:N -> SelectAutoAbility:N` | `auto` | `conditional_on_optional, pay_energy, move_cards` | `compound, temporal_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-bp5-005-R＋#- |
| 3 | 2 | `prompt_mismatch` | `PD none -> Unknown:N` | `ライブ成功時` | `modify_score` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-bp5-025-L#0 |
| 4 | 2 | `stage_mismatch` | `ST:N` | `activate` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp1-002-R#0, PL!SP-sd1-006-SD#- |
| 5 | 2 | `zone_transfer:missing_deck_return` | `pN:hand->pN:deck (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!S-bp6-020-L#10000, PL!-sd1-010-SD#- |
| 6 | 1 | `energy_mismatch` | `AP` | `auto` | `draw_card` | `appearance_condition, appearance` | src/ability/cost.c, src/ability/effects/ability_effects.c | PL!N-pb1-005-R#- |
| 7 | 1 | `energy_mismatch` | `AP` | `activate` | `move_cards` | `-` | src/ability/cost.c, src/ability/effects/ability_effects.c | PL!HS-bp2-004-R#- |
| 8 | 1 | `energy_mismatch` | `AP` | `登場` | `sequential, move_cards` | `-` | src/ability/cost.c, src/ability/effects/ability_effects.c | PL!-sd1-006-SD#- |
| 9 | 1 | `energy_mismatch` | `E N N -> E N N` | `activate` | `draw_card` | `-` | src/ability/cost.c, src/ability/effects/ability_effects.c | PL!HS-bp1-007-P#- |
| 10 | 1 | `energy_mismatch` | `E N N -> E N N` | `-` | `-` | `-` | src/ability/cost.c, src/ability/effects/ability_effects.c | - |
| 11 | 1 | `mod_blade_mismatch` | `(absent) -> M blade N N` | `-` | `-` | `-` | src/core/modifiers.c | PL!-pb2-005-PP#10000 |
| 12 | 1 | `mod_blade_mismatch` | `(absent) -> M blade N N` | `ライブ開始時` | `gain_resource` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-PR-037-PR#0 |
| 13 | 1 | `mod_blade_mismatch` | `M blade N N -> (absent)` | `ライブ開始時` | `conditional_on_optional, pay_energy, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb1-001-R#0 |
| 14 | 1 | `mod_cost_mismatch` | `M cost N N -> (absent)` | `常時` | `gain_ability, play_baton_touch` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp8-003-R＋#0 |
| 15 | 1 | `mod_cost_mismatch` | `M cost N N -> (absent)` | `-` | `-` | `-` | src/core/modifiers.c | - |
| 16 | 1 | `mod_heart_mismatch` | `(absent) -> M heart N N N` | `auto` | `gain_resource` | `movement_condition, area_move` | src/core/modifiers.c | PL!SP-sd2-012-SD2#0 |
| 17 | 1 | `mod_heart_mismatch` | `(absent) -> M heart N N N` | `ライブ開始時` | `sequential, select, gain_resource` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp8-007-P#0 |
| 18 | 1 | `mod_heart_mismatch` | `(absent) -> M heart N N N` | `ライブ開始時` | `sequential, specify_heart_color, gain_resource` | `compound, card_count_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp8-019-N#0 |
| 19 | 1 | `mod_heart_mismatch` | `M heart N N N -> (absent)` | `-` | `-` | `-` | src/ability/choice.c, src/ability/ability_queue.c | LL-bp2-001-R＋#1 |
| 20 | 1 | `mod_heart_mismatch` | `M heart N N N -> (absent)` | `ライブ開始時` | `sequential, move_cards, specify_heart_color` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp8-004-P#1 |
| 21 | 1 | `mod_need_mismatch` | `(absent) -> M need N N -N` | `常時` | `modify_required_hearts` | `location_condition` | src/core/modifiers.c | PL!-bp6-022-L#0 |
| 22 | 1 | `mod_need_mismatch` | `(absent) -> M need N N -N` | `ライブ開始時` | `modify_required_hearts` | `group_condition` | src/core/modifiers.c | PL!-bp5-020-L#0 |
| 23 | 1 | `mod_need_mismatch` | `(absent) -> M need N N -N` | `ライブ開始時` | `conditional_on_result, modify_required_hearts, move_cards` | `compound, card_count_condition` | src/core/modifiers.c | PL!N-bp8-028-L#0 |
| 24 | 1 | `mod_need_mismatch` | `M need N N -N -> (absent)` | `常時` | `gain_resource` | `location_condition` | src/core/modifiers.c | PL!HS-sd1-005-SD#1 |
| 25 | 1 | `mod_need_mismatch` | `M need N N -N -> (absent)` | `ライブ開始時` | `modify_required_hearts` | `card_count_condition` | src/core/modifiers.c | PL!HS-bp2-025-L#0 |
| 26 | 1 | `mod_need_mismatch` | `M need N N N -> (absent)` | `登場` | `modify_required_hearts_global` | `card_count_condition` | src/core/modifiers.c | PL!S-bp5-011-N#0 |
| 27 | 1 | `mod_score_mismatch` | `(absent) -> M score N N` | `ライブ開始時` | `sequential, modify_required_hearts, modify_score` | `score_threshold_condition` | src/core/modifiers.c | PL!SP-pb2-048-L#0 |
| 28 | 1 | `mod_score_mismatch` | `(absent) -> M score N N` | `ライブ成功時` | `modify_score` | `card_count_condition` | src/core/modifiers.c | PL!N-bp3-030-L#0 |
| 29 | 1 | `mod_score_mismatch` | `M score N N -> (absent)` | `ライブ成功時` | `modify_score` | `card_count_condition` | src/core/modifiers.c | PL!-bp8-023-L#1 |
| 30 | 1 | `mod_score_mismatch` | `M score N N -> (absent)` | `ライブ成功時` | `modify_score` | `comparison_condition` | src/core/modifiers.c | PL!S-bp5-022-L#1 |
| 31 | 1 | `orientation_mismatch` | `AH` | `登場` | `change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb1-012-R#0 |
| 32 | 1 | `orientation_mismatch` | `O:N` | `activate` | `draw_card` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-PR-023-PR#1 |
| 33 | 1 | `other_delta` | `AP` | `登場` | `look_and_select, choice, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb2-001-R#0 |
| 34 | 1 | `other_delta` | `DA` | `auto` | `sequential, move_cards, restriction` | `or_condition, appearance_condition` | - | PL!SP-bp7-005-R＋#0 |
| 35 | 1 | `phase_mismatch` | `PH Live Result N -> Done N` | `-` | `-` | `-` | src/ability/effects/state.c, src/turn/phase.c | - |
| 36 | 1 | `prompt_mismatch` | `AI -` | `ライブ開始時` | `gain_resource` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp8-014-N#- |
| 37 | 1 | `prompt_mismatch` | `DR N N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-pb1-013-R#0 |
| 38 | 1 | `prompt_mismatch` | `M cost N -N -> (absent)` | `ライブ開始時` | `conditional_on_optional, move_cards, sequential` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp8-021-L#0 |
| 39 | 1 | `prompt_mismatch` | `M heart N N N -> (absent)` | `ライブ開始時` | `sequential, select, gain_resource` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp3-012-N#0 |
| 40 | 1 | `prompt_mismatch` | `M heart N N N -> (absent)` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-pb1-005-R#- |
| 41 | 1 | `prompt_mismatch` | `M heart N N N -> (absent)` | `ライブ開始時` | `gain_resource` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-sd2-026-P#0 |
| 42 | 1 | `prompt_mismatch` | `O:N` | `ライブ開始時, 登場` | `change_state` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-sd2-013-SD2#- |
| 43 | 1 | `prompt_mismatch` | `PD SelectAutoAbility:N -> none` | `登場` | `sequential, move_cards, draw_card` | `card_count_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp1-008-R#- |
| 44 | 1 | `prompt_mismatch` | `PD SelectAutoAbility:N -> none` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-sd1-011-SD#0 |
| 45 | 1 | `prompt_mismatch` | `PD SelectAutoAbility:N -> none` | `activate` | `position_change` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp5-111-R#0 |
| 46 | 1 | `prompt_mismatch` | `PD SelectCard:N -> SelectCard:N` | `ライブ開始時` | `sequential, place_energy_under_member, change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-017-R#1 |
| 47 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `activate` | `sequential, move_cards, change_state` | `comparison_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp3-008-R#0 |
| 48 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `auto` | `sequential, move_cards, reduce_live_card_set_limit` | `compound, temporal_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp4-026-L#0 |
| 49 | 1 | `prompt_mismatch` | `PD SelectCard:N -> none` | `ライブ成功時` | `sequential, draw_card, move_cards` | `drawn_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-sd1-020-SD#0 |
| 50 | 1 | `prompt_mismatch` | `PD SelectHeartColor:N -> SelectAutoAbility:N` | `ライブ開始時` | `sequential, select, gain_resource` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp3-011-N#0 |
| 51 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `登場` | `look_and_select, select_cards, look_at` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!-sd1-004-SD#- |
| 52 | 1 | `prompt_mismatch` | `PD SelectTarget:N -> none` | `auto` | `move_cards` | `card_count_condition, zone_change` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp6-002-SEC#0 |
| 53 | 1 | `prompt_mismatch` | `PD none -> SelectAutoAbility:N` | `ライブ開始時, 登場` | `change_state` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb2-018-R#1 |
| 54 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `activate` | `activate_ability` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-bp2-006-P#1 |
| 55 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-006-R#0 |
| 56 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `ライブ成功時` | `move_cards` | `revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!-pb1-031-L#0 |
| 57 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `ライブ開始時` | `sequential, select, move_cards` | `card_count_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-PR-048-PR#0 |
| 58 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `ライブ成功時` | `modify_score` | `comparison_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp3-026-L#1 |
| 59 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `-` | `-` | `-` | src/ability/choice.c, src/ability/ability_queue.c | LL-bp2-001-R＋#1 |
| 60 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `登場` | `choice, change_state, place_energy_under_member` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-005-R#0 |
| 61 | 1 | `prompt_mismatch` | `PD none -> SelectCard:N` | `登場` | `sequential, select, activate_ability` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp3-003-R#0 |
| 62 | 1 | `prompt_mismatch` | `PD none -> SelectPosition:N` | `activate` | `move_cards` | `comparison_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp1-002-R＋#1 |
| 63 | 1 | `prompt_mismatch` | `PD none -> SelectTarget:N` | `ライブ開始時` | `sequential, modify_required_hearts, restriction` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp8-020-L#0 |
| 64 | 1 | `prompt_options_mismatch` | `PF - -> N` | `activate` | `activate_ability` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-bp2-006-P#- |
| 65 | 1 | `prompt_options_mismatch` | `PF - -> N,N` | `-` | `-` | `-` | src/ability/choice.c, src/ability/ability_queue.c | - |
| 66 | 1 | `prompt_options_mismatch` | `PF N,N -> N,N` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-006-R#0 |
| 67 | 1 | `prompt_options_mismatch` | `PF N,N,N -> N,N,N,N` | `登場` | `change_state` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-pb2-026-N#0 |
| 68 | 1 | `prompt_options_mismatch` | `PF N,N,N,N,N,N -> -` | `activate` | `sequential, specify_heart_color, conditional_on_result` | `all_revealed_match_heart_color` | src/ability/choice.c, src/ability/ability_queue.c | PL!-bp6-006-R＋#0 |
| 69 | 1 | `reveal_mismatch` | `REV` | `ライブ成功時` | `choice, move_cards` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp4-030-L#0 |
| 70 | 1 | `reveal_mismatch` | `REV` | `登場` | `sequential, draw_card, restriction` | `-` | src/ability/effects/look.c, src/ability/util.c | PL!HS-bp2-014-N#0 |
| 71 | 1 | `reveal_mismatch` | `REV` | `ライブ成功時` | `move_cards` | `group_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-pb1-027-L#0 |
| 72 | 1 | `reveal_mismatch` | `REV` | `常時` | `gain_resource` | `-` | src/ability/effects/look.c, src/ability/util.c | PL!-sd1-001-SD#1 |
| 73 | 1 | `reveal_mismatch` | `REV` | `ライブ成功時` | `move_cards` | `stage_members_share_heart_colour, revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-cl1-011-CL#0 |
| 74 | 1 | `reveal_mismatch` | `REV` | `ライブ成功時` | `move_cards` | `comparison_condition, revealed_cards` | src/ability/effects/look.c, src/ability/util.c | PL!HS-cl1-012-CL#0 |
| 75 | 1 | `stage_mismatch` | `AP` | `ライブ成功時` | `move_cards` | `revealed_cards` | src/ability/effects/state.c, src/turn/phase.c | PL!N-pb1-012-R#- |
| 76 | 1 | `sync_roundtrip_fail` | `pN:deck->? (N card delta)` | `activate` | `move_cards` | `comparison_condition` | - | PL!N-bp1-002-P#- |
| 77 | 1 | `under_cards_mismatch` | `M cost N N -> (absent)` | `常時` | `modify_cost` | `-` | - | PL!SP-pb2-006-R#0 |
| 78 | 1 | `under_cards_mismatch` | `U:N:N` | `登場` | `choice, change_state, place_energy_under_member` | `location_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-005-P#0 |
| 79 | 1 | `under_cards_mismatch` | `U:N:N` | `ライブ成功時` | `conditional_on_result, modify_score, move_cards` | `compound, card_count_condition` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-029-L#0 |
| 80 | 1 | `zone_order_diff` | `zone order diff (Z:N:deck)` | `登場` | `sequential, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp5-021-N#0 |
| 81 | 1 | `zone_order_diff` | `zone order diff (Z:N:deck)` | `登場` | `sequential, look_at, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp7-010-N#0 |
| 82 | 1 | `zone_order_diff` | `zone order diff (Z:N:waitroom)` | `登場` | `draw_card` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!SP-bp7-011-R#0 |
| 83 | 1 | `zone_order_diff` | `zone order diff (Z:N:waitroom)` | `ライブ開始時` | `sequential, reveal, select` | `location_condition, revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp5-029-L#0 |
| 84 | 1 | `zone_transfer:energy->energy_deck` | `pN:energy->pN:energy_deck (N card delta)` | `activate` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!N-bp7-010-R#0 |
| 85 | 1 | `zone_transfer:missing_discard` | `pN:hand->pN:waitroom (N card delta)` | `登場` | `move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-bp5-007-R#0 |
| 86 | 1 | `zone_transfer:missing_draw` | `pN:deck->pN:hand (N card delta)` | `ライブ開始時` | `gain_ability, modify_score` | `temporal_condition, temporal_count` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!N-bp3-005-R＋#1 |
| 87 | 1 | `zone_transfer:missing_draw` | `pN:deck->pN:hand (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!SP-sd1-020-SD#- |
| 88 | 1 | `zone_transfer:missing_draw` | `pN:deck->pN:hand (N card delta)` | `auto` | `sequential, change_state, draw_card` | `location_condition, movement_condition` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!N-bp5-005-R＋#0 |
| 89 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | - |
| 90 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `auto` | `conditional_on_result, sequential, re_yell` | `location_condition, revealed_cards` | src/ability/choice.c, src/ability/ability_queue.c | PL!S-bp2-004-R#0 |
| 91 | 1 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | `常時` | `restriction` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | PL!HS-bp6-006-P#1 |
| 92 | 1 | `zone_transfer:multi_zone_transfer` | `pN:deck->pN:hand,pN:waitroom (N card delta)` | `登場` | `sequential, move_cards` | `-` | src/ability/choice.c, src/ability/ability_queue.c | PL!HS-pb1-004-R#0 |
| 93 | 1 | `zone_transfer:zone_presence_only` | `pN:waitroom,pN:energy_deck->? (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | - |
| 94 | 1 | `zone_transfer:zone_presence_only` | `pN:waitroom->? (N card delta)` | `-` | `-` | `-` | src/ability/effects/move.c, src/ability/effects/draw.c | - |

## Blocks touching >= 3 traces (0 of 94)
