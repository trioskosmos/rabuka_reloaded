# Divergence family board

Generated 2026-12-31 01:06:34 from `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\report_b6` (5741 traces, **101 DIVERGED**).

Work queue: families ranked by shared mechanism, not by card. Only buckets/families touching >= 3 traces are eligible work items (master plan §1). Replay one family fast with:

```
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir <traces_dir> --trace-list <out>/trace_lists/<family>.txt --out <report_dir> --threads 4
```

## Families (ranked)

| Family | Traces | Share | Top classes | C handler hints |
|---|---:|---:|---|---|
| `prompt_resume_boundary` | 39 | 39% | prompt_mismatch (34), prompt_options_mismatch (5) | src/ability/choice.c, src/ability/ability_queue.c |
| `modifier_windows` | 20 | 20% | mod_need_mismatch (6), mod_heart_mismatch (5), mod_score_mismatch (4), mod_blade_mismatch (3) | src/core/modifiers.c, src/ability/choice.c, src/ability/ability_queue.c |
| `zone_transfer_ledger` | 25 | 25% | zone_order_diff (4), zone_transfer:missing_draw (3), under_cards_mismatch (3), zone_transfer:missing_live_discard (3) | src/ability/effects/move.c, src/ability/effects/draw.c, src/ability/choice.c, src/ability/ability_queue.c |
| `reveal_provenance` | 6 | 6% | reveal_mismatch (6) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/look.c, src/ability/util.c |
| `energy_ledger` | 5 | 5% | energy_mismatch (5) | src/ability/cost.c, src/ability/effects/ability_effects.c |
| `phase_flow` | 3 | 3% | phase_mismatch (3) | src/ability/effects/state.c, src/turn/phase.c |
| `other` | 3 | 3% | other_delta (2), sync_roundtrip_fail (1) | src/ability/choice.c, src/ability/ability_queue.c |

## `prompt_resume_boundary` — 39 traces

PD/PF prompt choice, options or resume route differs (Rust choice/ + resolver)

- Ops: A select (13), A resume (8), A play (4), A activate (3), A process_pending (3), A fire_idx (3), A record_boundary (2), A move_live_success (1), A pass (1), A drain (1)
- Trace list: `trace_lists/prompt_resume_boundary.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 8 | `prompt_mismatch` | `PD none -> SelectCard:N` | A select (4), A resume (2), A pass (1), A process_pending (1) | src/ability/choice.c, src/ability/ability_queue.c | discard_low_cost_group_member_trigger_debut_non_center_cost_card_reaches_waitroom_q240<br>q337_yoshiko_deploys_kosuzu_who_then_leaves_play_on_her_own<br>kaguya_live_success_cheer_recover<br>taking_one_still_places_it_on_deck_top<br>… +4 |
| 2 | 3 | `prompt_mismatch` | `M heart N N N -> (absent)` | A select (1), A play (1), A fire_idx (1) | src/ability/choice.c, src/ability/ability_queue.c | test_one_live_start_each_time_drains_no_choice<br>hazuki_debut_energy_placement_triggers_energy_watchers<br>n_sd2_026_blade_four_member_gains_two_heart02 |
| 3 | 3 | `prompt_mismatch` | `PD SelectAutoAbility:N -> none` | A play (1), A select (1), A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | kosuzu_with_a_two_card_deck_mills_what_there_is_and_draws_nothing<br>hazuki_ren_bp5_005_optional_pay_recovery_triggers_once_from_look_and_select_discard<br>position_change_triggered_grant_blade_to_moved_members |
| 4 | 3 | `prompt_mismatch` | `PD SelectCard:N -> none` | A select (2), A process_pending (1) | src/ability/choice.c, src/ability/ability_queue.c | live_recovery_is_mandatory_and_excludes_members_pl_s_bp3_008_r<br>ab0_triggers_for_p2_during_p2_main_phase<br>jimo_ai_draw_0_no_discard |
| 5 | 3 | `prompt_mismatch` | `PD none -> SelectAutoAbility:N` | A select (3) | src/ability/choice.c, src/ability/ability_queue.c | pb2_018_live_start_discards_three_distinct_bibi_names_and_waits_a_foe<br>q318_both_orders_are_legal_and_produce_different_eligible_sets<br>q318_mitsuki_first_discards_the_two_seeded_cards |
| 6 | 2 | `prompt_mismatch` | `PD SelectTarget:N -> SelectAutoAbility:N` | A activate (2) | src/ability/choice.c, src/ability/ability_queue.c | hazuki_ren_bp5_005_optional_pay_recovery_two_copies_both_trigger<br>hazuki_ren_bp5_005_optional_pay_recovery_two_copies_one_pays_one_declines |
| 7 | 2 | `prompt_mismatch` | `PD SelectTarget:N -> none` | A play (1), A process_pending (1) | src/ability/choice.c, src/ability/ability_queue.c | zero_match_look_discard_arms_the_any_zone_waitroom_watcher<br>own_live_zone_discard_optional_deck_optional_skip_does_not_consume_turn_limit |
| 8 | 2 | `prompt_mismatch` | `PD none -> Unknown:N` | A record_boundary (2) | src/ability/choice.c, src/ability/ability_queue.c | the_bot_declines_when_no_complete_block_is_reachable<br>the_bot_pays_for_blocks_that_decide_the_live |
| 9 | 1 | `prompt_mismatch` | `AI -` | A drain (1) | src/ability/choice.c, src/ability/ability_queue.c | unknown |
| 10 | 1 | `prompt_mismatch` | `DR N N` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | optional_two_energy_named_member_deploy_tracks_deployed_this_turn_q199 |
| 11 | 1 | `prompt_mismatch` | `M cost N -N -> (absent)` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | q351_with_another_miracula_her_cost_is_18_and_no_redeploy |
| 12 | 1 | `prompt_mismatch` | `O:N` | A play (1) | src/ability/choice.c, src/ability/ability_queue.c | ayumu_waits_opp_low_blade_when_stage_only_nijigasaki |
| 13 | 1 | `prompt_mismatch` | `PD SelectCard:N -> SelectCard:N` | A fire_idx (1) | src/ability/choice.c, src/ability/ability_queue.c | pb2_017_live_start_moves_an_under_card_out_and_waits_a_printemps |
| 14 | 1 | `prompt_mismatch` | `PD SelectHeartColor:N -> SelectAutoAbility:N` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | test_each_time_drains_between_live_starts_no_mix |
| 15 | 1 | `prompt_mismatch` | `PD none -> SelectPosition:N` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c | kasumi_q76_cannot_target_locked_area |
| 16 | 1 | `prompt_mismatch` | `PD none -> SelectTarget:N` | A fire_idx (1) | src/ability/choice.c, src/ability/ability_queue.c | aiishi_the_wait_cost_needs_two_members |
| 17 | 1 | `prompt_options_mismatch` | `PF - -> N` | A activate (1) | src/ability/choice.c, src/ability/ability_queue.c | discard_low_cost_group_member_trigger_debut_activate_discards_matching_card |
| 18 | 1 | `prompt_options_mismatch` | `PF - -> N,N` | A move_live_success (1) | src/ability/choice.c, src/ability/ability_queue.c | live_phase_success_zone_replacement_filters_multiple_waitroom_targets |
| 19 | 1 | `prompt_options_mismatch` | `PF N,N -> N,N` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c | deploy_stage_full_graceful |
| 20 | 1 | `prompt_options_mismatch` | `PF N,N,N -> N,N,N,N` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | mari_pb2_026_pay_bottoms_three_distinct_and_waits_boundary |
| 21 | 1 | `prompt_options_mismatch` | `PF N,N,N,N,N,N -> -` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | deck_reveal_prunes_stale_other_ability_reveals_without_touching_p1_hand |

## `modifier_windows` — 20 traces

M heart/blade/need/score/cost modifier window lifecycle (Rust modifiers)

- Ops: A resume (5), A process_pending (4), R recalc (3), A fire_idx (3), A select (2), A pass (2), A scan_live_start (1)
- Trace list: `trace_lists/modifier_windows.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 3 | `mod_heart_mismatch` | `(absent) -> M heart N N N` | A resume (2), A process_pending (1) | src/core/modifiers.c | q59_zone_return_resets_turn_limit<br>setsuna_bp8_007_grants_one_chosen_heart_only_to_the_member_holding_energy<br>setsuna_bp8_019_grants_nothing_when_the_chosen_colour_is_present |
| 2 | 3 | `mod_need_mismatch` | `(absent) -> M need N N -N` | A fire_idx (2), R recalc (1) | src/core/modifiers.c | as_long_as_expiration_on_zone_exit<br>bp5_020_live_start_reduces_required_hearts_from_center_heart03<br>dress_code_gates_on_all_colours_not_a_partial_overlap |
| 3 | 2 | `mod_blade_mismatch` | `(absent) -> M blade N N` | R recalc (1), A resume (1) | src/core/modifiers.c | revoking_the_gained_constant_withdraws_every_blade<br>pr037_eight_total_hearts_grants_no_blades |
| 4 | 2 | `mod_cost_mismatch` | `M cost N N -> (absent)` | A resume (1), R recalc (1) | src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c | q350_five_energy_cannot_pay_the_stacked_six<br>hand_cost_adds_one_per_energy_deck_card |
| 5 | 2 | `mod_heart_mismatch` | `M heart N N N -> (absent)` | A select (1), A resume (1) | src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c | q225_joint_cards_can_supply_distinct_groups<br>karaka_bp8_004_live_start_bottomdecks_the_revealed_card_and_gains_a_heart |
| 6 | 2 | `mod_need_mismatch` | `M need N N -N -> (absent)` | A pass (1), A process_pending (1) | src/core/modifiers.c | two_hasunosora_baton_touches_reduce_required_heart04<br>leaf_prices_two_baton_discount_for_kokon |
| 7 | 2 | `mod_score_mismatch` | `(absent) -> M score N N` | A pass (1), A process_pending (1) | src/core/modifiers.c | distortion_gate_counts_only_this_cards_own_heart02<br>love_u_q192_recolored_all_blade_does_not_score |
| 8 | 2 | `mod_score_mismatch` | `M score N N -> (absent)` | A fire_idx (1), A process_pending (1) | src/core/modifiers.c | snow_halation_grant_then_six_orange_reveals_score_plus2<br>q291_moving_the_first_players_revealed_live_does_not_erase_the_reveal_pool |
| 9 | 1 | `mod_blade_mismatch` | `M blade N N -> (absent)` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c, src/core/modifiers.c | both_players_get_own_live_start_effects |
| 10 | 1 | `mod_need_mismatch` | `M need N N N -> (absent)` | A scan_live_start (1) | src/core/modifiers.c | riko_bp5_live_card_set_after_debut_is_the_one_modified |

## `zone_transfer_ledger` — 25 traces

zone membership/order/transfer ledger (Rust position_change_events + move)

- Ops: A select (9), A play (4), A resume (4), A check_timing (3), A process_pending (2), A activate (1), A pass (1), A advance_phase (1)
- Trace list: `trace_lists/zone_transfer_ledger.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 3 | `zone_transfer:missing_draw` | `pN:deck->pN:hand (N card delta)` | A play (2), A process_pending (1) | src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c | ai_grant_is_a_flat_bonus_past_its_two_debut_threshold<br>a_cost_two_arrival_does_not_fire_the_cost_ten_watcher<br>q304_partner_cost_set_to_ten_does_not_draw |
| 2 | 3 | `zone_transfer:missing_live_discard` | `pN:live->pN:waitroom (N card delta)` | A check_timing (1), A select (1), A advance_phase (1) | src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c | rule_10_5_1_cleanup_is_skipped_in_main_and_live_phases<br>dia_re_yell_saves_failed_live_and_preserves_stage_modifiers<br>bot_converts_member_with_most_non_pink_hearts_under_josho |
| 3 | 2 | `stage_mismatch` | `ST:N` | A resume (1), A activate (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c | q338_sayaka_deploys_hime_both_autos_pending_player_orders_them<br>q347_low_cost_originals_own_kidou_is_blocked |
| 4 | 2 | `under_cards_mismatch` | `U:N:N` | A select (2) | src/ability/choice.c, src/ability/ability_queue.c | choosing_the_under_member_option_places_energy_under_a_niji_member<br>burn_moves_only_energy_member_card_stays_under |
| 5 | 2 | `zone_order_diff` | `zone order diff (Z:N:deck)` | A select (2) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c | debut_mill_two_live_fourth_q226_position_clamps_to_bottom<br>pl_s_bp7_010_n_decline_keeps_bottom_card |
| 6 | 2 | `zone_order_diff` | `zone order diff (Z:N:waitroom)` | A resume (1), A select (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c | tomari_discards_entire_hand_then_draws_6<br>mute_kibiriver_multiple_kasumi_in_revealed_select_one |
| 7 | 2 | `zone_transfer:missing_deck_return` | `pN:hand->pN:deck (N card delta)` | A process_pending (1), A play (1) | src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c | bouken_gain_ability_draws_on_live_success<br>miyashita_ai_q160_displaced_debuts_still_count |
| 8 | 1 | `orientation_mismatch` | `AH` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c | nico_blocks_kotori_activation |
| 9 | 1 | `orientation_mismatch` | `O:N` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/state.c | turn_cap_of_three_blocks_a_fourth_grant |
| 10 | 1 | `stage_mismatch` | `AP` | A play (1) | src/ability/effects/state.c, src/turn/phase.c | cost11_baton_replacement_moves_debut_watcher_to_waitroom_q198 |
| 11 | 1 | `under_cards_mismatch` | `M cost N N -> (absent)` | A pass (1) | - | discard_group_member_placed_under_self_on_live_success |
| 12 | 1 | `zone_transfer:energy->energy_deck` | `pN:energy->pN:energy_deck (N card delta)` | A select (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c | ayumu_energy_under_member_triggers_energy_deck_move |
| 13 | 1 | `zone_transfer:missing_discard` | `pN:hand->pN:waitroom (N card delta)` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c | debut_declined_discard_two_preserves_hand_count_q209 |
| 14 | 1 | `zone_transfer:multi_zone_transfer` | `pN:deck->pN:waitroom,pN:hand (N card delta)` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/move.c | pl_hs_pb1_004_r_declined_discard_skips_mill_and_live_recovery |
| 15 | 1 | `zone_transfer:zone_presence_only` | `pN:waitroom,pN:energy_deck->? (N card delta)` | A check_timing (1) | src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c | rule_10_4_keeps_newest_member_and_routes_older_stacks |
| 16 | 1 | `zone_transfer:zone_presence_only` | `pN:waitroom->? (N card delta)` | A check_timing (1) | src/ability/effects/move.c, src/ability/effects/draw.c, src/core/zones.c | invalid_resolution_card_returns_to_its_owner |

## `reveal_provenance` — 6 traces

REV revealed-card pool provenance/selection (Rust choice_reveal)

- Ops: A select (2), A pass (2), A resume (1), A fire_idx (1)
- Trace list: `trace_lists/reveal_provenance.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 6 | `reveal_mismatch` | `REV` | A select (2), A pass (2), A resume (1), A fire_idx (1) | src/ability/choice.c, src/ability/ability_queue.c, src/ability/effects/look.c | daydream_mermaid_choice_selects_recover<br>tote_mari_q68_live_performance_discards_live_card<br>live_success_discard_4_from_deck_unconditionally<br>live_success_revealed_total_score_applies_once_with_two_set_lives<br>… +2 |

## `energy_ledger` — 5 traces

E energy zone / resource ledger

- Ops: A play (2), A play_nb (1), A activate (1), A advance_phase (1)
- Trace list: `trace_lists/energy_ledger.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 3 | `energy_mismatch` | `AP` | A play (2), A play_nb (1) | src/ability/cost.c, src/ability/effects/ability_effects.c | cost10_baton_replacement_does_not_draw_from_departed_watcher_q197<br>q336_non_baton_occupied_play_still_blocked_on_deployed_this_turn_slot<br>q357_baton_is_legal_after_the_deployment_window_clears |
| 2 | 2 | `energy_mismatch` | `E N N -> E N N` | A activate (1), A advance_phase (1) | src/ability/cost.c, src/ability/effects/ability_effects.c | cost_four_start_abilities_are_locked_while_the_named_member_is_active<br>empty_energy_deck_player2_continues_game |

## `phase_flow` — 3 traces

PH phase transition / settlement

- Ops: A advance_phase (2), A pass (1)
- Trace list: `trace_lists/phase_flow.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 2 | `phase_mismatch` | `PH Live Result N -> Active N` | A advance_phase (2) | src/ability/effects/state.c, src/turn/phase.c | a_decided_game_in_live_victory_determination_settles_without_spinning<br>a_result_without_the_ended_flag_also_settles |
| 2 | 1 | `phase_mismatch` | `PH Live Result N -> Done N` | A pass (1) | src/ability/effects/state.c, src/turn/phase.c | poppin_multiple_cards_lower_total_fails |

## `other` — 3 traces

AR/CHECK/other state deltas not covered above

- Ops: A process_pending (1), A resume (1), A play (1)
- Trace list: `trace_lists/other.txt`

| # | Count | Class | Symptom | Ops | Handler hints | Tests |
|---:|---:|---|---|---|---|---|
| 1 | 1 | `other_delta` | `AP` | A resume (1) | src/ability/choice.c, src/ability/ability_queue.c | kanon_stage_full_falls_back_to_hand |
| 2 | 1 | `other_delta` | `DA` | A process_pending (1) | - | debut_or_own_energy_return_empty_energy_deck_places_nothing |
| 3 | 1 | `sync_roundtrip_fail` | `pN:deck->? (N card delta)` | A play (1) | - | reorder_prompt_preserves_the_looked_order |
