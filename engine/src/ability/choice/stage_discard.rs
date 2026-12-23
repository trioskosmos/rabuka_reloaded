use super::*;

impl super::resolver::AbilityResolver {
    /// LiveCardZone effect path: move validated cards to the destination and
    /// accumulate them into `selected_cards` / recently-moved.
    pub(in crate::ability::choice) fn move_live_card_zone_cards(
        &mut self,
        gs: &mut GameState,
        ctx: &SelectionContext,
        target_player_id: &Option<String>,
        card_db: &crate::card::CardDatabase,
        validate_card: &mut impl FnMut(i16) -> bool,
    ) {
        // Neither of these needs to be an owned `String`. `target_player_id`
        // is a borrowed parameter and `ctx.destination` borrows the context,
        // so neither touches the game state; building `tgt` as a String here
        // was two heap allocations to satisfy a `&str` parameter. The fallback
        // reads `entry_destination`, which is now `&'static str` (every arm is
        // `ZoneId::to_str()`), so it borrows nothing from `gs` either — the
        // `Cow::Owned` + `to_string()` this used to need is gone.
        let tgt = target_player_id.as_deref().unwrap_or("self");
        let dst_str: Cow<'_, str> = match ctx.destination.as_deref() {
            Some(d) => Cow::Borrowed(d),
            None => Cow::Borrowed(gs.entry_destination().unwrap_or(ZoneId::Discard.to_str())),
        };
        let Some(player) = gs.try_resolve_target_player_mut(tgt) else {
            return;
        };
        let card_ids: Vec<i16> = ctx.mfi(&ctx.indices)
            .iter()
            .filter_map(|&i| player.live_card_zone.cards.get(i).copied())
            .filter(|&cid| validate_card(cid))
            .collect();
        let (moved, _, _) = util::move_cards(
            gs,
            tgt,
            &card_ids,
            ZoneId::LiveCardZone.to_str(),
            &dst_str,
            None,
            card_db,
        );
        if moved > 0 {
            for &cid in &card_ids {
                if !self.selection.cards.contains(&cid) {
                    self.selection.cards.push(cid);
                }
            }
            gs.set_recently_moved_batch(card_ids.into(), Some(ZoneId::LiveCardZone.to_str()));
        }
    }

    /// LiveCardZone select-action path: record the chosen cards in
    /// `selected_cards` WITHOUT removing them from the zone (peek semantics,
    /// matching the Stage/Discard select-action handlers). A downstream
    /// move step removes the card from its physical zone itself
    /// (`resolve_from_selected_cards` → `atomic_take_for_transfer`); a
    /// peek-only consumer (e.g. `PL!N-bp4-010-P`'s LiveStart choose-to-check
    /// + conditional heart gain) never moves it, so physically removing it
    /// here destroyed the card — conservation broke with found=0 whenever
    /// the conditional step declined (measured on 4 arena decks).
    pub(in crate::ability::choice) fn take_live_card_zone_selection(
        &mut self,
        gs: &mut GameState,
        ctx: &SelectionContext,
        target_player_id: &Option<String>,
    ) {
        let target = target_player_id
            .clone()
            .unwrap_or_else(|| "self".to_string());
        let Some(player) = gs.try_resolve_target_player_mut(&target) else {
            return;
        };
        let mapped_indices = ctx.mfi(&ctx.indices);
        for &i in mapped_indices.iter() {
            if i < player.live_card_zone.cards.len() {
                let cid = player.live_card_zone.cards[i];
                if !self.selection.cards.contains(&cid) {
                    self.selection.cards.push(cid);
                }
            }
        }
        log::debug!(
            "[LIVE_CARD_SELECTION] selected_cards={:?} peeked from live_card_zone (left in place)",
            self.selection.cards
        );
    }

    /// UnderMember effect path: move validated cards, accumulate movement, and
    /// re-prompt for any_number selections while cards remain. Returns true
    /// when a re-prompt was issued (caller must return early).
    pub(in crate::ability::choice) fn handle_under_member_zone(
        &mut self,
        gs: &mut GameState,
        ctx: &SelectionContext,
        target_player_id: &Option<String>,
        validate_card: &mut impl FnMut(i16) -> bool,
    ) -> Result<bool, String> {
        let edst = gs.entry_destination().map(|s| s.to_string());
        let dst_str = ctx
            .destination
            .clone()
            .or(edst)
            .unwrap_or_else(|| ZoneId::EnergyDeck.to_str().to_string());
        let tgt = target_player_id
            .clone()
            .unwrap_or_else(|| "self".to_string());
        // 「自分のステージにいるメンバー1人の下にあるエネルギーカードを、
        // 好きな枚数…」: the card picks ONE member. The first card of an answer
        // fixes it, and an answer may never name a card the prompt did not
        // offer (the 「好きな枚数」 re-prompt is already restricted to it).
        let (scoped_indices, scoped_host): (Vec<usize>, Option<i16>) = {
            let Some(player) = gs.try_resolve_target_player(&tgt) else {
                return Err(format!(
                    "unresolvable target '{tgt}' — refusing stage discard (wrong-player guard)"
                ));
            };
            let slot_of = |idx: usize| -> Option<usize> {
                let mut global = 0;
                for si in 0..3 {
                    let len = player.stage.under_cards[si].len();
                    if idx < global + len {
                        return Some(si);
                    }
                    global += len;
                }
                None
            };
            let mut allowed = ctx.indices.clone();
            // Mirror action generation: an EMPTY filtered_indices means "no
            // filter", not "nothing is selectable".
            if let Some(offered) = &ctx.filtered_indices {
                if !offered.is_empty() {
                    allowed.retain(|i| offered.contains(i));
                }
            }
            if let Some(&first) = allowed.first() {
                if let Some(slot) = slot_of(first) {
                    allowed.retain(|&i| slot_of(i) == Some(slot));
                }
            }
            let host = allowed
                .first()
                .and_then(|&i| slot_of(i))
                .map(|si| player.stage.stage[si])
                .filter(|&h| h != -1);
            (allowed, host)
        };
        let moved = self.move_from_under_member(
            gs,
            &scoped_indices,
            validate_card,
            &dst_str,
            &tgt,
        )?;
        if !moved.is_empty() {
            self.selection.moved_cards.extend(moved.iter().copied());
            // Accumulate across any_number re-prompts unconditionally
            // (same card ID can appear multiple times under a member).
            gs.accumulate_recently_moved(&moved);
        }
        // any_number re-prompt: after each selection, show remaining cards
        // Empty indices = player chose to stop selecting (skip).
        if ctx.indices.is_empty() {
            return Ok(false);
        }
        if ctx.count == 0 && ctx.allow_skip {
            let Some(player) = gs.try_resolve_target_player_mut(&tgt) else {
                return Err(format!("unresolvable target '{tgt}' — refusing stage discard (wrong-player guard)"));
            };
            let mut remaining_idxs: Vec<usize> = Vec::new();
            let mut global_idx = 0;
            for si in 0..3 {
                // Only what is left under the member this activation chose.
                let hosted = scoped_host.is_none_or(|h| player.stage.stage[si] == h);
                for &cid in &player.stage.under_cards[si] {
                    if hosted && validate_card(cid) {
                        remaining_idxs.push(global_idx);
                    }
                    global_idx += 1;
                }
            }
            if !remaining_idxs.is_empty() {
                self.awaiting.choice = Some(
                    Choice::select_cards(
                        ZoneId::UnderMember.to_str(),
                        0,
                        "Select more energy cards (or skip to finish)",
                        true,
                    )
                    .description_ja(Some(
                        "エネルギーカードをさらに選択（スキップで終了）".to_string(),
                    ))
                    .card_type(Some("energy_card".to_string()))
                    .target_player_id(Some(tgt.clone()))
                    .filtered_indices(Some(remaining_idxs))
                    .build(),
                );
                self.store_pending_choice(gs);
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(in crate::ability::choice) fn handle_stage_selection(
        &mut self,
        gs: &mut GameState,
        ctx: &SelectionContext,
        validate_card: &mut impl FnMut(i16) -> bool,
    ) -> Result<(), String> {
        if ctx.is_select_action {
            if ctx.indices.is_empty() {
                if self.carried.both_activation_pending_self {
                    // Both-activation self-half SKIP (idx298): drop only
                    // the self re-apply (pending[0]); the queued
                    // opponent half behind it must still run — the
                    // activator passed the single activation across.
                    self.carried.both_activation_pending_self = false;
                    let mut pending = gs.ability_queue.take_pending_actions();
                    if !pending.is_empty() {
                        pending.remove(0);
                    }
                    log::debug!(
                        "[CHOICE] both-activation self skip: dropped re-apply, {} pending remain",
                        pending.len()
                    );
                    gs.ability_queue.set_pending_actions(pending);
                } else {
                    gs.ability_queue.take_pending_actions();
                }
                self.selection.cards = SmallVec::new();
                // For under_member optional skip, mark no move
                if gs.ability_queue.current_entry().is_some_and(|e| {
                    e.ability.effect.as_ref().is_some_and(|eff| {
                        eff.source
                            .as_ref()
                            .is_some_and(|z| z.to_str() == "under_member")
                            || eff
                                .compound_branch()
                                .and_then(|c| c.primary_effect.as_ref())
                                .is_some_and(|pe| {
                                    pe.source
                                        .as_ref()
                                        .is_some_and(|z| z.to_str() == "under_member")
                                })
                    })
                }) {
                    self.carried.last_move_moved_any = Some(false);
                    self.selection.moved_cards.clear();
                    gs.clear_recently_moved_batch();
                }
            log::trace!("[CHOICE] stage selected: no selection, cleared pending commands");
            }
            let stage_indices = ctx.mfi(&ctx.indices);
            let stage_target = ctx.target_player_id.as_deref().unwrap_or("self");
            let Some(trace_player) = gs.try_resolve_target_player(stage_target) else {
                return Err(format!("unresolvable target '{stage_target}' — refusing stage selection (wrong-player guard)"));
            };
            log::trace!(
                "[CHOICE] stage index mapping: indices={:?} mapped={:?} filtered={:?} stage={:?}",
                ctx.indices,
                stage_indices,
                ctx.filtered_indices,
                trace_player.stage.stage
            );
            let Some(player) = gs.try_resolve_target_player_mut(stage_target) else {
                return Err(format!("unresolvable target '{stage_target}' — refusing stage selection (wrong-player guard)"));
            };
            let mut cards: Vec<i16> = Vec::new();
            for &idx in stage_indices.iter() {
                if idx < 3 && player.stage.stage[idx] != -1 {
                    let cid = player.stage.stage[idx];
                    if validate_card(cid) {
                        cards.push(cid);
                    } else {
                        log::debug!("[SELECT_STAGE] validate failed cid={} stage idx {}", cid, idx);
                    }
                } else {
                    log::debug!("[SELECT_STAGE] empty slot idx {}", idx);
                }
            }
            for &cid in &cards {
                if !self.selection.cards.contains(&cid) {
                    self.selection.cards.push(cid);
                }
            }
            // Dispatch on the DECLARED intent of this prompt. Every producer
            // of an is_select_action Stage choice declares one; there is no
            // guess-based fallback.
            log::debug!(
                "[CHOICE] source={:?} stage selection: intent={:?} mapped_indices={:?} cards={:?} effect_started={}",
                self.session.activating_card_id,
                self.awaiting.stage_select_intent,
                stage_indices,
                cards,
                gs.ability_queue
                    .current_entry()
                    .is_some_and(|e| e.effect_started)
            );
            match self.awaiting.stage_select_intent.take() {
                Some(crate::ability::types::StageSelectIntent::ChangeStateWait) => {
                    // Both-activation self-half prompt (idx298): a pick
                    // spends the combined activation budget so the
                    // queued opponent half no-ops; a skip leaves it free.
                    if self.carried.both_activation_pending_self {
                        self.carried.both_activation_pending_self = false;
                        if !cards.is_empty() {
                            self.carried.both_activation_spent = true;
                        }
                    }
                    if !cards.is_empty()
                        && gs
                            .ability_queue
                            .current_entry()
                            .is_some_and(|e| !e.effect_started)
                    {
                        for &cid in &cards {
                            gs.set_orientation(cid, "wait");
                            gs.last_cost_waited_members.push(cid);
                        }
                    }
                    // Effect phase: the stored ChangeState pending-action
                    // re-applies with wait-immunity filtering.
                }
                Some(crate::ability::types::StageSelectIntent::UnderMemberMove) => {
                    if !cards.is_empty() {
                        let entry_target = gs
                            .ability_queue
                            .current_entry()
                            .and_then(|e| e.ability.effect.as_ref())
                            .and_then(|eff| eff.target.as_deref())
                            .unwrap_or("self")
                            .to_string();
                        let mut moved: Vec<i16> = Vec::new();
                        // Drain budget stashed by the prompt producer
                        // (`resolve_from_under_member`): `None` = all (the
                        // 「すべてのエネルギーカード」 shape), `Some(n)` = a
                        // fixed-count clause. Falls back to all only when no
                        // prompt produced this resume.
                        let mut budget = self
                            .awaiting
                            .stage_select_drain_limit
                            .take()
                            .unwrap_or(None);
                        for &mid in &cards {
                            if budget == Some(0) {
                                break;
                            }
                            let position = {
                                let Some(member_player) = gs.try_resolve_target_player(&entry_target) else {
                                    return Err(format!("unresolvable target '{entry_target}' — refusing stage selection (wrong-player guard)"));
                                };
                                member_player
                                    .stage
                                    .stage
                                    .iter()
                                    .position(|&id| id == mid)
                            };
                            if let Some(idx) = position {
                                let mut m = crate::ability::effects::move_cards::drain_under_cards_to_energy_zone(
                                    gs, &entry_target, idx, budget,
                                );
                                if let Some(b) = budget.as_mut() {
                                    *b = b.saturating_sub(m.len());
                                }
                                moved.append(&mut m);
                            }
                        }
                        if !moved.is_empty() {
                            self.selection.moved_cards.extend(moved.iter().copied());
gs.set_recently_moved_batch(moved.clone().into(), Some("under_member"));
                            self.carried.last_move_moved_any = Some(true);
                        } else {
                            self.carried.last_move_moved_any = Some(false);
                        }
                        log::debug!(
                            "[UNDER_MEMBER_VIA_STAGE] moved {} energies for members {:?}",
                            moved.len(),
                            cards
                        );
                    }
                    return Ok(());
                }
                Some(crate::ability::types::StageSelectIntent::CollectTargets) => {
                    return Ok(());
                }
                Some(crate::ability::types::StageSelectIntent::PlaceEnergyDeckUnder) => {
                    if let Some(effect) = gs.entry_effect().cloned() {
                        let target = effect
                            .target
                            .as_deref()
                            .unwrap_or("self")
                            .to_string();
                        let count = effect.count.unwrap_or(1);
                        let mut placed = Vec::new();
                        {
                            let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                                return Err(format!("unresolvable target '{target}' — refusing stage selection (wrong-player guard)"));
                            };
                            if let Some(&member) = cards.first() {
                                if let Some(idx) =
                                    player.stage.stage.iter().position(|&id| id == member)
                                {
                                    let area = crate::ability::util::pos_to_area(idx);
                                    for _ in 0..count {
                                        if let Some(energy) = player.energy_deck.draw() {
                                            player.stage.place_under_card(area, energy);
                                            placed.push(energy);
                                        } else {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        if !placed.is_empty() {
                            let player_id = gs.try_resolve_target_player(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing stage selection (wrong-player guard)"))?.id.clone();
                            for &energy in &placed {
                                gs.push_movement_event(
                                    energy,
                                    "energy_deck",
                                    "under_member",
                                    cards.first().copied(),
                                    &player_id,
                                    false,
                                );
                            }
                            self.selection.moved_cards = placed.clone().into();
                            gs.set_recently_moved_batch(placed.into(), Some("under_member"));
                            gs.recalculate_constants();
                        }
                        self.clear_choice_state_and_resume(gs)?;
                    }
                    return Ok(());
                }
                None => {}
            }
        } else {
            let edst = gs.entry_destination().map(|s| s.to_string());
            let dst_str = ctx
                .destination
                .clone()
                .or(edst)
                .unwrap_or_else(|| ZoneId::Discard.to_string());
            let card_db = gs.card_database.clone();
            let tgt = ctx.target_player_id.as_deref().unwrap_or("self");
            let (valid_ids, owner_id, last_vacated) = {
                let player = gs.try_resolve_target_player_mut(tgt).ok_or_else(|| format!("unresolvable target '{tgt}' — refusing stage discard (wrong-player guard)"))?;
                let card_ids =
                    util::resolve_indices_to_ids(player, ZoneId::Stage.to_str(), &ctx.indices);
                let valid_ids: Vec<i16> = card_ids
                    .into_iter()
                    .filter(|&cid| validate_card(cid))
                    .collect();
                let mut last_vacated = None;
                for &cid in &valid_ids {
                    if let Some(pos) = player.stage.stage.iter().position(|&x| x == cid) {
                        last_vacated = Some(pos);
                    }
                }
                (valid_ids, player.id.clone(), last_vacated)
            };
            let (moved_count, member_under, energy_under) = util::move_cards(
                gs,
                tgt,
                &valid_ids,
                ZoneId::Stage.to_str(),
                &dst_str,
                None,
                &card_db,
            );
            if moved_count > 0 {
                if let Some(pos) = last_vacated {
                    gs.last_vacated_stage_area = Some(pos.u8_count());
                }
                self.selection.cards = valid_ids.clone().into();
                self.selection.moved_cards = valid_ids.clone().into();
                // Record the member's own movement
                // (stage -> destination). A discard
                // from the stage is a placement to
                // the waitroom (Discard and Waitroom
                // are the same zone here), so the
                // 「メンバーが控え室に置かれたとき」
                // watchers must fire. `effect_only`
                // follows the phase: a cost-phase
                // discard is not an effect, an
                // effect-phase discard is.
                let effect_only = gs
                    .ability_queue
                    .current_entry()
                    .is_some_and(|e| e.effect_started);
                for &cid in &valid_ids {
                    gs.push_movement_event(
                        cid,
                        ZoneId::Stage.to_str(),
                        &dst_str,
                        gs.activating_card,
                        owner_id.as_str(),
                        effect_only,
                    );
                }
                gs.set_recently_moved_batch(valid_ids.into(), Some("stage"));
            }
            // Rule 10.5.3-10.5.4: the under-cards of
            // every member discarded off the stage are
            // placed to the waitroom / energy deck.
            // Record those placements so the
            // 「…控え室に置かれたとき」 watchers fire.
            gs.record_under_card_recycling(
                owner_id.as_str(),
                &member_under,
                &energy_under,
                gs.activating_card,
            );
        }
        Ok(())
    }

    pub(in crate::ability::choice) fn filter_discard_by_budget(
        &self,
        gs: &GameState,
        ctx: &SelectionContext,
        waitroom_cards: &[i16],
    ) -> (Option<u8>, Vec<usize>) {
        let spent: u8 = self
            .selection.cards
            .iter()
            .filter_map(|&cid| gs.card_database.get_card(cid).and_then(|c| c.cost))
            .sum();
        let remaining_budget = ctx.cost_total.map(|tb| tb.saturating_sub(spent));
        let use_budget_filter = match ctx.cost_total_operator.as_deref() {
            Some(op) => op == "<=",
            None => ctx.cost_total.is_some(),
        };
        let all_idxs: Vec<usize> = if use_budget_filter {
            let rb = remaining_budget.unwrap_or(0);
            waitroom_cards
                .iter()
                .enumerate()
                .filter(|(_, &cid)| {
                    gs.card_database
                        .get_card(cid)
                        .and_then(|c| c.cost)
                        .unwrap_or(99)
                        <= rb
                })
                .map(|(idx, _)| idx)
                .collect()
        } else {
            (0..waitroom_cards.len()).collect()
        };
        (remaining_budget, all_idxs)
    }

    pub(in crate::ability::choice) fn handle_discard_selection(
        &mut self,
        gs: &mut GameState,
        ctx: &SelectionContext,
        context: &ExecutionContext,
        _validate_card: &mut impl FnMut(i16) -> bool,
    ) -> Result<(), String> {
        let mapped_indices = ctx.mfi(&ctx.indices);
        // 「3枚まで選び」 is a CEILING, not a quota: a player who picks fewer is
        // finished, not chased for the rest of `ctx.count`. The printed 「まで」 is
        // the `max` flag, and it lives on the queued select action — not on the
        // context, which only carries the numeric count.
        let printed_max = gs
            .ability_queue
            .current_entry()
            .and_then(|e| e.ability.effect.as_ref())
            .map(|ef| {
                // Single-effect shape: `compound.select_action`, or the effect itself.
                let c = ef.compound_branch();
                ef.max.unwrap_or(false)
                    || c.and_then(|c| c.select_action.as_ref())
                        .is_some_and(|sa| sa.max.unwrap_or(false))
                    // Sequential shape (「…選び、デッキの上に置く」 parses as
                    // select → move): the 「まで」 lives on the select STEP.
                    || c.and_then(|c| c.actions.as_ref())
                        .is_some_and(|steps| steps.iter().any(|a| a.max.unwrap_or(false)))
            })
            .unwrap_or(false);
        let picked_now = mapped_indices.len();
        log::debug!(
            "[SELECT_ANSWER] zone=discard select_action={} picked={} selected_so_far={} count={} max={} allow_skip={}",
            ctx.is_select_action,
            picked_now,
            self.selection.cards.len(),
            ctx.count,
            printed_max,
            ctx.allow_skip
        );
        if ctx.is_select_action {
            let target = ctx
                .target_player_id
                .as_deref()
                .unwrap_or("self")
                .to_string();
            let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                return Err(format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"));
            };
            let mut cards: Vec<i16> = Vec::new();
            for &i in mapped_indices.iter() {
                if i < player.waitroom.cards.len() {
                    let cid = player.waitroom.cards[i];
                    if !self.selection.cards.contains(&cid) {
                        self.selection.cards.push(cid);
                        cards.push(cid);
                    }
                }
            }
            let selected_so_far = self.selection.cards.len();
            // A 「3枚まで」 re-prompt is an OFFER, not a quota: the player may stop
            // after a partial pick. The re-prompt still appears (the remaining cards
            // are still legally selectable) — it just becomes skippable, which is
            // the difference between 「3枚まで」 (up to 3) and 「3枚必ず」 (exactly 3).
            let may_reprompt =
                ctx.count > 0 && !mapped_indices.is_empty() && selected_so_far < ctx.count;
            let skippable = ctx.allow_skip || printed_max;
            log::debug!(
                "[SELECT_REPROMPT] selected_so_far={} count={} max={} skip={} -> {}",
                selected_so_far,
                ctx.count,
                printed_max,
                skippable,
                if may_reprompt { "offer the rest" } else { "finalize" }
            );
            if may_reprompt {
                let remaining = ctx.count - selected_so_far;
                let waitroom_cards: Vec<i16> = {
                    let p = gs.try_resolve_target_player_mut(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"))?;
                    p.waitroom.cards.to_vec()
                };
                let mut filtered_idxs: Vec<usize> = (0..waitroom_cards.len())
                    .filter(|&i| !self.selection.cards.contains(&waitroom_cards[i]))
                    .collect();
                // Same remainder rule as the non-select branch: stay within
                // the original prompt's matching set (zone indices are
                // still current here — select-action picks are not moved yet).
                if let Some(fi) = &ctx.filtered_indices {
                    filtered_idxs.retain(|i| fi.contains(i));
                }
                let remaining_count = filtered_idxs.len();
                let fi = if filtered_idxs.is_empty() {
                    None
                } else {
                    Some(filtered_idxs)
                };
                let desc = format!(
                    "Select {} more card(s) from discard from {} remaining",
                    remaining, remaining_count
                );
                let desc_ja = format!(
                    "控え室から残り{}枚中さらに{}枚選択",
                    remaining_count, remaining
                );
                self.awaiting.choice = Some(
                    self.build_reprompt(
                        ctx,
                        ZoneId::Discard.to_str(),
                        remaining,
                        desc,
                        desc_ja,
                        skippable,
                        fi,
                        Some(target.clone()),
                        ctx.cost_total,
                        ctx.cost_total_operator.clone(),
                    )
                    .is_select_action(true)
                    .build(),
                );
                self.store_pending_choice(gs);
                return Ok(());
            }
            return self.finalize_choice(gs, context);
        } else {
            // An empty pick (index outside filtered_indices, or nothing mapped)
            // must never satisfy a MANDATORY (allow_skip=false) selection:
            // silently completing would skip the required move entirely
            // (Q123: 必ず手札に加える必要がある). Re-offer the SAME choice so
            // the player can pick legal targets.
            if mapped_indices.is_empty() && !ctx.allow_skip {
                let target = ctx
                    .target_player_id
                    .clone()
                    .unwrap_or_else(|| "self".to_string());
                self.awaiting.choice = Some(
                    self.build_reprompt(
                        ctx,
                        ZoneId::Discard.to_str(),
                        ctx.count,
                        format!(
                            "Select {} card(s) from the waiting room",
                            ctx.count
                        ),
                        format!("控え室から{}枚選択", ctx.count),
                        false,
                        None,
                        Some(target),
                        ctx.cost_total,
                        ctx.cost_total_operator.clone(),
                    )
                    .build(),
                );
                self.store_pending_choice(gs);
                return Ok(());
            }
            if !mapped_indices.is_empty() && ctx.count > 0 && mapped_indices.len() < ctx.count {
                let target = ctx
                    .target_player_id
                    .as_deref()
                    .unwrap_or("self")
                    .to_string();
                let waitroom_cards: Vec<i16> = {
                    let p = gs.try_resolve_target_player_mut(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"))?;
                    p.waitroom.cards.to_vec()
                };
                let mut filtered_idxs: Vec<usize> = Vec::new();
                if !self.selection.cards.is_empty() {
                    for (idx, cid) in waitroom_cards.iter().enumerate() {
                        if self.selection.cards.contains(cid) && !filtered_idxs.contains(&idx) {
                            filtered_idxs.push(idx);
                        }
                    }
                }
                let current_card_ids: Vec<i16> = mapped_indices
                    .iter()
                    .filter_map(|&idx| {
                        if idx < waitroom_cards.len() {
                            Some(waitroom_cards[idx])
                        } else {
                            None
                        }
                    })
                    .collect();
                // Original prompt's matching ids (pre-move snapshot): the
                // remainder re-prompts below must stay within this set.
                // filter_discard_by_budget only applies the cost budget, so
                // without the intersect a partial pick re-offers the whole
                // waitroom — including cards the print excludes (idx587
                // remainder offered members/μ's lives for an Aqours-live
                // 「2枚まで」 placement).
                let matching_ids: Vec<i16> = match &ctx.filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .filter_map(|&i| waitroom_cards.get(i).copied())
                        .collect(),
                    None => Vec::new(),
                };
                for &cid in &current_card_ids {
                    if !self.selection.cards.contains(&cid) {
                        self.selection.cards.push(cid);
                    }
                }
                self.execute_selected_cards_from_zone(
                    gs,
                    ZoneId::Discard.to_str(),
                    &mapped_indices,
                    ctx.card_type.as_deref(),
                    ctx.cost_limit,
                    ctx.cost_limit_operator.as_deref(),
                    ctx.cost_total,
                    ctx.cost_total_operator.as_deref(),
                    ctx.group.as_deref(),
                    ctx.characters.as_ref(),
                    ctx.target_player_id.as_deref(),
                )?;
                if self.in_flight.sub_choice_created {
                    self.in_flight.sub_choice_created = false;
                    let remaining = ctx.count.saturating_sub(mapped_indices.len());
                    if remaining > 0 {
                        let waitroom_cards: Vec<i16> = {
                            let p = gs.try_resolve_target_player_mut(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"))?;
                            p.waitroom.cards.to_vec()
                        };
                        let (remaining_budget, mut all_idxs) =
                            self.filter_discard_by_budget(gs, ctx, &waitroom_cards);
                        if ctx.filtered_indices.is_some() {
                            all_idxs.retain(|&i| {
                                waitroom_cards
                                    .get(i)
                                    .is_some_and(|cid| matching_ids.contains(cid))
                            });
                        }
                        if !all_idxs.is_empty() || ctx.allow_skip {
                            let desc = format!(
                                "Select {} more card(s) from discard{}",
                                remaining,
                                if ctx.allow_skip {
                                    " (or skip to finish)"
                                } else {
                                    ""
                                }
                            );
                            let desc_ja = format!(
                                "控え室からさらに{}枚選択{}",
                                remaining,
                                if ctx.allow_skip {
                                    "（スキップで終了）"
                                } else {
                                    ""
                                }
                            );
                            let fi = if all_idxs.is_empty() {
                                Some(vec![])
                            } else {
                                Some(all_idxs)
                            };
                            let reprompt = self
                                .build_reprompt(
                                    ctx,
                                    ZoneId::Discard.to_str(),
                                    remaining,
                                    desc,
                                    desc_ja,
                                    ctx.allow_skip,
                                    fi,
                                    Some(target),
                                    remaining_budget,
                                    Some("<=".to_string()),
                                )
                                .build();
        let pending = gs.ability_queue.take_pending_actions();
                            self.awaiting.reprompt = Some(reprompt);
                            gs.ability_queue.set_pending_actions(pending);
                        }
                    }
                    return Ok(());
                }
                let waitroom_cards: Vec<i16> = {
                    let p = gs.try_resolve_target_player_mut(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"))?;
                    p.waitroom.cards.to_vec()
                };
                let (remaining_budget, mut all_idxs) =
                    self.filter_discard_by_budget(gs, ctx, &waitroom_cards);
                if ctx.filtered_indices.is_some() {
                    all_idxs.retain(|&i| {
                        waitroom_cards
                            .get(i)
                            .is_some_and(|cid| matching_ids.contains(cid))
                    });
                }
                let remaining = ctx.count.saturating_sub(mapped_indices.len());
                let desc = format!(
                    "Select {} more card(s) from discard{}",
                    remaining,
                    if ctx.allow_skip {
                        " (or skip to finish)"
                    } else {
                        ""
                    }
                );
                let desc_ja = format!(
                    "控え室からさらに{}枚選択{}",
                    remaining,
                    if ctx.allow_skip {
                        "（スキップで終了）"
                    } else {
                        ""
                    }
                );
                let fi = if all_idxs.is_empty() {
                    Some(vec![])
                } else {
                    Some(all_idxs)
                };
                self.awaiting.choice = Some(
                    self.build_reprompt(
                        ctx,
                        ZoneId::Discard.to_str(),
                        remaining,
                        desc,
                        desc_ja,
                        ctx.allow_skip || printed_max,
                        fi,
                        Some(target),
                        remaining_budget,
                        Some("<=".to_string()),
                    )
                    .build(),
                );
                self.store_pending_choice(gs);
                return Ok(());
            }
            let target = ctx
                .target_player_id
                .as_deref()
                .unwrap_or("self")
                .to_string();
            let mut all_idxs: Vec<usize> = mapped_indices.to_vec();
            let prev_ids = self.selection.cards.clone();
            if !prev_ids.is_empty() {
                let waitroom_cards: Vec<i16> = {
                    let p = gs.try_resolve_target_player_mut(&target).ok_or_else(|| format!("unresolvable target '{target}' — refusing discard selection (wrong-player guard)"))?;
                    p.waitroom.cards.to_vec()
                };
                for (idx, cid) in waitroom_cards.iter().enumerate() {
                    if prev_ids.contains(cid) && !all_idxs.contains(&idx) {
                        all_idxs.push(idx);
                    }
                }
            }
            self.execute_selected_cards_from_zone(
                gs,
                ZoneId::Discard.to_str(),
                &all_idxs,
                ctx.card_type.as_deref(),
                ctx.cost_limit,
                ctx.cost_limit_operator.as_deref(),
                ctx.cost_total,
                ctx.cost_total_operator.as_deref(),
                ctx.group.as_deref(),
                ctx.characters.as_ref(),
                ctx.target_player_id.as_deref(),
            )?;
            self.selection.cards.clear();
            self.selection.chosen_names.clear();
            if self.in_flight.sub_choice_created {
                self.store_pending_choice(gs);
            }
        }
        self.handle_selection_epilogue(gs, context)
    }

    pub(in crate::ability::choice) fn handle_selection_epilogue(
        &mut self,
        gs: &mut GameState,
        context: &ExecutionContext,
    ) -> Result<(), String> {
        if gs.ability_queue.has_pending_actions() && self.awaiting.choice.is_none() {
            self.clear_choice_state(gs);
            return self.resume_pending_actions(gs);
        }
        self.finalize_choice(gs, context)
    }

}
