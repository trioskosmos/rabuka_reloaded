//! Early-return special cases of `gain_resource` (§6.4).
//!
//! `execute_gain_resource` handles the canonical blade/heart grant path; these
//! handlers own the printed clauses that bypass that path (distinct discarded
//! heart colours, surplus-heart gain/loss, heart colours copied from a selected
//! card, all-heart grants). Keeping them in one module lets the orchestrator
//! read as a single linear path without eight interleaved branches.

use super::*;

impl AbilityResolver {
    /// The distinct heart colours among cards that recently reached the
    /// discard. Member cards carry their colours in `base_heart`; `need_heart`
    /// exists only on live cards and would miss every member.
    pub(super) fn distinct_discarded_colors(
        card_db: &crate::card::CardDatabase,
        moved: Option<&SmallVec<[i16; 4]>>,
    ) -> SmallVec<[crate::card::HeartColor; 8]> {
        let mut distinct_colors: SmallVec<[crate::card::HeartColor; 8]> = SmallVec::new();
        let Some(moved) = moved else {
            return distinct_colors;
        };
        for &cid in moved {
            let Some(bh) = card_db.get_card(cid).and_then(|c| c.base_heart.as_ref()) else {
                continue;
            };
            for &(color, amt) in &bh.hearts {
                if amt > 0 && !distinct_colors.contains(&color) {
                    distinct_colors.push(color);
                }
            }
        }
        distinct_colors
    }

    pub(super) fn handle_distinct_discarded_heart_colors(
        &self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<bool, String> {
        // Parser-stamped `heart_colors_from_discarded_cards`: grant 1 heart of
        // each distinct colour among the cards this ability just discarded
        // (LL-bp6-001 ab#1). No longer detected from field shape.
        if !effect.filter().heart_colors_from_discarded_cards
            .unwrap_or(false)
        {
            return Ok(false);
        }

        let card_db = self.card_db();
        let duration = effect.filter().duration.as_deref();
        let is_temporary = util::is_temporary_duration(duration);
        let target = effect.target_name().to_string();
        let activating_card_id = gs.activating_card;

        let recently_moved = gs.recently_moved_cards();
        let distinct_colors = Self::distinct_discarded_colors(&card_db, recently_moved.as_ref());

        log::debug!(
            "[BP6_HEART] distinct colors from {} discarded cards: {:?}",
            recently_moved.as_ref().map(|v| v.len()).unwrap_or(0),
            distinct_colors
        );

        let Some(card_id) = activating_card_id else {
            return Ok(true);
        };
        for color in &distinct_colors {
            gs.mods.add_heart_modifier_with_trace(
                card_id,
                *color,
                1,
                &mut gs.ability_applications,
                gs.activating_card.unwrap_or(-1),
                &effect.text,
            );
            gs.record_ability_application(
                card_id,
                effect.text.to_string(),
                "heart_bonus",
                card_id,
                Some(color.index().u8_count()),
                1,
            );
        }
        if is_temporary && !distinct_colors.is_empty() {
            let color_names: Vec<String> = distinct_colors
                .iter()
                .map(|c| format!("{:?}", c).to_lowercase())
                .collect();
            let items: Vec<crate::core::types::CardEffectItem> = distinct_colors
                .iter()
                .map(|color| crate::core::types::CardEffectItem {
                    card_id,
                    amount: 1,
                    color: Some(color.to_string()),
                })
                .collect();
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::GainHeart,
                duration,
                &target,
                &format!("Gain 1 heart of each color: {}", color_names.join(", ")),
                Some(crate::core::types::EffectData::MultiCard { items }),
            );
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_gain_surplus_heart(
        &self,
        gs: &mut GameState,
        _effect: &AbilityEffect,
        target: &str,
        is_temporary: bool,
        duration: Option<&str>,
        sign: Option<&str>,
        is_all: bool,
    ) -> Result<(), String> {
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let is_p1 = player.id == gs.player1.id;
        let old = if sign == Some("negative") && is_all {
            // Compute surplus from snapshot total_hearts minus requirements,
            // so test modifications to the snapshot (e.g. total_hearts)
            // are reflected in last_surplus_loss_count.
            let pid = if is_p1 {
                &gs.player1.id
            } else {
                &gs.player2.id
            };
            let v = gs
                .performance_snapshots
                .iter()
                .rev()
                .find(|s| &s.player_id == pid && s.turn == gs.turn_number)
                .map(|s| {
                    // A generated (but legal) deck can hold a live whose
                    // requirement exceeds the hearts in the snapshot; losing
                    // "all surplus hearts" then means losing none, not a panic.
                    // Keep the arithmetic in u32 and clamp before narrowing.
                    let total: u32 = s.total_hearts.iter().map(|&x| u32::from(x)).sum();
                    let required: u32 = s
                        .lives
                        .iter()
                        .flat_map(|l| l.required.iter())
                        .map(|&x| u32::from(x))
                        .sum();
                    u8::try_from(total.saturating_sub(required)).unwrap_or(u8::MAX)
                })
                .unwrap_or(if is_p1 {
                    gs.self_live_surplus_count
                } else {
                    gs.opponent_live_surplus_count
                });
            gs.mods.set_last_surplus_loss_count(v);
            if is_p1 {
                gs.self_live_surplus_count = 0;
            } else {
                gs.opponent_live_surplus_count = 0;
            }
            Some(v)
        } else {
            None
        };
        if is_temporary {
            let desc = format!(
                "{} all surplus hearts",
                if sign == Some("negative") {
                    "Lose"
                } else {
                    "Gain"
                }
            );
            let effect_data = old.map(|v| crate::core::types::EffectData::SurplusHeart {
                is_p1,
                old_value: v,
            });
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::GainSurplusHeart,
                duration,
                target,
                &desc,
                effect_data,
            );
        }

        Ok(())
    }

    /// `heart_colors_from_selected_card`: gain 1 heart of each color
    /// that the previously-selected card in the sequential has (base_heart).
    pub(super) fn gain_heart_colors_from_selected_card(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let card_db = self.card_db();
        // Read the debug flag once: it is a relaxed atomic load and this path
        // reads it on every traced mutation below.
        let debug =
            crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed);
        let target_ids: Vec<i16> = {
            let target_str = effect.target_name().to_string();
            let Some(player) = gs.try_resolve_target_player_mut(&target_str) else {
                return Err(format!(
                    "unresolvable target '{target_str}' — refusing (wrong-player guard)"
                ));
            };
            player
                .stage
                .stage
                .iter()
                .cloned()
                .filter(|&tid| {
                    tid != -1
                        && crate::ability::util::card_matches_characters(
                            &card_db,
                            tid,
                            effect.filter().characters.as_deref().map(|v| &**v),
                        )
                })
                .collect()
        };
        if debug {
            log::debug!("[GR_SELECTED_CARD] entering branch. selected_cards={:?} target_ids={:?} gs.activating={:?}",
                self.selection.cards, target_ids, gs.activating_card);
        }
        if let Some(&selected_id) = self.selection.cards.first() {
            if let Some(selected_card) = card_db.get_card(selected_id) {
                if debug {
                    log::debug!("[GR_SELECTED_BH] selected_id={} has_base_heart={} hearts_count={}",
                        selected_id,
                        selected_card.base_heart.is_some(),
                        selected_card
                            .base_heart
                            .as_ref()
                            .map(|bh| bh.hearts.len())
                            .unwrap_or(0));
                }
                if let Some(ref base_heart) = selected_card.base_heart {
                    for &target_id in &target_ids {
                        for &color in base_heart.hearts.keys() {
                            if debug {
                                log::debug!("[GR_APPLY] target={} color={:?} before={}",
                                    target_id,
                                    color,
                                    gs.mods.get_heart_modifier(target_id, color));
                            }
                            gs.mods.add_heart_modifier_with_trace(
                                target_id,
                                color,
                                1,
                                &mut gs.ability_applications,
                                target_id,
                                &effect.text,
                            );
                            if debug {
                                log::debug!("[GR_APPLY] target={} color={:?} after={}",
                                    target_id,
                                    color,
                                    gs.mods.get_heart_modifier(target_id, color));
                            }
                            if effect.filter().duration.as_deref() == Some("live_end") {
                                let effect_data = crate::core::types::EffectData::SingleCard {
                                    card_id: target_id,
                                    amount: 1,
                                    color: Some(color.to_string()),
                                };
                                crate::ability::util::push_temporary_effect(
                                    gs,
                                    crate::core::types::TemporaryEffectKind::GainHeart,
                                    Some("live_end"),
                                    "self",
                                    &format!("Gain +1 {:?} from selected card", color),
                                    Some(effect_data),
                                );
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn gain_heart_all_type(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let target_str = effect.target_name().to_string();
        // Capture values before mutable borrow of gs
        let triggering_member = gs
            .ability_queue
            .current_entry()
            .and_then(|e| e.triggering_member_id);
        let activating = gs.activating_card;
        let has_explicit_target = effect.target.as_deref().is_some();
        let Some(player) = gs.try_resolve_target_player_mut(&target_str) else {
            return Err(format!(
                "unresolvable target '{target_str}' — refusing (wrong-player guard)"
            ));
        };
        let card_id = triggering_member.or_else(|| {
            if let Some(pos) = effect.filter().position.as_deref() {
                let pos_str = pos.get_position()?;
                let idx = crate::ability::util::stage_position_index(pos_str)?;
                if idx < player.stage.stage.len() && player.stage.stage[idx] != -1 {
                    Some(player.stage.stage[idx])
                } else {
                    None
                }
            } else if has_explicit_target {
                player.stage.stage.iter().find(|&&id| id != -1).copied()
            } else {
                activating
            }
        });
        if let Some(card_id) = card_id {
            let amount = i16::from(effect.count_or(1));
            gs.mods.add_heart_modifier_with_trace(
                card_id,
                crate::card::HeartColor::All,
                amount,
                &mut gs.ability_applications,
                card_id,
                &effect.text,
            );
            if effect.filter().duration.as_deref() == Some("live_end") {
                let effect_data = crate::core::types::EffectData::SingleCard {
                    card_id,
                    amount,
                    color: Some("all".to_string()),
                };
                crate::ability::util::push_temporary_effect(
                    gs,
                    crate::core::types::TemporaryEffectKind::GainHeart,
                    Some("live_end"),
                    "self",
                    &format!("Gain {} all-heart", amount),
                    Some(effect_data),
                );
            }
        }
        Ok(())
    }
}
