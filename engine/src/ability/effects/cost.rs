//! `modify_cost`, `set_cost`, `set_cost_to_use` and `activation_cost`.
//!
//! `modify_cost` is 16 of the 936 unique abilities; the other three are the
//! cost action types that write the same value.
use crate::core::constants::CountCast;

use super::super::resolver::AbilityResolver;

use super::super::util;

use crate::card::{AbilityEffect};

use crate::game_state::GameState;
use smallvec::SmallVec;


#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// Narrow `card_ids` to the effect's group/character filter when it carries
/// one. A no-op when the effect names only a card type or a location, so the
/// caller's own zone/card-type selection stands. Shared by `set_cost` and
/// `modify_cost`, whose candidates are gathered identically before this step.
fn apply_group_character_filter(
    card_ids: &mut SmallVec<[i16; 8]>,
    gs: &GameState,
    effect: &AbilityEffect,
) {
    if effect.filter().group_names.as_deref().is_some()
        || effect.filter().exclude_group_names.as_deref().is_some()
        || effect.filter().characters.as_deref().is_some()
        || effect.filter().exclude_characters.as_deref().is_some()
    {
        let filter = effect.filter_subset();
        *card_ids = util::matching_ids_filtered(
            &*card_ids,
            &gs.card_database,
            &filter,
            true,
            None,
            None,
            None,
        )
        .into();
    }
}

impl AbilityResolver {

    pub(crate) fn execute_set_cost(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let value: u8 = effect.filter().value.unwrap_or(0);
        let target = effect.target_name();
        let ct_binding = effect.filter().card_type.as_ref();
        let card_type = ct_binding;
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return;
        };
        let mut card_ids: SmallVec<[i16; 8]> = if Some(&crate::card::CardType::Live) == card_type {
            player.live_card_zone.cards.iter().copied().collect()
        } else if Some(&crate::card::CardType::Member) == card_type {
            player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .copied()
                .collect()
        } else {
            player.hand.cards.iter().copied().collect()
        };
        apply_group_character_filter(&mut card_ids, gs, effect);
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: [[log_set_cost]]", pp, act_name));
        }
        for card_id in card_ids {
            gs.mods.apply_stat_modifier(
                crate::core::game_modifiers::StatChannel::Cost,
                card_id,
                crate::core::game_modifiers::Modifier::Set(i16::from(value)),
            );
            gs.record_ability_application(
                gs.activating_card.unwrap_or(-1),
                effect.text.to_string(),
                "cost_set",
                card_id,
                None,
                value as i16,
            );
        }
    }

    pub(crate) fn execute_modify_cost(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let operation = effect.operation_typed_or(crate::card::Operation::Add);
        let target = effect.target_name();
        let ct_binding = effect.filter().card_type.as_ref();
        let card_type = ct_binding;
        let dur_binding = effect.filter().duration.as_deref();
        let duration = dur_binding;
        // Compute the final value: base value scaled by per-unit count.
        let mut value: u8 = effect.filter().value.unwrap_or(0);
        if effect.filter().per_unit.unwrap_or(false) {
            let put_binding = effect.filter().per_unit_type.as_deref();
            let loc_binding2 = effect.filter().location.as_deref();
            // No zone named: the clause counts under-member cards when it names
            // members and hand cards otherwise (the parser's old 「枚」 split).
            let per_unit_type_str = put_binding.or(loc_binding2).unwrap_or_else(|| {
                if effect.filter().card_type.as_ref() == Some(&crate::card::CardType::Member) {
                    "under_member"
                } else {
                    "card"
                }
            });
            let Some(player) = gs.try_resolve_target_player(target) else {
                return;
            };
            // Use resolve_per_unit_count which handles under_member,
            // discard, waitroom_card and other special zones that
            // zone_cards() cannot represent as a flat slice.
            let per_unit_filter = crate::ability::util::CardFilter::from_effect(effect);
            let matching_count = crate::ability::util::resolve_per_unit_count(
                true,
                Some(per_unit_type_str),
                player,
                &gs.card_database,
                &per_unit_filter,
                &[],
                effect.filter().state.as_ref().map(|s| s.as_str()),
                &gs.mods.orientation_modifiers,
                gs.activating_card,
            );
            let per_unit_count = effect.filter().per_unit_count.unwrap_or(1).max(1);
            let mut units = matching_count / per_unit_count;
            // Apply max_repeats cap (aliased as repeat_limit).
            // The text side-constraint "N枚までしか数えない" is parsed as
            // max_repeats on the effect.
            if let Some(cap) = effect.filter().repeat_limit {
                units = units.min(cap);
            }
            value *= units;
        }
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_modify_cost:op={},value={}]]",
            pp, act_name, operation.as_str(), value
        ));
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return;
        };
        let is_hand_cost = effect.source.map(|z| z.as_str()) == Some("hand")
            || effect.filter().location.as_deref() == Some("hand")
            || effect.filter().location.as_deref() == Some("deck") && effect.source.map(|z| z.as_str()) == Some("hand");
        let mut card_ids: SmallVec<[i16; 8]> = if is_hand_cost {
            // "手札にあるこのカードのコストは..." — a cost modifier on cards in
            // HAND (play cost), not on stage members. Collect from hand.
            player.hand.cards.iter().copied().collect()
        } else if Some(&crate::card::CardType::Live) == card_type {
            player.live_card_zone.cards.iter().copied().collect()
        } else if Some(&crate::card::CardType::Member) == card_type {
            player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .copied()
                .collect()
        } else if Some(&crate::card::CardType::Energy) == card_type {
            player.energy_zone.cards.iter().copied().collect()
        } else {
            player.hand.cards.iter().copied().collect()
        };
        // Filter by group_names etc. using the effect's CardFilter
        apply_group_character_filter(&mut card_ids, gs, effect);
        // Restrict to the activating card when the effect says "this card":
        //
        //  * Legacy `self_target: true` boolean (村野さやか pb1-002-R
        //    「このカードのコストを+4」, kosuzu bp6-005 「…コストを+6」): an
        //    `add` on the activating card only. HEAD always restricted these;
        //    an earlier attempt to AND the boolean with `set_from_reference`
        //    disabled it and leaked the +N onto every matching stage member
        //    (kosuzu's +6 hit Kanoha; two sayaka instances double-counted).
        //
        //  * `target: "self"` + `operation: set_from_reference`
        //    (徒町 小鈴 PL!HS-bp5-005-*: 「このメンバーのコストは、選んだメンバーが
        //    元々持つコストより1低い値に等しくなる」): the parser emits no boolean
        //    here, so HEAD applied the copy to EVERY DOLLCHESTRA member on
        //    stage. A SET overwrites one card's cost — restricting to the
        //    holder is the printed reading.
        //
        // NOT restricted to the activating card: `target: "self"` on an `add`
        // with an in-step pick (村野さやか bp6-010-R 「…メンバー1人のコストを
        // +5する」) — "self" means "your own side's stage" and the pick names
        // the recipient. That pick is honoured by the selection restriction
        // below, not by this activating-card restriction.
        let is_set_from_reference = operation == crate::card::Operation::SetFromReference;
        if effect.is_self_target()
            || (effect.target.as_deref() == Some("self") && is_set_from_reference)
        {
            if let Some(cid) = gs.activating_card {
                log::debug!(
                    "[MOD_COST] set_from_reference on self restricts to activating card {}",
                    cid
                );
                card_ids.retain(|id| *id == cid);
            }
        }
        // 「…のメンバー1人のコストを＋Nする」 (村野さやか PL!HS-bp6-010-R): the pick
        // stored by the preceding `select` decides the recipient. Restrict the
        // delta to the chosen member(s) instead of every matching member on
        // stage. Keyed on the same shape the parser inserts that pick for
        // (parser `_insert_implicit_single_member_cost_pick`) — an
        // add/subtract on your own stage member with a group/character filter,
        // neither self_target nor per_unit — gated on a populated selection so
        // a bare `add` with a lingering selection is left alone.
        if effect.target.as_deref() == Some("self")
            && !effect.is_self_target()
            && !is_set_from_reference
            && !effect.filter().per_unit.unwrap_or(false)
            && (effect.filter().group_names.as_deref().is_some() || effect.filter().characters.as_deref().is_some())
            && !self.selection.cards.is_empty()
        {
            log::debug!(
                "[MOD_COST] single-member pick restricts {} -> {:?}",
                card_ids.len(),
                self.selection.cards
            );
            card_ids.retain(|id| self.selection.cards.contains(id));
        }
        log::debug!(
            "[MOD_COST_ENTRY] op={:?} offset={:?} reference={:?} value={:?} ids={:?}",
            effect.filter().operation .map(|op| op.as_str()),
            effect.filter().cost_offset,
            effect.filter().cost_reference.as_deref(),
            effect.filter().value,
            card_ids
        );
        // 「このメンバーのコストは、選んだメンバーが元々持つコストよりN低い/高い
        // 値に等しくなる」 (bp5-005-R family): resolve the previously selected/
        // moved card, take its ORIGINAL printed cost ± offset, and apply that as
        // an additive modifier relative to each target's own printed cost.
        //
        // NOTE: must run BEFORE the plain add/subtract/set delta match — that
        // match's wildcard arm treats any other operation string as unknown.
        if operation == crate::card::Operation::SetFromReference {
            // 「選んだメンバー」 resolves from selection results FIRST — a
            // preceding select action stores its target in selected_cards.
            // moved_cards only holds cards physically MOVED (e.g. a discarded
            // cost payment), which would pick the wrong card here.
            let selected = self.selection.cards.last().copied();
            let moved = self.selection.moved_cards.last().copied();
            let recently = gs
                .recently_moved_cards()
                .as_ref()
                .and_then(|cards| cards.last().copied());
            let Some(ref_id) = selected.or(moved).or(recently) else {
                log::debug!("[MOD_COST_REF] no selected/moved card to reference");
                return;
            };
            let ref_cost = gs
                .card_database
                .get_card(ref_id)
                .and_then(|c| c.cost)
                .unwrap_or_else(|| {
                    log::debug!("[MOD_COST_REF] ref card {} has no printed cost", ref_id);
                    0
                }) as i32;
            let offset = effect.filter().cost_offset.unwrap_or(0) as i32;
            let resolved = crate::constants::saturate_u8(ref_cost.saturating_add(offset)) as i32;
            log::debug!(
                "[MOD_COST_REF] ref={} ref_cost={} offset={} resolved={}",
                ref_id,
                ref_cost,
                offset,
                resolved
            );
            // Absolute-set semantics (「…に等しくなる」): the delta is
            // computed against the target's CURRENT effective cost, not
            // its printed cost. Re-firing with the same reference then
            // re-derives the same value (delta 0) instead of stacking
            // the printed-relative delta a second time (idx 213 Kozue:
            // second copy read 28, not the re-derived 16). Both
            // applications share this ability's duration, so their
            // recorded deltas still revert exactly at live end.
            let deltas: SmallVec<[i16; 8]> = card_ids
                .iter()
                .map(|&cid| {
                    let printed =
                        gs.card_database.get_card(cid).and_then(|c| c.cost).unwrap_or(0)
                            as i32;
                    let current =
                        gs.mods.effective_cost(cid, printed.clamp(0, u8::MAX as i32) as u8)
                            as i32;
                    (resolved - current).i16_count()
                })
                .collect();
            for (card_id, d) in card_ids.iter().zip(deltas.iter()) {
                // Additive (not the `set` field) so live_end revert via
                // remove_cost_modifier restores exactly what was applied.
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Cost,
                    *card_id,
                    crate::core::game_modifiers::Modifier::Add(*d),
                );
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "cost_bonus",
                    *card_id,
                    None,
                    *d,
                );
                log::debug!("[MOD_COST_REF] card={} applied delta={}", card_id, d);
            }
            if let Some(dur) = duration {
                if dur != "permanent" {
                let target_str = target.to_string();
                let items: Vec<crate::core::types::CardEffectItem> = card_ids
                    .iter()
                    .zip(deltas.iter())
                    .map(|(&cid, &d)| crate::core::types::CardEffectItem {
                        card_id: cid,
                        // The SIGNED delta, not its magnitude. Expiry reverts with
                        // `remove_cost_modifier(card_id, amount)`, which does
                        // `additive = additive - amount` — so undoing an applied
                        // `d` requires passing `d` back, not `d.abs()`. A cost
                        // REDUCTION applies a negative delta, and storing `|d|`
                        // made expiry subtract the magnitude in the wrong
                        // direction.
                        //
                        // The bug is invisible while nothing else touches the same
                        // card: `.max(0)` in remove_cost_modifier clamps
                        // `-2 - 2` back to 0, which is the right answer by accident.
                        // It is wrong the moment a competing modifier exists — a
                        // reduction of 2 alongside an increase of 3 leaves
                        // `additive = 1`, and expiry computed `1 - 2 = 0` where the
                        // correct revert is `1 - (-2) = 3`.
                        amount: d,
                        color: None,
                    })
                    .collect();
                    util::push_temporary_effect(
                        gs,
                        crate::core::types::TemporaryEffectKind::ModifyCost,
                        Some(dur),
                        &target_str,
                        &format!("Cost set_from_reference ({})", dur),
                        Some(crate::core::types::EffectData::MultiCard { items }),
                    );
                }
            }
            return;
        }
        let delta = match operation {
            crate::card::Operation::Add => value as i16,
            crate::card::Operation::Subtract => -(value as i16),
            crate::card::Operation::Set => value as i16,
            other => {
                log::warn!(
                    "[MODIFY_COST] unknown operation '{}' — no-op",
                    other.as_str()
                );
                return;
            }
        };
        for card_id in &card_ids {
            if operation == crate::card::Operation::Set {
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Cost,
                    *card_id,
                    crate::core::game_modifiers::Modifier::Set(delta),
                );
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "cost_set",
                    *card_id,
                    None,
                    delta,
                );
            } else {
                gs.mods.apply_stat_modifier(
                    crate::core::game_modifiers::StatChannel::Cost,
                    *card_id,
                    crate::core::game_modifiers::Modifier::Add(delta),
                );
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "cost_bonus",
                    *card_id,
                    None,
                    delta,
                );
            }
        }
        if let Some(dur) = duration {
            if dur != "permanent" {
                if operation == crate::card::Operation::Set {
                    // A `set` cost lives in the entry's `set` field, and expiry's
                    // `modify_cost` revert calls `remove_cost_modifier`, which only
                    // touches `additive` — so a `set` with a duration would never be
                    // undone and the override would outlive the printed effect.
                    //
                    // No card does this today (the corpus' only `set` has no
                    // duration), so this is reported rather than half-fixed: the
                    // revert needs to know which field was written, which means a
                    // new `EffectData` variant, and guessing here would leave a
                    // second silent path in place.
                    log::error!(
                        "[MODIFY_COST] operation 'set' with duration '{}' is not \
                         revertable: the set override will outlive the effect \
                         (card count={}). Add an EffectData variant recording the \
                         field so expiry can call remove_cost_modifier_set.",
                        dur,
                        card_ids.len()
                    );
                    return;
                }
                let target_str = target.to_string();
                let items: Vec<crate::core::types::CardEffectItem> = card_ids
                    .iter()
                    .map(|&cid| crate::core::types::CardEffectItem {
                        card_id: cid,
                        // Signed, for the same reason as the set_from_reference path
                        // above: expiry subtracts this from `additive`, so undoing an
                        // applied `delta` means passing `delta` back unchanged.
                        // `operation == "set"` is the exception and is NOT handled
                        // here — see the note below.
                        amount: delta,
                        color: None,
                    })
                    .collect();
                util::push_temporary_effect(
                    gs,
                    crate::core::types::TemporaryEffectKind::ModifyCost,
                    Some(dur),
                    &target_str,
                    &format!("Cost {} {} ({})", operation.as_str(), value, dur),
                    Some(crate::core::types::EffectData::MultiCard { items }),
                );
            }
        }
    }

    pub(crate) fn execute_activation_cost(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let operation = effect.operation_or("increase");
        let value: u8 = effect.filter().value.unwrap_or(0);
        let target = effect.target_name();
        let duration_binding = effect.filter().duration.as_deref();
        let duration = duration_binding;
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_activation_cost:op={},value={}]]",
            pp, act_name, operation, value
        ));
        // TemporaryEffectKind carries the operation without the value, so the
        // revert arm matches the stored prohibition by its stable prefix.
        let effect_type = if operation == "increase" {
            crate::core::types::TemporaryEffectKind::ActivationCostIncrease
        } else {
            crate::core::types::TemporaryEffectKind::ActivationCostDecrease
        };
        match target {
            "self" | "opponent" => {
                gs.prohibition_effects
                    .push(crate::core::types::Prohibition::ActivationCost {
                        operation: operation.to_string(),
                        value,
                    });
            }
            _ => {}
        }
        util::push_temporary_effect(
            gs,
            effect_type,
            duration,
            target,
            &format!("Modify activation cost by {} {}", operation, value),
            None,
        );
    }

    pub(crate) fn execute_set_cost_to_use(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let value: u8 = effect.filter().value.unwrap_or(0);
        let card_id = self.session.activating_card_id.or(gs.activating_card);
        if let Some(card_id) = card_id {
            gs.mods.apply_stat_modifier(
                crate::core::game_modifiers::StatChannel::Cost,
                card_id,
                crate::core::game_modifiers::Modifier::Set(i16::from(value)),
            );
        }
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: 使用コスト設定", pp, act_name));
        }
        Ok(())
    }
}