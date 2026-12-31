//! Required-heart changes: `modify_required_hearts` (16),
//! `modify_required_hearts_global` (3), `modify_required_hearts_success`,
//! `specify_heart_color` and `choose_required_hearts`.
//!
//! `docs/ABILITY_MATRIX.md`, "modify required hearts". The per-unit
//! arithmetic they share with `modify_score` stays in `ability/util/per_unit.rs`.
use crate::core::constants::CountCast;

use super::super::resolver::AbilityResolver;
use super::super::types::{Choice};
use super::super::util;
use super::super::util::{capped_units, per_unit_base, per_unit_source_cards, PerUnitFilter};
use crate::card::{AbilityEffect, CardDatabase};
use crate::game_state::GameState;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// A 「元のスコアがN以上」 qualifier on a required-heart modification.
pub(crate) struct OriginalScoreFilter<'a> {
    pub(crate) enabled: bool,
    pub(crate) count: Option<u8>,
    pub(crate) operator: Option<&'a str>,
}

impl OriginalScoreFilter<'_> {
    /// Does `card_id` clear the original-score threshold? A card with no score,
    /// or a threshold the text did not fully state, is not filtered out.
    pub(crate) fn accepts(&self, db: &CardDatabase, card_id: i16) -> bool {
        if !self.enabled {
            return true;
        }
        let (Some(score), Some(threshold), Some(op)) = (
            db.get_card(card_id).and_then(|c| c.score),
            self.count,
            self.operator,
        ) else {
            return true;
        };
        crate::ability::util::compare_counts(Some(op), score, threshold)
    }
}

impl AbilityResolver {

    pub(crate) fn execute_modify_required_hearts(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let operation = effect.operation_typed_or(crate::card::Operation::Decrease);
        let mut value: u8 = effect.value_or_count(0);
        let heart_colors = effect.filter().heart_colors.as_slice();
        let target = effect.target_name();
        let per_unit = effect.filter().per_unit.unwrap_or(false);
        let per_unit_count: u8 = effect.filter().per_unit_count.unwrap_or(1);
        let group_name = effect.group_name();
        let timing_condition_binding = effect.filter().timing_condition.as_deref();
        let timing_condition = timing_condition_binding;
        let location_binding = effect.filter().location.as_deref();
        let location = location_binding;
        let original_value = effect.filter().original_value;
        let original_count = effect.filter().original_count;
        let original_operator_binding = effect.filter().original_operator;
        let original_operator = original_operator_binding.as_deref();
        let exclude_self = effect.filter().exclude_self.unwrap_or(false);
        let self_target = effect.is_self_target();
        let exclude_heart_colors = effect.filter().exclude_heart_colors .as_deref() .map(|b| b.as_slice()) .unwrap_or(&[]);
        let max = effect.max.unwrap_or(false);
        let repeat_limit = effect.filter().repeat_limit;
        let per_unit_heart_colors = effect.filter().per_unit_heart_colors.as_slice();
        let distinct = effect.filter().distinct.as_deref().copied();
        let is_distinct_names = matches!(
            distinct,
            Some(crate::card::DistinctType::CardName)
                | Some(crate::card::DistinctType::True)
                | Some(crate::card::DistinctType::Distinct)
        );
        if per_unit {
            let card_db = &gs.card_database;
            let Some(player) = gs.try_resolve_target_player(target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            // The unit criteria, resolved once. The default and per-colour
            // branches below accept the same set of cards.
            let unit_filter = PerUnitFilter {
                exclude_self,
                group: group_name,
                distinct_names: is_distinct_names,
                timing_condition,
                exclude_heart_colors,
            };
            // Dress Code: 「その含まれるハートの色1つにつき」 counts the
            // DISTINCT colours of the moved member that the stage covers,
            // not paid energy and not a plain zone tally.
            if effect.filter().per_unit_type.as_deref() == Some("included_heart_colors") {
                let moved: Vec<i16> = if self.selection.moved_cards.is_empty() {
                    gs.recently_moved_cards()
                        .unwrap_or_default()
                        .to_vec()
                } else {
                    self.selection.moved_cards.to_vec()
                };
                let (_, included) =
                    util::moved_member_included_colours(gs, &moved, target);
                log::debug!("[DRESS_CODE_UNIT] moved={:?} included={}", moved, included);
                value = per_unit_base(max, value)
                    * capped_units(included.u8_count(), per_unit_count, repeat_limit);
            } else if !per_unit_heart_colors.is_empty() {
                // Count total heart icon count of specified colors across matching members.
                // Used for patterns like "そのメンバーが持つheart03 2つにつき" (count heart03 on card).
                //
                // Position/group-scoped prints count ONLY the member the
                // print names. idx293 Wonder zone: 「センターエリアにいる
                // 『μ's』のメンバーが持つheart03 2つにつき」 — the effect's
                // `position` names her slot and her condition names her
                // group (the effect filter itself carries no group).
                // Summing the whole stage let side members inflate the
                // reduction: three Honoka copies read -3 where the
                // centre μ's member alone gives -1.
                let position_slot: Option<usize> = effect.filter().position.as_deref()
                    .and_then(|p| p.get_position())
                    .and_then(|pos| {
                        let normalized = pos.strip_suffix("_side").unwrap_or(pos);
                        normalized
                            .parse::<crate::zones::MemberArea>()
                            .ok()
                            .map(|area| area.to_index())
                    });
                let condition_group: Option<String> = effect
                    .condition
                    .as_deref()
                    .and_then(|c| c.get_group_names())
                    .and_then(|gs| gs.first().cloned());
                // 「これにより…置かれたカードが持つheart」 (PL!S-pb2-041-L):
                // the counted set is the batch the preceding step MOVED
                // (per_unit_source previous_moved_cards), not the stage —
                // the placed member sits in the deck by now. Mirrors the
                // included_heart_colors branch's moved resolution above
                // and resource.rs's gain-path handling of the same field.
                // An empty batch counts ZERO (never a stage fall-through).
                let from_previous_moved =
                    effect.filter().per_unit_source.as_deref() == Some("previous_moved_cards");
                let source_ids: Vec<(usize, i16)> = if from_previous_moved {
                    let moved: Vec<i16> = if self.selection.moved_cards.is_empty() {
                        gs.recently_moved_cards()
                            .unwrap_or_default()
                            .to_vec()
                    } else {
                        self.selection.moved_cards.to_vec()
                    };
                    moved.into_iter().enumerate().collect()
                } else {
                    player
                        .stage
                        .stage
                        .iter()
                        .copied()
                        .enumerate()
                        .collect()
                };
                let mut total_hearts = 0u8;
                let mut seen_names = crate::HashSet::default();
                for &(slot, card_id) in &source_ids {
                    if card_id == -1 {
                        continue;
                    }
                    if !from_previous_moved && position_slot.is_some_and(|want| want != slot) {
                        continue;
                    }
                    if !unit_filter.accepts(gs, card_db, card_id, &mut seen_names) {
                        continue;
                    }
                    if group_name.is_none() {
                        if let Some(g) = &condition_group {
                            if !util::card_matches_group_str(card_db, card_id, Some(g.as_str())) {
                                continue;
                            }
                        }
                    }
                    if let Some(card) = card_db.get_card(card_id) {
                        if let Some(ref base) = card.base_heart {
                            for hc_str in per_unit_heart_colors {
                                let hc: crate::card::HeartColor =
                                    hc_str.parse().unwrap_or(crate::card::HeartColor::Heart00);
                                total_hearts += base.hearts.get(&hc).copied().unwrap_or(0);
                            }
                        }
                    }
                }
                log::debug!(
                    "[PER_UNIT_HEARTS] position_slot={:?} condition_group={:?} total_hearts={} per_unit_count={} repeat_limit={:?}",
                    position_slot,
                    condition_group,
                    total_hearts,
                    per_unit_count,
                    repeat_limit
                );
                value = per_unit_base(max, value) * capped_units(total_hearts, per_unit_count, repeat_limit);
            } else {
                // Default per-unit: count cards in the specified location.
                let cards = per_unit_source_cards(player, location);
                let mut seen_names = crate::HashSet::default();
                let count = cards
                    .iter()
                    .filter(|&&card_id| {
                        unit_filter.accepts(gs, card_db, card_id, &mut seen_names)
                    })
                    .count()
                    .u8_count();
                value = per_unit_base(max, value) * capped_units(count, per_unit_count, repeat_limit);
            }
        }
        let card_ids: Vec<i16> = {
            // Include success_live_card_zone only when the activating card
            // is in that zone AND has self_target.  This handles LiveStart
            // triggers from a previously successful card (e.g. EMOTION),
            // while constant-ability evaluation
            // (evaluate_success_zone_heart_reductions) only targets
            // live_card_zone.
            let activating_in_success = if self_target {
                match gs.activating_card {
                    Some(cid) => {
                        let Some(player_ref) = gs.try_resolve_target_player(target) else {
                            return Err(format!(
                                "unresolvable target '{target}' — refusing (wrong-player guard)"
                            ));
                        };
                        player_ref.success_live_card_zone.cards.contains(&cid)
                    }
                    None => false,
                }
            } else {
                false
            };
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            if activating_in_success {
                player
                    .live_card_zone
                    .cards
                    .iter()
                    .chain(player.success_live_card_zone.cards.iter())
                    .copied()
                    .collect()
            } else {
                player.live_card_zone.cards.to_vec()
            }
        };
        let db = &gs.card_database;
        let original_score_filter = OriginalScoreFilter {
            enabled: original_value.unwrap_or(false),
            count: original_count,
            operator: original_operator,
        };
        let card_ids: Vec<i16> = card_ids
            .into_iter()
            .filter(|&card_id| {
                // When self_target is set, only the activating card receives the
                // modifier (e.g. ハナムスビ reduces only its own heart requirement).
                if self_target {
                    if let Some(act) = gs.activating_card {
                        if card_id != act {
                            return false;
                        }
                    }
                }
                // Filter by group_name (e.g. "μ's")
                if let Some(gn) = group_name {
                    if !util::card_matches_group_str(db, card_id, Some(gn)) {
                        return false;
                    }
                }
                original_score_filter.accepts(db, card_id)
            })
            .collect();
        log::debug!(
            "[MOD_REQ_HEARTS] op={} value={} colors={:?} self_target={:?} activating={:?} candidates={:?}",
            operation.as_str(),
            value,
            heart_colors,
            effect.is_self_target(),
            gs.activating_card,
            card_ids
        );
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        let colors = if heart_colors.is_empty() {
            vec!["heart00".to_string()]
        } else {
            heart_colors.to_vec()
        };
        // value is now always per-color count (parser fix: per-color, not total).
        // Each listed color gets the same per-color value.
        let per_color_value = value;
        for hc in &colors {
            let color = crate::card::parse_heart_color(hc);
            gs.push_rule_log_fmt(format_args!(
                "{} {}: [[log_required_hearts:op={},value={},color={}]]",
                pp, act_name, operation.as_str(), per_color_value, hc
            ));
            for card_id in &card_ids {
                let (op_kind, delta) = match operation {
                    crate::card::Operation::Decrease => ("need_heart_mod", -(value as i16)),
                    crate::card::Operation::Increase => ("need_heart_mod", value as i16),
                    crate::card::Operation::Set => ("need_heart_set", per_color_value as i16),
                    other => {
                        return Err(format!("Unknown operation: {}", other.as_str()))
                    }
                };
                match operation {
                    crate::card::Operation::Set => {
                        gs.mods
                            .set_need_heart_modifier(*card_id, color, per_color_value as i16);
                    }
                    _ => {
                        gs.mods.add_need_heart_modifier(*card_id, color, delta);
                    }
                }
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    op_kind,
                    *card_id,
                    Some(color.index().u8_count()),
                    delta,
                );
            }
        }
        Ok(())
    }

    /// Route the global required-hearts modifier by its printed timing.
    ///
    /// 登場 printings dated 「相手のライブ開始時」 must be parked for the
    /// opponent's next live start (applying them now would hit the current live
    /// cards and miss any set afterwards); every other printing applies
    /// immediately. Kept beside the two executors so dispatch stays a pure
    /// routing table.
    pub(crate) fn execute_modify_required_hearts_global(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        if effect.filter().timing_condition.as_deref() == Some("opponent_live_start") {
            return self.queue_opponent_live_start_required_hearts(gs, effect);
        }
        self.execute_modify_required_hearts_standard(
            gs,
            effect.operation_typed_or(crate::card::Operation::Increase),
            effect.value_or_count(1),
            effect.filter().heart_colors.as_slice(),
            effect.target_name(),
            // The printed scope: 「ライブカード1枚」 names a count; the
            // constant form 「すべてのライブカード」 sets `all` and leaves
            // `count` unset. `None` here means "every live card in the zone"
            // (Wien), `Some(n)` means "at most n cards".
            if effect.filter().all.unwrap_or(false) {
                None
            } else {
                effect.count
            },
            &effect.text,
        )
    }

    /// Park a 登場 heart increase that the print dates 「相手のライブ開始時」
    /// (`PL!S-bp5-010-N` / `PL!S-bp5-011-N`).
    ///
    /// The printed CONDITION (e.g. 「heart02が合計5つ以上」) has already been
    /// checked by the time dispatch reaches here, so the only deferred part is
    /// the zone modification. Resolving 「相手」 now pins the correct player
    /// even when the card belongs to the second seat; resolving 「1枚」 later
    /// is what lets a live card set after the debut be the one penalised.
    pub(crate) fn queue_opponent_live_start_required_hearts(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let operation = effect.operation_typed_or(crate::card::Operation::Increase);
        if operation != crate::card::Operation::Increase {
            return Err(format!(
                "Unsupported deferred required-heart operation: {}",
                operation.as_str()
            ));
        }
        let target = effect.target_name();
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let player_id = player.id.clone();
        let colors: Vec<String> = {
            let printed = effect.filter().heart_colors.as_slice();
            if printed.is_empty() {
                vec!["heart00".to_string()]
            } else {
                printed.to_vec()
            }
        };
        let card_count = if effect.filter().all.unwrap_or(false) {
            None
        } else {
            effect.count
        };
        let value = effect.value_or_count(1);
        gs.pending_opponent_live_start_heart_mods
            .push(crate::core::game_state::PendingOpponentLiveStartHeartMod {
                player_id: player_id.clone(),
                card_count,
                value,
                colors: colors.clone(),
                source_card_id: gs.activating_card.unwrap_or(-1),
                effect_text: effect.text.to_string(),
            });
        log::debug!(
            "[DEFERRED_HEART_MOD] queued player={} value={} colors={:?} count={:?}",
            player_id,
            value,
            colors,
            card_count
        );
        Ok(())
    }

    pub(crate) fn execute_modify_required_hearts_standard(
        &mut self,
        gs: &mut GameState,
        operation: crate::card::Operation,
        value: u8,
        heart_colors: &[String],
        target: &str,
        count_limit: Option<u8>,
        effect_text: &str,
    ) -> Result<(), String> {
        // Both collections were `Vec`s built per call: the colors
        // a `to_vec` of the effect's printed slice (plus one
        // `String` per color), the target's live cards a full
        // clone of the zone. Effects print a handful of colors and
        // a live zone holds a couple of cards, so SmallVecs hold
        // both inline — no heap on this path at all.
        let mut color_buf: smallvec::SmallVec<[&str; 4]> =
            heart_colors.iter().map(String::as_str).collect();
        if color_buf.is_empty() {
            color_buf.push("heart00");
        }
        let card_ids: smallvec::SmallVec<[i16; 2]> = {
            let Some(player) = gs.try_resolve_target_player_mut(target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            // 「ライブカード1枚は…」 scopes the effect to a fixed NUMBER of cards;
            // `None` (the constant form 「すべてのライブカード」) takes the whole
            // zone. Without this the conditional form over-applies to every live
            // card the opponent has (PL!S-bp5-010-N / PL!S-bp5-011-N).
            let take = match count_limit {
                Some(n) => n as usize,
                None => usize::MAX,
            };
            player.live_card_zone.cards.iter().copied().take(take).collect()
        };
        for hc in &color_buf {
            let color = crate::card::parse_heart_color(hc);
            for card_id in &card_ids {
                let modifier_value = match operation {
                    crate::card::Operation::Increase => value as i16,
                    crate::card::Operation::Decrease => -(value as i16),
                    other => {
                        return Err(format!("Unknown operation: {}", other.as_str()))
                    }
                };
                gs.mods
                    .add_need_heart_modifier(*card_id, color, modifier_value);
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect_text.to_string(),
                    "need_heart_mod",
                    *card_id,
                    Some(color.index().u8_count()),
                    modifier_value,
                );
            }
        }
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_required_hearts_std:op={},value={}]]",
            pp, act_name, operation.as_str(), value
        ));
        Ok(())
    }

    pub(crate) fn execute_modify_required_hearts_success(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let operation = effect.operation_typed_or(crate::card::Operation::Increase);
        let value: u8 = effect.filter().value.unwrap_or(0);
        let target = effect.target_name();
        let card_type = effect.filter().card_type.as_ref().map(|ct| ct.as_card_str());
        let heart_colors = effect.filter().heart_colors.as_slice();
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_success_hearts:op={},value={}]]",
            pp, act_name, operation.as_str(), value
        ));
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            return;
        };
        let card_ids: Vec<i16> = if let Some("live_card") = card_type {
            player
                .success_live_card_zone
                .cards
                .iter()
                .copied()
                .collect()
        } else {
            vec![]
        };
        let delta = match operation {
            crate::card::Operation::Increase => value as i16,
            crate::card::Operation::Decrease => -(value as i16),
            other => {
                // Void signature (siblings at :280/:397 Err); warn is
                // the visible ceiling here (D41). Corpus: 0
                // modify_required_hearts_success nodes.
                log::warn!(
                    "[REQ_HEARTS_SUCCESS] unknown operation '{}' — no-op",
                    other.as_str()
                );
                return;
            }
        };
        let color_strs: Vec<&str> = if !heart_colors.is_empty() {
            heart_colors.iter().map(|s| s.as_str()).collect()
        } else {
            vec![
                "heart00", "heart01", "heart02", "heart03", "heart04", "heart05", "heart06",
            ]
        };
        for card_id in card_ids {
            for color_str in &color_strs {
                let color = crate::card::parse_heart_color(color_str);
                gs.mods
                    .add_need_heart_modifier(card_id, color, delta as i16);
                gs.record_ability_application(
                    gs.activating_card.unwrap_or(-1),
                    effect.text.to_string(),
                    "need_heart_mod",
                    card_id,
                    Some(color.index().u8_count()),
                    delta as i16,
                );
            }
        }
    }

    pub(crate) fn execute_specify_heart_color(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) {
        let choice = effect.filter().choice.unwrap_or(false);
        log::debug!(
            "[SPECIFY_HEART] entry: choice_any={} action={:?}",
            choice,
            effect.action
        );
        if choice {
            // Q190 (2025.11.17): ALL heart (heart00) cannot be selected.
            // Present the 6 individual heart colors for the player to choose.
            self.awaiting.choice = Some(Choice::SelectHeartColor {
                count: 1,
                options: vec![
                    "heart01".into(),
                    "heart02".into(),
                    "heart03".into(),
                    "heart04".into(),
                    "heart05".into(),
                    "heart06".into(),
                ],
                description: "Choose a heart color".to_string(),
                description_en: Some("Choose a heart color".to_string()),
                description_ja: Some("ハートの色を選択".to_string()),
            });
        }
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!("{} {}: ハート色指定", pp, act_name));
        }
    }

    /// Resolve heart color for gain_resource. Returns Ok(Some(color)) if fixed, Ok(None) if choice was set or not a heart resource.
    pub(crate) fn resolve_gain_heart_color(
        &mut self,
        _gs: &mut GameState,
        effect: &AbilityEffect,
        resource: &str,
        count: u8,
        heart_colors: &[String],
        heart_selection: bool,
    ) -> Result<Option<String>, String> {
        if resource != "heart" {
            return Ok(None);
        }
        if heart_colors.is_empty() && !heart_selection && effect.filter().heart_type.as_deref().is_none() {
            return Ok(None);
        }
        let colors: Vec<String> = if let Some(ref ht) = effect.filter().heart_type.as_deref() {
            vec![ht.to_string()]
        } else if !heart_colors.is_empty() {
            heart_colors.to_vec()
        } else {
            vec![
                "heart01".into(),
                "heart02".into(),
                "heart03".into(),
                "heart04".into(),
                "heart05".into(),
                "heart06".into(),
            ]
        };
        let mut unique_colors: Vec<String> = Vec::new();
        for c in colors {
            // Q286 / rule 2.1.1.4: never offer orange (or the wildcard `all`
            // icon) as a choosable heart colour.
            if !crate::ability::util::is_choosable_heart_color(&c) {
                log::debug!("[HEART_CHOICE] dropping non-choosable token={}", c);
                continue;
            }
            if !unique_colors.contains(&c) {
                unique_colors.push(c);
            }
        }
        if unique_colors.len() == 1 && !heart_selection {
            Ok(Some(unique_colors[0].clone()))
        } else if !heart_selection
            && unique_colors.len() > 1
            && count as usize >= unique_colors.len()
        {
            // Multiple fixed heart colors with matching or exceeding count.
            // Don't create a choice — caller will distribute the count across all colors.
            Ok(None)
        } else {
            self.awaiting.choice = Some(Choice::SelectHeartColor {
                count: count as usize,
                options: unique_colors,
                description: "Choose a heart color".to_string(),
                description_en: Some("Choose a heart color".to_string()),
                description_ja: Some("ハートの色を選択".to_string()),
            });
            Ok(None)
        }
    }

    pub(crate) fn execute_choose_required_hearts(&mut self, gs: &mut GameState) {
        self.awaiting.choice = Some(Choice::SelectTarget {
            target: "choose_required_hearts".to_string(),
            description: "Choose required hearts".to_string(),
            description_en: Some("Choose required hearts".to_string()),
            description_ja: Some("必要なハートを選択".to_string()),
            allow_skip: false,
            options: None,
        });
        let pp = self.player_prefix(gs);
        gs.push_rule_log_fmt(format_args!("{}: [[log_heart_select]]", pp));
    }
}