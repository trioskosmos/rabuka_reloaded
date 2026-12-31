use super::super::super::enums::ZoneId;
use super::super::super::resolver::AbilityResolver;
use super::super::super::types::{Choice, ExecutionContext, LookAndSelectStep};
use super::super::super::util;
use crate::card::{AbilityEffect, CardDatabase, Operator, PlacementOrder};
use crate::game_state::GameState;
use crate::HashMap;
use super::placement::log_move_result;
use super::DeckOrderHint;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use smallvec::SmallVec;

/// The 「デッキの上からN番目に置く」 position a selection must land at, if any.
///
/// A position only means anything when the cards are going onto the deck top,
/// so a stated position with any other destination is ignored. `stashed` is the
/// fallback for when the effect context is already gone by answer time.
fn numeric_deck_position(
    select_action: Option<&AbilityEffect>,
    current: Option<&AbilityEffect>,
    stashed: Option<usize>,
    destination: &str,
) -> Option<usize> {
    if !matches!(ZoneId::from_str(destination), Some(ZoneId::DeckTop | ZoneId::Deck)) {
        return None;
    }
    select_action
        .and_then(|sa| sa.filter().position.as_deref())
        .or_else(|| current.and_then(|c| c.filter().position.as_deref()))
        .and_then(|pi| pi.get_position())
        .and_then(|s| s.parse::<usize>().ok())
        .or(stashed)
        .filter(|&n| n > 0)
}

/// The filter a card-selection step applies to a chosen card.
///
/// Assembled from the Choice the player was offered, plus `card_property` and
/// `negation`, which that Choice does not carry and which therefore come from
/// the activating effect. Same shape as the other selection filters in the
/// engine: build once, then ask `accepts` about each candidate.
struct SelectionFilter<'a> {
    db: crate::compat::Arc<CardDatabase>,
    card_type: Option<&'a str>,
    cost_limit: Option<u8>,
    cost_operator: Option<&'a str>,
    group: Option<&'a str>,
    characters: Option<&'a Vec<String>>,
    card_property: Option<&'a str>,
    property_negation: bool,
}

impl SelectionFilter<'_> {
    /// Does `cid` satisfy every stated restriction?
    ///
    /// A card property with a name this engine does not know is treated as
    /// absent rather than as a filter nothing can pass, so an unrecognised
    /// property cannot silently empty the selection.
    fn accepts(&self, cid: i16) -> bool {
        util::card_matches_type(&self.db, cid, self.card_type)
            && util::card_matches_cost_limit_op(
                &self.db,
                cid,
                self.cost_limit,
                self.cost_operator,
            )
            && util::card_matches_group_str(&self.db, cid, self.group)
            && match self.characters {
                Some(chars) if !chars.is_empty() => {
                    util::card_matches_characters(&self.db, cid, Some(chars))
                }
                _ => true,
            }
            && match self.card_property.as_deref() {
                Some(prop) => {
                    let has = match prop {
                        "has_blade_heart" => {
                            self.db.get_card(cid).is_some_and(|c| c.has_blade_heart())
                        }
                        "has_score_icon" => {
                            self.db.get_card(cid).is_some_and(|c| c.has_score_icon())
                        }
                        "has_all_blade" => {
                            self.db.get_card(cid).is_some_and(|c| c.has_all_blade())
                        }
                        "has_draw_icon" => {
                            self.db.get_card(cid).is_some_and(|c| c.has_draw_icon())
                        }
                        "has_colourless_blade_heart" => self
                            .db
                            .get_card(cid)
                            .is_some_and(|c| c.has_colourless_blade_heart()),
                        // 「ブレードハートを持たない」 — polarity is in the property name,
                        // so `property_negation` stays false for it (see
                        // CardProperty::NoBladeHeart / docs/FINDINGS.md NEG).
                        "no_blade_heart" => self
                            .db
                            .get_card(cid)
                            .is_some_and(|c| !c.has_blade_heart()),
                        _ => {
                            log::warn!(
                                "[CARD_PROPERTY] unknown card_property '{prop}' — rejecting card {cid}"
                            );
                            false
                        }
                    };
                    if self.property_negation {
                        !has
                    } else {
                        has
                    }
                }
                None => true,
            }
    }
}

impl<'a> SelectionFilter<'a> {
    /// Keep only the indices whose card passes the filter, logging each
    /// rejection. Non-matching cards are silently skipped from the effect's
    /// point of view (consistent with the cost-phase handler).
    fn retain_valid(
        &self,
        player: &crate::player::Player,
        zone: &str,
        indices: &[usize],
    ) -> Vec<usize> {
        let cards = util::zone_cards(player, zone);
        let result: Vec<usize> = indices
            .iter()
            .filter(|&&idx| {
                let ok = idx < cards.len() && self.accepts(cards[idx]);
                if !ok {
                    log::debug!(
                        "[SELECTION_REJECTED] zone={} index={} reason={}",
                        zone,
                        idx,
                        if idx >= cards.len() {
                            "out_of_bounds"
                        } else {
                            "filter_mismatch"
                        }
                    );
                    log::trace!("[SELECTION_CARD] index={} id={:?}", idx, cards.get(idx));
                }
                ok
            })
            .copied()
            .collect();
        log::debug!(
            "[SELECTION_MAPPED] zone={} requested={:?} accepted={:?}",
            zone,
            indices,
            result
        );
        result
    }
}


impl AbilityResolver {
    pub fn handle_select_position(
        &mut self,
        gs: &mut GameState,
        position: &str,
        context: ExecutionContext,
    ) -> Result<(), String> {
        match &context {
            ExecutionContext::LookAndSelect {
                step:
                    LookAndSelectStep::Finalize {
                        destination,
                        source_zone,
                    },
            } => {
                if ZoneId::from_str(destination) == Some(ZoneId::Stage) {
                        if let Some(&card_id) = gs.looked_at_cards.last() {
                            // The SEAT comes from the activating card's owner -
                            // never a hardcoded player1: a P2 look-and-select
                            // deploying to stage put the card on P1's stage (and
                            // evicted P1's occupant into P1's waitroom). Fail
                            // closed when there is no owner to resolve, like the
                            // sibling MoveCardsPosition arm.
                            let Some(seat) = gs
                                .activating_card
                                .and_then(|cid| gs.locate_card(cid))
                                .map(|(s, _)| s)
                            else {
                                return Err(
                                    "look-and-select placement: no resolvable owner for the \
                                     activating card"
                                        .to_string(),
                                );
                            };
                            let player = gs.seat_player_mut(seat);
                            let pos_idx = super::util::stage_position_index(position);
                            let should_lock = source_zone != ZoneId::Stage.to_str();
                            fn do_place(
                                player: &mut crate::player::Player,
                                idx: usize,
                                card_id: i16,
                                should_lock: bool,
                            ) {
                                if player.stage.stage[idx] != -1 {
                                    player.waitroom.add_card(player.stage.stage[idx]);
                                }
                                player.stage.set_slot(idx, card_id);
                                if should_lock {
                                    // Rule 9.6.2.1.2.1: Track card deployed from non-stage.
                                    player.track_deployment(card_id);
                                }
                            }
                            match pos_idx {
                                Some(0) => do_place(player, 0, card_id, should_lock),
                                Some(1) => do_place(player, 1, card_id, should_lock),
                                Some(2) => do_place(player, 2, card_id, should_lock),
                                _ => {
                                    player.hand.add_card(card_id);
                                }
                            }
                            gs.looked_at_cards.clear();
                        }
                    }
            }
            ExecutionContext::MoveCardsPosition {
                card_id,
                state_change,
                target,
                source_zone,
            } => {
                let card_id = *card_id;
                let state_change = state_change.clone();
                let target = target.clone();
                let should_lock = source_zone != ZoneId::Stage.to_str();

                let pos_idx = super::util::stage_position_index(position);

                let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                let mut placed = match pos_idx {
                    Some(idx) if idx < 3 && player.stage.stage[idx] == -1 => {
                        player.stage.set_slot(idx, card_id);
                        if should_lock {
                            // Rule 9.6.2.1.2.1: Track card deployed from non-stage.
                            player.track_deployment(card_id);
                        }
                        true
                    }
                    _ => false,
                };
                // If chosen position is occupied, replace (move existing to waitroom)
                if !placed {
                    if let Some(idx) = pos_idx {
                        if idx < 3 && player.stage.stage[idx] != -1 {
                            player.waitroom.add_card(player.stage.stage[idx]);
                            player.stage.set_slot(idx, card_id);
                            if should_lock {
                                // Rule 9.6.2.1.2.1: Track card deployed from non-stage.
                                player.track_deployment(card_id);
                            }
                            placed = true;
                        }
                    }
                }
                if !placed {
                    player.hand.add_card(card_id);
                }

                gs.mods.clear_all_for_card(card_id);
                gs.record_card_movement(card_id);
                if !self.selection.moved_cards.contains(&card_id) {
                    self.selection.moved_cards.push(card_id);
                }
                if state_change.as_deref() == Some("wait") {
                    gs.set_orientation(card_id, "wait");
                }
                log::debug!("[DEPLOY_POSITION] target={} position={} placed={} next=debut_side_effects", target, position, placed);
                let Some(log_player) = gs.try_resolve_target_player(&target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                log_move_result(log_player, &gs.card_database, card_id, source_zone, "stage");
                self.fire_debut_side_effects(gs, card_id, &target);
            }
            _ => {}
        }
        // Clear only the position choice itself. fire_debut_side_effects may
        // have queued the placed card's OWN debut (Q200/Q201/Q202), whose
        // cost/effect prompts must survive — a blanket clear here silently
        // swallowed them.
        if matches!(
            self.awaiting.choice,
            Some(Choice::SelectPosition { .. })
        ) {
            self.awaiting.choice = None;
        }
        log::debug!(
            "[DEPLOY] after position handling: pending={:?}",
            format!("{:?}", self.awaiting.choice)
        );
        self.in_flight.execution_context = ExecutionContext::None;
        // Place remaining cards deferred by multi-card stage selection
        // BEFORE resuming pending commands, so deferred cards get their
        // position choices before the re-prompt (if any).
        if !self.awaiting.stage_cards.is_empty() {
            let remaining = core::mem::take(&mut self.awaiting.stage_cards);
            for (i, (cid, tgt)) in remaining.iter().enumerate() {
                // `spawn_context.source` is a `&'static str` zone literal — the
                // old `.clone().unwrap_or_default()` allocated a `String` per
                // deferred stage card.
                let source = self.in_flight.spawn_context.source.unwrap_or_default();
                match self.place_card_with_stage_choice(
                    gs,
                    tgt,
                    *cid,
                    ZoneId::Stage.to_str(),
                    None,
                    false,
                    1,
                    None,
                    None,
                    source,
                    false,
                    false,
                ) {
                    Ok(true) => {
                        if i + 1 < remaining.len() {
                            self.awaiting.stage_cards = remaining[i + 1..].into();
                        }
                        return Ok(());
                    }
                    Ok(false) => {
                        self.fire_debut_side_effects(gs, *cid, tgt);
                        gs.mods.clear_all_for_card(*cid);
                        gs.record_card_movement(*cid);
                    }
                    Err(_) => {}
                }
            }
        }
        self.resume_pending_actions(gs)?;
        log::debug!(
            "[DEPLOY] after resume_pending_actions: pending={:?}",
            format!("{:?}", self.awaiting.choice)
        );
        Ok(())
    }


pub fn execute_selected_cards_from_zone(
        &mut self,
        gs: &mut GameState,
        zone: &str,
        indices: &[usize],
        card_type_filter: Option<&str>,
        cost_limit: Option<u8>,
        cost_limit_operator: Option<&str>,
        cost_total: Option<u8>,
        cost_total_operator: Option<&str>,
        group: Option<&str>,
        characters: Option<&Vec<String>>,
        target_player_id: Option<&str>,
    ) -> Result<(), String> {
        // All three arms are `ZoneId::as_str()` literals (`entry_destination`
        // and `spawn_context` now return `&'static str`), so the whole chain
        // is allocation-free AND borrow-free — the old `Option<String>` build
        // paid one allocation per selection-routed move and tied the value to
        // a borrow of `gs`, which is what forced the owned form in the first
        // place.
        let destination: Option<&'static str> = gs
            .entry_destination()
            .or_else(|| self.in_flight.spawn_context.destination)
            // Sub-action select_cards steps carry their own destination
            // (e.g. 希 bp3-007 「1枚をデッキの上に置き」) — without this
            // fallback they all defaulted to discard.
            .or_else(|| {
                gs.entry_effect()
                    .and_then(|e| e.destination.map(|z| z.to_str()))
            });
        // Target for zone operations (whose zone to read/write) comes from spawn_context.target
        // (set by the effect execution), NOT from target_player_id (who makes the choice).
        // `ArcStr` clones are refcount bumps and the "self" default is an
        // interned per-process handle, so no arm allocates.
        let target = self
            .in_flight.spawn_context
            .target
            .clone()
            .or_else(|| gs.entry_effect().and_then(|e| e.target.clone()))
            .unwrap_or_else(crate::ability::types::self_target);
        // target_player_id is only used for choice routing, not for zone operations
        let _choice_player = target_player_id;
        let card_db = gs.card_database.clone();
        let vacated_area = gs.last_vacated_stage_area;

        // Card-property restriction (e.g. emma bp7-008 「ブレードハートを
        // 持たないメンバーカード」→ card_property="has_blade_heart",
        // negation=true). The Choice advertised to the player does not carry
        // these fields, so read them from the activating effect.
        let filter = SelectionFilter {
            db: card_db.clone(),
            card_type: card_type_filter,
            cost_limit,
            cost_operator: cost_limit_operator,
            group,
            characters,
            card_property: gs
                .entry_effect()
                .and_then(|e| e.filter().card_property.as_deref()),
            property_negation: gs
                .entry_effect()
                .and_then(|e| e.filter().negation)
                .unwrap_or(false),
        };

        // Filter indices to only include cards that match required filters.
        let Some(target_player) = gs.try_resolve_target_player(&target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        let filtered_indices: Vec<usize> =
            filter.retain_valid(target_player, zone, indices);

        let zone_enum = ZoneId::from_str(zone);
        let dest = destination.unwrap_or(if zone_enum == Some(ZoneId::Discard) {
            ZoneId::Hand.to_str()
        } else {
            ZoneId::Discard.to_str()
        });
        log::debug!("[SELECTION_ROUTE] source={} destination={} fallback={} target={} choice_player={:?}", zone, dest, destination.is_none(), target, target_player_id);
        // 「好きな順番で」 starts from the 控え室 as often as from the hand
        // (PL!S-bp7-007-P 「控え室から『Aqours』のメンバーカードを3枚まで好きな順番で
        // デッキの下に置く」).
        //
        // There is deliberately NO zone guard here any more. This used to be
        // `if zone_enum == Some(ZoneId::Hand)`, and when `maybe_prompt_deck_order` grew
        // a 控え室 arm the two lists drifted: the callee was willing to ask, the
        // caller never called it, and the cards landed in selection order with no
        // prompt (FINDINGS DZ2). `maybe_prompt_deck_order` is now the only place that
        // decides, and it already returns `false` for every ineligible source, so a
        // zone added there is live immediately instead of needing a second edit that
        // nothing would fail without.
        if let Some(effect) = self.owning_effect(gs) {
            let mut order_indices = filtered_indices.clone();
            // The hand path removes by index, so it walks them high-to-low and
            // `maybe_prompt_deck_order` reverses the pool back to prompt order.
            // The 控え室 path keeps the order the player just saw.
            if zone_enum == Some(ZoneId::Hand) {
                order_indices.sort_unstable_by(|a, b| b.cmp(a));
            }
            let order_card_ids = {
                let Some(player) = gs.try_resolve_target_player(&target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                util::resolve_indices_to_ids(player, zone, &order_indices)
            };
            let mut order_moved = Vec::new();
            if self.maybe_prompt_deck_order(
                gs,
                DeckOrderHint::of(effect),
                &order_card_ids,
                zone,
                dest,
                &mut order_moved,
            ) {
                let removed = {
                    let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                        return Err(format!(
                            "unresolvable target '{target}' — refusing (wrong-player guard)"
                        ));
                    };
                    util::zone_remove_at_indices(player, zone, &filtered_indices)
                };
                gs.on_cards_left_zones(&removed);
                self.in_flight.sub_choice_created = true;
                return Ok(());
            }
        }
        let mut moved = Vec::new();
        match zone_enum {
            Some(ZoneId::Hand)
            | Some(ZoneId::Discard)
            | Some(ZoneId::Deck)
            | Some(ZoneId::LiveCardZone) => {
                if ZoneId::from_str(dest) == Some(ZoneId::Stage) {
                    let Some(player) = gs.try_resolve_target_player(&target) else {
                        return Err(format!(
                            "unresolvable target '{target}' — refusing (wrong-player guard)"
                        ));
                    };
                    if player.stage.stage.iter().all(|&id| id != -1) {
                        log::debug!("[STAGE_PLACEMENT] stage is full, cannot place cards");
                        return Ok(());
                    }
                }

                // A SUM constraint applies only when the ability text states a
                // total (「コストの合計」→ parsed cost_total). Falling back to
                // the per-card cost_limit here was wrong: 「コスト2以下の
                // メンバーを2枚まで」 limits EACH card, and eligibility is
                // already enforced by the filtered_indices pass above.
                let sum_limit = cost_total;
                let sum_operator = cost_total_operator;
                if zone_enum == Some(ZoneId::Discard) {
                    if let Some(limit) = sum_limit {
                        let Some(player) = gs.try_resolve_target_player(&target) else {
                            return Err(format!(
                                "unresolvable target '{target}' — refusing (wrong-player guard)"
                            ));
                        };
                        let op = sum_operator.unwrap_or("<=");
                        let card_ids =
                            util::resolve_indices_to_ids(player, zone, &filtered_indices);
                        let total_cost: u8 = card_ids
                            .iter()
                            .filter_map(|&cid| card_db.get_card(cid).and_then(|c| c.cost))
                            .sum();
                        // A selection with no stated operator means "up to the
                        // limit", so an operator we do not know keeps that meaning
                        // rather than rejecting the selection.
                        let ok = util::compare_with_operator(op, total_cost, limit)
                            .unwrap_or(total_cost <= limit);
                        if !ok {
                            log::debug!(
                                "[SELECTION_REJECTED] reason=total_cost actual={} operator={} limit={}",
                                total_cost,
                                op,
                                limit
                            );
                            return Ok(());
                        }
                    }
                }

                let card_ids = {
                    let Some(player) = gs.try_resolve_target_player(&target) else {
                        return Err(format!(
                            "unresolvable target '{target}' — refusing (wrong-player guard)"
                        ));
                    };
                    util::resolve_indices_to_ids(player, zone, &filtered_indices)
                };

                match ZoneId::from_str(dest) {
                    Some(ZoneId::Stage) | Some(ZoneId::EmptyArea) | Some(ZoneId::SameArea)
                        if zone_enum != Some(ZoneId::Deck) =>
                    {
                        moved = self.execute_stage_placement_choices(
                            gs,
                            &card_ids,
                            zone,
                            dest,
                            vacated_area,
                            &target,
                        )?;
                    }
                    Some(ZoneId::Deck) => {
                        // Resolve deck position from the entry effect,
                        // falling back to spawn_context.position for sub-action effects.
                        let deck_pos = gs
                            .entry_effect()
                            .and_then(|ef| {
                                ef.filter().position.as_deref().as_ref().and_then(|p| match p {
                                    crate::card::PositionInfo::String(s) => s.parse::<u8>().ok(),
                                    crate::card::PositionInfo::Struct { position, .. } => {
                                        position.as_ref().and_then(|s| s.parse::<u8>().ok())
                                    }
                                })
                            })
                            .or(self.in_flight.spawn_context.position)
                            .map(|p| if p > 0 { p - 1 } else { 0 });
                        for &cid in &card_ids {
                            if let Some(pos) = deck_pos {
                                let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                                    return Err(format!(
                                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                                    ));
                                };
                                let clamped = (pos as usize).min(player.main_deck.cards.len());
                                player.main_deck.insert_at(clamped, cid);
                            } else {
                                util::place_card_in_zone_checked(
                                    gs, &target, cid, dest, None, false, 1,
                                );
                            }
                        }
                        let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                            return Err(format!(
                                "unresolvable target '{target}' — refusing (wrong-player guard)"
                            ));
                        };
                        util::zone_remove_at_indices(player, zone, &filtered_indices);
                        for &cid in &card_ids {
                            log_move_result(player, &card_db, cid, zone, dest);
                        }
                        // Direct-insert path bypasses `util::move_cards`;
                        // purge snapshot entries here too (see
                        // `purge_revealed_snapshot`).
                        for &cid in &card_ids {
                            gs.purge_revealed_snapshot(cid);
                        }
                        moved = card_ids;
                    }
                    _ if dest == "deck_top_or_bottom" => {
                        if let Some(&cid) = card_ids.first() {
                            // Multi-card batch (PL!S-pb2-006-PP): park the
                            // whole batch so the answer handler places every
                            // card at the SAME end (printed: cannot split).
                            if card_ids.len() > 1 {
                                gs.looked_at_cards = card_ids.clone().into();
                            }
                            self.prompt_deck_top_or_bottom(
                                cid,
                                None,
                                target.clone(),
                                zone.to_string(),
                                false,
                            );
                            self.in_flight.sub_choice_created = true;
                            return Ok(());
                        }
                    }
                    _ => {
                        log::debug!(
                            "[MOVE_INTENT] source={} destination={} selected_count={} target={}",
                            zone,
                            dest,
                            card_ids.len(),
                            target
                        );
                        log::debug!(
                            "[SUCCESS_REPLACEMENT_SOURCE] card={:?} source_zone={} dest={}",
                            card_ids.first(), zone, dest
                        );
                        // Check for success zone replacement (e.g. 錯覚CROSSROADS)
                        if let Some(&replaced_card_id) = card_ids.first() {
                            let effect_revealed_from_hand = self
                                .owning_effect(gs)
                                .is_some_and(|e| e.filter().revealed_from_hand.unwrap_or(false));
                            if self.maybe_prompt_success_replacement(
                                gs,
                                replaced_card_id,
                                dest,
                                &target,
                                crate::ability::enums::ZoneId::from_str(zone)
                                    == Some(crate::ability::enums::ZoneId::Hand)
                                    || zone == "revealed_cards"
                                    || effect_revealed_from_hand,
                            ) {
                                return Ok(());
                            }
                        }
                        let (_, member_under, energy_under) =
                            util::move_cards(gs, &target, &card_ids, zone, dest, None, &card_db);
                        {
                            let Some(player) = gs.try_resolve_target_player(&target) else {
                                return Err(format!(
                                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                                ));
                            };
                            for &cid in &card_ids {
                                log_move_result(player, &card_db, cid, zone, dest);
                            }
                        }
                        moved = card_ids;
                        // Rule 10.5.3-10.5.4: the under-cards
                        // of every member moved off the stage
                        // are placed to the waitroom / energy
                        // deck. The member's own movement is
                        // recorded by `finalize_card_movement`;
                        // record the under-card placements here
                        // so the 「…控え室に置かれたとき」
                        // watchers fire.
                        let Some(owner_player) = gs.try_resolve_target_player(&target) else {
                            return Err(format!(
                                "unresolvable target '{target}' — refusing (wrong-player guard)"
                            ));
                        };
                        let owner_id = owner_player.id.clone();
                        gs.record_under_card_recycling(
                            owner_id.as_str(),
                            &member_under,
                            &energy_under,
                            gs.activating_card,
                        );
                    }
                }

                if zone_enum == Some(ZoneId::Hand)
                    && (ZoneId::from_str(dest) == Some(ZoneId::Discard)
                        || ZoneId::from_str(dest) == Some(ZoneId::Waitroom))
                {
                    gs.mods.record_last_cost_discards(&moved);
                }
            }
            Some(ZoneId::Stage) => {
                let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                for &idx in &filtered_indices {
                    if idx < 3 && player.stage.stage[idx] != -1 {
                        self.selection.cards.push(player.stage.stage[idx]);
                    }
                }
            }
            Some(ZoneId::RevealedCards) => {
                for &idx in filtered_indices.iter().rev() {
                    if idx < gs.revealed_cards.len() {
                        let card_id = gs
                            .remove_revealed_at(idx)
                            .expect("index bounds checked above");
                        self.selection.cards.push(card_id);
                    }
                }
            }
            _ => return Err(format!("Unknown zone: {}", zone)),
        }

        // A move whose source selection was deferred to a choice recorded
        // `last_move_moved_any = Some(false)` back in `execute_move_cards`,
        // because `taken` was empty when the prompt was raised. The commit
        // happens HERE, once the player answers, so upgrade the flag now.
        // Without this, a following 「…したとき」 leg (e.g. the score payoff of
        // PL!HS-bp8-017-L after its hand→控え室 choice) is skipped by
        // `gate_sequential_consequence` even though the card really moved.
        // Only ever upgrade false→true: every early-return above is either a
        // rejection or another pending prompt, and those must keep the "no
        // move" verdict they already have.
        if !moved.is_empty() {
            self.carried.last_move_moved_any = Some(true);
            log::debug!(
                "[MOVE_CHOICE_COMMIT] moved={} cards, last_move_moved_any -> true",
                moved.len()
            );
        }

        for cid in &moved {
            gs.mods.clear_all_for_card(*cid);
            if !self.selection.cards.contains(cid) {
                self.selection.cards.push(*cid);
            }
            if !self.selection.moved_cards.contains(cid) {
                self.selection.moved_cards.push(*cid);
            }
        }

        let state_change = gs
            .ability_queue
            .current_entry()
            .and_then(|e| e.ability.effect.as_ref())
            .and_then(|ef| ef.filter().state_change.as_ref().map(|s| s.as_str()).map(|s| s.to_string()));
        if let Some(sc) = state_change {
            if sc == "wait" {
                for &cid in &moved {
                    gs.set_orientation(cid, "wait");
                }
            }
        }

        if !moved.is_empty() {
            let cause_cid = gs.activating_card;
            let cause_pid = gs
                .ability_queue
                .current_entry()
                .map(|e| e.player_id.clone())
                .unwrap_or_default();
            for &cid in &moved {
                if cid != -1 {
                    gs.push_movement_event(cid, zone, dest, cause_cid, &cause_pid, true);
                }
            }
        }
        Ok(())
    }

    /// Handle looked_at card selection: validate, move to destination, handle multi-select and remaining cards.
    // Q86 / Q122 / Rule 4.8.3: Finalize look-and-select selection
    //
    // After the user selects cards from looked_at_cards:
    //   1. Selected cards → destination (usually hand, via place_card_in_zone)
    //   2. Unselected cards → discard (if discard_remaining = true)
    //      or → deck bottom (if discard_remaining = false)
    //   3. Per-group constraint (max_per_group) enforced before moving
    //
    // Rule 4.8.3: When moving multiple cards from main deck, they are moved
    //   one at a time. Since these cards are already in looked_at_cards
    //   (not in the deck zone anymore), this rule doesn't apply here.
    //
    // Q86: After selected cards go to hand and remainder to discard, if
    //   the source deck is now empty, Rule 10.2.2.1 triggers at next
    //   check timing (refresh).
    //
    // Q122: If an effect looks at cards and puts them back on deck
    //   (rearrangement), the cards were never removed from the deck zone
    //   for refresh purposes, so no refresh occurs during the effect.
    pub fn handle_select_cards_looked_at(
        &mut self,
        gs: &mut GameState,
        indices: &[usize],
        ctx_destination: Option<String>,
        ctx_discard_remaining: Option<bool>,
    ) -> Result<(), String> {
        let target = self
            .in_flight.spawn_context
            .target
            .clone()
            .or_else(|| gs.entry_effect().and_then(|e| e.target.clone()))
            .unwrap_or_else(crate::ability::types::self_target);
        let select_action = self
            .owner.executing
            .as_ref()
            .and_then(|ef| ef.compound_branch().and_then(|c| c.select_action.clone()))
            .or_else(|| {
                gs.ability_queue
                    .current_entry()
                    .and_then(|e| e.ability.effect.as_ref())
                    .and_then(|ef| ef.compound_branch().and_then(|c| c.select_action.clone()))
            })
            .or_else(|| {
                self.owner.executing.as_ref().and_then(|ef| {
                    if ef.action == crate::ability::enums::ActionType::SelectCards {
                        Some(crate::Arc::new(ef.clone()))
                    } else {
                        None
                    }
                })
            });
        let current = self.owner.executing.as_ref();
        let remainder_dest = select_action
            .as_ref()
            .and_then(|sa| sa.filter().remainder_destination.as_deref())
            .or_else(|| current.and_then(|c| c.filter().remainder_destination.as_deref()))
            .map(str::to_string);
        log::debug!(
            "[LA_REMAINDER] selected_indices={:?} destination={:?}",
            indices,
            remainder_dest
        );
        // Whether the EFFECT TEXT explicitly says what happens to the
        // unselected remainder (e.g. 「残りを控え室に置く」). When it does NOT,
        // a fully-declined optional selection must return the cards to where
        // they were looked at from — not to the discard fallback.
        let explicit_discard = select_action
            .as_ref()
            .and_then(|sa| sa.filter().discard_remaining)
            .or_else(|| current.and_then(|c| c.filter().discard_remaining))
            .or(ctx_discard_remaining);
        let (destination, discard_remaining, placement_order) = (
            select_action
                .as_ref()
                .and_then(|sa| sa.destination.map(|s| s.to_string()))
                .or_else(|| current.and_then(|c| c.destination.map(|s| s.to_string())))
                .or(ctx_destination)
                .unwrap_or_else(|| ZoneId::Hand.to_str().to_string()),
            explicit_discard.unwrap_or(true),
            select_action
                .as_ref()
                .and_then(|sa| sa.filter().placement_order)
                .or_else(|| current.and_then(|c| c.filter().placement_order)),
        );

        if gs.looked_at_cards.is_empty() && !self.selection.cards.is_empty() {
            gs.looked_at_cards = self.selection.cards.iter().copied().collect();
        }

        log::debug!(
            "[LA_DEBUG] len={} indices={:?}",
            gs.looked_at_cards.len(),
            indices
        );
        log::debug!(
            "[LA_DEST_DBG] resolved_dest={:?} discard_remaining={:?} placement_order={:?}",
            destination, discard_remaining, placement_order
        );

        // Extract per-group constraint from execution context
        let max_per_group = match &self.in_flight.execution_context {
            ExecutionContext::LookAndSelect {
                step: LookAndSelectStep::Select { max_per_group, .. },
            } => *max_per_group,
            _ => None,
        };

        let looked_at = &mut gs.looked_at_cards;

        // Validate per-group constraint before removing cards.
        // Seeded from the cumulative tally so repeated one-at-a-time
        // answers cannot walk past the cap (idx 251 Mei per-group).
        if let Some(mpg) = max_per_group {
            let card_db = &gs.card_database;
            let mut group_counts: HashMap<String, u8> = HashMap::default();
            for (series, taken) in &self.carried.looked_at_taken_series {
                group_counts.insert(series.clone(), *taken);
            }
            for &idx in indices {
                if idx < looked_at.len() {
                    let cid = looked_at[idx];
                    if let Some(card) = card_db.get_card(cid) {
                        if !card.series.is_empty() {
                            let count = group_counts.entry(card.series.to_string()).or_insert(0);
                            *count += 1;
                            if *count > mpg {
                                return Err(format!(
                                    "Cannot select more than {} {} from the same series ({})",
                                    mpg, util::card_plural(mpg as usize), card.series
                                ));
                            }
                        }
                    }
                }
            }
        }

        let mut indices_sorted: Vec<usize> = indices.to_vec();
        indices_sorted.sort_by(|a, b| b.cmp(a));

        let mut selected_cards: Vec<i16> = Vec::new();
        for i in indices_sorted {
            if i < looked_at.len() {
                selected_cards.insert(0, looked_at.remove(i));
            }
        }

        {
            let card_db = &gs.card_database;
            let cost_limit = select_action.as_ref().and_then(|sa| sa.filter().cost_limit);
            let cost_limit_operator = select_action
                .as_ref()
                .and_then(|sa| sa.filter().cost_limit_operator.map(Operator::as_str));
            selected_cards.retain(|&cid| {
                util::card_matches_cost_limit_op(card_db, cid, cost_limit, cost_limit_operator)
            });
        }
        // AFTER the cost-limit retain: a card the filter rejects was never taken,
        // so it must not count against the printed cap.
        let selected_count = selected_cards.len();
        // Cumulative per-series tally for max_per_group re-prompts:
        // only cards actually taken (post-retain) count.
        if max_per_group.is_some() {
            let card_db = &gs.card_database;
            for &cid in &selected_cards {
                if let Some(card) = card_db.get_card(cid) {
                    if !card.series.is_empty() {
                        let key = card.series.to_string();
                        match self
                            .carried
                            .looked_at_taken_series
                            .iter_mut()
                            .find(|(s, _)| *s == key)
                        {
                            Some((_, n)) => *n = n.saturating_add(1),
                            None => self.carried.looked_at_taken_series.push((key, 1)),
                        }
                    }
                }
            }
        }
        // 「2枚まで」 bounds the TOTAL this look hands over across every repeated
        // answer. Measuring each answer on its own let a player who picked one card
        // at a time walk past the cap. Counted here (before any early return) so
        // every later path — including choice.rs's own re-prompt — sees one number.
        self.carried.looked_at_taken += selected_count;
        let cumulative_taken = self.carried.looked_at_taken;

        let remaining_cards: SmallVec<[i16; 8]> = core::mem::take(looked_at);

        let is_deck_dest = ZoneId::from_str(&destination) == Some(ZoneId::DeckTop)
            || ZoneId::from_str(&destination) == Some(ZoneId::Deck)
            || ZoneId::from_str(&destination) == Some(ZoneId::DeckBottom);
        let needs_order = is_deck_dest
            && placement_order == Some(PlacementOrder::AnyOrder)
            && selected_cards.len() > 1;

        if needs_order {
            gs.looked_at_cards = selected_cards.into();
            let dest_zone = if discard_remaining {
                ZoneId::Discard.to_str()
            } else {
                ZoneId::DeckBottom.to_str()
            };
            for card_id in remaining_cards {
                util::place_card_in_zone_checked(gs, &target, card_id, dest_zone, None, false, 1);
            }
            let card_count = gs.looked_at_cards.len();
            self.awaiting.choice = Some(Choice::SelectTarget {
                target: "order".to_string(),
                description: format!("Choose order for cards on deck ({} cards)", card_count),
                description_en: Some(format!(
                    "Choose order for cards on deck ({} cards)",
                    card_count
                )),
                description_ja: Some(format!("山札のカード順を選択（{}枚）", card_count)),
                allow_skip: false,
                options: None,
            });
            self.in_flight.execution_context = ExecutionContext::LookAndSelect {
                step: LookAndSelectStep::Finalize {
                    // Same reason as `maybe_prompt_deck_order`: the ordering
                    // handler needs the real slot, or 「デッキの下」 comes back out
                    // on top.
                    destination: ZoneId::from_str(&destination)
                        .map(|z| z.to_str())
                        .unwrap_or(ZoneId::Deck.to_str())
                        .to_string(),
                    source_zone: String::new(),
                },
            };
            return Ok(());
        }

        // ver.1.09 (LL-bp8-001-R＋ ab#0): 「公開し、このメンバーの下に置いて
        // もよい」 — the selected card must go under THE ACTIVATING MEMBER, not
        // under whatever slot `place_card_in_zone` falls back to (center).
        // `place_card_in_zone`'s `vacated_stage_area` is exactly the target
        // slot index for an `under_member` destination.
        let under_member_host = if destination == ZoneId::UnderMember.to_str() {
            let Some(host_player) = gs.try_resolve_target_player(&target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            gs.activating_card.and_then(|c| {
                host_player
                    .stage
                    .stage
                    .iter()
                    .position(|&id| id == c)
            })
        } else {
            None
        };
        let Some(player) = gs.try_resolve_target_player_mut(&target) else {
            return Err(format!(
                "unresolvable target '{target}' — refusing (wrong-player guard)"
            ));
        };
        // 「デッキの上からN番目に置く」— numeric deck position insert
        // (PositionInfo position "4" = 4th from the TOP = index N-1).
        // The effect context is gone at answer time, so also honor the
        // position captured when the optional looked_at choice was spawned.
        // The stash is consumed unconditionally so a stale value can never
        // leak into an unrelated later selection.
        let stashed_deck_pos = self.carried.looked_at_deck_position.take();
        let numeric_deck_pos = numeric_deck_position(
            select_action.as_deref(),
            current,
            stashed_deck_pos,
            &destination,
        );
        if let Some(n) = numeric_deck_pos {
            for &card_id in &selected_cards {
                let idx = (n - 1).min(player.main_deck.cards.len());
                player.main_deck.insert_at(idx, card_id);
                log::debug!(
                    "[LA_DECK_POS] inserted card {} at index {} ({}th from top)",
                    card_id, idx, n
                );
            }
        } else {
            for &card_id in &selected_cards {
                util::place_card_in_zone_checked(
                    gs,
                    &target,
                    card_id,
                    &destination,
                    under_member_host,
                    false,
                    1,
                );
            }
        }
        self.selection.moved_cards.extend(selected_cards.iter().copied());

        let any_number = select_action
            .as_ref()
            .and_then(|sa| sa.filter().any_number)
            .unwrap_or(false);
        let json_count = select_action.as_ref().and_then(|sa| sa.count).unwrap_or(1) as usize;
        // 「好きな枚数」 caps at the WHOLE look window: cards taken on earlier answers
        // plus what is still offered. Recomputing from this answer alone cut the cap
        // short as soon as a second answer arrived.
        let max_select = if any_number {
            cumulative_taken + remaining_cards.len()
        } else {
            json_count
        };
        let can_select_more = select_action
            .as_ref()
            .map(|sa| {
                sa.max.unwrap_or(false)
                    || sa.optional.unwrap_or(false)
                    || any_number
                    || json_count > cumulative_taken
            })
            .unwrap_or(false);

        // 「…3枚まで公開して手札に加えてもよい。残りを控え室に置く。」 — a
        // 「残り」 card is by definition one the filter REJECTS, so it is not
        // offerable again. Gating the re-prompt on `!remaining_cards.is_empty()`
        // therefore built a zero-option prompt the moment the eligible set ran
        // out, and the remainder was stranded rather than milled: see
        // `stranded_remainder_risk` in `cards/test_inventory.py`. Test
        // reachability on the ELIGIBLE set — which is also what bounds the
        // honest pick count.
        let remaining_indices: Vec<usize> = {
            let card_db = &gs.card_database;
            let filter = select_action
                .as_ref()
                .map(|sa| util::CardFilter::from_effect(sa));
            match filter {
                Some(ref f) if f.has_filter() => remaining_cards
                    .iter()
                    .enumerate()
                    .filter(|&(_, &cid)| f.matches(card_db, cid, false))
                    .map(|(i, _)| i)
                    .collect(),
                _ => (0..remaining_cards.len()).collect(),
            }
        };
        // Per-group cap: series already taken up to max_per_group in
        // earlier answers are no longer offerable.
        let remaining_indices: Vec<usize> = if let Some(mpg) = max_per_group {
            let card_db = &gs.card_database;
            remaining_indices
                .into_iter()
                .filter(|&i| {
                    let Some(cid) = remaining_cards.get(i) else {
                        return false;
                    };
                    let Some(card) = card_db.get_card(*cid) else {
                        return false;
                    };
                    if card.series.is_empty() {
                        return true;
                    }
                    let taken = self
                        .carried
                        .looked_at_taken_series
                        .iter()
                        .find(|(s, _)| *s == card.series.to_string())
                        .map(|(_, n)| *n)
                        .unwrap_or(0);
                    taken < mpg
                })
                .collect()
        } else {
            remaining_indices
        };

        if selected_count > 0
            && can_select_more
            && max_select > cumulative_taken
            && !remaining_indices.is_empty()
        {
            gs.looked_at_cards = remaining_cards.clone();
            let remaining_available = gs.looked_at_cards.len();
            // Never promise more picks than there are cards left that CAN be
            // picked. With no filter this is `remaining_available` as before.
            let remaining_selections =
                (max_select - cumulative_taken).min(remaining_indices.len());
            let description = format!(
                "Select up to {} more {} from the {} remaining looked-at {}",
                remaining_selections,
                util::card_plural(remaining_selections as usize),
                remaining_available,
                util::card_plural(remaining_available)
            );
            let description_ja = format!(
                "残りの見たカード{}枚から最大{}枚まで選択（スキップ可）",
                remaining_available, remaining_selections
            );
            log::debug!(
                "[LOOKED_AT_PROMPT] remaining dest=looked_at en={:?} ja={:?}",
                description, description_ja
            );
            self.awaiting.choice = Some(
                Choice::select_cards(
                    ZoneId::LookedAt.to_str(),
                    remaining_selections,
                    description,
                    true,
                )
                .description_ja(Some(description_ja))
                .card_type(
                    select_action
                        .as_ref()
                        .and_then(|sa| sa.filter().card_type.as_ref().map(|s| s.to_string())),
                )
                .cost_limit(
                    select_action.as_ref().and_then(|sa| sa.filter().cost_limit),
                    select_action
                        .as_ref()
                        .and_then(|sa| sa.filter().cost_limit_operator.map(|s| s.to_string())),
                )
                .group(
                    select_action
                        .as_ref()
                        .and_then(|sa| sa.filter().group_names.as_deref())
                        .and_then(|v| v.first().cloned()),
                )
                .characters(
                    select_action
                        .as_ref()
                        .and_then(|sa| sa.filter().characters.as_deref().cloned()),
                )
                .filtered_indices(Some(remaining_indices))
                .build(),
            );
            return Ok(());
        }

        // Optional move DECLINED outright (nothing selected, no explicit
        // remainder directive): the looked-at cards go back where they came
        // from. Rule 5.7 — 見る only informs; skipping 「置いてもよい」 must not
        // discard or reposition anything.
        if selected_cards.is_empty() && explicit_discard.is_none() && remainder_dest.is_none() {
            let origin = self
                .carried.looked_at_origin
                .clone()
                .unwrap_or_else(|| ZoneId::DeckTop.to_str().to_string());
            for &card_id in &remaining_cards {
                util::place_card_in_zone_checked(gs, &target, card_id, &origin, None, false, 1);
            }
            log::debug!(
                "[LA_SKIP_RETURN] {} {} returned to origin {}",
                remaining_cards.len(),
                util::card_plural(remaining_cards.len()),
                origin
            );
            gs.looked_at_cards.clear();
            self.awaiting.choice = None;
            return Ok(());
        }

        // If the effect specifies where the REMAINING (unselected) looked-at cards
        // go (e.g. "残りを好きな順番でデッキの下に置く" → deck_bottom), honor that.
        // Otherwise fall back to discard_remaining (discard) or deck top.
        if remainder_dest.as_deref() == Some("looked_at") {
            // Intermediate leg of a multi-destination look split (希 bp3-007):
            // leftovers stay in the pool for the NEXT select step.
            gs.looked_at_cards = remaining_cards;
            self.awaiting.choice = None;
            return Ok(());
        }
        let dest_zone = if let Some(rd) = remainder_dest {
            rd
        } else if discard_remaining {
            ZoneId::Discard.to_str().to_string()
        } else {
            ZoneId::DeckTop.to_str().to_string()
        };
        for &card_id in &remaining_cards {
            util::place_card_in_zone_checked(gs, &target, card_id, &dest_zone, None, false, 1);
        }
        if discard_remaining {
            // Track the discarded cards so each_time watchers (e.g. Hazuki Ren ab#1)
            // can react to them as a single batch discard event.
            self.finalize_card_movement(gs, &remaining_cards, &dest_zone, "deck_top", &None, None);
        }

        // Clear the stale looked_at choice now that all cards have been
        // processed (selected cards → hand, remaining → waitroom).
        // Without this, finalize_choice's should_preserve logic keeps the
        // original looked_at SelectCard alive through the followup_action
        // pending command, and resume_queue_with_choice re-stages it as a
        // spurious sub-choice prompt.
        self.awaiting.choice = None;

        Ok(())
    }

    /// Execute energy zone selection: optionally move cards to a destination.
    pub fn handle_energy_zone_selection(
        &mut self,
        gs: &mut GameState,
        indices: &[usize],
        count: usize,
        destination: Option<String>,
        validate_card: &mut impl FnMut(i16) -> bool,
    ) -> Result<(), String> {
        let Some(log_player) = gs.try_resolve_target_player("self") else {
            return Err(
                "unresolvable target 'self' — refusing (wrong-player guard)".to_string(),
            );
        };
        log::debug!(
            "[ENERGY_SEL] indices={:?} count={} dst={:?} zone_now={:?}",
            indices,
            count,
            destination,
            log_player.energy_zone.cards
        );
        if let Some(ref dst) = destination {
            let cids: Vec<i16> = {
                let Some(player) = gs.try_resolve_target_player_mut("self") else {
                    return Err(
                        "unresolvable target 'self' — refusing (wrong-player guard)"
                            .to_string(),
                    );
                };
                let mut removed = Vec::new();
                // High→low so earlier removals don't shift later indices.
                // remove_at adjusts the counter only for actually-active
                // cards (positional convention).
                for &i in indices.iter().rev() {
                    if i < player.energy_zone.cards.len()
                        && validate_card(player.energy_zone.cards[i])
                    {
                        if let Some(cid) = player.energy_zone.remove_at(i) {
                            removed.push(cid);
                        }
                    }
                }
                removed.reverse();
                removed
            };
            if dst == ZoneId::UnderMember.to_str() {
                if cids.is_empty() {
                    // Optional placement was skipped (allow_skip). Clear the
                    // pending conditional actions (そうした場合) so subsequent
                    // effects (e.g. draw / gain_resource) do not still fire.
                    gs.ability_queue.take_pending_actions();
                    if let Some(entry) = gs.ability_queue.current_entry_mut() {
                        entry.optional_cost_result = Some(false);
                    }
                } else {
                    self.place_energy_under_member_selected(gs, &cids);
                }
            } else {
                for &cid in &cids {
                    crate::ability::util::place_card_in_zone_checked(
                        gs, "self", cid, dst, None, false, 1,
                    );
                }
            }
            for &cid in &cids {
                gs.mods.clear_all_for_card(cid);
                gs.record_card_movement(cid);
            }
            self.selection.moved_cards = cids.into();
        } else {
            self.execute_selected_energy_zone_cards(gs, indices, count)?;
        }
        Ok(())
    }

    /// Place the tapped energy cards under the activating member (Rule 10.5.3).
    /// Used for the energy_zone → under_member placement choice. Falls back to
    /// the moved_cards / center / left / right slots when the activating card is
    /// not on stage. If the chosen slot has no member, energy goes to the energy
    /// deck (Rule 10.5.4).
    fn place_energy_under_member_selected(
        &mut self,
        gs: &mut GameState,
        cids: &[i16],
    ) {
        if cids.is_empty() {
            return;
        }
        // ver.1.09 (PL!N-bp8-001-P ab#0): 「このメンバーと…ほかの『虹ヶ咲』の
        // メンバー1人の下に…それぞれ1枚まで置く」. A `multiple_targets`
        // energy placement distributes one energy per host instead of stacking
        // every selected card under the activating member.
        let multiple_targets = gs
            .entry_effect()
            .map(|e| e.filter().multiple_targets.unwrap_or(false))
            .unwrap_or(false)
            || self
                .owner
                .executing
                .as_ref()
                .map(|e| e.filter().multiple_targets.unwrap_or(false))
                .unwrap_or(false);
        if multiple_targets {
            self.place_energy_under_distinct_members(gs, cids);
            return;
        }
        let Some(self_player) = gs.try_resolve_target_player("self") else {
            return;
        };
        let activating_pos =
            gs.activating_card.and_then(|c| self_player.stage.stage.iter().position(|&id| id == c));
        let Some(player) = gs.try_resolve_target_player_mut("self") else {
            return;
        };
        let target_index = if let Some(idx) = activating_pos {
            if player.stage.stage[idx] != -1 {
                idx
            } else {
                for &card in cids {
                    player.energy_deck.add_card(card);
                }
                return;
            }
        } else if let Some(idx) = self
            .selection.moved_cards
            .iter()
            .rev()
            .find_map(|&cid| player.stage.stage.iter().position(|&id| id == cid))
        {
            idx
        } else if player.stage.stage[1] != -1 {
            1
        } else if player.stage.stage[0] != -1 {
            0
        } else if player.stage.stage[2] != -1 {
            2
        } else {
            for &card in cids {
                player.energy_deck.add_card(card);
            }
            return;
        };
        if player.stage.stage[target_index] == -1 {
            for &card in cids {
                player.energy_deck.add_card(card);
            }
            return;
        }
        let area = util::pos_to_area(target_index);
        for &card in cids {
            player.stage.place_under_card(area, card);
        }
        // Record the placement as a movement event so energy-placement watcher
        // triggers (e.g. "エネルギーがメンバーの下に置かれたとき") fire.
        let cause_pid = gs
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_default();
        let cause_cid = gs.activating_card;
        for &card in cids {
            gs.push_movement_event(
                card,
                "energy_zone",
                "under_member",
                cause_cid,
                &cause_pid,
                true,
            );
        }
        gs.recalculate_constants();
        let pp = self.player_prefix(gs);
        let act_name = gs
            .activating_card
            .map(|c| self.card_name(c))
            .unwrap_or_default();
        gs.push_rule_log_fmt(format_args!(
            "{} {}: [[log_energy_under:n={}]]",
            pp, act_name, cids.len()
        ));
    }

    /// ver.1.09 / PL!N-bp8-001-P ab#0 — distribute the tapped energies ONE per
    /// host: first this member, then one other stage member matching the
    /// printed group (『虹ヶ咲』). 「それぞれ1枚まで」 is an upper bound, so a
    /// single selected card goes only under this member; with no eligible
    /// second host the extra cards return to the energy deck (rule 10.5.4),
    /// never stacked illegally.
    fn place_energy_under_distinct_members(
        &mut self,
        gs: &mut GameState,
        cids: &[i16],
    ) {
        let db = gs.card_database.clone();
        let groups: Vec<String> = gs
            .entry_effect()
            .and_then(|e| e.filter().group_names.as_deref())
            .map(|g| g.iter().map(|x| x.to_string()).collect())
            .unwrap_or_default();
        let Some(self_stage) = gs.try_resolve_target_player("self") else {
            return;
        };
        let this_idx = gs
            .activating_card
            .and_then(|c| self_stage.stage.stage.iter().position(|&id| id == c));
        let other_idx = (0..3).find(|&i| {
            Some(i) != this_idx
                && self_stage.stage.stage[i] != -1
                && (groups.is_empty()
                    || groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(
                            &db,
                            self_stage.stage.stage[i],
                            Some(g.as_str()),
                        )
                    }))
        });
        let hosts = [this_idx, other_idx];
        let Some(player) = gs.try_resolve_target_player_mut("self") else {
            return;
        };
        for (n, &card) in cids.iter().enumerate() {
            // 「それぞれ1枚まで」 is an upper bound PER HOST, so host n takes at
            // most one card. There is deliberately NO fallback to the first
            // host: with no second 『虹ヶ咲』 member the remaining cards return
            // to the energy deck rather than stacking two under this member.
            let slot = hosts
                .get(n)
                .copied()
                .flatten()
                .filter(|&i| player.stage.stage[i] != -1);
            match slot {
                Some(i) => {
                    let area = util::pos_to_area(i);
                    player.stage.place_under_card(area, card);
                }
                None => player.energy_deck.add_card(card),
            }
        }
        let cause_pid = gs
            .ability_queue
            .current_entry()
            .map(|e| e.player_id.clone())
            .unwrap_or_default();
        let cause_cid = gs.activating_card;
        for &card in cids {
            gs.push_movement_event(
                card,
                "energy_zone",
                "under_member",
                cause_cid,
                &cause_pid,
                true,
            );
        }
        gs.recalculate_constants();
    }

    /// Execute energy zone cards: move to wait state. Only actually-active
    /// cards move the counter (mark_waited is a no-op for already-waited);
    /// the wait mod write below stays idempotent.
    pub fn execute_selected_energy_zone_cards(
        &mut self,
        gs: &mut GameState,
        indices: &[usize],
        _count: usize,
    ) -> Result<(), String> {
        let Some(player) = gs.try_resolve_target_player_mut("self") else {
            return Err(
                "unresolvable target 'self' — refusing (wrong-player guard)".to_string(),
            );
        };
        // Snapshot the selected ids BEFORE rebuilding (positions shift).
        let to_mark: Vec<i16> = indices
            .iter()
            .filter_map(|&i| player.energy_zone.cards.get(i).copied())
            .collect();
        // Positional rebuild (duplicate-id safe): no id re-resolution.
        player.energy_zone.set_indices_waited(indices);
        for cid in to_mark {
            gs.mods.clear_all_for_card(cid);
            gs.set_orientation(cid, "wait");
        }
        Ok(())
    }


}
