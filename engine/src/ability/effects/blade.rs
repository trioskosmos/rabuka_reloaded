//! `set_blade_type`, `set_blade_count` and `all_blade_timing`.
//!
//! 3 of the 936 unique abilities write blade state. They share one file on
//! purpose: one file per action would be three files for three functions.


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

impl AbilityResolver {

    pub(crate) fn execute_set_blade_type(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let bt_binding = effect.filter().blade_type.as_deref();
        let blade_type = bt_binding;
        let target = effect.target_name();
        let dur_binding = effect.filter().duration.as_deref();
        let duration = dur_binding;
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        let bt_str = blade_type.unwrap_or("none");
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_set_blade_type:type={}]]",
            pp, act_name, bt_str
        ));
        let card_db = self.card_db();
        let blade_color = blade_type.and_then(|bt| match bt {
            "red" | "赤ブレード" => Some(crate::card::BladeColor::Red),
            "blue" | "青ブレード" => Some(crate::card::BladeColor::Blue),
            "green" | "緑ブレード" => Some(crate::card::BladeColor::Green),
            "yellow" | "黄ブレード" => Some(crate::card::BladeColor::Yellow),
            "purple" | "紫ブレード" => Some(crate::card::BladeColor::Purple),
            _ => {
                log::warn!("[SET_BLADE_TYPE] unknown blade type: {:?}", bt);
                None
            }
        });
        if blade_type.is_some() && blade_color.is_none() {
            // Unrecognized type (D41): the loop below would still push
            // per-card temporary expiries (and the rule log above claims
            // a set happened) while applying no colour. Skip entirely.
            return;
        }
        let mut stage_card_ids: Vec<(i16, String)> = {
            let Some(player) = gs.try_resolve_target_player(target) else {
                return;
            };
            (0..3)
                .filter_map(|i| {
                    let id = player.stage.stage[i];
                    if id == -1 {
                        None
                    } else {
                        Some((id, player.id.to_string()))
                    }
                })
                .collect()
        };
        if effect.filter().group_names.as_deref().is_some()
            || effect.filter().exclude_group_names.as_deref().is_some()
            || effect.filter().characters.as_deref().is_some()
            || effect.filter().exclude_characters.as_deref().is_some()
        {
            let filter = effect.filter_subset();
            let ids: Vec<i16> = stage_card_ids.iter().map(|(id, _)| *id).collect();
            let filtered = util::matching_ids_filtered(
                &ids,
                &gs.card_database,
                &filter,
                true,
                None,
                None,
                None,
            );
            stage_card_ids.retain(|(id, _)| filtered.contains(id));
        }
        for (card_id, pid) in stage_card_ids {
            if let Some(color) = blade_color {
                // Q327 — when two ライブ開始時 conversions both trigger, the
                // player resolves them in the order they choose and the LAST
                // conversion to resolve wins (qa_data.json Q327: 凛→VIVID ⇒
                // all blue, VIVID→凛 ⇒ all yellow). The earlier "first wins"
                // guard inverted both orders; keep the unconditional set so the
                // most recently resolved colour overwrites the previous one.
                if let Some(previous) = gs.mods.blade_type_modifiers.get(&card_id) {
                    log::debug!(
                        "[SET_BLADE_TYPE] card={} had {:?} — Q327 last conversion wins, \
                         overwriting with {:?}",
                        card_id,
                        previous,
                        color
                    );
                }
                gs.mods.set_blade_type_modifier(card_id, color);
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "blade_type_set",
                    card_id,
                    None,
                    0,
                );
            }
            let ed = crate::core::types::EffectData::SetBladeCount { card_id };
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::SetBladeType,
                duration,
                &pid,
                &format!(
                    "Set blade type to {} for {}",
                    blade_type.unwrap_or(""),
                    card_db
                        .get_card(card_id)
                        .map(|c| c.name.as_ref())
                        .unwrap_or("unknown")
                ),
                Some(ed),
            );
        }
    }

    /// 「…は{{blade_heart08.png|b_heart08}}を持つ」 (PL!-bp8-023-L, ver.1.09).
    ///
    /// A CONTINUOUS grant, not a one-shot write: the printed cards only start
    /// existing after the yell reveal, which happens AFTER this ライブ開始時
    /// trigger resolves. So the executor does exactly two things — records the
    /// owner marker that `process_yell_zone_cards` and the
    /// `has_orange_blade_heart` condition predicate read, and registers a
    /// `live_end` temporary effect whose expiry clears the marker. Which
    /// revealed cards qualify (own, cost ≤ 4, no printed blade heart) is decided
    /// lazily at every read site, so no card list is snapshot here.
    pub(crate) fn execute_grant_blade_heart(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let blade_type_binding = effect.filter().blade_type.as_deref();
        let blade_type = blade_type_binding.unwrap_or("");
        if blade_type != "b_heart08" && blade_type != "orange" && blade_type != "heart08" {
            log::error!(
                "[GRANT_BLADE_HEART] unsupported blade heart {:?} — only the \
                 ver.1.09 orange blade heart (b_heart08) has a grant path",
                blade_type
            );
            return;
        }
        let target = effect.target_name();
        let dur_binding = effect.filter().duration.as_deref();
        let duration = dur_binding;
        let Some(player) = gs.try_resolve_target_player(target) else {
            return;
        };
        let owner_id = player.id.as_str().to_string();
        let seat = if owner_id == gs.player1.id.as_str() { 0usize } else { 1usize };
        gs.mods.orange_blade_grant[seat] = true;
        gs.push_rule_log_fmt(format_args!(
            "[GRANT_BLADE_HEART] owner={} seat={} until {:?}",
            owner_id,
            seat,
            duration.unwrap_or("(none)")
        ));
        // Duration expiry owns the revert (see revert_expired_effect's
        // "grant_blade_heart" arm). Without a registered effect the marker
        // would outlive the printed ライブ終了時まで.
        if duration.is_some() {
            util::push_temporary_effect(
                gs,
                crate::core::types::TemporaryEffectKind::GrantBladeHeart,
                duration,
                &owner_id,
                "Grant orange blade heart (b_heart08) to qualifying yell-revealed members",
                None,
            );
        }
    }

    pub(crate) fn execute_set_blade_count(&mut self, gs: &mut GameState, effect: &AbilityEffect) {        let value: u8 = effect.filter().value.unwrap_or(effect.count_or(0));
        let target = effect.target_name();
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_set_blade_count:n={}]]",
            pp, act_name, value
        ));
        let mut stage_cards: SmallVec<[i16; 8]> = {
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return;
            };
            player.stage.stage.iter().copied().collect()
        };
        stage_cards.retain(|id| *id != -1);
        if effect.filter().group_names.as_deref().is_some()
            || effect.filter().exclude_group_names.as_deref().is_some()
            || effect.filter().characters.as_deref().is_some()
            || effect.filter().exclude_characters.as_deref().is_some()
        {
            let filter = effect.filter_subset();
            stage_cards = util::matching_ids_filtered(
                &stage_cards,
                &gs.card_database,
                &filter,
                true,
                None,
                None,
                None,
            )
            .into();
        }
        if let Some(pos) = effect.filter().position.as_deref() {
            if let Some(p) = pos.get_position() {
                match util::stage_position_index(p) {
                    Some(stage_idx) => {
                        let Some(player) = gs.try_resolve_target_player(target) else {
                            return;
                        };
                        let expected = player.stage.stage[stage_idx];
                        if expected == -1 {
                            stage_cards.clear();
                        } else {
                            stage_cards.retain(|cid| *cid == expected);
                        }
                    }
                    None => {
                        // Specified-but-unrecognized position (D41):
                        // previously the filter was skipped entirely and
                        // the set applied to EVERY stage card.
                        log::warn!(
                            "[SET_BLADE_COUNT] unknown position '{p}' — no targets"
                        );
                        stage_cards.clear();
                    }
                }
            }
        }
        for &card_id in &stage_cards {
            gs.mods.apply_stat_modifier(
                crate::core::game_modifiers::StatChannel::Blade,
                card_id,
                crate::core::game_modifiers::Modifier::Set(i16::from(value)),
            );
            gs.record_ability_application(
                gs.activating_card.unwrap_or(-1),
                effect.text.to_string(),
                "blade_set",
                card_id,
                None,
                value as i16,
            );
            // Register for cleanup at live end / duration expiry
            if effect.filter().duration.as_deref().is_some() {
                util::push_temporary_effect(
                    gs,
                    crate::core::types::TemporaryEffectKind::SetBladeCount,
                    effect.filter().duration.as_deref(),
                    target,
                    &format!("set blade count to {} for card {}", value, card_id),
                    Some(crate::core::types::EffectData::SetBladeCount { card_id }),
                );
            }
        }
    }

    pub(crate) fn execute_all_blade_timing(&mut self, gs: &mut GameState, effect: &AbilityEffect) {
        let timing_binding = effect.filter().timing.as_deref();
        let timing = timing_binding.unwrap_or("check_required_hearts");
        let treat_as_binding = effect.filter().treat_as.as_deref();
        let treat_as = treat_as_binding.unwrap_or("any_heart_color");
        let card_id = self.session.activating_card_id.or(gs.activating_card);
        if let Some(card_id) = card_id {
            gs.prohibition_effects.push(
                crate::core::types::Prohibition::AllBladeTiming {
                    card_id,
                    timing: timing.to_string(),
                    treat_as: treat_as.to_string(),
                },
            );
        }
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: 全ブレードタイミング", pp, act_name));
        }
    }
}