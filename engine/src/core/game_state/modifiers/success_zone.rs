//! Success-zone constant evaluation and application.
//!
//! Split out of `modifiers.rs` (C6): the success-zone scan and its effect
//! application are one responsibility and were the tail of the file.

use super::*;

impl GameState {
    /// Evaluate all constant (常時) abilities on cards in the success_live_card_zone.
    /// Handles the following action types:
    ///   - modify_required_hearts: heart requirement reductions (existing behavior)
    ///   - gain_resource(blade): blade grants to stage members
    ///   - gain_resource(heart): heart grants to stage members
    ///   - modify_score: score bonuses to live cards
    ///   - sequential: recurses into sub-actions
    ///
    /// Uses a clear-and-re-evaluate pattern to ensure as_long_as semantics: when a
    /// card leaves the success zone, its modifier is not re-applied.
    /// Evaluate all constant (常時) abilities on cards in the success_live_card_zone.
    /// Used during the live flow (victory determination and live success triggering).
    /// Clears need_heart_modifiers first, then delegates to
    /// evaluate_success_zone_constant_modifiers for the tracked bonuses.
    pub fn evaluate_success_zone_constant_abilities(&mut self) {
        crate::core::runtime_flags::trace_recompute(self, "recalc_sz_enter");
        self.mods.clear_need_heart_modifiers();
        self.evaluate_success_zone_constant_modifiers();
        crate::core::runtime_flags::trace_recompute(self, "recalc_sz_exit");
    }

    /// Restore performance-time need_heart_modifiers that were cleared by
    /// evaluate_success_zone_constant_abilities. This preserves modifications
    /// from live_start triggers and other non-constant sources, ensuring
    /// should_trigger_live_success uses the correct requirements.
    ///
    /// Single source of truth shared by the victory-determination flow
    /// (turn/live.rs) and live-success triggering (turn/triggers.rs).
    pub fn restore_performance_need_heart_modifiers(&mut self) {
        
        // IMPORTANT: deduplicate (cid,color) pairs — the same global modifier
        // may appear in multiple players' snapshots, causing double-counting.
        let mut restored: HashSet<(i16, crate::card::HeartColor)> = HashSet::default();
        for snap in &self.performance_snapshots {
            for &(cid, color, ref entry) in &snap.performance_need_heart_modifiers {
                if !restored.insert((cid, color)) {
                    continue;
                }
                let target = self
                    .mods
                    .need_heart_modifiers
                    .entry(cid)
                    .or_default()
                    .entry(color)
                    .or_default();
                if entry.set != 0 && target.set == 0 {
                    target.set = entry.set;
                }
                target.additive = target.additive.saturating_add(entry.additive);
            }
        }
    }

    /// Apply the heart increases that 登場 abilities dated
    /// 「相手のライブ開始時」 parked when they resolved.
    ///
    /// Called at the TOP of every live-start scan, before any live-start
    /// ability is evaluated, so both the 「1枚」 selection and any ability
    /// that reads a live card's requirements see the penalty. Entries for
    /// other players stay queued for their own live start.
    pub fn apply_pending_live_start_heart_mods(&mut self, player_id: &str) {
        if self.pending_opponent_live_start_heart_mods.is_empty() {
            return;
        }
        let mut due = SmallVec::<[PendingOpponentLiveStartHeartMod; 2]>::new();
        let mut i = 0;
        while i < self.pending_opponent_live_start_heart_mods.len() {
            if self.pending_opponent_live_start_heart_mods[i].player_id.as_str() == player_id {
                due.push(self.pending_opponent_live_start_heart_mods.remove(i));
            } else {
                i += 1;
            }
        }
        if due.is_empty() {
            return;
        }

        for pending in due {
            let card_ids: SmallVec<[i16; 2]> = {
                let player = if player_id == self.player1.id {
                    &self.player1
                } else {
                    &self.player2
                };
                let take = pending.card_count.map_or(usize::MAX, |n| n as usize);
                player
                    .live_card_zone
                    .cards
                    .iter()
                    .copied()
                    .take(take)
                    .collect()
            };
            if card_ids.is_empty() {
                log::debug!(
                    "[DEFERRED_HEART_MOD] player={} has no live card at its live start",
                    player_id
                );
                continue;
            }
            let delta = pending.value as i16;
            for hc in &pending.colors {
                let color = crate::card::parse_heart_color(hc);
                for &card_id in &card_ids {
                    self.mods.add_need_heart_modifier(card_id, color, delta);
                    self.record_ability_application(
                        pending.source_card_id,
                        pending.effect_text.clone(),
                        "need_heart_mod",
                        card_id,
                        Some(color.index().u8_count()),
                        delta,
                    );
                }
            }
            self.push_rule_log_fmt(format_args!(
                "{}: [[log_required_hearts_std:op=increase,value={}]] (deferred to live start)",
                player_id, pending.value
            ));
            log::debug!(
                "[DEFERRED_HEART_MOD] applied player={} value={} colors={:?} cards={:?}",
                player_id,
                pending.value,
                pending.colors,
                card_ids
            );
        }
    }

    /// Evaluate constant abilities on success zone cards for tracked bonuses
    /// (blade, heart, score). Does NOT touch need_heart_modifiers.
    /// Called from recalculate_constants on every state change, and from
    /// evaluate_success_zone_constant_abilities during the live flow.
    pub fn evaluate_success_zone_constant_modifiers(&mut self) {
        use crate::ability::condition::ConditionContext;

        if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
            log::trace!(
                "[CONSTANT_RECALC] success-zone cards: p1={:?} p2={:?}",
                self.player1.success_live_card_zone.cards,
                self.player2.success_live_card_zone.cards
            );
        }

        // ── Clear previously-applied success zone bonuses ──
        let old_sz_blade = core::mem::take(&mut self.mods.success_zone_blade_bonuses);
        for (cid, val) in &old_sz_blade {
            self.mods.remove_blade_modifier(*cid, *val);
        }
        let old_sz_heart = core::mem::take(&mut self.mods.success_zone_heart_bonuses);
        for (cid, cols) in &old_sz_heart {
            for (color_str, delta) in cols {
                let hc = crate::card::parse_heart_color(color_str);
                self.mods.remove_heart_modifier(*cid, hc, *delta);
            }
        }
        let old_sz_score = core::mem::take(&mut self.mods.success_zone_score_bonuses);
        for (cid, val) in &old_sz_score {
            self.mods.remove_score_modifier(*cid, *val);
        }
        // Source attribution is rebuilt from scratch alongside the bonuses.
        self.mods.success_zone_blade_sources.clear();
        self.mods.success_zone_heart_sources.clear();
        self.mods.success_zone_score_sources.clear();
        // The live-total channel ('ライブの合計スコアを＋１') is the fourth
        // success-zone bonus: subtract exactly what the previous pass added so a
        // repeated evaluation (victory determination, then each player's
        // live-success scan) stays at +N instead of stacking a fresh copy.
        let old_p1_total = self.mods.p1_success_zone_total_score_bonus;
        let old_p2_total = self.mods.p2_success_zone_total_score_bonus;
        if old_p1_total != 0 || old_p2_total != 0 {
            self.mods.add_constant_total_score_bonus(true, -old_p1_total);
            self.mods.add_constant_total_score_bonus(false, -old_p2_total);
            self.mods.p1_success_zone_total_score_bonus = 0;
            self.mods.p2_success_zone_total_score_bonus = 0;
        }

        // Track non-stackable effects locally so they are reset each evaluation
        let mut local_non_stackable: HashSet<String> = HashSet::default();

        // Collect all (cid, player_index, effect) pairs upfront to avoid borrow conflicts.
        //
        // BOTH live zones are scanned, not just the success one. 「自分のライブカード
        // 置き場**か**成功ライブカード置き場にあり」 (PL!-pb2-038-L) is a single
        // disjunction, and the live card zone half had no scanner at all, so a card
        // being PERFORMED contributed nothing while the same card in the success zone
        // did. `live_card_zone` holds the card currently performing, so the same
        // effect must be evaluated there too.
        //
        // The `AbilityRef` handle is stored instead of a resolved
        // `Arc<Ability>`: it is `Copy`, and the application loop below
        // re-borrows the ability through `resolve_ability!` — the borrow is
        // then tied to the local `entries` SmallVec, not to `self`, so it is
        // still disjoint from the `&mut self` that applies the bonus. That
        // keeps the collect-up-front the borrow rule requires while dropping
        // an `Arc::clone` (an atomic RMW on a line shared by every worker
        // thread) per matched constant ability per pass. The handle also
        // replaces the cloned `AbilityEffect` this loop used to store: the
        // effect is borrowed from the decode slot, and a `SmallVec` keeps the
        // common ≤4-entry board on the stack instead of allocating a `Vec`
        // buffer every pass.
        let mut entries: SmallVec<[(i16, usize, usize, crate::ability::ability_store::AbilityRef); 4]> =
            SmallVec::new();
        // 常時 yell-source overrides (e.g. 恋になりたいAQUARIUM: yell from the deck
        // bottom) live on the same live/success-zone cards this pass already scans.
        // Collected here rather than by a second walk over the two zones.
        let mut yell_from_bottom = [false, false];
        for (player_idx, zone_cards) in [
            (0usize, &self.player1.live_card_zone.cards),
            (0usize, &self.player1.success_live_card_zone.cards),
            (1, &self.player2.live_card_zone.cards),
            (1, &self.player2.success_live_card_zone.cards),
        ] {
            for cid in zone_cards {
                // Dense flag first: most board cards carry no 常時 ability,
                // and the walk below resolves every ability just to test the
                // trigger. `None` (index never built) keeps the old walk.
                if self.card_database.constant_ability_flag(*cid) == Some(false) {
                    continue;
                }
                let card = match self.card_database.get_card(*cid) {
                    Some(c) => c,
                    None => continue,
                };
                for (ab_idx, ar) in card.abilities.iter().enumerate() {
                    // Borrow, don't own — read-only trigger/effect field checks.
                    let ability_owned;
                    let ability = crate::resolve_ability!(ar, ability_owned);
                    let is_constant = ability
                        .triggers
                        .as_ref()
                        .is_some_and(|t| t.contains(crate::triggers::CONSTANT));
                    if !is_constant {
                        continue;
                    }
                    if let Some(effect) = ability.effect.as_ref() {
                        if effect.action == crate::ability::enums::ActionType::ModifyYellSource
                            && effect.filter().yell_source.as_deref() == Some("deck_bottom")
                        {
                            yell_from_bottom[player_idx] = true;
                        }
                        entries.push((*cid, player_idx, ab_idx, *ar));
                    }
                }
            }
        }

        for (cid, player_idx, ab_idx, ar) in &entries {
            crate::core::runtime_flags::trace_resolve_card(
                &self.card_database,
                *cid,
                *ab_idx,
                "constant",
            );
            let ability_owned;
            let ability = crate::resolve_ability!(ar, ability_owned);
            let Some(effect) = ability.effect.as_ref() else {
                continue;
            };
            let prev_activating = self.activating_card;
            self.activating_card = Some(*cid);
            let self_player = match player_idx {
                0 => Some(&self.player1),
                1 => Some(&self.player2),
                _ => None,
            };
            let ctx = ConditionContext::new_with_self(self, self_player);
            let cond_met = effect
                .condition
                .as_ref()
                .is_none_or(|c| ctx.evaluate_condition(c));
            if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed) {
                log::debug!("[CONSTANT_CONDITION] zone=success source={} owner={} action={} passes={}",
                    cid, self_player.map(|p| p.id.as_str()).unwrap_or("unknown"), effect.action, cond_met);
            }
            if !cond_met {
                self.activating_card = prev_activating;
                continue;
            }
            if effect.non_stackable.unwrap_or(false) {
                let effect_key = format!("{}:{}", effect.action, effect.text);
                if local_non_stackable.contains(&effect_key) {
                    self.activating_card = prev_activating;
                    continue;
                }
                local_non_stackable.insert(effect_key);
            }

            self.apply_success_zone_effect(*cid, *player_idx, effect);
            self.activating_card = prev_activating;
        }
        if log::log_enabled!(log::Level::Debug) {
            if old_sz_score != self.mods.success_zone_score_bonuses {
                log::debug!("[CONSTANT_SCORE] success-zone bonuses: {:?} -> {:?}",
                    old_sz_score, self.mods.success_zone_score_bonuses);
            }
            if old_sz_blade != self.mods.success_zone_blade_bonuses
                || old_sz_heart != self.mods.success_zone_heart_bonuses
            {
                log::debug!("[CONSTANT_RESOURCE] success-zone blades: {:?} -> {:?}; hearts: {:?} -> {:?}",
                    old_sz_blade, self.mods.success_zone_blade_bonuses,
                    old_sz_heart, self.mods.success_zone_heart_bonuses);
            }
        }
        // OR the timed flag in: a live-scoped `modify_yell_source` lives in
        // `timed_yell_from_bottom` and must survive a recalculation.
        for (idx, player) in [&mut self.player1, &mut self.player2]
            .into_iter()
            .enumerate()
        {
            player.yell_from_bottom =
                player.timed_yell_from_bottom || yell_from_bottom[idx];
        }
    }

    /// Apply a single success zone constant effect. Called by
    /// evaluate_success_zone_constant_modifiers and recursively for sequential sub-actions.
    fn apply_success_zone_effect(
        &mut self,
        cid: i16,
        player_idx: usize,
        effect: &crate::card::AbilityEffect,
    ) {
        use crate::ability::enums::ActionType;
        use crate::ability::resolver::AbilityResolver;

        // Resolve the correct player directly since these effects don't go through the ability queue
        let owner_player = match player_idx {
            0 => &mut self.player1,
            1 => &mut self.player2,
            _ => return,
        };

        match effect.action {
            ActionType::ModifyRequiredHearts => {
                let prev = self.activating_card;
                self.activating_card = Some(cid);
                // Set queue context so resolve_target_player("self") targets
                // the correct owner, not always player1.
                let owner_id = match player_idx {
                    0 => "player1",
                    1 => "player2",
                    _ => "player1",
                };
                self.ability_queue
                    .push_constant_context(crate::core::player::PlayerId::from(owner_id));
                let mut resolver = AbilityResolver::new(self.card_database.clone(), Some(cid));
                // A3: never discard a success-zone constant failure silently.
                if let Err(e) = resolver.execute_modify_required_hearts(self, effect) {
                    log::warn!(
                        "[CONSTANT_REQ_HEARTS] execute_modify_required_hearts failed: {}",
                        e
                    );
                }
                self.ability_queue.pop_constant_context();
                self.activating_card = prev;
            }
            ActionType::GainResource => {
                let resource_binding = effect.filter().resource.as_deref();
                let resource = resource_binding.unwrap_or("");
                let amount = i16::from(
                    effect.filter().resource_icon_count
                        .unwrap_or(effect.count_or(1)),
                );
                let card_db = self.card_database.clone();
                let player = match effect.target_name() {
                    "self" | "自分" => owner_player,
                    "opponent" | "相手" => match player_idx {
                        0 => &mut self.player2,
                        1 => &mut self.player1,
                        _ => return,
                    },
                    _ => owner_player,
                };
                if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
                {
                    log::trace!(
                        "[CONSTANT_RESOURCE] source={} resource={} amount={} target={} position={:?} stage={:?}",
                        cid,
                        resource,
                        amount,
                        effect.target_name(),
                        effect.filter().position.as_deref(),
                        player.stage.stage
                    );
                }

                let candidates: Vec<i16> = player
                    .stage
                    .stage
                    .iter()
                    .enumerate()
                    .filter(|&(_, &idx)| idx != -1)
                    .filter(|&(pos, _)| {
                        if let Some(pos_req) = effect.filter().position.as_deref() {
                            let pos_str = pos_req.get_position();
                            match pos_str {
                                Some("center") => pos == 1,
                                Some("left") | Some("left_side") => pos == 0,
                                Some("right") | Some("right_side") => pos == 2,
                                _ => true,
                            }
                        } else {
                            true
                        }
                    })
                    .filter(|&(_, &id)| {
                        if let Some(groups) = effect.filter().group_names.as_deref() {
                            groups.iter().any(|g| {
                                crate::ability::util::card_matches_group_str(
                                    &card_db,
                                    id,
                                    Some(g.as_str()),
                                )
                            })
                        } else {
                            true
                        }
                    })
                    .map(|(_, &id)| id)
                    .collect();

                if crate::ability::debug::ABILITY_DEBUG.load(core::sync::atomic::Ordering::Relaxed)
                {
                    log::debug!(
                        "[SZ_DEBUG] GainResource resource={} amount={}",
                        resource,
                        amount
                    );
                    log::debug!(
                        "[SZ_DEBUG] candidates count={} ids={:?}",
                        candidates.len(),
                        candidates
                    );
                }
                match resource {
                    "blade" => {
                        for &target_id in &candidates {
                            if crate::ability::debug::ABILITY_DEBUG
                                .load(core::sync::atomic::Ordering::Relaxed)
                            {
                                log::debug!(
                                    "[SZ_DEBUG] ADDING blade {} to target {}",
                                    amount,
                                    target_id
                                );
                            }
                                self.mods.apply_stat_modifier(
                                    crate::core::game_modifiers::StatChannel::Blade,
                                    target_id,
                                    crate::core::game_modifiers::Modifier::Add(amount),
                                );
                            let slot = self
                                .mods
                                .success_zone_blade_bonuses
                                .entry(target_id)
                                .or_insert(0);
                            *slot = slot.saturating_add(amount);
                            // Display-only attribution (read solely by
                            // game/display.rs). The bonus HashMaps above are
                            // the engine-readable data; the source Vec is not,
                            // so skip the push — and its Vec growth — when the
                            // UI is off, exactly as the stage-constant path's
                            // DisplaySources already does.
                            if crate::core::runtime_flags::action_display_enabled() {
                                self.mods.success_zone_blade_sources.push(
                                    crate::core::game_modifiers::BonusSource::new(
                                        cid,
                                        ui_text(&effect.text),
                                        target_id,
                                        amount,
                                        None,
                                        ui_kind("blade"),
                                    ),
                                );
                            }
                        }
                    }
                    "heart" => {
                        let heart_colors = effect.filter().heart_colors.as_slice();
                        let per_color = amount / heart_colors.len().max(1) as i16;
                        let colors = heart_colors
                            .iter()
                            .map(String::as_str)
                            .chain(heart_colors.is_empty().then_some("heart01"));
                        for &target_id in &candidates {
                            for color_str in colors.clone() {
                                let hc = crate::card::parse_heart_color(color_str);
                                self.mods.add_heart_modifier(target_id, hc, per_color);
                                let slot = self
                                    .mods
                                    .success_zone_heart_bonuses
                                    .entry(target_id)
                                    .or_default()
                                    .entry(color_str.to_string())
                                    .or_insert(0);
                                *slot = slot.saturating_add(per_color);
                                // Display-only; see the blade arm above.
                                // Gating also skips the per-color
                                // `color_str.to_string()` allocation.
                                if crate::core::runtime_flags::action_display_enabled() {
                                    self.mods.success_zone_heart_sources.push(
                                        crate::core::game_modifiers::BonusSource::new(
                                            cid,
                                            ui_text(&effect.text),
                                            target_id,
                                            per_color,
                                            Some(color_str.to_string()),
                                            ui_kind("heart"),
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    _ => {
                        log::warn!(
                            "[SZ_RESOURCE] unknown resource '{resource}' — skipping (card={})",
                            effect.text
                        );
                    }
                }
            }
            ActionType::ModifyScore => {
                let player = match effect.target_name() {
                    "self" | "自分" => owner_player,
                    "opponent" | "相手" => match player_idx {
                        0 => &mut self.player2,
                        1 => &mut self.player1,
                        _ => return,
                    },
                    _ => owner_player,
                };
                // value_or_count is u8-bounded, so i16 storage never truncates here.
                let value = i16::from(effect.value_or_count(1));
                let op = effect.operation_typed_or(crate::card::Operation::Add);
                // 「ライブの合計スコアを＋１する」 on a card in a live zone modifies the
                // OWNER'S live total, not any one card. This arm previously had only
                // `self_target` (per-card, how Angelic Angel works) and "target the
                // cards in the live set zone", so a `live_total` effect fell into the
                // second case and — with an empty live set zone, which is the normal
                // state for a card sitting in the SUCCESS zone — targeted nothing and
                // silently contributed 0. The stage-constant path has had a
                // `live_total` case all along (see the `belongs_to_p1` routing in
                // recalculate_constants); this is the same routing for live zones.
                if effect.target.as_deref() == Some("live_total") {
                    let delta = if op == crate::card::Operation::Set { value } else { value };
                    self.mods.add_constant_total_score_bonus(player_idx == 0, delta);
                    if player_idx == 0 {
                        self.mods.p1_success_zone_total_score_bonus = self
                            .mods
                            .p1_success_zone_total_score_bonus
                            .saturating_add(delta);
                    } else {
                        self.mods.p2_success_zone_total_score_bonus = self
                            .mods
                            .p2_success_zone_total_score_bonus
                            .saturating_add(delta);
                    }
                    self.mods.constant_score_sources.push((
                        cid,
                        ui_text(&effect.text),
                        delta,
                    ));
                    return;
                }
                // When self_target is true, apply the score modifier to the
                // success zone card itself (e.g. Angelic Angel's +5 self buff).
                // Otherwise, target cards in the live set zone.
                let targets: Vec<i16> = if effect.is_self_target() {
                    vec![cid]
                } else {
                    player.live_card_zone.cards.to_vec()
                };
                for &target_id in &targets {
                    match op {
                        crate::card::Operation::Set => {
                            self.mods.apply_stat_modifier(
                                crate::core::game_modifiers::StatChannel::Score,
                                target_id,
                                crate::core::game_modifiers::Modifier::Set(value),
                            );
                            self.mods
                                .success_zone_score_bonuses
                                .insert(target_id, value);
                            // Display-only attribution; see the blade arm.
                            if crate::core::runtime_flags::action_display_enabled() {
                                self.mods.success_zone_score_sources.push(
                                    crate::core::game_modifiers::BonusSource::new(
                                        cid,
                                        ui_text(&effect.text),
                                        target_id,
                                        value,
                                        None,
                                        ui_kind("score_set"),
                                    ),
                                );
                            }
                        }
                        crate::card::Operation::Add => {
                            self.mods.apply_stat_modifier(
                                crate::core::game_modifiers::StatChannel::Score,
                                target_id,
                                crate::core::game_modifiers::Modifier::Add(value),
                            );
                            let slot = self
                                .mods
                                .success_zone_score_bonuses
                                .entry(target_id)
                                .or_insert(0);
                            *slot = slot.saturating_add(value);
                            // Display-only attribution; see the blade arm.
                            if crate::core::runtime_flags::action_display_enabled() {
                                self.mods.success_zone_score_sources.push(
                                    crate::core::game_modifiers::BonusSource::new(
                                        cid,
                                        ui_text(&effect.text),
                                        target_id,
                                        value,
                                        None,
                                        ui_kind("score"),
                                    ),
                                );
                            }
                        }
                        other => {
                            // Fail closed (D41): other variants (`remove` on
                            // this path) previously fell into the
                            // add arm. The corpus `remove` node lives on
                            // the live-success dispatch, not this scan.
                            log::warn!(
                                "[SZ_SCORE] unknown operation '{}' — skipping (card={})",
                                other.as_str(),
                                effect.text
                            );
                        }
                    }
                }
            }
            ActionType::Sequential => {
                if let Some(actions) = effect.actions() {
                    for sub in actions.iter().map(|b| b.as_ref()) {
                        self.apply_success_zone_effect(cid, player_idx, sub);
                    }
                }
            }
            _ => {
                // Other 常時 actions on success-zone lives are handled by
                // dedicated scans; name the skip at debug so a future
                // unhandled action is visible in traces (D41).
                log::debug!(
                    "[SZ_EFFECT] unhandled success-zone action {:?} (card={})",
                    effect.action,
                    effect.text
                );
            }
        }
    }
}
