//! `change_state` - put a member active or wait.
//!
//! Home of `ActionType::ChangeState`: 59 of the 936 unique abilities in
//! `cards/abilities.json` (`docs/ABILITY_MATRIX.md`, "change active/wait
//! state"). `resolve_blade_limit` and the per-unit scaling it needs travel
//! with it because nothing else derives them.
use crate::core::constants::CountCast;
use super::super::enums::{TargetPlayer, ZoneId};
use super::super::resolver::AbilityResolver;
use super::super::types::{Choice, ChoiceRoute, ExecutionContext};
use super::super::util;

use crate::card::{AbilityEffect};
use crate::game_state::GameState;


#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};


impl AbilityResolver {

    /// How many times a 「〜1枚につき」 state change fires.
    ///
    /// A `previous_moved` source counts the cards the PRECEDING sequential step
    /// moved rather than a zone. Anything else counts the zone's cards through
    /// the effect's own filter, with the card type dropped — a state change
    /// applies to whatever is there — and the cost limit kept.
    fn per_unit_state_count(
        &self,
        gs: &GameState,
        effect: &AbilityEffect,
        target: &str,
        cost_limit: Option<u8>,
        count: u8,
    ) -> u8 {
        let per_unit_cnt = effect.filter().per_unit_count.unwrap_or(1);
        if effect.filter().per_unit_source.as_deref()
            .is_some_and(|s| s.contains("previous_moved"))
        {
            return (self.selection.moved_cards.len().u8_count() / per_unit_cnt) * count.max(1);
        }
        let Some(player) = gs.try_resolve_target_player(target) else {
            return 0;
        };
        let location = effect.filter().location.as_deref()
            .unwrap_or(ZoneId::Stage.to_str());
        let cards: Vec<i16> = util::zone_cards(player, location).to_vec();
        let mut per_unit_filter = util::CardFilter::from_effect(effect);
        per_unit_filter.card_type = None;
        per_unit_filter.cost_limit = cost_limit;
        // 「このメンバーと名前の異なる『X』のメンバー1人につき」 — Q281/Q282
        // (米女メイ PL!SP-pb2-018-R / -P＋). The phrase names the comparison
        // target as THIS card, so every stage card sharing its name drops out
        // of the count (the source member included, Q282①②) while copies of
        // another name stay in (Q281②③) — which is why the parser emits the
        // source-name exclusion instead of the `distinct` a bare 「名前の異なる」
        // would give. Resolution lives in util::resolve_excluded_names, shared
        // with the gain and target-selection paths so the source kind cannot be
        // dropped there.
        let source_names = util::resolve_excluded_names(gs, effect, &[]);
        if !source_names.is_empty() {
            per_unit_filter.exclude_names = Some(&source_names);
        }
        let matching: Vec<i16> = cards
            .iter()
            .filter(|&&cid| per_unit_filter.matches(&gs.card_database, cid, false))
            .copied()
            .collect();
        log::debug!(
            "[PER_UNIT_STATE] location={} zone_len={} matched={} distinct={:?} excluded_name={:?} activating={:?}",
            location,
            cards.len(),
            matching.len(),
            effect.filter().distinct.as_deref().copied(),
            source_names,
            gs.activating_card
        );
        let matched_count = if matches!(
            effect.filter().distinct.as_deref().copied(),
            Some(crate::card::DistinctType::CardName)
        ) {
            // Joint-aware distinct-name count (Q278/Q279): ordinary cards dedupe by
            // name; a joint (multi-name) card adds one unit if it introduces a name
            // not already present as a single-name card.
            util::count_distinct_member_name_units(&matching, &gs.card_database).u8_count()
        } else {
            util::apply_distinct_filter(&matching, effect.filter().distinct.as_deref().copied(), &gs.card_database)
                .len()
                .u8_count()
        };
        (matched_count / per_unit_cnt) * count.max(1)
    }

    /// The blade limit, and whether it can match nothing.
    ///
    /// Two limits are computed rather than read. Q266 derives one from the
    /// member paid as the wait cost; C5 from the energy under the activating
    /// member. Q266 can come out negative, which no card can satisfy — and
    /// clamping it to zero would let every member qualify, so that case is
    /// reported for the caller to require "< 0", which nothing meets.
    fn resolve_blade_limit(gs: &GameState, effect: &AbilityEffect) -> (Option<u8>, bool) {
        if effect.filter().blade_limit_from_cost_member.unwrap_or(false) {
            // Q266: dynamic limit = (original blade of the member paid as the
            // wait cost) − offset. 「元々持つブレードの数が…より2つ以上少ない」
            // → limit = costed_blade − 2.
            let base = effect.filter().blade_limit_offset.unwrap_or(0) as i32;
            let cost_member_blade = gs
                .last_cost_wait_member()
                .and_then(|cid| gs.card_database.get_card(cid).map(|c| c.blade))
                .unwrap_or(0) as i32;
            let signed = cost_member_blade - base;
            return if signed < 0 {
                (Some(0), true)
            } else {
                (Some(signed.u8_count()), false)
            };
        }
        if effect.filter().blade_limit_from_activating_member.unwrap_or(false) {
            // 「このメンバーより少ない数のブレードを持つ」 (PL!S-pb2-011-P＋):
            // limit = (activating member's printed blade) - offset, strict
            // fewer via the caller's <= operator.
            let base = effect.filter().blade_limit_offset.unwrap_or(0) as i32;
            let act_blade = gs
                .activating_card
                .and_then(|cid| gs.card_database.get_card(cid))
                .map(|c| c.blade)
                .unwrap_or(0) as i32;
            let signed = act_blade - base;
            log::debug!(
                "[BLADE_LIMIT_ACT] act_blade={} offset={} signed={}",
                act_blade,
                base,
                signed
            );
            return if signed < 0 {
                (Some(0), true)
            } else {
                (Some(signed.u8_count()), false)
            };
        }
        if effect.filter().blade_limit_from_energy_under.unwrap_or(false) {
            // C5: dynamic limit = (energy cards under the activating member) + offset.
            let base = effect.filter().blade_limit_offset.unwrap_or(0) as i32;
            // Fail-closed: an unresolvable "self" reports the unreachable
            // limit (<0 matches nothing), aborting candidate collection
            // rather than deriving a limit from a 0 under-count.
            let Some(p) = gs.try_resolve_target_player("self") else {
                return (Some(0), true);
            };
            let under_count = gs.activating_card.map_or(0, |aid| {
                p.stage
                    .stage
                    .iter()
                    .position(|&id| id == aid)
                    .map(|idx| p.stage.under_cards[idx].len().i32_count())
                    .unwrap_or(0)
            });
            return (Some(crate::constants::saturate_u8(under_count + base)), false);
        }
        (effect.filter().blade_limit, false)
    }

    /// Any stage member of `target_player_id` that satisfies the orientation
    /// requirement and the optional card-type / group filters. Used to decide
    /// whether an optional state change is worth offering at all.
    ///
    /// `want_wait` is `true` for 「アクティブにする」 (only a wait member can
    /// change) and `false` for 「ウェイトにする」 (Q137: only an active member
    /// can be put to wait).
    fn has_change_state_target(
        gs: &GameState,
        target_player_id: &str,
        want_wait: bool,
        card_type_filter: Option<&str>,
        group_filter: Option<&str>,
    ) -> bool {
        let Some(p) = gs.try_resolve_target_player(target_player_id) else {
            return false;
        };
        p.stage.stage.iter().any(|&cid| {
            if cid == -1 {
                return false;
            }
            let is_wait = gs
                .mods
                .get_orientation_modifier(cid)
                .is_some_and(|o| o == "wait");
            if is_wait != want_wait {
                return false;
            }
            if let Some(t) = card_type_filter {
                if !util::card_matches_type(&gs.card_database, cid, Some(t)) {
                    return false;
                }
            }
            if let Some(g) = group_filter {
                if !util::card_matches_group_str(&gs.card_database, cid, Some(g)) {
                    return false;
                }
            }
            true
        })
    }

    /// Collect stage candidates for a member state change: prior
    /// selection first, stage scan as fallback, then the self-cost
    /// restriction and the Q275 wait-immune retain. Returns `None`
    /// when the caller must stop here (self-cost member absent or
    /// already in the target state) — the two early `return Ok(())`
    /// exits of the pre-extraction inline block (D50).
    #[allow(clippy::too_many_arguments)]
    fn collect_member_candidates(
        &self,
        gs: &GameState,
        effect: &AbilityEffect,
        player: &crate::player::Player,
        filter: &crate::ability::util::CardFilter,
        card_db: &crate::card::CardDatabase,
        state_change: &str,
        target: &str,
        self_cost: bool,
    ) -> Option<Vec<(usize, i16)>> {
        let mut candidates: Vec<(usize, i16)> = Vec::new();

        // If we have selected cards from a previous choice, use them
        if !self.selection.cards.is_empty() {
            for &card_id in &self.selection.cards {
                if let Some(pos) = player.stage.stage.iter().position(|&id| id == card_id) {
                    candidates.push((pos, card_id));
                }
            }
            // A prior step's selection that left NO card on the target
            // stage cannot be the object of a stage rest (waiting requires
            // the stage). Fall through to the stage scan so stage-scoped
            // follow-up clauses like 「（そうした場合、）相手のステージにいる
            // 元々…ブレード3つ以下のメンバー1人をウェイトにする」
            // (百生吟子 PL!HS-PR-035-PR, whose select/move steps populate
            // selected_cards from the DISCARD) still resolve correctly.
            if candidates.is_empty() {
                log::debug!(
                    "[EXEC_CHANGE_STATE] prior selection {:?} has no card on the target stage; scanning the stage instead",
                    self.selection.cards
                );
            }
        }
        if candidates.is_empty() {
            // Collect all potential candidates (filter by card_type, group, etc.)
            // in a first pass, then filter by orientation in a second pass
            // to avoid borrow conflicts with gs.mods.
            let stage_snapshot: Vec<(usize, i16)> = player
                .stage
                .stage
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, id)| *id != -1 && filter.matches(card_db, *id, false))
                .collect();
            for (i, card_id) in &stage_snapshot {
                // State-based candidate filtering:
                //   wait→active (state_change=="active"): only "wait" members.
                //   active→wait with state=="active" filter: only active members.
                //   Everything else: accept any member.
                let matches_state = if state_change == "active" {
                    let ori = gs.mods.get_orientation_modifier(*card_id);
                    ori.is_some_and(|o| o == "wait")
                } else if effect.filter().state .as_ref() .map(|s| s.as_str()) == Some("active") {
                    // e.g. "アクティブ状態のメンバーをウェイトにする"
                    // Only members currently in active state (no wait modifier).
                    let ori = gs.mods.get_orientation_modifier(*card_id);
                    ori.is_none_or(|o| o != "wait")
                } else if state_change == "wait" {
                    // For "wait" state change, exclude cards already in wait state
                    // so previously waited targets don't remain selectable.
                    let ori = gs.mods.get_orientation_modifier(*card_id);
                    ori.is_none_or(|o| o != "wait")
                } else {
                    true
                };
                if matches_state {
                    candidates.push((*i, *card_id));
                }
            }
        }

        // When self_cost or self_target explicitly restricts to "this member"
        // (e.g. "このメンバーをウェイトにする"), filter candidates to only the
        // activating card. If the card is already in the target state, skip.
        if (self_cost || effect.is_self_target()) && self.selection.cards.is_empty() {
            if let Some(act_id) = gs.activating_card {
                if candidates.iter().any(|(_, cid)| *cid == act_id) {
                    candidates.retain(|(_, cid)| *cid == act_id);
                } else {
                    let Some(player) = gs.try_resolve_target_player(target) else {
                        return None;
                    };
                    let on_stage = player.stage.stage.contains(&act_id);
                    if !on_stage {
                        log::debug!(
                            "[EXEC_CHANGE_STATE] self_cost: activating card not on stage"
                        );
                        return None;
                    }
                    let ori = gs.mods.get_orientation_modifier(act_id);
                    let already_target = match state_change {
                        "wait" => ori.is_some_and(|o| o == "wait"),
                        "active" => ori.is_none_or(|o| o != "wait"),
                        _ => false,
                    };
                    if already_target {
                        log::debug!(
                            "[EXEC_CHANGE_STATE] self_cost: already {}, skipping",
                            state_change
                        );
                        return None;
                    }
                    // Should be in candidates but wasn't — add it back
                    if let Some(pos) = player.stage.stage.iter().position(|&id| id == act_id) {
                        candidates.push((pos, act_id));
                    }
                }
            }
        }

        // Q275: when an effect makes the TARGET player select members of their OWN
        // stage to be waited (e.g. セラス "action_by: opponent" — "相手は、自分の
        // ステージのアクティブなメンバーをウェイトにする"), a member that is
        // wait-immune against the effect's controller is NOT a legal choice. Exclude
        // it from the offered candidates so the sacrificing player must pick a
        // waitable member. This is the inverse of Q274 (opponent freely picking a
        // victim): there `action_by` is self and the member stays selectable, with
        // the wait suppressed only at application time below.
        if state_change == "wait" && matches!(effect.filter().action_by .as_ref() .map(|s| -> &str { s }), Some("opponent")) {
            let controller = gs.ability_master_id();
            candidates.retain(|(_, cid)| !gs.is_wait_immune(*cid, controller));
        }

        Some(candidates)
    }

    /// Apply a resolved member state change: orientation writes,
    /// wait→active history, constants recalc, both-activation budget,
    /// selection bookkeeping, auto re-trigger and the rule-log line.
    /// Extracted verbatim from `execute_change_state` (D50).
    fn apply_change_state_targets(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
        state_change: &str,
        card_type_filter: Option<&str>,
        actual_targets: &[&(usize, i16)],
        is_cannot_activate_by_effect: bool,
    ) {
        // Count how many are in wait state before changing (for wait→active tracking)
        let wait_before_count = actual_targets
            .iter()
            .filter(|(_, card_id)| {
                let o = gs.mods.get_orientation_modifier(*card_id);
                // None = active (no modifier), Some("wait") = wait
                o.is_some_and(|o| o == "wait")
            })
            .count();

        for (_, card_id) in actual_targets {
            if is_cannot_activate_by_effect {
                log::debug!(
                    "[EXEC_CHANGE_STATE] blocked by cannot_activate_by_effect: card_id={}",
                    card_id
                );
                continue;
            }
            log::debug!(
                "[EXEC_CHANGE_STATE] applying: card_id={} state={} before_ori={:?}",
                card_id,
                state_change,
                gs.mods.get_orientation_modifier(*card_id)
            );
            gs.set_orientation(*card_id, state_change);
            log::debug!(
                "[EXEC_CHANGE_STATE] after: card_id={} ori={:?}",
                card_id,
                gs.mods.get_orientation_modifier(*card_id)
            );
            // Record wait -> active so the per-turn history clause can see it:
            // 「このターン中に…ウェイト状態からアクティブにしていたメンバー」. A
            // card already in the list is left alone, so the history is a SET and
            // not a tally — activating a card twice in one turn still counts once.
            if state_change == "active" && !gs.cards_activated_this_turn.contains(card_id) {
                gs.cards_activated_this_turn.push(*card_id);
            }
        }

        // Conditional constants read wait/active orientations, so they must be
        // re-evaluated as soon as the orientation change is applied — otherwise
        // a card whose own effect satisfies its 「~が2人以上いる」 常時 stays stale.
        log::debug!(
            "[EXEC_CHANGE_STATE] recalculating constants after state={}",
            state_change
        );
        gs.recalculate_constants();

        // Immediate (non-prompted) self-half application of a
        // both-activation spends the combined budget.
        if effect.filter().action_by .as_ref() .map(|s| -> &str { s }) == Some("self")
            && state_change == "active"
            && card_type_filter == Some("member_card")
            && !actual_targets.is_empty()
        {
            self.carried.both_activation_spent = true;
        }
        // Push changed cards to selected_cards so subsequent sequential
        // actions (e.g. gain_resource with target_from_selection: true)
        // can target the affected member(s).
        for (_, card_id) in actual_targets {
            log::debug!(
                "[EXEC_CHANGE_STATE] pushing card_id={} to selected_cards (len={})",
                card_id,
                self.selection.cards.len()
            );
            if !self.selection.cards.contains(card_id) {
                self.selection.cards.push(*card_id);
            }
        }
        // Record the members this step changed so a following delayed
        // restriction step ("そのメンバーは次のターンのアクティブフェイズに
        // アクティブしない") can key its flags on exactly these victims.
        self.selection.changed_state_members =
            actual_targets.iter().map(|(_, cid)| *cid).collect();

        // Track how many members were actually changed from wait→active
        // (activations blocked by cannot_activate_by_effect don't count)
        if state_change == "active" {
            let actual_count = if is_cannot_activate_by_effect {
                0
            } else {
                wait_before_count.u8_count()
            };
            gs.last_state_change_wait_to_active_count = actual_count;
        }

        // Transitions are recorded by `set_orientation` as each modifier is
        // applied (recently_state_changed + turn_state_changes + the
        // [STATE_CHANGE] log), which is the only consumer transition
        // detection ever had — the pre-change orientation snapshot this
        // function used to build, store on `GameState`, and immediately
        // discarded was read by nothing.

        // Re-trigger auto abilities for both players — a member's state
        // change may satisfy state_change_condition on an auto ability
        // (e.g. "when opponent cost ≤4 member is waited → draw").
        log::debug!(
            "[STATE_CHANGE] modifier applied, re-triggering auto abilities (state={})",
            state_change
        );
        let p1 = gs.player1.id.clone();
        let p2 = gs.player2.id.clone();
        gs.trigger_auto_abilities_for_player(&p1);
        gs.trigger_auto_abilities_for_player(&p2);

        if crate::core::runtime_flags::logging_enabled() {
            let pp = self.player_prefix(gs);
            let act_name = gs
                .activating_card
                .map(|c| self.card_name(c))
                .unwrap_or_default();
            gs.push_rule_log_fmt(format_args!(
                "{} {}: 状態変更→{}",
                pp, act_name, state_change
            ));
        }
    }

    pub(crate) fn execute_change_state(
        &mut self,
        gs: &mut GameState,
        effect: &AbilityEffect,
    ) -> Result<(), String> {
        // All five borrow from `effect`, which every caller passes as a local
        // clone or a non-`gs` param — so they live across the `&mut gs` calls
        // below without conflict. They used to be five `to_string()`
        // allocations per change_state execution (two of them from `'static`
        // literals), and none of them is ever stored past this frame.
        let state_change = effect.filter().state_change.as_ref().map(|s| s.as_str()).unwrap_or("");
        let target = effect.target_name();
        let card_type = effect.filter().card_type.as_ref().map(|ct| ct.as_card_str());
        let card_type_filter = card_type;
        // Combined-pool both-activation budget (idx298): once the
        // self half of a both-targets activation has applied its one
        // change, the opponent half must not activate a second member.
        if self.carried.both_activation_spent
            && target == "opponent"
            && state_change == "active"
            && card_type_filter.as_deref() == Some("member_card")
        {
            log::debug!(
                "[EXEC_CHANGE_STATE] both-activation budget already spent by self half; opponent half skipped"
            );
            return Ok(());
        }
        let cost_limit = if effect.filter().cost_from_revealed.unwrap_or(false) {
            gs.revealed_cards
                .first()
                .and_then(|&cid| gs.card_database.get_card(cid))
                .and_then(|c| c.cost)
        } else {
            effect.filter().cost_limit
        };
        // Per-unit count derivation (1x per N matching cards).
        let mut count: u8 = effect.count_or(0);
        let mut group_name = effect.group_name();
        if effect.filter().per_unit.unwrap_or(false) {
            count = self.per_unit_state_count(gs, effect, &target, cost_limit, count);
            group_name = None;
        }
        if effect.filter().per_unit.unwrap_or(false) && count == 0 {
            return Ok(());
        }
        let max = effect.max.unwrap_or(false);
        let optional = effect.optional.unwrap_or(false);
        let self_cost = effect.filter().self_cost.unwrap_or(false);
        let source = effect.source.map(|z| z.as_str());
        let destination = effect.destination.map(|z| z.as_str());
        let cost_limit_operator = effect.filter().cost_limit_operator;
        let characters = effect.filter().characters.as_deref();
        let (blade_limit, blade_limit_unreachable) = Self::resolve_blade_limit(gs, effect);
        let blade_limit_operator_binding = effect.filter().blade_limit_operator;
        let mut blade_limit_operator = blade_limit_operator_binding.as_deref();
        if blade_limit_unreachable {
            blade_limit_operator = Some("<");
        }
        // When targeting opponent, group_names is trigger-level metadata
        // (from the wrapper's condition), not an effect filter.
        let group_filter = if effect.target_name_player() == Some(TargetPlayer::Opponent) {
            None
        } else {
            group_name
        };

        if optional {
            let decided = gs
                .ability_queue
                .current_entry()
                .and_then(|e| e.optional_cost_result);
            if decided.is_none() {
                // Only offer the optional choice if there's at least one valid target.
                // For state_change="active", the member must be in "wait" state.
                // For state_change="wait", any member works.
                // If no valid targets exist, return early without creating the choice.
                let can_target = if state_change == "active" {
                    // 「アクティブにする」: only a member currently in wait.
                    Self::has_change_state_target(
                        gs,
                        &target,
                        true,
                        card_type_filter.as_deref(),
                        group_filter.as_deref(),
                    )
                } else if state_change == "wait" {
                    // Q137: 「ウェイトにする」とは、アクティブ状態のメンバーをウェイト状態に
                    // することを意味します。既にウェイト状態のメンバーは対象外です。
                    Self::has_change_state_target(
                        gs,
                        &target,
                        false,
                        card_type_filter.as_deref(),
                        group_filter.as_deref(),
                    )
                } else {
                    true // no state filter for non-wait: any member is a valid target
                };
                if !can_target {
                    log::debug!(
                        "[EXEC_CHANGE_STATE] optional {} but no valid targets — skipping",
                        state_change
                    );
                    return Ok(());
                }
                self.emit_pay_skip_gate(
                    gs,
                    Some(ChoiceRoute::ChangeState),
                    format!("Change state to {} (pay optional cost)?", state_change),
                    format!("状態を{}に変更（オプションコスト）？", state_change),
                    optional,
                    None,
                );
                if let Some(entry) = gs.ability_queue.current_entry_mut() {
                    entry.choice_card_no = Some(ChoiceRoute::ChangeState);
                }
                return Ok(());
            } // end if decided.is_none
        }

        // Draw from energy deck and place in energy zone with state (e.g. wait)
        if ZoneId::from_str(source.unwrap_or("")) == Some(ZoneId::Deck)
            && ZoneId::from_str(destination.unwrap_or(""))
                .is_some_and(|z| z.equivalent(&ZoneId::Energy))
        {
            self.execute_energy_placement(gs, &state_change, &target, count);
            return Ok(());
        }

        // Member card state change — operate on stage
        let is_member_op = card_type_filter.as_deref() == Some("member_card") || self_cost;

        if is_member_op {
            log::debug!(
                "[EXEC_CHANGE_STATE] member_op: target={} count={} max={} state_change={}",
                target,
                count,
                max,
                state_change
            );

            // Check cannot_activate_by_effect restriction before mutable borrow.
            let is_cannot_activate_by_effect = if state_change == "active" {
                let Some(target_player) = gs.try_resolve_target_player(&target) else {
                    return Err(format!(
                        "unresolvable target '{target}' — refusing (wrong-player guard)"
                    ));
                };
                gs.cannot_activate_members
                    .iter()
                    .any(|x| x.as_str() == target_player.id.as_str())
            } else {
                false
            };

            let exclude_self_id = if effect.filter().exclude_self.unwrap_or(false) {
                gs.activating_card
            } else {
                None
            };

            let card_db = self.card_db();
            let Some(player) = gs.try_resolve_target_player_mut(&target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };

            let filter = crate::ability::util::CardFilter {
                card_type: card_type_filter.as_deref(),
                group: group_filter.as_deref(),
                cost_limit,
                cost_operator: cost_limit_operator.as_deref(),
                characters,
                exclude_self: exclude_self_id,
                ..Default::default()
            };
            let filter = filter
                .original_blade_limit(blade_limit, blade_limit_operator)
                // 「元々持つハートの数がNつ以下」 — e.g. PL!-pb2-006 西木野真姫
                // 「相手のステージにいる元々持つハートの数が1つ以下のメンバー1人を
                // ウェイトにする」. Without this the clause degrades to "any member"
                // and the selection offers over-budget members too.
                .original_heart_total(
                    effect.filter().heart_total_limit,
                    effect.filter().heart_total_operator.as_deref().or(Some("<=")),
                );
            // End the &mut player borrow before the immutable-gs helper call
            // (the inline block's `let _ = player;` did the same job).
            let _ = player;
            let Some(player_ref) = gs.try_resolve_target_player(&target) else {
                return Err(format!(
                    "unresolvable target '{target}' — refusing (wrong-player guard)"
                ));
            };
            let Some(mut candidates) = self.collect_member_candidates(
                gs,
                effect,
                player_ref,
                &filter,
                &card_db,
                state_change,
                target,
                self_cost,
            ) else {
                return Ok(());
            };
            // 「右サイドエリアか左サイドエリアにいる…」 - a position PAIR on
            // the effect is a filter on the TARGETS. It used to be overlaid
            // onto the activating card's own condition (so 千歌's area decided
            // the outcome) and never applied here (centre members were waited
            // from either side). Only the pair shape is filtered: a lone
            // `position` also serves self-area clauses elsewhere.
            if effect.filter().position_compare.as_deref().is_some() {
                let allowed: Vec<usize> = effect.filter().position.as_deref()
                    .and_then(|p| p.get_position())
                    .into_iter()
                    .chain(effect.filter().position_compare.as_deref())
                    .filter_map(|p| {
                        crate::ability::util::stage_position_index(p)
                    })
                    .collect();
                log::debug!(
                    "[EXEC_CHANGE_STATE] target-area filter allowed={:?} candidates={:?}",
                    allowed,
                    candidates
                );
                candidates.retain(|(pos, _)| allowed.contains(pos));
            }

            if candidates.is_empty() {
                // Energy state change (parser emits card_type="energy_card"
                // when エネルギー is the object; mixed either/or steps are
                // split into choice options upstream).
                let declares_energy = effect.filter().card_type.as_ref() == Some(&crate::card::CardType::Energy);
                if declares_energy {
                    if let Err(e) = self.execute_energy_state_change(
                        gs,
                        effect,
                        &state_change,
                        &target,
                        count,
                        max,
                        Some("energy_card"),
                        None,
                    ) {
                        log::debug!("Failed to change energy state: {}", e);
                    }
                }
                // No target, but the CARD still changed state earlier in this
                // resolution — most often an optional self-wait COST paid via
                // handle_optional_cost_payment, which writes the activating
                // card's orientation directly. Every other exit from this
                // function recalculates (see the end), so a card whose
                // orientation this ability wrote would otherwise be left
                // ACTIVE-facing: its own 常時 would not see the wait it just
                // paid for. E.g. 統堂英玲奈 PL!-bp5-333-R pays 「このメンバーを
                // ウェイトにしてもよい」 for free of any コスト9以下 target and
                // then grants herself no heart05.
                gs.recalculate_constants();
                return Ok(());
            }

            // count=0 means "change all matching" (no limit)
            let is_change_all = count == 0;

            // Prompt when: there are candidates to choose from AND we haven't already selected,
            // AND either max allows subset selection or more candidates than count need narrowing.
            // Exception: if the effect targets "this member" (activating card is among candidates)
            // and it's a single-target self-member effect, auto-select instead of prompting.
            let is_self_target = count == 1
                && target != "opponent"
                && card_type_filter.as_deref() == Some("member_card")
                && gs
                    .activating_card
                    .is_some_and(|act_id| candidates.iter().any(|(_, cid)| *cid == act_id));
            let needs_prompt = !is_self_target
                && self.selection.cards.is_empty()
                && ((max && !candidates.is_empty())
                    || (!is_change_all && candidates.len() > count as usize));

            if needs_prompt {
                // Both-activation self half: remember the prompt so the
                // finalize path can mark the combined budget spent when
                // the player actually picks (a skip leaves it free for
                // the opponent half).
                if effect.filter().action_by .as_ref() .map(|s| -> &str { s }) == Some("self")
                    && state_change == "active"
                    && card_type_filter.as_deref() == Some("member_card")
                {
                    self.carried.both_activation_pending_self = true;
                }
                let allow_skip = max;
                let pick_count = usize::from(count);
                let desc = if max {
                    format!("Select up to {} member(s) to change state", count)
                } else {
                    format!("Select {} member(s) to change state", count)
                };
                // Map candidate positions to stage indices for filtered_indices
                let candidate_positions: Vec<usize> =
                    candidates.iter().map(|(pos, _)| *pos).collect();
                let state_label =
                    crate::ability::describe::state_verb_ja(Some(state_change));
                let desc_ja = format!("{}に変更するメンバーを{}体選択", state_label, pick_count);
                self.awaiting.choice = Some(
                    Choice::select_cards(
                        ZoneId::Stage.to_str(),
                        pick_count,
                        desc.clone(),
                        allow_skip,
                    )
                    .description_ja(Some(desc_ja))
                    // The prompt builder takes owned Strings; these two
                    // conversions now happen only when a prompt is actually
                    // built, instead of on every change_state execution.
                    .card_type(card_type_filter.map(|s| s.to_string()))
                    .cost_limit(cost_limit, cost_limit_operator.map(|s| s.to_string()))
                    .group(group_filter.map(|s| s.to_string()))
                    .characters(characters.cloned())
                    .filtered_indices(Some(candidate_positions))
                    .is_select_action(true)
                    .target_player_id(Some(target.to_string()))
                    .build(),
                );
                self.awaiting.stage_select_intent =
                    Some(crate::ability::types::StageSelectIntent::ChangeStateWait);
                self.in_flight.execution_context = ExecutionContext::SingleEffect { effect_index: 0 };
                // Store a re-apply effect so finalize_choice applies the state
                // change to the selected target after the choice is resolved.
                gs.ability_queue
                    .set_pending_actions(vec![crate::card::AbilityEffect {
                        action: crate::ability::enums::ActionType::ChangeState,
                        target: Some(target.into()),
                        count: Some(count),
                        kind: effect.kind.clone(),
                        ..Default::default()
                    }]);
                return Ok(());
            }

            let change_count = if is_change_all {                candidates.len()
            } else {
                count.min(candidates.len().u8_count()) as usize
            };

            let actual_targets: Vec<_> = if is_self_target {
                if let Some(act_id) = gs.activating_card {
                    candidates
                        .iter()
                        .filter(|(_, cid)| *cid == act_id)
                        .take(change_count)
                        .collect()
                } else {
                    candidates.iter().take(change_count).collect()
                }
            } else {
                candidates.iter().take(change_count).collect()
            };
            // Wait-immunity ("相手の効果によってはウェイトしない"): drop members that
            // are recorded as wait-immune against the current effect's controller.
            let actual_targets: Vec<_> = if state_change == "wait" {
                let controller = gs.ability_master_id();
                actual_targets
                    .into_iter()
                    .filter(|(_, cid)| !gs.is_wait_immune(*cid, controller))
                    .collect()
            } else {
                actual_targets
            };

            log::debug!(
                "[EXEC_CHANGE_STATE] targets={:?} state_change={}",
                actual_targets
                    .iter()
                    .map(|(_, cid)| cid)
                    .collect::<Vec<_>>(),
                state_change
            );

            // Application extracted to apply_change_state_targets (D50).

            self.apply_change_state_targets(
                gs,
                effect,
                &state_change,
                card_type_filter.as_deref(),
                &actual_targets,
                is_cannot_activate_by_effect,
            );

            // (re-trigger + rule log live in apply_change_state_targets)
            return Ok(());
        }

        // Energy card state change (original behavior) — delegated
        self.execute_energy_state_change(
            gs,
            effect,
            &state_change,
            &target,
            count,
            max,
            card_type_filter.as_deref(),
            group_filter.as_deref(),
        )
    }
}