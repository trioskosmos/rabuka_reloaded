//! `position_change` (19), `rotation` and `play_baton_touch` (1).
//!
//! 20 of the 936 unique abilities. Formation changes, not zone moves: a
//! position change swaps members on stage rather than relocating a card.
use crate::core::constants::CountCast;
use super::super::enums::{ZoneId};
use super::super::resolver::AbilityResolver;
use super::super::types::{Choice, ChoiceRoute, PositionChangeSource};
use super::super::util;

use crate::card::AbilityEffect;

use crate::game_state::GameState;



// `Cow` is the borrow-vs-own split for the "front" destination string below —
// a plain `&str` optimisation with no std dependency, so it comes from `alloc`
// on `no_std` and from `std` (the same type) on host builds.
#[cfg(not(feature = "no_std"))]
use std::borrow::Cow;
#[cfg(feature = "no_std")]
use alloc::{
    borrow::Cow,
    string::{String, ToString},
    vec::Vec,
};

impl AbilityResolver {

    pub(crate) fn execute_play_baton_touch(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        let count: u8 = effect.count_or(1);
        let target = effect.target_name();
        log::debug!("play_baton_touch: count={}, target={}", count, target);
        let player_id = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?.id.clone();
        if gs.get_baton_touch_count(&player_id) > 0 {
            // Already performed baton touch during play action — no-op now.
            return Ok(());
        }
        // Double baton: generate member pair choices so the player can pick
        // which 2 occupied positions to replace. This path is used when the
        // constant ability is triggered directly (e.g. via web UI buttons).
        if count > 1 {
            let player = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            let stage_ids = [
                player.stage.stage[0],
                player.stage.stage[1],
                player.stage.stage[2],
            ];
            let occupied: Vec<(usize, &str)> = [0, 1, 2]
                .iter()
                .filter(|&&idx| stage_ids[idx] != -1)
                // Rule 9.6.2.1.2.1: Check card identity, not area identity.
                .filter(|&&idx| !player.deployed_this_turn.contains(&stage_ids[idx]))
                .map(|&idx| {
                    let area_names = ["left", "center", "right"];
                    (idx, area_names[idx])
                })
                .collect();
            if occupied.len() < 2 {
                return Err(
                    "Not enough unlocked occupied positions for double baton touch".to_string(),
                );
            }
            let mut options = Vec::new();
            for i in 0..occupied.len() {
                for j in (i + 1)..occupied.len() {
                    let (_idx1, name1) = occupied[i];
                    let (_idx2, name2) = occupied[j];
                    options.push(format!("{},{}", name1, name2));
                }
            }
            self.awaiting.choice = Some(Choice::SelectTarget {
                target: "double_baton_touch".to_string(),
                description: "Choose 2 occupied areas for double baton touch".to_string(),
                description_en: Some("Choose 2 occupied areas for double baton touch".to_string()),
                description_ja: Some("ダブルバトンのエリア2つを選択".to_string()),
                allow_skip: true,
                options: Some(options.to_vec()),
            });
            return Ok(());
        }
        gs.prohibition_effects
            .push(crate::core::types::Prohibition::BatonTouchAllowed(count));
        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            gs.push_rule_log_fmt(format_args!("{}: バトンタッチ {}回", pp, count));
        }
        Ok(())
    }

    /// Build the shared "position|destination" selection prompt used by every
    /// position-change path. The `description` field mirrors the English text.
    fn emit_position_destination_choice(
        &mut self,
        allow_skip: bool,
        description: String,
        description_ja: String,
        options: Vec<String>,
    ) {
        self.awaiting.choice = Some(Choice::SelectTarget {
            target: "position|destination".to_string(),
            description: description.clone(),
            description_en: Some(description),
            description_ja: Some(description_ja),
            allow_skip,
            options: Some(options),
        });
    }

    /// Each-time resolution watcher mode of `execute_position_change`,
    /// extracted verbatim (D53). Returns `Ok(true)` when handled
    /// (prompt emitted, or resolver not on stage); `Ok(false)` falls
    /// through to the main flow when no triggering member is carried.
    fn execute_each_time_watcher(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> Result<bool, String> {
        if effect.filter().trigger_type.as_deref() == Some("each_time") {
            if let Some(triggering_member) = gs
                .ability_queue
                .current_entry()
                .and_then(|e| e.triggering_member_id)
            {
                let cur_idx = {
                    let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
                    player
                        .stage
                        .stage
                        .iter()
                        .position(|&id| id == triggering_member)
                };
                let Some(cur_idx) = cur_idx else {
                    log::debug!(
                        "[RESOLVE_WATCHER] triggering member {} not on {} stage — nothing to move",
                        triggering_member,
                        target
                    );
                    return Ok(true);
                };
                let cur_area = util::pos_to_area(cur_idx).to_string();
                let valid_destinations: Vec<String> = ["left", "center", "right"]
                    .iter()
                    .filter(|p| **p != cur_area.as_str())
                    .map(|p| p.to_string())
                    .collect();
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.choice_card_no = Some(ChoiceRoute::position_change(
                        target,
                        Some(PositionChangeSource::Fixed(cur_area.clone())),
                    ));
                }
                let member_name = self.card_name(triggering_member);
                self.emit_position_destination_choice(
                    effect.optional.unwrap_or(false),
                    format!(
                        "Choose destination for {} (currently at {})",
                        member_name,
                        util::pos_to_area(cur_idx)
                    ),
                    format!(
                        "{}の移動先を選択（現在: {}）",
                        member_name,
                        util::pos_to_area(cur_idx)
                    ),
                    valid_destinations,
                );
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Opponent "front" destination source choice, extracted verbatim
    /// from `execute_position_change` (D53).
    fn execute_front_destination_choice(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> Result<(), String> {
        // "front" destination for opponent: the destination is fixed (front area of
        // activating card). Create a choice to select which OPPONENT member to move.
        let valid_sources: Vec<String> = {
            let player = gs.try_resolve_target_player(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            (0..3)
                .filter(|&i| player.stage.stage[i] != -1)
                .map(|i| util::pos_to_area(i).to_string())
                .collect()
        };
        if valid_sources.is_empty() {
            return Ok(());
        }
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::position_change(
                "opponent",
                Some(PositionChangeSource::Front),
            ));
        }
        self.emit_position_destination_choice(
            effect.optional.unwrap_or(false),
            "Choose which opponent member to move".to_string(),
            "移動する相手のメンバーを選択".to_string(),
            valid_sources,
        );
        Ok(())
    }

    /// `target_member: "select"` source choice, extracted verbatim
    /// from `execute_position_change` (D53).
    fn execute_select_source_choice(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> Result<(), String> {
        let valid_sources: Vec<String> = {
            let card_db = self.card_db();
            let gns_binding = effect.filter().group_names.as_deref();
            let group_names = gns_binding.as_ref();
            let exclude_self = effect.filter().exclude_self.unwrap_or(false);
            let activating_card_id = gs.activating_card;
            let has_explicit_target = effect.target.as_deref().is_some();

            // When target is null (no "自分の" qualifier in card text),
            // the ability can target ANY member on either player's stage.
            // When target is explicitly set, only that player's stage.
            let players_to_check: Vec<&str> = if has_explicit_target {
                vec![target]
            } else {
                vec!["self", "opponent"]
            };

            let mut sources = Vec::new();
            for player_key in &players_to_check {
                let player = gs.try_resolve_target_player(player_key).ok_or_else(|| format!("unresolvable target '{player_key}' — refusing (wrong-player guard)"))?;
                for i in 0..3 {
                    let card_id = player.stage.stage[i];
                    if card_id == -1 {
                        continue;
                    }
                    if exclude_self && Some(card_id) == activating_card_id {
                        continue;
                    }
                    if let Some(gn) = group_names {
                        if !gn.iter().any(|g| {
                            util::card_matches_group_str(&card_db, card_id, Some(g.as_str()))
                        }) {
                            continue;
                        }
                    }
                    let pos = util::pos_to_area(i);
                    if has_explicit_target {
                        sources.push(pos.to_string());
                    } else {
                        sources.push(format!("{}:{}", player_key, pos));
                    }
                }
            }
            sources
        };
        if valid_sources.is_empty() {
            return Ok(());
        }
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::position_change(
                target,
                Some(PositionChangeSource::Select),
            ));
        }
        self.emit_position_destination_choice(
            effect.optional.unwrap_or(false),
            "Choose which member to move".to_string(),
            "移動するメンバーを選択".to_string(),
            valid_sources,
        );
        Ok(())
    }

    /// `target: "both"` mode (opponent first, then self), extracted
    /// verbatim from `execute_position_change` (D53).
    fn execute_both_targets(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        position: Option<&crate::card::PositionInfo>,
        target_member: &str,
    ) -> Result<(), String> {
        let mut opp_effect = effect.clone();
        opp_effect.target = Some("opponent".into());
        self.execute_position_change(gs, &opp_effect, position, "opponent", target_member)?;
        if self.awaiting.choice.is_some() {
            let mut self_effect = effect.clone();
            self_effect.target = Some("self".into());
            gs.ability_queue.set_pending_actions(vec![self_effect]);
        } else {
            let mut self_effect = effect.clone();
            self_effect.target = Some("self".into());
            self.execute_position_change(gs, &self_effect, position, "self", target_member)?;
        }
        Ok(())
    }

    /// `target_member: "this_member"` mode (formation / source-position /
    /// stored-area / activating-card destination choices), extracted
    /// verbatim from `execute_position_change` (D53).
    fn execute_this_member(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
        position_str: &str,
    ) -> Result<(), String> {
        // Handle "multiple_targets=true" (それぞれ) pattern: iterate all stage members.
        if effect.filter().multiple_targets.unwrap_or(false) {
            // Check for predetermined rotation: multiple_targets + position specified.
            // e.g. 003-R: center→left, left→right, right→center
            if effect.filter().position.as_deref().is_some() || effect.filter().source_position.as_deref().is_some() {
                return self.execute_rotation(gs, effect, target);
            }

            let target_m = effect.target.as_deref().unwrap_or("self");
            let card_db = self.card_db();
            // One plan entry per OCCUPIED SLOT -- the slot, not the card
            // id, is what a formation change permutes. An id-keyed plan
            // cannot distinguish two slots holding the same id, which is
            // what stalled audit_1D6A4Q g2 (stage [2979, 2979, 2995]):
            // every answer resolved to the first slot and the prompts
            // looped. Slot identity also keeps this correct if such a
            // duplicate ever reaches the board again.
            let mut entries: Vec<crate::ability::resolver::FormationEntry> = Vec::new();
            {
                let player = gs.try_resolve_target_player_mut(target_m).ok_or_else(|| format!("unresolvable target '{target_m}' — refusing (wrong-player guard)"))?;
                for i in 0..3 {
                    let cid = player.stage.stage[i];
                    if cid != -1 {
                        entries.push(crate::ability::resolver::FormationEntry {
                            from: i as u8,
                            card_id: cid,
                            dest: String::new(),
                        });
                    }
                }
            }
            if entries.is_empty() {
                return Ok(());
            }

            // Initialize formation_plan with all members (no destination yet).
            // This drives zone exclusion in compute_valid_position_destinations
            // and tracks which members still need assignment.
            self.carried.formation_plan = entries.into();

            // First member: create destination choice.
            let first_card_id = self.carried.formation_plan[0].card_id;
            let pos_name = match self.carried.formation_plan[0].from {
                0 => "Left",
                1 => "Center",
                2 => "Right",
                _ => "?",
            };
            let _first_card_name = card_db
                .get_card(first_card_id)
                .map(|c| c.name.to_string())
                .unwrap_or_else(|| "member".to_string());

            let valid_destinations =
                self.compute_valid_position_destinations(gs, effect, target_m);
            if valid_destinations.is_empty() {
                self.carried.formation_plan.clear();
                return Ok(());
            }
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.choice_card_no = Some(ChoiceRoute::position_change(
                    "self",
                    Some(PositionChangeSource::CardId(first_card_id)),
                ));
            }
            self.emit_position_destination_choice(
                effect.optional.unwrap_or(false),
                format!(
                    "Choose destination for {} (currently at {})",
                    card_db
                        .get_card(first_card_id)
                        .map(|c| c.name.as_ref())
                        .unwrap_or("member"),
                    pos_name
                ),
                format!(
                    "{}の移動先を選択（現在: {}）",
                    card_db
                        .get_card(first_card_id)
                        .map(|c| c.name.as_ref())
                        .unwrap_or("member"),
                    pos_name
                ),
                valid_destinations,
            );
            return Ok(());
        }

        if !position_str.is_empty() {
            // Position is SOURCE ("member AT center"). Find that member on
            // the target's stage and create choice to pick destination.
            let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            let pos_idx = util::stage_position_index(position_str)
                .ok_or_else(|| format!("Unknown position: {}", position_str))?;
            if player.stage.stage[pos_idx] == -1 {
                return Ok(()); // no member at source → skip this side
            }
            let valid_destinations =
                self.compute_valid_position_destinations(gs, effect, target);
            if valid_destinations.is_empty() {
                return Ok(());
            }
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.choice_card_no = Some(ChoiceRoute::position_change(
                    target,
                    Some(PositionChangeSource::Fixed(position_str.to_string())),
                ));
            }
            let from_label = match position_str.to_lowercase().as_str() {
                "center" => "Center",
                "left" | "left_side" => "Left",
                "right" | "right_side" => "Right",
                _ => position_str,
            };
            self.emit_position_destination_choice(
                effect.optional.unwrap_or(false),
                format!(
                    "Choose destination for position change (currently at {})",
                    from_label
                ),
                format!("移動先を選択（現在: {}）", from_label),
                valid_destinations,
            );
            return Ok(());
        }

        // No position specified: check if a previous area_select stored the destination.
        let stored_area = self.selection.area.clone();
        if let Some(ref area) = stored_area {
            self.selection.area = None;
            let mut copy = effect.clone();
            copy.destination = Some(ZoneId::from_source_str(area));
            return self.execute_position_change_with_destination(gs, &copy, area);
        }

        // No position specified: create choice for destination (move activating card).
        // Delegates to compute_valid_position_destinations which handles empty slots,
        // source exclusion, and group filtering consistently across all code paths.
        let valid_destinations = self.compute_valid_position_destinations(gs, effect, target);
        if valid_destinations.is_empty() {
            return Ok(());
        }
        // Find the activating card's current position on stage.
        let activating_card_id = gs.activating_card;
        let from_label = {
            let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            let pos = player
                .stage
                .stage
                .iter()
                .position(|&id| Some(id) == activating_card_id);
            match pos {
                Some(0) => "Left".to_string(),
                Some(1) => "Center".to_string(),
                Some(2) => "Right".to_string(),
                _ => "?".to_string(),
            }
        };
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(ChoiceRoute::position_change("self", None));
        }
        self.emit_position_destination_choice(
            effect.optional.unwrap_or(false),
            format!(
                "Choose destination for position change (currently at {})",
                from_label
            ),
            format!("移動先を選択（現在: {}）", from_label),
            valid_destinations,
        );
        Ok(())
    }

    /// Specific card_no target with no destination: destination choice
    /// for the named member, extracted verbatim (D53).
    fn execute_named_member_choice(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> Result<(), String> {
        let target_m = target.to_string();
        let card_no = effect.filter().target_member.as_deref().unwrap_or("").to_string();
        let optional = effect.optional.unwrap_or(false);
        let card_db = gs.card_database.clone();
        // Collect stage card info before mutable borrow
        let stage_snapshot: Vec<(i16, String)> = {
            let player = gs.try_resolve_target_player_mut(&target_m).ok_or_else(|| format!("unresolvable target '{target_m}' — refusing (wrong-player guard)"))?;
            (0..3)
                .filter_map(|i| {
                    let cid = player.stage.stage[i];
                    if cid == -1 {
                        None
                    } else {
                        let cn = card_db
                            .get_card(cid)
                            .map(|c| c.card_no.to_string())
                            .unwrap_or_default();
                        Some((cid, cn))
                    }
                })
                .collect()
        };
        let target_pos = stage_snapshot.iter().position(|(_, cn)| cn == &card_no);
        if let Some(current_idx) = target_pos {
            let card_id = stage_snapshot[current_idx].0;
            let pos_name = match current_idx {
                0 => "Left",
                1 => "Center",
                _ => "Right",
            };
            let card_name = card_db
                .get_card(card_id)
                .map(|c| c.name.to_string())
                .unwrap_or_else(|| "member".to_string());
            let valid_destinations =
                self.compute_valid_position_destinations(gs, effect, &target_m);
            if valid_destinations.is_empty() {
                return Ok(());
            }
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.choice_card_no = Some(ChoiceRoute::position_change(
                    "self",
                    Some(PositionChangeSource::Fixed(card_no.clone())),
                ));
            }
            self.emit_position_destination_choice(
                optional,
                format!(
                    "Choose destination for {} (currently at {})",
                    card_name, pos_name
                ),
                format!(
                    "{}の移動先を選択（現在: {}）",
                    card_name, pos_name
                ),
                valid_destinations,
            );
        }
        Ok(())
    }

    pub fn execute_position_change(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        // Borrowed: the param is only read (`get_position`) and re-passed to
        // the recursive "both" call, which is now a `Copy` of the reference
        // instead of a `PositionInfo` clone — and the dispatch site's
        // `filter().position.cloned()` disappears with it.
        position: Option<&crate::card::PositionInfo>,
        target: &str,
        target_member: &str,
    ) -> Result<(), String> {
        let pp = self.player_prefix(gs);
        if crate::core::runtime_flags::logging_enabled() {
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!(
                "{} {}: [[log_position_change]]",
                pp, act_name
            ));
        }

        // Each-time resolution watchers (「…能力が解決したとき、そのメンバーを
        // ポジションチェンジする」): the member to move is the RESOLVER carried
        // by the queue entry (triggering_member_id), at its CURRENT area.
        // The parsed `position` field belongs to the TRIGGER clause
        // (「センターエリアにいる…」) and must not be read as a source or
        // destination here (Q255: the resolver may already have left center).
        if self.execute_each_time_watcher(gs, effect, target)? {
            return Ok(());
        }

        // Check source_position from effect (new parser field), fall back to position param
        let source_pos_binding = effect.filter().source_position.as_deref();
        let source_pos = source_pos_binding
            .or_else(|| position.and_then(|p| p.get_position()));
        let position_str = source_pos.unwrap_or("");

        // If destination is already specified (from conditional position_change or area_select),
        // route directly to execute_position_change_with_destination.
        // EXCEPTION: "front" destination for opponent needs source selection first.
        if let Some(dest) = effect.destination.map(|z| z.as_str()) {
            if dest == "front" && target == "opponent" {
                return self.execute_front_destination_choice(gs, effect, target);
            } else {
                return self.execute_position_change_with_destination(gs, effect, dest);
            }
        }

        // "target_member: select" from parser — player must pick which member to move
        if target_member == "select" {
            return self.execute_select_source_choice(gs, effect, target);
        }

        // Handle "both" target: opponent first (choice), then self (choice via pending).
        if target == "both" {
            return self.execute_both_targets(gs, effect, position, target_member);
        }

        if target_member == "this_member" {
            return self.execute_this_member(gs, effect, target, position_str);
        }

        // Handle specific card_no target with no destination specified:
        // find the card's current position and create a destination choice.
        if effect.filter().target_member.as_deref().is_some() && position_str.is_empty() {
            return self.execute_named_member_choice(gs, effect, target);
        }

        let card_db = self.card_db();
        let (cause_cid, mover_pid) = (
            gs.activating_card,
            gs.ability_queue
                .current_entry()
                .map(|e| e.player_id.clone())
                .unwrap_or_default(),
        );
        let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
        let target_index = util::stage_position_index(position_str)
            .ok_or_else(|| format!("Unknown position: {}", position_str))?;

        let current_index = player.stage.stage.iter().position(|&card_id| {
            if card_id == -1 {
                false
            } else {
                card_db
                    .get_card(card_id)
                    .map(|c| c.card_no == target_member)
                    .unwrap_or(false)
            }
        });

        if let Some(current_idx) = current_index {
            let from_area = util::pos_to_area(current_idx);
            let to_area = util::pos_to_area(target_index);
            let (target_id, source_id) = (
                player.stage.stage[target_index],
                player.stage.stage[current_idx],
            );
            if player.stage.position_change(from_area, to_area).is_ok() {
                // Push events BEFORE push_movement_event so the
                // PositionChangeEvent list captures the change before the
                // self-trigger fires from within push_movement_event.
    let source_old = current_idx.u8_count();
    let source_new = target_index.u8_count();
                if source_id != -1 {
                    gs.position_change_events
                        .push(crate::types::PositionChangeEvent {
                            moved_card_id: source_id,
                            old_position: source_old,
                            new_position: source_new,
                            cause_card_id: cause_cid,
                            cause_player_id: mover_pid.as_str().into(),
                            effect_only: true,
                        });
                }
                if target_id != -1 {
                    gs.position_change_events
                        .push(crate::types::PositionChangeEvent {
                            moved_card_id: target_id,
                            old_position: source_new,
                            new_position: source_old,
                            cause_card_id: cause_cid,
                            cause_player_id: mover_pid.as_str().into(),
                            effect_only: true,
                        });
                }
                let moved_ids = [target_id, source_id];
                for &cid in &moved_ids {
                    if cid != -1 {
                        gs.push_movement_event_typed(
                            cid,
                            crate::core::types::ZoneId::Stage,
                            crate::core::types::ZoneId::Stage,
                            cause_cid,
                            &mover_pid,
                            true,
                        );
                    }
                }
            } else {
                return Err(format!(
                    "Failed to move member from {:?} to {:?}",
                    from_area, to_area
                ));
            }
        } else {
            return Err(format!("Member not found: {}", target_member));
        }
        gs.position_change_occurred_this_turn = true;
        gs.trigger_auto_abilities_for_movement_current();
        gs.recalculate_constants();
        Ok(())
    }

    pub(crate) fn compute_valid_position_destinations(
        &self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        target: &str,
    ) -> Vec<String> {
        let card_db = self.card_db();
        let Some(player) = gs.try_resolve_target_player(target) else {
            return Vec::new();
        };
        let activating_card_id = gs.activating_card;
        let gns_binding = effect.filter().group_names.as_deref();
        let group_names = gns_binding.as_ref();
        let exclude_self = effect.filter().exclude_self.unwrap_or(false);

        let position_names = ["left", "center", "right"];
        let mut valid = Vec::new();

        // Formation change: exclude zones already assigned to another member.
        //
        // THIS is where the printed restriction lives:
        // 「この効果で1つのエリアに2人以上のメンバーを移動させることはできない。」
        // — the parenthetical gloss on the whole-stage フォーメーションチェンジ cards
        // (PL!SP-sd2-001-SD2 澁谷かのん, PL!SP-bp4-027-L, PL!SP-pb2-014-P＋,
        // PL!S-bp7-012-N, PL!SP-pb2-050-L).
        //
        // The rule is NOT read from `parenthetical` — nothing in the engine reads that
        // field, and it is deliberately not turned into a `max_per_area` field. It holds
        // structurally instead: a stage is a fixed [i16; 3] of one member per area, and
        // each member claims a distinct zone here before the next one is prompted.
        //
        // Consequences worth respecting when refactoring:
        //  * relaxing the `planned_zones` skip, or making the stage hold N per area,
        //    would silently permit 2-in-an-area with nothing to catch it except the
        //    test at tests/test_modules/effects/position/area_move/position_change_multi_test.rs
        //    ::formation_change_destination_excludes_already_claimed_area;
        //  * do NOT add a second, parenthetical-driven exclusion on top of this one —
        //    the two would compound and lock members out of their own area.
        // Compare against the planned destinations by `&str`: the old code
        // cloned every planned zone into a fresh `Vec<String>` AND built a
        // `pos_name.to_string()` per candidate slot purely to answer
        // `contains`, so each call paid up to four allocations to read strings
        // it already had.
        let zone_claimed =
            |name: &str| self.carried.formation_plan.iter().any(|e| !e.dest.is_empty() && e.dest == name);

        for (i, &pos_name) in position_names.iter().enumerate() {
            let card_id = player.stage.stage[i];

            // Formation change: skip zones already claimed.
            if zone_claimed(pos_name) {
                continue;
            }

            // Exclude explicitly excluded positions (e.g. "センターエリア以外" → exclude center).
            if let Some(exclude_pos) = effect.filter().exclude_position.as_deref() {
                if pos_name == exclude_pos {
                    continue;
                }
            }

            if !effect.filter().multiple_targets.unwrap_or(false) {
                if let Some(source_index) = effect.filter().source_position.as_deref()
                    .and_then(util::stage_position_index)
                {
                    if i == source_index {
                        continue;
                    }
                }
            }

            // Exclude the activating card's own position when exclude_self is set.
            if exclude_self && Some(card_id) == activating_card_id {
                continue;
            }

            // Apply group filter if specified: only positions occupied by a
            // matching group member are valid destinations. For formation
            // changes (multiple_targets=true), empty slots are always valid
            // destinations — you can move a member to any area, including
            // empty ones. For single position changes (e.g. "move to a X
            // member's area"), empty slots are invalid.
            if let Some(gn) = group_names {
                if card_id == -1 {
                    if !effect.filter().multiple_targets.unwrap_or(false) {
                        continue;
                    }
                } else {
                    let matches = gn
                        .iter()
                        .any(|g| util::card_matches_group_str(&card_db, card_id, Some(g.as_str())));
                    if !matches {
                        continue;
                    }
                }
            }

            valid.push(pos_name.to_string());
        }

        log::debug!(
            "[POSITION_DESTINATIONS] target={} source={:?} exclude_self={} valid={:?}",
            target,
            effect.filter().source_position.as_deref(),
            exclude_self,
            valid
        );
        valid
    }

    /// Execute all formation change swaps as a batch after all members have
    /// been assigned destinations via `formation_plan`.  Each swap is executed
    /// via `stage.position_change` and each member's movement is individually
    /// tracked via `push_movement_event`.
    pub(crate) fn finalize_formation_change(&mut self, gs: &mut GameState) -> Result<(), String> {
        if self.carried.formation_plan.is_empty() {
            return Ok(());
        }
        let (cause_cid, mover_pid) = (
            gs.activating_card,
            gs.ability_queue
                .current_entry()
                .map(|e| e.player_id.clone())
                .unwrap_or_default(),
        );
        let target = "self";

        // Build the desired final stage as a slot-keyed permutation.
        //
        // Every plan entry knows the slot its member occupied (`from`) and the
        // destination the player chose (`dest`). Because
        // `compute_valid_position_destinations` excludes already-claimed areas,
        // the assignments are a bijection onto distinct areas, so writing each
        // member straight into its destination slot yields the complete final
        // arrangement -- no eviction bookkeeping needed. Keying by slot (not
        // card id) is what makes a duplicated id survivable: the two slots are
        // two independent members even when they carry the same id.
        let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
        let old_stage = player.stage.stage;
        let old_under = player.stage.take_all_under();
        let mut new_stage = [-1i16; 3];
        let mut new_under = [
            smallvec::SmallVec::new(),
            smallvec::SmallVec::new(),
            smallvec::SmallVec::new(),
        ];
        let mut events: Vec<(i16, u8, u8)> = Vec::new();

        // Pass 1: place every assigned entry at its destination.
        let mut placed = vec![false; self.carried.formation_plan.len()];
        for (k, entry) in self.carried.formation_plan.iter().enumerate() {
            let from_idx = entry.from as usize;
            let dest_idx = match entry.dest.as_str() {
                "left" => 0,
                "center" => 1,
                "right" => 2,
                _ => from_idx,
            };
            if from_idx >= 3 || dest_idx >= 3 || new_stage[dest_idx] != -1 {
                continue; // unassigned or colliding -- handled below
            }
            new_stage[dest_idx] = entry.card_id;
            new_under[dest_idx] = old_under[from_idx].clone();
            placed[k] = true;
            if from_idx != dest_idx {
                events.push((entry.card_id, from_idx.u8_count(), dest_idx.u8_count()));
            }
        }

        // Pass 2: entries that could not take their destination (no answer yet,
        // or two entries claiming one area) fall back to their ORIGINAL slot if
        // it is still free. This keeps an early finalize -- e.g. every remaining
        // area was already claimed -- from dropping members off the board.
        for (k, entry) in self.carried.formation_plan.iter().enumerate() {
            if placed[k] {
                continue;
            }
            let from_idx = entry.from as usize;
            if from_idx < 3 && new_stage[from_idx] == -1 {
                new_stage[from_idx] = entry.card_id;
                new_under[from_idx] = old_under[from_idx].clone();
                placed[k] = true;
            }
        }

        // Pass 3 (last resort): a member with nowhere left goes to the first
        // free slot. Dropping it would silently delete a card from the board.
        for (k, entry) in self.carried.formation_plan.iter().enumerate() {
            if placed[k] {
                continue;
            }
            if let Some(free) = new_stage.iter().position(|&id| id == -1) {
                new_stage[free] = entry.card_id;
                new_under[free] = smallvec::SmallVec::new();
                placed[k] = true;
            }
        }

        // Phase 3: stage cards not covered by the plan keep their original slot
        // if it is free (nothing planned a move out of that slot).
        for (i, &cid) in old_stage.iter().enumerate() {
            if new_stage[i] == -1
                && cid != -1
                && !self
                    .carried
                    .formation_plan
                    .iter()
                    .any(|e| e.from as usize == i)
            {
                new_stage[i] = cid;
                new_under[i] = old_under[i].clone();
            }
        }

        // Apply atomic update
        player.stage.replace_slots(new_stage);
        player.stage.replace_under_all(new_under);

        // Record position_change_events and push_movement_event for each moved card
        for &(moved_card_id, old_pos, new_pos) in &events {
            gs.position_change_events
                .push(crate::types::PositionChangeEvent {
                    moved_card_id,
                    old_position: old_pos,
                    new_position: new_pos,
                    cause_card_id: cause_cid,
                    cause_player_id: mover_pid.as_str().into(),
                    effect_only: true,
                });
            gs.push_movement_event(moved_card_id, "stage", "stage", cause_cid, &mover_pid, true);
        }

        gs.position_change_occurred_this_turn = true;
        gs.recalculate_constants();
        self.carried.formation_plan.clear();
        Ok(())
    }

    pub fn execute_position_change_with_destination(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        destination: &str,
    ) -> Result<(), String> {
        let raw_target = effect.target.as_deref().unwrap_or("self");
        // "both" at resolution time means "self" (the ability controller resolves choices)
        let target = if raw_target == "both" {
            "self"
        } else {
            raw_target
        };
        let target_member_binding = effect.filter().target_member.as_deref();
        let target_member = target_member_binding.unwrap_or("this_member");
        // Check source_position first (new parser field), fall back to position
        let sp_binding = effect.filter().source_position.as_deref();
        let source_position = sp_binding.or_else(|| {
            effect.filter().position.as_deref()
                .as_ref()
                .and_then(|p| p.get_position())
        });
        log::debug!(
            "[EPCWD] entry: target={} target_member={} source_pos={:?} dest={} activating={:?}",
            target,
            target_member,
            source_position,
            destination,
            self.session.activating_card_id
        );

        // destination "same_area" means the area that was just vacated by the
        // previous position_change (the source area of the first move). Since
        // position_change already swaps members, this second move is redundant.
        if destination == "same_area" {
            log::debug!("[EPCWD] same_area → early return");
            return Ok(());
        }

        // destination "front" means the area in front of the activating member
        // (mirrored position on opponent's stage per Rule 4.5.7).
        let dest_owned: Cow<'_, str> = if destination == "front" {
            let self_player = gs.try_resolve_target_player("self").ok_or_else(|| format!("unresolvable target 'self' — refusing (wrong-player guard)"))?;
            let front_pos = gs.activating_card.and_then(|cid| {
                let idx = self_player.stage.stage.iter().position(|&id| id == cid)?;
                let area = util::pos_to_area(idx);
                let front = area.front_area();
                match front {
                    crate::zones::MemberArea::LeftSide => Some("left"),
                    crate::zones::MemberArea::Center => Some("center"),
                    crate::zones::MemberArea::RightSide => Some("right"),
                }
            });
            Cow::Owned(front_pos.unwrap_or("left").to_string())
        } else {
            Cow::Borrowed(destination)
        };
        let destination = dest_owned.as_ref();

        // Reject destination if it matches exclude_position
        if let Some(ref exclude) = effect.filter().exclude_position.as_deref() {
            let exclude_idx = util::stage_position_index(exclude).unwrap_or(999);
            let dest_idx = util::stage_position_index(destination).unwrap_or(999);
            if exclude_idx == dest_idx {
                return Err(format!(
                    "Destination {} is excluded by exclude_position={}",
                    destination, exclude
                ));
            }
        }

        let target_index = util::stage_position_index(destination)
            .ok_or_else(|| format!("Unknown destination: {}", destination))?;

        if let Some(source) = source_position {
            // Source position specified: move member AT source TO destination.
            let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
            let source_idx = util::stage_position_index(source)
                .ok_or_else(|| format!("Unknown source position: {}", source))?;
            if player.stage.stage[source_idx] == -1 {
                return Ok(()); // no member at source, skip
            }
            if source_idx == target_index {
                log::debug!("[EPCWD] source == target → NOOP");
                return Ok(()); // same position, no move needed
            }
            let from_area2 = util::pos_to_area(source_idx);
            let to_area2 = util::pos_to_area(target_index);
            let (target_id2, source_id2) = (
                player.stage.stage[target_index],
                player.stage.stage[source_idx],
            );
            player.stage.position_change(from_area2, to_area2)?;
            let _ = player;
            gs.record_stage_position_swap(
                source_id2,
                source_idx.u8_count(),
                target_id2,
                target_index.u8_count(),
            );
            gs.trigger_auto_abilities_for_movement_current();
            gs.recalculate_constants();
            return Ok(());
        }

        // Handle specific card_no (for "multiple_targets" each-member pattern)
        if let Some(ref card_no) = effect.filter().target_member.as_deref() {
            if *card_no != "this_member" {
                log::debug!("[EPCWD] card_no branch: card_no={}", card_no);
                let card_db = self.card_db();
                let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
                let current_index = player.stage.stage.iter().position(|&cid| {
                    if cid == -1 {
                        false
                    } else {
                        card_db
                            .get_card(cid)
                            .map(|c| c.card_no == *card_no)
                            .unwrap_or(false)
                    }
                });
                if let Some(current_idx) = current_index {
                    if current_idx == target_index {
                        return Ok(());
                    }
                    let from_area = util::pos_to_area(current_idx);
                    let to_area = util::pos_to_area(target_index);
                    let (target_id, source_id) = (
                        player.stage.stage[target_index],
                        player.stage.stage[current_idx],
                    );
                    player.stage.position_change(from_area, to_area)?;
                    let _ = player;
                    gs.record_stage_position_swap(
                        source_id,
                        current_idx.u8_count(),
                        target_id,
                        target_index.u8_count(),
                    );
                    gs.trigger_auto_abilities_for_movement_current();
                    gs.recalculate_constants();
                    return Ok(());
                }
            }
        }

        if target_member == "this_member" {
            log::debug!(
                "[EPCWD] this_member branch: target={} dest_idx={}",
                target,
                target_index
            );
            if let Some(activating_card_id) = self.session.activating_card_id {
                let player = gs.try_resolve_target_player_mut(target).ok_or_else(|| format!("unresolvable target '{target}' — refusing (wrong-player guard)"))?;
                log::debug!("[EPCWD] stage: {:?}", player.stage.stage);

                let current_index = player
                    .stage
                    .stage
                    .iter()
                    .position(|&card_id| card_id == activating_card_id);

                if let Some(current_idx) = current_index {
                    if current_idx == target_index {
                        return Ok(());
                    }
                    let from_area3 = util::pos_to_area(current_idx);
                    let to_area3 = util::pos_to_area(target_index);
                    let target_id3 = player.stage.stage[target_index];
                    player.stage.position_change(from_area3, to_area3)?;
                    let _ = player;
                    // Source is the activating card, which we just located on
                    // stage, so it is never -1; the helper's unguarded source
                    // push matches what this branch did.
                    gs.record_stage_position_swap(
                        activating_card_id,
                        current_idx.u8_count(),
                        target_id3,
                        target_index.u8_count(),
                    );
                } else {
                    return Err(format!(
                        "Activating card {} not found on stage",
                        activating_card_id
                    ));
                }
            } else {
                return Err("No activating card for position change".to_string());
            }
        }
        gs.position_change_occurred_this_turn = true;
        gs.trigger_auto_abilities_for_movement_current();
        gs.recalculate_constants();
        Ok(())
    }

    pub fn execute_rotation(
        &mut self,
        gs: &mut GameState,
        _effect: &AbilityEffect,
        target: &str,
    ) -> Result<(), String> {
        let targets: Vec<&str> = if target == "both" {
            vec!["self", "opponent"]
        } else {
            vec![target]
        };

        for tgt in targets {
            let (moved_card_ids, original_positions): (Vec<i16>, Vec<(u8, u8)>) = {
                let player = gs.try_resolve_target_player_mut(tgt).ok_or_else(|| format!("unresolvable target '{tgt}' — refusing (wrong-player guard)"))?;

                // Snapshot current stage
                let snapshot_cards = player.stage.stage;
                let snapshot_under = player.stage.under_cards.clone();

                // Rotation mapping: left(0)→right(2), center(1)→left(0), right(2)→center(1)
                let rotation_map = [2usize, 0, 1];

                // Clear the stage
                for i in 0..3 {
                    player.stage.set_slot(i, -1);
                    player.stage.clear_under(i);
                }

                let mut moved = Vec::new();
                let mut positions = Vec::new();
                // Place rotated members
                for src_idx in 0..3 {
                    let card_id = snapshot_cards[src_idx];
                    if card_id == -1 {
                        continue;
                    }
                    let dest_idx = rotation_map[src_idx];
                    player.stage.set_slot(dest_idx, card_id);
                    player.stage.set_under(dest_idx, snapshot_under[src_idx].clone());
                    moved.push(card_id);
                    positions.push((
        src_idx.u8_count(),
        dest_idx.u8_count(),
    ));
                }
                (moved, positions)
            };

            for (i, &cid) in moved_card_ids.iter().enumerate() {
                let (old_pos, new_pos) = original_positions[i];
                // push_movement_event covers cards_moved_this_turn, the derived turn-area view,
                // last_area_move_card_id/by_player, batch_movements, and
                // position_change_occurred_this_turn — all needed for TAS "moves" conditions.
                gs.push_movement_event(cid, "stage", "stage", gs.activating_card, "", true);
                gs.position_change_events
                    .push(crate::types::PositionChangeEvent {
                        moved_card_id: cid,
                        old_position: old_pos,
                        new_position: new_pos,
                        cause_card_id: gs.activating_card,
                        cause_player_id: crate::core::types::ArcStr::default(),
                        effect_only: true,
                    });
            }
        }

        gs.position_change_occurred_this_turn = true;
        gs.recalculate_constants();
        gs.trigger_auto_abilities_for_movement_current();
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.rule_log
            .push(format!("{} {}: [[log_rotation]]", pp, act_name));
        Ok(())
    }
}