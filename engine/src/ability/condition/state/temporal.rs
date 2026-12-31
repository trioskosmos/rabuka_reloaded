//! Temporal ("このターンに…した") condition evaluation, split out of
//! `state.rs` so temporal action tracking and plain state checks are
//! separate cohesive layers. Methods are on `ConditionContext`.

use super::super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util;
use crate::card::Condition;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

impl<'a> ConditionContext<'a> {
    pub(crate) fn evaluate_temporal_condition(&self, condition: &Condition) -> bool {
        let temporal = condition.get_temporal().unwrap_or("");
        let phase = condition.get_phase();
        log::debug!(
            "[TEMPORAL_EVAL] temporal={:?} phase={:?} has_nested={} aggregate={:?}",
            temporal,
            phase,
            condition.get_condition().is_some(),
            condition.get_aggregate()
        );

        match temporal {
            "this_turn" => {
                if let Some(count) = condition.get_count() {
                    if ZoneId::from_str(condition.get_location().unwrap_or("")) == Some(ZoneId::Stage)
                        && condition.get_card_type().map(|ct| ct.as_str()) == Some("member_card")
                    {
                        let target = condition.get_target().unwrap_or("self");
                        let Some(player) = self.try_resolve_condition_player(target) else {
                            return false;
                        };
                        if let Some(groups) = self.group_names(condition) {
                            if !groups.is_empty() {
                                let card_db = &self.game_state.card_database;
                                let debut_count_matching = player
                                    .stage
                                    .stage
                                    .iter()
                                    .filter(|&&cid| cid != -1)
                                    .filter(|&&cid| {
                                        groups.iter().any(|g| {
                                            crate::ability::util::card_matches_group_str(
                                                card_db,
                                                cid,
                                                Some(g),
                                            )
                                        })
                                    })
                                    .filter(|&&cid| self.game_state.has_card_moved_this_turn(cid))
                                    .count();
                                return debut_count_matching >= (count as usize);
                            }
                        }
                        return player.debut_count_this_turn >= count;
                    }
                }
                if let Some(created_turn) = condition
                    .get_temporal_scope()
                    .as_ref()
                    .and_then(|s| s.parse::<u8>().ok())
                {
                    created_turn == self.game_state.turn_number
                } else {
                    if let Some(nested_condition) = condition.get_condition() {
                        let nested_movement = match nested_condition {
                            Condition::Movement { movement, .. } => {
                                movement.as_deref().unwrap_or("not_moved")
                            }
                            _ => "",
                        };
                        log::debug!("[TEMPORAL_TURN] nested movement={:?}", nested_movement);
                        match nested_movement {
                            "not_moved" => {
                                if let Some(activating_card_id) = self.activating_card_id {
                                    !self.game_state.has_card_moved_this_turn(activating_card_id)
                                } else {
                                    true
                                }
                            }
                            "has_moved" => {
                                let check_card = self
                                    .game_state
                                    .ability_queue
                                    .current_entry()
                                    .and_then(|entry| entry.triggering_member_id)
                                    .or_else(|| {
                                        self.position(condition).and_then(|pos| {
                                            pos.get_position().and_then(|pos_str| {
                                                let target =
                                                    condition.get_target().unwrap_or("self");
                                                self.try_resolve_condition_player(target)
                                                    .and_then(|player| {
                                                        util::stage_position_index(pos_str)
                                                            .and_then(|idx| {
                                                                if idx < 3
                                                                    && player.stage.stage[idx] != -1
                                                                {
                                                                    Some(player.stage.stage[idx])
                                                                } else {
                                                                    None
                                                                }
                                                            })
                                                    })
                                            })
                                        })
                                    });
                                let exclude_self = nested_condition
                                    .get_exclude_self()
                                    .or_else(|| condition.get_exclude_self())
                                    .unwrap_or(false);
                                let self_target = nested_condition
                                    .get_self_target()
                                    .or_else(|| condition.get_self_target())
                                    .unwrap_or(false);
                                if let Some(card_id) = check_card {
                                    // Positioned subject (「センターエリアにいる…メン
                                    // バー」): the member CURRENTLY at the named slot
                                    // must match the group filter and have moved.
                                    let groups = self.group_names(nested_condition)
                                        .map(|g| g.to_vec())
                                        .or_else(|| {
                                            self.group_names(condition).map(|g| g.to_vec())
                                        });
                                    let card_db = &self.game_state.card_database;
                                    let in_group = groups.as_ref().is_none_or(|g| {
                                        g.iter().any(|name| {
                                            crate::ability::util::card_matches_group_str(
                                                card_db,
                                                card_id,
                                                Some(name),
                                            )
                                        })
                                    });
                                    let moved = self.game_state.has_card_moved_this_turn(card_id);
                                    log::debug!(
                                        "[TEMPORAL_TURN] has_moved positioned card={} in_group={} moved={}",
                                        card_id, in_group, moved
                                    );
                                    in_group
                                        && moved
                                        && !(exclude_self
                                            && Some(card_id) == self.activating_card_id)
                                } else if self.position(condition).is_some() {
                                    // Position named but the slot is empty: nobody
                                    // currently satisfies 「<position>にいる」 — never
                                    // widen to a whole-stage scan (Special Color's
                                    // center Liella! leaving center must stop scoring).
                                    log::debug!(
                                        "[TEMPORAL_TURN] has_moved position slot empty -> false"
                                    );
                                    false
                                } else if self_target {
                                    // 「このメンバーが…移動」: subject is the
                                    // activating member itself (triggering
                                    // member when event-driven), never a
                                    // whole-stage scan.
                                    match self
                                        .game_state
                                        .ability_queue
                                        .current_entry()
                                        .and_then(|entry| entry.triggering_member_id)
                                        .or(self.activating_card_id)
                                    {
                                        Some(cid) => {
                                            self.game_state.has_card_moved_this_turn(cid)
                                        }
                                        None => false,
                                    }
                                } else if exclude_self {
                                    // 「ほかのメンバーが…移動」: any OTHER stage
                                    // member (activating card excluded).
                                    let target = condition.get_target().unwrap_or("self");
                                    let groups = self.group_names(nested_condition)
                                        .map(|g| g.to_vec())
                                        .or_else(|| {
                                            self.group_names(condition).map(|g| g.to_vec())
                                        });
                                    let card_db = &self.game_state.card_database;
                                    self.try_resolve_condition_player(target)
                                        .is_some_and(|player| {
                                            player.stage.stage.iter().any(|&cid| {
                                                cid != -1
                                                    && Some(cid) != self.activating_card_id
                                                    && self.game_state.has_card_moved_this_turn(cid)
                                                    && groups.as_ref().is_none_or(|g| {
                                                        g.iter().any(|name| {
                                                            crate::ability::util::card_matches_group_str(
                                                                card_db,
                                                                cid,
                                                                Some(name),
                                                            )
                                                        })
                                                    })
                                            })
                                        })
                                } else if self.game_state.position_change_occurred_this_turn {
                                    let target = condition.get_target().unwrap_or("self");
                                    // Group restriction (「『Liella!』のメンバーが…移動し
                                    // ているかぎり」): only members matching the nested/
                                    // outer group filter count as satisfying the gate.
                                    let groups = self.group_names(nested_condition)
                                        .map(|g| g.to_vec())
                                        .or_else(|| {
                                            self.group_names(condition).map(|g| g.to_vec())
                                        });
                                    let card_db = &self.game_state.card_database;
                                    self.try_resolve_condition_player(target)
                                        .is_some_and(|player| {
                                            player.stage.stage.iter().any(|&cid| {
                                                cid != -1
                                                    && self.game_state.has_card_moved_this_turn(cid)
                                                    && groups.as_ref().is_none_or(|g| {
                                                        g.iter().any(|name| {
                                                            crate::ability::util::card_matches_group_str(
                                                                card_db,
                                                                cid,
                                                                Some(name),
                                                            )
                                                        })
                                                    })
                                            })
                                        })
                                } else if let Some(activating_card_id) = self.activating_card_id {
                                    // 「ほかのメンバー」: the activating card's own
                                    // move never satisfies it.
                                    !exclude_self
                                        && self
                                            .game_state
                                            .has_card_moved_this_turn(activating_card_id)
                                } else {
                                    false
                                }
                            }
                            _ => self.evaluate_condition(nested_condition),
                        }
                    } else {
                        log::debug!(
                            "[TEMPORAL_TURN] no nested condition for temporal=this_turn -> default true"
                        );
                        true
                    }
                }
            }
            "live_end" => matches!(
                self.game_state.current_phase,
                crate::game_state::Phase::LiveVictoryDetermination
            ),
            "during_live" | "this_live" => self.evaluate_temporal_during_live(condition),
            "before_live" => !self.game_state.current_phase.is_live_phase(),
            "first_turn" => self.game_state.is_first_turn(),
            _ => {
                let turn_ok = match condition.get_turn_number() {
                    Some(tn) => self.game_state.turn_number == tn,
                    None => true,
                };
                if !turn_ok {
                    return false;
                }
                if let Some(phase_str) = phase {
                    // NOTE: the phase key is intentionally matched verbatim, and
                    // the catch-all stays `_ => true`. Restriction-shaped
                    // conditions name the phase to say WHEN THE LOCK BITES
                    // (「…はアクティブフェイズにアクティブにならない」 — a static
                    // restriction that must be registered so those members
                    // never become active), not "only check me during that
                    // phase". Normalising "active_phase" -> "active" here made
                    // the lock disappear outside the Active phase and broke
                    // PL!HS-pb1-008-R and 絢瀬 かな. The real phase gate lives in
                    // condition.rs::check_phase_gate, which does normalise.
                    match phase_str {
                        "active" => matches!(
                            self.game_state.current_phase,
                            crate::game_state::Phase::Active
                        ),
                        "live_phase" | "live" => self.game_state.current_phase.is_live_phase(),
                        "live_card_set" => matches!(
                            self.game_state.current_phase,
                            crate::game_state::Phase::LiveCardSetFirstAttacker
                                | crate::game_state::Phase::LiveCardSetSecondAttacker
                        ),
                        "live_performance" => {
                            matches!(
                                self.game_state.current_phase,
                                crate::game_state::Phase::FirstAttackerPerformance
                            ) || matches!(
                                self.game_state.current_phase,
                                crate::game_state::Phase::SecondAttackerPerformance
                            )
                        }
                        "live_victory" => matches!(
                            self.game_state.current_phase,
                            crate::game_state::Phase::LiveVictoryDetermination
                        ),
                        _ => {
                            // Deliberately not a gate (see the NOTE above):
                            // restriction-shaped conditions register their
                            // lock here, so an unrecognised spelling must not
                            // silently disable it. `check_phase_gate` is the
                            // evaluator that normalises and fails closed; log
                            // here so a typo is still visible in traces.
                            log::debug!(
                                "[TEMPORAL] phase '{phase_str}' not normalised in the restriction path — treated as unrestricted (check_phase_gate owns the real gate)"
                            );
                            true
                        }
                    }
                } else {
                    true
                }
            }
        }
    }

    /// `during_live`/`this_live` arm of `evaluate_temporal_condition`,
    /// extracted verbatim (A12/D98): phase gate, zone scan for a
    /// matching live card, aggregate-total shortcut.
    fn evaluate_temporal_during_live(&self, condition: &Condition) -> bool {
        if !self.game_state.current_phase.is_live_phase() {
            log::debug!(
                "[DURING_LIVE] phase gate failed: phase={:?}",
                self.game_state.current_phase
            );
            return false;
        }
        // Build list of zones to check from condition.locations or condition.location
        let zones_to_check: Vec<&str> = {
            let mut zones = Vec::new();
            if let Some(locs) = condition.get_locations() {
                for z in locs {
                    zones.push(z.as_str());
                }
            } else if let Some(loc) = condition.get_location() {
                zones.push(loc);
            } else if condition.get_heart_colors().is_some() {
                // If checking heart colors but no zone specified, default to live_card_zone
                zones.push("live_card_zone");
            }
            zones
        };
        // Normalise through `ZoneId::from_str` rather than comparing the raw
        // strings. The corpus spells the success zone BOTH
        // `success_live_card_zone` and `success_live_zone` (`ZoneId::from_str`
        // accepts both, and `to_str` emits the short one), so a raw `==`
        // here meant the short spelling skipped the zone scan entirely and
        // fell through to `true` at the bottom of this arm — the condition
        // passed vacuously for every ability that used it.
        let has_success_or_live_zone = zones_to_check.iter().any(|z| {
            matches!(
                ZoneId::from_str(z),
                Some(ZoneId::SuccessLiveZone) | Some(ZoneId::LiveCardZone)
            )
        });
        if has_success_or_live_zone {
            let target = condition.get_target().unwrap_or("self");
            let Some(player) = self.try_resolve_condition_player(target) else {
                return false;
            };
            log::debug!(
                "[DURING_LIVE] zones={:?} live_cards={:?}",
                zones_to_check,
                player.live_card_zone.cards
            );

            // Aggregate total with heart_colors: sum need_heart across all live cards
            if condition.get_aggregate() == Some("total")
                && condition.get_heart_colors().is_some_and(|c| !c.is_empty())
            {
                let location = condition.get_location().unwrap_or("live_card_zone");
                let res = self
                    .check_aggregate_total(condition, player, location)
                    .unwrap_or(false);
                log::debug!("[DURING_LIVE] aggregate_total -> {}", res);
                return res;
            }
            let mut found_match = false;
            'zone_loop: for zone_name in &zones_to_check {
                // Same normalisation as the gate above: both spellings of the
                // success zone reach the same zone.
                let cards: Vec<i16> = match ZoneId::from_str(zone_name) {
                    Some(ZoneId::SuccessLiveZone) => {
                        player.success_live_card_zone.cards.to_vec()
                    }
                    Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
                    _ => continue,
                };
                if crate::ability::debug::ABILITY_DEBUG
                    .load(core::sync::atomic::Ordering::Relaxed)
                {
                    log::debug!(
                        "[TEMP_DIAG] checking zone={} {} cards={:?}",
                        zone_name,
                        cards.len(),
                        cards
                    );
                }
                for &cid in &cards {
                    if let Some(card) = self.game_state.card_database.get_card(cid) {
                        let group_ok = self.group_names(condition).is_none_or(|groups| {
                            groups.iter().any(|g| {
                                crate::ability::util::card_matches_group_str(
                                    &self.game_state.card_database,
                                    cid,
                                    Some(g),
                                )
                            })
                        });
                        if crate::ability::debug::ABILITY_DEBUG
                            .load(core::sync::atomic::Ordering::Relaxed)
                        {
                            log::debug!(
                                "[TEMP_DIAG]   card={} name={} group_ok={} nh={:?}",
                                cid,
                                card.name,
                                group_ok,
                                card.need_heart
                            );
                        }
                        if !group_ok {
                            continue;
                        }
                        if let Some(hc_list) = condition.get_heart_colors() {
                            if let Some(ref nh) = card.need_heart {
                                // Check if ALL specified heart colors meet the count threshold
                                let threshold = condition.get_count().unwrap_or(1);
                                let all_hearts_present = hc_list.iter().all(|color_str| {
                                    let color = crate::card::parse_heart_color(color_str);
                                    nh.hearts.get(&color).copied().unwrap_or(0) >= threshold
                                });
                                if crate::ability::debug::ABILITY_DEBUG
                                    .load(core::sync::atomic::Ordering::Relaxed)
                                {
                                    log::debug!(
                                        "[TEMP_DIAG]   all_hearts_present={}",
                                        all_hearts_present
                                    );
                                }
                                if all_hearts_present {
                                    found_match = true;
                                    break 'zone_loop;
                                }
                            } else {
                                if crate::ability::debug::ABILITY_DEBUG
                                    .load(core::sync::atomic::Ordering::Relaxed)
                                {
                                    log::debug!("[TEMP_DIAG]   no need_heart on card");
                                }
                            }
                        } else {
                            found_match = true;
                            break 'zone_loop;
                        }
                    }
                }
            }
            if !found_match {
                if crate::ability::debug::ABILITY_DEBUG
                    .load(core::sync::atomic::Ordering::Relaxed)
                {
                    log::debug!("[TEMP_DIAG] CONDITION FAILED: no matching card in zones");
                }
                return false;
            }
            if crate::ability::debug::ABILITY_DEBUG
                .load(core::sync::atomic::Ordering::Relaxed)
            {
                log::debug!("[TEMP_DIAG] CONDITION PASSED");
            }
        } else if !zones_to_check.is_empty() {
            // A zone WAS named, but it is not one this arm can scan (the arm
            // only understands the two live zones). The old behaviour here was
            // to fall through to `true`, which made the condition pass without
            // reading anything — a silent false positive. Failing instead turns
            // an unscannable `during_live` into a visible defect rather than a
            // free pass.
            log::debug!(
                "[DURING_LIVE] named zone(s) {:?} are not scannable by this arm \
                         -> false",
                zones_to_check
            );
            return false;
        }
        true
    }

}
