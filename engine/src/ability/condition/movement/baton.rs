//! Baton-touch ("バトンタッチした") movement condition evaluation, split out
//! of `movement.rs`. Method is on `ConditionContext`.

use super::super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util::compare_counts;
use crate::card::{CardProperty, Condition, TriggerEvent};

impl<'a> ConditionContext<'a> {
    /// A 「バトンタッチした」 condition.
    ///
    /// The condition is written from the point of view of ONE member — the
    /// one whose own ability declares the trigger. Which card the group's
    /// qualifier (group_names / cost_limit / card_property) applies to depends
    /// on where that member ended up: replaced members sit in a waitroom, so a
    /// waitroom `location` means the qualifier describes the ARRIVING member,
    /// while a stage `location` means it describes the REPLACED one.
    ///
    /// Traces go through `log::debug!` (`RUST_LOG=debug`), not an
    /// unconditional `eprintln!`: this runs from the condition evaluator on
    /// every ability check, and `BOT_STRATEGY.md` section 8.4 records that
    /// logging perturbs allocation layout and changes outcomes, so a harness
    /// that measured a run with stderr spam on was measuring the logging.
    pub(super) fn evaluate_baton_touch_condition(
        &self,
        condition: &Condition,
        te: Option<&TriggerEvent>,
        location: &str,
        player: &crate::player::Player,
    ) -> bool {
            let triggered = condition.get_baton_touch_trigger().unwrap_or(false);
            log::debug!(
                "[BATON_TOUCH] triggered={} location={} activating={:?}",
                triggered,
                location,
                self.game_state.activating_card
            );
            if !triggered {
                return false;
            }
            // Check per-player baton touch count
            let player_id = player.id.as_str();
            let bt_count = self.game_state.get_baton_touch_count(player_id);
            log::debug!("[BATON_TOUCH] player={} count={}", player_id, bt_count);
            if bt_count == 0 {
                log::debug!("[BATON_TOUCH] no baton touch recorded -> false");
                return false;
            }
            if let Some(min_count) = condition
                .get_min_baton_touch_count()
                .or_else(|| te.and_then(|t| t.min_count))
            {
                if bt_count < min_count {
                    return false;
                }
            }
            // Multi-member gates (「メンバー2人からバトンタッチして登場」,
            // PL!S-pb2-000): the singular replaced-member check below only
            // ever sees the LAST replaced member, so a mixed touch (one
            // matching + one not, matching second) would pass. When this
            // arrival recorded its replaced set, that set is authoritative
            // for the count and group checks.
            let loc_is_discard = matches!(
                ZoneId::from_str(location),
                Some(ZoneId::Discard | ZoneId::Waitroom)
            );
            if !loc_is_discard {
                if let Some(min2) = condition
                    .get_min_baton_touch_count()
                    .or_else(|| te.and_then(|t| t.min_count))
                {
                    if min2 >= 2 {
                        if let Some((_, replaced)) = self
                            .game_state
                            .baton_touch_arrivals
                            .iter()
                            .find(|(arr, _)| self.game_state.activating_card == Some(*arr))
                        {
                            let count_ok = replaced.len() >= min2 as usize;
                            let group_ok = match self.group_names(condition) {
                                Some(groups) if !groups.is_empty() => {
                                    replaced.iter().all(|&r| {
                                        groups.iter().any(|g| {
                                            crate::ability::util::card_matches_group_str(
                                                &self.game_state.card_database,
                                                r,
                                                Some(g),
                                            )
                                        })
                                    })
                                }
                                _ => true,
                            };
                            log::debug!(
                                "[BATON_ARRIVAL] activating={:?} replaced={:?} min={} count_ok={} group_ok={}",
                                self.game_state.activating_card,
                                replaced,
                                min2,
                                count_ok,
                                group_ok
                            );
                            if !count_ok || !group_ok {
                                return false;
                            }
                        }
                    }
                }
            }
            let replaced_id = match self.game_state.baton_touch_replaced_member_id {
                Some(id) => id,
                None => return false,
            };
            // Verify the baton touch belongs to this player: the replaced
            // card must be in this player's waitroom (baton touch always
            // moves the replaced member to the owner's waitroom).
            let own_waitroom = if player_id == self.game_state.player1.id {
                &self.game_state.player1.waitroom.cards
            } else {
                &self.game_state.player2.waitroom.cards
            };
            if !own_waitroom.contains(&replaced_id) {
                return false;
            }
            if !location.is_empty()
                && (ZoneId::from_str(location) == Some(ZoneId::Discard)
                    || ZoneId::from_str(location) == Some(ZoneId::Waitroom))
                {
                    let in_discard = self
                        .game_state
                        .player1
                        .waitroom
                        .cards
                        .contains(&replaced_id)
                        || self
                            .game_state
                            .player2
                            .waitroom
                            .cards
                            .contains(&replaced_id);
                    if !in_discard {
                        return false;
                    }
                }
            if condition.get_exclude_self().unwrap_or(false)
                && self.game_state.activating_card == Some(replaced_id)
            {
                return false;
            }
            // group_names and cost_limit may describe the arriving member
            // ("baton touch WITH a X member") or the replaced member
            // ("baton touch FROM a X member"). The location field determines
            // which: if self is in discard (location=discard), self is the
            // replaced member, so group/cost describe the ARRIVING member.
            // If self is on stage (location=stage), self is the arriving
            // member, so group/cost describe the REPLACED member.
            let arriving_id = self.game_state.baton_touch_arriving_card_id;
            let loc_discard = matches!(
                ZoneId::from_str(location),
                Some(ZoneId::Discard | ZoneId::Waitroom)
            );
            let check_id_for_group = if loc_discard {
                // Self is replaced: group/cost describe the arriving member
                arriving_id
            } else {
                // Self is arriving: group/cost describe the replaced member
                Some(replaced_id)
            };
            if let Some(groups) = self.group_names(condition) {
                if !groups.is_empty() {
                    if let Some(check_card) = check_id_for_group {
                        let group_ok = groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(
                                &self.game_state.card_database,
                                check_card,
                                Some(g),
                            )
                        });
                        if !group_ok {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
            }
            // ability_filter + card_type: apply to the same check_id as
            // group_names (arriving or replaced member depending on location).
            if let Some(check_card) = check_id_for_group {
                if let Some(card) = self.game_state.card_database.get_card(check_card) {
                    if let Some(af) = condition.get_ability_filter() {
                        match &**af {
                            "no_ability" => {
                                if !card.abilities.is_empty() {
                                    return false;
                                }
                            }
                            "has_ability"
                                if card.abilities.is_empty() => {
                                    return false;
                                }
                            _ => {
                                log::warn!(
                                    "[BATON_TOUCH_FILTER] unknown ability_filter — failing closed"
                                );
                                return false;
                            }
                        }
                    }
                    if let Some(ct) = condition.get_card_type() {
                        let card_type_ok = match ct.as_str() {
                            "member_card" | "member" => card.is_member(),
                            "live_card" => {
                                matches!(card.card_type, crate::card::CardType::Live)
                            }
                            _ => {
                                log::warn!(
                                    "[BATON_TOUCH_FILTER] unknown card_type '{ct:?}' — failing closed"
                                );
                                false
                            }
                        };
                        if !card_type_ok {
                            return false;
                        }
                    }
                } else {
                    return false;
                }
            }
            let bt_source = condition
                .get_baton_touch_source()
                .or_else(|| te.and_then(|t| t.source_character.as_deref()));
            if let Some(source_name) = bt_source {
                if let Some(card) = self.game_state.card_database.get_card(replaced_id) {
                    // `source_name` (`baton_touch_source` / `source_character`) is
                    // squashed by the parser; `name_key` is the card side.
                    if !card.name_key.contains(source_name) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            // 「「X」以外の…からバトンタッチして登場した場合」 — the REPLACED
            // member must NOT be X (PL!HS-sd1-005-SD 徒町小鈴).
            if let Some(excluded) = condition.get_exclude_characters() {
                if crate::ability::util::card_matches_characters(
                    &self.game_state.card_database,
                    replaced_id,
                    Some(excluded),
                ) {
                    log::debug!(
                        "[BATON_TOUCH] replaced={} is in exclude_characters {:?} — verdict=FAIL",
                        replaced_id,
                        excluded
                    );
                    return false;
                }
            }
            if let Some(cost_limit) = condition.get_cost_limit() {
                if let Some(check_card) = check_id_for_group {
                    if let Some(card) = self.game_state.card_database.get_card(check_card) {
                        let op = condition
                            .get_cost_limit_operator()
                            .map(|o| o.as_str())
                            .unwrap_or(">=");
                        // Q304/Q319 — 「コスト15以上のメンバーとバトンタッチした」 is
                        // about the cost AT THE TIME, which a 常時 ability may have
                        // set or shifted. Reading the printed cost made a member
                        // reduced from 15 to 13 (or set to 10) look like 15.
                        let effective_cost = self
                            .game_state
                            .mods
                            .effective_cost(check_card, card.cost.unwrap_or(0));
                        if !compare_counts(Some(op), effective_cost, cost_limit) {
                            return false;
                        }
                    } else {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            if let Some(prop) = condition.get_card_property() {
                if let Some(check_card) = check_id_for_group {
                    let has_prop = match prop {
                        CardProperty::HasBladeHeart => self
                            .game_state
                            .card_database
                            .get_card(check_card)
                            .is_some_and(|c| c.has_blade_heart()),
                        _ => false,
                    };
                    if condition.get_negation().unwrap_or(false) == has_prop {
                        return false;
                    }
                }
            }
            let has_cost_comparison = condition.get_comparison_type() == Some("cost")
                || te.is_some_and(|t| t.cost_comparison.is_some());
            if has_cost_comparison {
                if let Some(replaced_cost) = self.game_state.baton_touch_replaced_member_cost {
                    if let Some(activating_id) = self.game_state.activating_card {
                        if let Some(card) =
                            self.game_state.card_database.get_card(activating_id)
                        {
                            if let Some(current_cost) = card.cost {
                                let op = condition.get_operator().or_else(|| {
                                    te.and_then(|t| {
                                        t.cost_comparison
                                            .as_ref()
                                            .and_then(|cc| cc.operator.map(|o| o.as_str()))
                                    })
                                });
                                if !compare_counts(op, replaced_cost, current_cost) {
                                    return false;
                                }
                            }
                        }
                    }
                }
            }
            true
    }
}
