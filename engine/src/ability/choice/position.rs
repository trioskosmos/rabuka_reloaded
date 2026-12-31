use super::*;
use core::str::FromStr;

impl super::resolver::AbilityResolver {
    pub(in crate::ability::choice) fn handle_position_change_choice(
        &mut self,
        gs: &mut GameState,
        choice_card_no: Option<ChoiceRoute>,
        selected: &str,
    ) -> Result<(), String> {
        log::debug!(
            "[HPCC] entry: choice_card_no={:?} selected={} entry_effect={:?} activating={:?}",
            choice_card_no,
            selected,
            gs.entry_effect().map(|e| e.action),
            gs.activating_card
        );
        if selected == "skip" {
            self.carried.formation_plan.clear();
            // Clear pending actions so conditional-sequential sub-effects
            // (e.g. gain_resource gated by this position change) don't fire
            // when the player skips.
            gs.ability_queue.set_pending_actions(vec![]);
            self.clear_choice_state_and_resume(gs)?;
            self.in_flight.execution_context = ExecutionContext::None;
            return Ok(());
        }
        if let Some(effect) = gs.entry_effect().cloned() {
            let mut modified = effect.clone();
            let dest = match selected {
                "0" | "left" | "left_side" => "left",
                "1" | "center" => "center",
                "2" | "right" | "right_side" => "right",
                _ => selected
                    .split_once(':')
                    .map(|(_, pos)| pos)
                    .unwrap_or(selected),
            };
            let mut explicit_source_pos: Option<String> = None;
            if let Some(ChoiceRoute::PositionChange { target: route_target, source }) = choice_card_no.as_ref() {
                if route_target == "opponent"
                    && matches!(source, Some(PositionChangeSource::Front))
                {
                    if let Some(f) = modified.kind.as_mut().map(crate::Arc::make_mut) {
                        f.source_position = Some(selected.into());
                    }
                    let pc_ok =
                        self.execute_position_change_with_destination(gs, &modified, "front");
                    if let Err(ref e) = pc_ok {
                        log::debug!("Failed to execute position change: {}", e);
                    }
                    if pc_ok.is_ok() {
                        gs.trigger_auto_abilities_for_movement_current();
                    }
                    self.clear_choice_state_and_resume(gs)?;
                    return Ok(());
                } else {
                    modified.target = Some(route_target.clone().into());
                    match source {
                        Some(PositionChangeSource::Select) => {
                            // Check if the selected option encodes player info (e.g. "self:left",
                            // "opponent:center") — used when effect.target was null (any member).
                            if let Some((player_prefix, position)) = selected.split_once(':') {
                                modified.target = Some(player_prefix.into());
                                explicit_source_pos = Some(position.to_string());
                            } else {
                                explicit_source_pos = Some(dest.to_string());
                            }
                        }
                        Some(PositionChangeSource::Fixed(src)) => {
                            if super::util::stage_position_index(src).is_some() {
                                explicit_source_pos = Some(src.clone());
                            } else {
                                modified.set_target_member(Some(src.clone().into()));
                            }
                        }
                        Some(PositionChangeSource::CardId(id)) => {
                            let src = id.to_string();
                            if super::util::stage_position_index(&src).is_some() {
                                explicit_source_pos = Some(src);
                            } else {
                                modified.set_target_member(Some(src.into()));
                            }
                        }
                        Some(PositionChangeSource::Front) | None => {}
                    }
                }
            }
            let was_select = choice_card_no.as_ref().is_some_and(|ccn| ccn.is_position_change_select());
            if was_select {
                // The user just chose WHICH member to move (the source position).
                let target_str = modified
                    .target
                    .clone()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "self".to_string());
                self.clear_choice_meta(gs);
                self.awaiting.choice = None;
                // If the card fixes the destination (e.g. "…をセンターエリアにポジション
                // チェンジ" → position=center), use it directly — no destination choice.
                // Otherwise ask the player where to move the chosen member.
                let fixed_dest = modified.filter().position.as_deref()
                    .and_then(|p| p.get_position())
                    .map(|s| s.to_string());
                if let Some(fixed_dest) = fixed_dest {
                    // The selected source is `dest` (from the source-selection choice);
                    // move that member to the fixed destination.
                    if let Some(entry) = gs.ability_queue.current_entry_mut() {
                        entry.choice_card_no = Some(ChoiceRoute::position_change(
                            target_str.clone(),
                            Some(PositionChangeSource::Fixed(dest.to_string())),
                        ));
                    }
modified.destination = Some(ZoneId::from_source_str(dest));
                    if let Some(ref src_pos) = explicit_source_pos {
                        Self::apply_selected_position_change(gs, &modified, src_pos, &fixed_dest);
                    }
                    self.clear_choice_state_and_resume(gs)?;
                    return Ok(());
                }
                // Compute destinations directly — all positions except source
                // are valid (no group_names/exclude_self filtering for dest).
                let all_positions = ["left", "center", "right"];
                let valid_destinations: Vec<String> = all_positions
                    .iter()
                    .filter(|pos| **pos != dest)
                    .map(|pos| pos.to_string())
                    .collect();
                if valid_destinations.is_empty() {
                    self.clear_choice_state_and_resume(gs)?;
                    return Ok(());
                }
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.choice_card_no = Some(ChoiceRoute::position_change(
                        target_str.clone(),
                        Some(PositionChangeSource::Fixed(dest.to_string())),
                    ));
                }
                let from_label = match dest {
                    "left" | "left_side" => "Left",
                    "center" => "Center",
                    "right" | "right_side" => "Right",
                    _ => "?",
                };
                self.awaiting.choice = Some(Choice::SelectTarget {
                    target: "position|destination".to_string(),
                    description: format!(
                        "Choose destination for position change (currently at {})",
                        from_label
                    ),
                    description_en: Some(format!(
                        "Choose destination for position change (currently at {})",
                        from_label
                    )),
                    description_ja: Some(format!("移動先を選択（現在: {}）", from_label)),
                    allow_skip: false,
                    options: Some(valid_destinations),
                });
                self.store_pending_choice(gs);
                return Ok(());
            }

            // Formation change: store the assignment and either present the next
            // destination choice or finalize the batch once all members are set.
            if !self.carried.formation_plan.is_empty() {
                let target_card_id = choice_card_no
                    .as_ref()
                    .and_then(|ccn| ccn.position_change_card_id());
                // Resolve the plan slot THIS prompt belongs to. Prompts are
                // only issued for the first entry with an empty destination, and
                // the handler resolves back the same way (first EMPTY entry
                // whose member id matches). Prompts are issued in that same
                // first-empty order, so the round-trip is exact even when two
                // entries share a card id. The id-only fallback keeps
                // re-prompts of an already-assigned slot working.
                let entry_idx = target_card_id.and_then(|cid| {
                    self.carried
                        .formation_plan
                        .iter()
                        .position(|e| e.card_id == cid && e.dest.is_none())
                        .or_else(|| {
                            self.carried
                                .formation_plan
                                .iter()
                                .position(|e| e.card_id == cid)
                        })
                });
                if let Some(idx) = entry_idx {
                    self.carried.formation_plan[idx].dest = crate::zones::MemberArea::from_str(dest).ok();
                    let next = self
                        .carried
                        .formation_plan
                        .iter()
                        .position(|e| e.dest.is_none());
                    if let Some(next_idx) = next {
                        let next_cid = self.carried.formation_plan[next_idx].card_id;
                        let next_cname = self
                            .session.card_database
                            .get_card(next_cid)
                            .map(|c| c.name.to_string())
                            .unwrap_or_else(|| "member".to_string());
                        // Report the slot this entry actually occupies. An id
                        // lookup would report the first copy's area for every
                        // duplicate member.
                        let pos_name = crate::zones::MemberArea::from_index(
                            self.carried.formation_plan[next_idx].from as usize,
                        )
                        .map(|a| a.display_name())
                        .unwrap_or("?");
                        let valid_destinations =
                            self.compute_valid_position_destinations(gs, &effect, "self");
                        if valid_destinations.is_empty() {
                            self.finalize_formation_change(gs)?;
                            gs.trigger_auto_abilities_for_movement_current();
                            self.clear_choice_state_and_resume(gs)?;
                            return Ok(());
                        }
                        if let Some(entry) = gs.ability_queue.current_entry_mut() {
                            entry.choice_card_no = Some(ChoiceRoute::position_change(
                                "self",
                                Some(PositionChangeSource::CardId(next_cid)),
                            ));
                        }
                        self.awaiting.choice = Some(Choice::SelectTarget {
                            target: "position|destination".to_string(),
                            description: format!(
                                "Choose destination for {} (currently at {})",
                                next_cname, pos_name
                            ),
                            description_en: Some(format!(
                                "Choose destination for {} (currently at {})",
                                next_cname, pos_name
                            )),
                            description_ja: Some(format!(
                                "{}の移動先を選択（現在: {}）",
                                next_cname, pos_name
                            )),
                            allow_skip: effect.optional.unwrap_or(false),
                            options: Some(valid_destinations),
                        });
                        self.store_pending_choice(gs);
                        return Ok(());
                    } else {
                        // All members assigned — execute batch swap.
                        self.finalize_formation_change(gs)?;
                        gs.trigger_auto_abilities_for_movement_current();
                        self.clear_choice_state_and_resume(gs)?;
                        return Ok(());
                    }
                }
            }

            modified.destination = Some(ZoneId::from_source_str(dest));
            // Use explicit_source_pos if available (handles Choice/compound
            // effects where the effect's source_position is None).
            if let Some(ref src_pos) = explicit_source_pos {
                Self::apply_selected_position_change(gs, &modified, src_pos, dest);
            } else {
                if let Err(e) = self.execute_position_change_with_destination(gs, &modified, dest) {
                    log::debug!("Failed to execute position change: {}", e);
                } else {
                    gs.trigger_auto_abilities_for_movement_current();
                }
            }
            self.selection.area = None;
        }
        self.clear_choice_state_and_resume(gs)?;
        Ok(())
    }

    pub(in crate::ability::choice) fn apply_selected_position_change(
        gs: &mut GameState,
        effect: &AbilityEffect,
        source: &str,
        destination: &str,
    ) {
        let target = effect.target.as_deref().unwrap_or("self");
        let Some(player) = gs.try_resolve_target_player_mut(target) else {
            gs.trigger_auto_abilities_for_movement_current();
            return;
        };
        let src_idx = util::stage_position_index(source).unwrap_or(999);
        let dst_idx = util::stage_position_index(destination).unwrap_or(999);
        if src_idx != dst_idx && src_idx < 3 && dst_idx < 3 && player.stage.stage[src_idx] != -1 {
            let from = util::pos_to_area(src_idx);
            let to = util::pos_to_area(dst_idx);
            let tgt_id = player.stage.stage[dst_idx];
            let src_id = player.stage.stage[src_idx];
            if let Err(e) = player.stage.position_change(from, to) {
                log::debug!("Direct position change failed: {}", e);
            } else {
                gs.position_change_occurred_this_turn = true;
                // Record the same movement evidence the executor swap
                // paths record (position.rs swap: events BEFORE the
                // movement trigger scan): PositionChangeEvents plus
                // push_movement_event_typed (turn_movements/derived area view etc.).
                // Without either, area-move watchers on the MOVED
                // member (idx542 Ria moved by Dia's debut) never fire —
                // pce_match and tm_match both read these lists.
                let cause_cid = gs.activating_card;
                let mover_pid = gs
                    .ability_queue
                    .current_entry()
                    .map(|e| e.player_id.clone())
                    .unwrap_or_default();
                if src_id != -1 {
                    gs.position_change_events
                        .push(crate::types::PositionChangeEvent {
                            moved_card_id: src_id,
                            old_position: src_idx.u8_count(),
                            new_position: dst_idx.u8_count(),
                            cause_card_id: cause_cid,
                            cause_player_id: mover_pid.as_str().into(),
                            effect_only: true,
                        });
                }
                if tgt_id != -1 {
                    gs.position_change_events
                        .push(crate::types::PositionChangeEvent {
                            moved_card_id: tgt_id,
                            old_position: dst_idx.u8_count(),
                            new_position: src_idx.u8_count(),
                            cause_card_id: cause_cid,
                            cause_player_id: mover_pid.as_str().into(),
                            effect_only: true,
                        });
                }
                for &cid in &[src_id, tgt_id] {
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
                log::debug!(
                    "[APPLY_SELECTED_POS_CHANGE] src={} {}->{} tgt={} events recorded",
                    src_id,
                    src_idx,
                    dst_idx,
                    tgt_id
                );
            }
        }
        gs.trigger_auto_abilities_for_movement_current();
    }

    pub(in crate::ability::choice) fn apply_effect_modification<F>(
        &mut self,
        gs: &mut GameState,
        modifier: F,
    ) -> Result<(), String>
    where
        F: Fn(&mut AbilityEffect),
    {
        self.clear_choice_state(gs);
        if let Some(mut effect) = gs.entry_effect().cloned() {
            modifier(&mut effect);
            gs.ability_queue.set_pending_actions(vec![effect]);
        }
        self.resume_pending_actions(gs)?;
        Ok(())
    }

    pub(in crate::ability::choice) fn handle_primary_alternative(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        self.apply_effect_modification(gs, |effect| {
            let chosen: Option<&AbilityEffect> = if selected == "1"
                || selected == "alternative"
                || selected == "secondary"
            {
                effect.filter().alternative_effect.as_deref()
                    .or(effect.compound_branch().and_then(|c| c.primary_effect.as_deref()))
            } else {
                effect.compound_branch().and_then(|c| c.primary_effect.as_deref())
            };
            if let Some(sub_effect) = chosen {
                *effect = sub_effect.clone();
            }
        })
    }

    pub(in crate::ability::choice) fn handle_position_destination(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        if self.selection.cards.is_empty() {
            if let Some(&card_id) = gs.revealed_cost_cards.last() {
                self.selection.cards.push(card_id);
            }
        }
        // Check if we have a saved MoveCardsPosition context (card was already taken from source zone).
        // If so, place the card directly instead of re-running the entire effect which would fail
        // because the card is no longer in the source zone.
        let ctx = core::mem::replace(&mut self.in_flight.execution_context, ExecutionContext::None);
        match ctx {
            ExecutionContext::MoveCardsPosition {
                card_id,
                target,
                source_zone,
                ..
            } => {
                // Consume use_limit for optional effects BEFORE the mutable
                // player borrow, to avoid borrow conflicts with gs.
                let mut use_limit_key: Option<(i16, usize, u8)> = None;
                if selected != "skip" {
                    if let Some(entry) = gs.ability_queue.current_entry() {
                        let is_optional = entry
                            .ability
                            .effect
                            .as_ref()
                            .is_some_and(|e| e.optional.unwrap_or(false));
                        if is_optional && entry.ability.use_limit.is_some() {
                            if let Some(cid) = entry.card_id.or(gs.activating_card) {
                                use_limit_key = Some((cid, entry.ability_index, gs.turn_number));
                            }
                        }
                    }
                }
                let destination = selected;
                let card_db = self.card_db();
                let zone_prohibited = gs.zone_placement_prohibited(destination);
                // Batch park (PL!S-pb2-006-PP ab#0): a multi-card top/bottom
                // placement prompted once with the batch in looked_at_cards;
                // every card goes to the SAME end (printed: cannot split).
                // The player names the group top-to-bottom, so the segment
                // reads in named order at BOTH ends: deck_top inserts at 0
                // (place in reverse), deck_bottom appends (place forward).
                // Computed BEFORE the player borrow below, which would
                // otherwise conflict with the pool.
                let batch: Vec<i16> = {
                    let pool: Vec<i16> = gs.looked_at_cards.to_vec();
                    if pool.len() > 1 && pool.contains(&card_id) {
                        gs.looked_at_cards.clear();
                        pool
                    } else {
                        vec![card_id]
                    }
                };
                log::debug!(
                    "[DECK_TOP_BOTTOM_BATCH] card_id={} batch={:?} dest={}",
                    card_id,
                    batch,
                    destination
                );
                let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                    return Err(format!("unresolvable target '{target}' — refusing position destination (wrong-player guard)"));
                };
                // Player chose to skip — card stays in waitroom, no-op.
                if destination == "skip" {
                    if ABILITY_DEBUG.load(Ordering::Relaxed) {
                        log::debug!("[DECK_DIAG] skip — card stays in waitroom");
                    }
                    // Mark optional as skipped so the RWC handler doesn't record use_limit.
                    if let Some(entry) = gs.ability_queue.current_entry_mut() {
                        entry.optional_cost_result = Some(false);
                    }
                    self.clear_choice_state(gs);
                    return self.resume_pending_actions(gs);
                }
                if ABILITY_DEBUG.load(Ordering::Relaxed) {
                    log::debug!("[DECK_DIAG] handle_position_destination ctx=MoveCardsPosition card_id={} dest={} src={}", card_id, destination, source_zone);
                }
                // Remove card from source zone first, then place in destination.
                // The card was left in place when the deck_top_or_bottom choice was created.
                let src_is_hand = source_zone == ZoneId::Hand.to_str();
                let bottom_first =
                    ZoneId::from_str(destination) == Some(ZoneId::DeckBottom);
                let ordered: Vec<i16> = if bottom_first {
                    batch.clone()
                } else if destination == "deck_top" || destination == "deck" {
                    batch.iter().rev().copied().collect()
                } else {
                    batch.clone()
                };
                log::debug!(
                    "[DECK_TOP_BOTTOM_BATCH] destination={} placement_order={:?}",
                    destination,
                    ordered
                );
                for &cid in &ordered {
                    if source_zone == ZoneId::Discard.to_str()
                        || source_zone == ZoneId::Waitroom.to_str()
                        || source_zone == "those_cards"
                    {
                        if ABILITY_DEBUG.load(Ordering::Relaxed) {
                            log::debug!(
                                "[DECK_DIAG] waitroom before retain={:?} removing card_id={}",
                                player.waitroom.cards,
                                cid
                            );
                        }
                        let before = player.waitroom.cards.len();
                        player.waitroom.retain_cards(|c| *c != cid);
                        if ABILITY_DEBUG.load(Ordering::Relaxed) {
                            log::debug!(
                                "[DECK_DIAG] waitroom after retain={:?} ({} -> {})",
                                player.waitroom.cards,
                                before,
                                player.waitroom.cards.len()
                            );
                        }
                    } else if src_is_hand {
                        if ABILITY_DEBUG.load(Ordering::Relaxed) {
                            log::debug!(
                                "[DECK_DIAG] hand before retain={:?} removing card_id={}",
                                player.hand.cards,
                                cid
                            );
                        }
                        player.hand.retain_cards(|c| *c != cid);
                    }
                    crate::ability::util::place_card_in_zone_checked_player(
                        &mut *player,
                        cid,
                        destination,
                        &card_db,
                        zone_prohibited,
                        None,
                        false,
                        1,
                    );
                }
                if ABILITY_DEBUG.load(Ordering::Relaxed) {
                    log::debug!(
                        "[DECK_DIAG] deck len={} first={:?} last={:?}",
                        player.main_deck.cards.len(),
                        player.main_deck.cards.first(),
                        player.main_deck.cards.last()
                    );
                }
                if batch.len() > 1 {
                    for &cid in &batch {
                        if !self.selection.moved_cards.contains(&cid) {
                            self.selection.moved_cards.push(cid);
                        }
                    }
                    gs.set_recently_moved_batch(
                        batch.clone().into(),
                        if source_zone.is_empty() {
                            None
                        } else {
                            Some(source_zone.as_str())
                        },
                    );
                }
                // The player chose to place the card — insert use_limit key
                // after the player borrow is done (avoid conflicts with gs).
                if let Some(key) = use_limit_key {
                    gs.record_ability_use(key);
                    if ABILITY_DEBUG.load(Ordering::Relaxed) {
                        log::debug!("[DECK_DIAG] recorded use_limit for optional effect");
                    }
                }
                self.clear_choice_state(gs);
                self.resume_pending_actions(gs)
            }
            _ => {
                // Fall back to effect modification for non-card-specific position choices
                // (e.g. stage position selection).
                self.apply_effect_modification(gs, |effect| {
                    effect.destination = Some(ZoneId::from_source_str(selected));
                })
            }
        }
    }

    pub(in crate::ability::choice) fn handle_double_baton_touch(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        if selected == "skip" {
            self.clear_choice_state(gs);
            return Ok(());
        }
        // selected is "left,center" or "left,right" or "center,right"
        let areas: Vec<&str> = selected.split(',').collect();
        if areas.len() != 2 {
            self.clear_choice_state(gs);
            return Err(format!("Invalid double baton selection: {}", selected));
        }
        let area_from_name = |name: &str| -> usize {
            match name {
                "left" => 0,
                "center" => 1,
                "right" => 2,
                _ => 999,
            }
        };
        let idx1 = area_from_name(areas[0]);
        let idx2 = area_from_name(areas[1]);
        if idx1 > 2 || idx2 > 2 {
            self.clear_choice_state(gs);
            return Err(format!(
                "Invalid area in double baton selection: {}",
                selected
            ));
        }
        // Resolve the SEAT the choice belongs to - never a hardcoded player1.
        // The queue entry names the acting player; its id may be canonical
        // ("p1"/"p2") or a custom string, so match the players' own ids first.
        let seat: Option<u8> = gs.ability_queue.current_entry().and_then(|e| {
            if e.player_id.as_str() == gs.player1.id.as_str() {
                Some(0)
            } else if e.player_id.as_str() == gs.player2.id.as_str() {
                Some(1)
            } else {
                e.player_id.seat().map(|s| s.index())
            }
        });
        let Some(seat) = seat else {
            self.clear_choice_state(gs);
            return Err("double baton touch: no resolvable acting seat".to_string());
        };
        // The arriving card is the one whose ability is resolving - not "the
        // first non-empty stage slot", which is an untouched member whenever
        // slot 0 is occupied.
        let arriving = gs.activating_card;
        let mut replaced_ids: Vec<i16> = Vec::new();
        let acting_id = {
            let p = gs.seat_player_mut(seat);
            for idx in [idx1, idx2] {
                if p.stage.stage[idx] != -1 {
                    let old_id = p.stage.stage[idx];
                    p.waitroom.add_card(old_id);
                    replaced_ids.push(old_id);
                    p.stage.set_slot(idx, -1);
                    // Rule 9.6.2.1.2.1: Card left stage, clean up tracking
                    // (member-based, not area-based).
                    p.deployed_this_turn.retain(|id| *id != old_id);
                }
            }
            p.id.clone()
        };
        // NOTE: record_baton_touch is called TWICE deliberately — this matches the
        // canonical double-baton path in phases.rs ("Record 2 baton touches"), which
        // also records 2. Do NOT "fix" this into a single call.
        gs.record_baton_touch(&acting_id, arriving);
        gs.record_baton_touch(&acting_id, arriving);
        if let Some(arriving_id) = arriving {
            gs.record_baton_touch_arrival(arriving_id, &replaced_ids);
        }
        // Place the activating card (Sumire) in the player's chosen placement area.
        // The play_baton_touch constant ability fires after PlayMemberToStage has already
        // placed the card, so at this point the card is already on stage. If this is triggered
        // as a standalone ability (non-PlayMemberToStage path), we need to move the card.
        // For now, the baton touch replacements and lock are recorded so debut abilities
        // see baton_touch_count > 0 and can trigger correctly.
        self.clear_choice_state(gs);
        self.resume_pending_actions(gs)
    }

    pub(in crate::ability::choice) fn handle_conditional_optional(
        &mut self,
        gs: &mut GameState,
        selected: &str,
    ) -> Result<(), String> {
        // Safety timeout: a runaway optional-cost re-trigger loop (see the
        // each_time watcher fix) must abort rather than hang forever.
        // Counted PER QUEUE ENTRY (card + ability index): the counter resets
        // whenever resolution moves to a different ability, so long batch or
        // arena runs can no longer accumulate toward the cap across games and
        // silently clear an unrelated game's queue.
        use crate::compat::atomic::AtomicU32;
        use core::sync::atomic::Ordering;
        static CHOICE_CALLS: AtomicU32 = AtomicU32::new(0);
        static LAST_CARD: AtomicU32 = AtomicU32::new(u32::MAX);
        static LAST_ABILITY: AtomicU32 = AtomicU32::new(u32::MAX);
        let entry = gs.ability_queue.current_entry();
        let key_card = u32::try_from(
            entry
                .and_then(|e| e.card_id)
                .map_or(-1, i32::from),
        )
        .unwrap_or(u32::MAX);
        let key_ability = entry
            .map(|e| e.ability_index.u32_count())
            .unwrap_or(u32::MAX);
        if LAST_CARD.load(Ordering::Relaxed) != key_card
            || LAST_ABILITY.load(Ordering::Relaxed) != key_ability
        {
            CHOICE_CALLS.store(0, Ordering::Relaxed);
            LAST_CARD.store(key_card, Ordering::Relaxed);
            LAST_ABILITY.store(key_ability, Ordering::Relaxed);
        }
        if CHOICE_CALLS.fetch_add(1, Ordering::Relaxed) > 200_000 {
            log::error!(
                "[CHOICE_TIMEOUT] exceeded 200k conditional-optional resolutions for one ability; aborting"
            );
            gs.ability_queue.clear();
            return Ok(());
        }
        // Read before clear_choice_state since it nullifies conditional_choice.
        let entry_eff = gs.entry_effect().cloned();
        let cond_choice = gs.entry_conditional_choice();
        let chose_yes = selected == "1" || selected == "yes";
        self.clear_choice_state(gs);

        // Set choice_card_no and optional_cost_result AFTER clear_choice_state
        // which would otherwise erase them.
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.choice_card_no = Some(crate::ability::types::ChoiceRoute::OptionalCost);
            entry.optional_cost_result = Some(chose_yes);
        }

        // Prefer cond_choice (the sub-effect with optional_action/conditional_action)
        // over entry_eff (which may return a parent sequential effect lacking these fields).
        let effect = cond_choice
            .and_then(|cc| match cc {
                ConditionalChoice::Effect(e) => Some(e),
                _ => None,
            })
            .or(entry_eff);
        if let Some(effect) = effect {
            let is_negation = effect
                .compound_branch()
                .and_then(|c| c.conditional_negation)
                .unwrap_or(false);
            if chose_yes && !is_negation {
                if let Some(optional) = effect
                    .compound_branch()
                    .and_then(|c| c.optional_action.as_ref())
                {
                    if optional.action == ActionType::PayEnergy {
                        let mut payment_arc = optional.clone();
                        let payment = crate::Arc::make_mut(&mut payment_arc);
                        payment.set_optional(Some(false));
                        log::debug!(
                            "[CONDITIONAL_OPTIONAL] source={:?} action=pay_energy energy={:?} target={:?}",
                            self.session.activating_card_id,
                            payment.filter().energy_count,
                            payment.target
                        );
                        self.execute_effect(gs, &payment)?;
                    }
                }
            }
            if chose_yes {
                if let Some(entry) = gs.ability_queue.current_entry() {
                    if let Some(cid) = entry.card_id {
                        let turn = gs.turn_number;
                        // Record the use against the ability ACTUALLY being resolved
                        // (entry.ability_index), not the first ability on the card with a
                        // use_limit. Recording the wrong ability (e.g. the parent's ab#0
                        // instead of this each_time ab#1) leaves the real ability unmarked
                        // as used, so a later movement re-trigger re-queues it forever.
                        let key = (cid, entry.ability_index, turn);
                        gs.record_ability_use(key);
                    }
                }
            }
            let cmd =
                super::compound::conditional::route_conditional_branch(&effect, chose_yes, is_negation);
            log::debug!(
                "[CONDITION] source={:?} action={} answer={:?} accepted={} negation={} branch={} next_action={:?}",
                self.session.activating_card_id, effect.action, selected, chose_yes, is_negation,
                if cmd.is_none() { "none" } else if chose_yes && is_negation { "optional" } else { "conditional" },
                cmd.as_ref().map(|a| a.action)
            );
            // The player accepted the optional placement. Arm the gate so the
            // trailing "そうしたとき" consequence only fires if the placement
            // actually moved a card. Any optional move that auto-skips (e.g. a
            // group with no card in discard) clears it, suppressing the draw —
            // Q118 "それぞれ1枚ずつ…置いてもよい。そうしたとき" is all-or-nothing.
            if chose_yes && !is_negation {
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.optional_moves_all_moved = Some(true);
                }
            }
            if let Some(cmd) = cmd {
                gs.ability_queue.set_pending_actions(vec![(*cmd).clone()]);
            }
        }
        self.resume_pending_actions(gs)?;
        Ok(())
    }

}
