use super::{comparison_default_count, ConditionContext};
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::ability::queue::ConditionalChoice;
use crate::card::{
    ComparisonTarget, Condition, HeartColor,
};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use smallvec::SmallVec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComparisonKind<'a> {
    /// D22: property of `previous_selected` compared against the activating member.
    SelectedVsSelfProperty,
    /// Effective cost of `previous_selected` compared against a printed threshold.
    SelectedCostBound,
    /// Per-turn cost-payment history of the activating member (`paid_cost_this_turn`).
    PaidCostThisTurn,
    /// Opponent active energy minus own active energy (`energy_relative`).
    RelativeEnergy,
    /// Effective cost of the activating card (`location: "activating_card"`).
    ActivatingCardCost,
    /// Current score vs printed original score (`original_value: true, score`).
    OriginalScore,
    /// Front-area member comparison (`position: "front"`).
    FrontPosition,
    /// Specific stage-position member cost comparison (`position: <area>, cost`).
    PositionCost(&'a str),
    /// General zone / aggregate numeric count or value comparison.
    GenericNumeric,
}

fn classify_comparison<'a>(
    condition: &'a Condition,
    position: Option<&'a crate::card::PositionInfo>,
) -> ComparisonKind<'a> {
    let ref_card = condition.get_reference_card();
    let cmp_type = condition.get_comparison_type();
    let cmp_target = condition.get_comparison_target();

    if ref_card == Some("previous_selected")
        && cmp_target == Some(ComparisonTarget::Self_)
        && matches!(cmp_type, Some("hearts" | "cost" | "blade"))
    {
        return ComparisonKind::SelectedVsSelfProperty;
    }
    if ref_card == Some("previous_selected")
        && cmp_type == Some("cost")
        && cmp_target != Some(ComparisonTarget::Self_)
    {
        return ComparisonKind::SelectedCostBound;
    }
    if condition.get_paid_cost_this_turn() == Some(true) {
        return ComparisonKind::PaidCostThisTurn;
    }
    if cmp_type == Some("energy_relative") {
        return ComparisonKind::RelativeEnergy;
    }
    if cmp_type == Some("cost") && condition.get_location() == Some("activating_card") {
        return ComparisonKind::ActivatingCardCost;
    }
    if condition.get_original_value() == Some(true) && cmp_type == Some("score") {
        return ComparisonKind::OriginalScore;
    }
    if let Some(pos) = position {
        if pos.get_position() == Some("front") {
            return ComparisonKind::FrontPosition;
        }
        if cmp_type == Some("cost") {
            if let Some(position) = pos.get_position() {
                return ComparisonKind::PositionCost(position);
            }
        }
    }
    ComparisonKind::GenericNumeric
}

mod superlative;
impl<'a> ConditionContext<'a> {
    /// D22 — the property comparison between the previously selected card and
    /// the activating member.
    ///
    /// Three properties, each the printed meaning of one clause:
    ///   * `hearts` — 「同じ色のハートがある場合」: ANY printed colour in common
    ///     (an intersection, not an equality of counts).
    ///   * `cost` — 「コストが同じ場合」: printed cost equality.
    ///   * `blade` — 「元々のブレードの数が同じ場合」: printed blade equality.
    ///
    /// Fails closed when either side is missing: a condition about "the chosen
    /// member" cannot be true if nothing was chosen, which is exactly the case
    /// the old fall-through granted a blade for.
    fn evaluate_selected_vs_self_property(&self, condition: &Condition) -> bool {
        let (Some(&selected_id), Some(self_id)) =
            (self.selected_card_ids.last(), self.activating_card_id)
        else {
            log::debug!(
                target: "rabuka_engine::ability::condition::comparison",
                "[SEL_VS_SELF] fail: selected={:?} self={:?} (missing side)",
                self.selected_card_ids.last(),
                self.activating_card_id
            );
            return false;
        };
        let db = &self.game_state.card_database;
        let (Some(selected), Some(me)) = (db.get_card(selected_id), db.get_card(self_id))
        else {
            log::debug!(
                target: "rabuka_engine::ability::condition::comparison",
                "[SEL_VS_SELF] fail: card lookup selected={selected_id} self={self_id}"
            );
            return false;
        };
        let result = match condition.get_comparison_type() {
            Some("hearts") => {
                let theirs: SmallVec<[HeartColor; 6]> = selected
                    .base_heart
                    .as_ref()
                    .map(|h| {
                        h.hearts
                            .iter()
                            .filter(|(_, n)| n > &0)
                            .map(|(c, _)| *c)
                            .collect()
                    })
                    .unwrap_or_default();
                if theirs.is_empty() {
                    false
                } else {
                    me.base_heart.as_ref().is_some_and(|h| {
                        h.hearts
                            .iter()
                            .any(|(c, n)| n > &0 && theirs.contains(c))
                    })
                }
            }
            Some("cost") => compare_counts(
                condition.get_operator(),
                selected.cost.unwrap_or(0),
                me.cost.unwrap_or(0),
            ),
            Some("blade") => compare_counts(
                condition.get_operator(),
                selected.blade,
                me.blade,
            ),
            _ => false,
        };
        log::debug!(
            target: "rabuka_engine::ability::condition::comparison",
            "[SEL_VS_SELF] prop={:?} op={:?} selected={}({}) self={}({}) -> {}",
            condition.get_comparison_type(),
            condition.get_operator(),
            selected.card_no,
            selected_id,
            me.card_no,
            self_id,
            result
        );
        result
    }

    pub(crate) fn evaluate_both_condition(&self, condition: &Condition) -> bool {
        let values = match condition.get_values() {
            Some(v) if !v.is_empty() => v,
            _ => return false,
        };
        let location = condition.get_location().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let cards: Vec<i16> = match ZoneId::from_str(location) {
            Some(ZoneId::SuccessLiveZone) => player.success_live_card_zone.cards.to_vec(),
            Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
            _ => {
                // Fail closed (D41): an unknown/missing location
                // previously scanned BOTH live zones, widening the
                // value pool. The sole corpus node uses
                // success_live_card_zone (audited).
                log::warn!("[BOTH_COND] unknown location '{location}' — failing closed");
                return false;
            }
        };
        values.iter().all(|&val| {
            cards.iter().any(|&cid| {
                self.game_state
                    .card_database
                    .get_card(cid)
                    .and_then(|c| c.score) == Some(val)
            })
        })
    }

    pub(crate) fn evaluate_comparison_condition(&self, condition: &Condition) -> bool {
        if let Some(v) = self.evaluate_check_self_condition(condition) {
            return v;
        }
        // 「選んだ名前を持つメンバーカードが…置かれた場合」 (PL!S-pb2-003-PP):
        // the preceding step's moved card must carry the SELECTED
        // card's name. Selected = the name-choice pick; moved = the
        // card the primary then moved (deck-bottom mill).
        // Q359: names are constituent-level. The name-choice pick records
        // the chosen CONSTITUENT (`selected_names`, threaded from the
        // resolver's selection): 「渡辺曜」 matches the multi-name
        // `LL-bp2-001-R＋` when milled because 渡辺曜 is one of its
        // constituents — and ONLY that constituent matches, never a
        // cardmate the picker did not choose. When no constituent was
        // recorded (card-pick shapes), fall back to constituent-set
        // intersection of the picked and moved instances.
        if condition.get_comparison_type() == Some("name")
            && condition.get_reference_card() == Some("previous_selected")
        {
            let db = &self.game_state.card_database;
            let met = match (self.previous_selected().last_with_chosen(), self.moved_cards.last()) {
                (Some((sel, chosen)), Some(&mov)) => {
                    // Alignment guard lives in PreviousSelected::last_with_chosen.
                    if let Some(chosen) = chosen {
                        db.get_card_names(mov)
                            .iter()
                            .any(|n| *n == &**chosen)
                    } else {
                        let a = db.get_card_names(sel);
                        let b = db.get_card_names(mov);
                        !a.is_empty() && a.iter().any(|n| b.contains(n))
                    }
                }
                _ => false,
            };
            log::debug!(
                "[CMP_NAME_MATCH] selected={:?} moved={:?} met={}",
                self.selected_card_ids.last(),
                self.moved_cards.last(),
                met
            );
            return met;
        }
        let kind = classify_comparison(condition, self.position(condition));
        log::debug!(
            target: "rabuka_engine::ability::condition::comparison",
            "[CMP_DISPATCH] kind={:?} type={:?} loc={:?} op={:?} count={:?}",
            kind,
            condition.get_comparison_type(),
            condition.get_location(),
            condition.get_operator(),
            condition.get_count()
        );
        match kind {
            ComparisonKind::SelectedVsSelfProperty => {
                return self.evaluate_selected_vs_self_property(condition);
            }
            ComparisonKind::SelectedCostBound => {
                let Some(&selected_id) = self.selected_card_ids.last() else {
                    return false;
                };
                if self.game_state.card_database.get_card(selected_id).is_none() {
                    return false;
                }
                let cost = self.effective_condition_cost(selected_id);
                return compare_counts(
                    condition.get_operator(),
                    cost,
                    condition.get_count().unwrap_or(0),
                );
            }
            ComparisonKind::PaidCostThisTurn => {
                let payer = self.activating_card_id.or_else(|| {
                    self.game_state
                        .ability_queue
                        .current_entry()
                        .and_then(|e| e.card_id)
                });
                let paid = match payer {
                    Some(cid) => self.game_state.cards_paid_cost_this_turn.contains(&cid),
                    None => false,
                };
                let need = condition.get_count().unwrap_or(1).max(1) as usize;
                return usize::from(paid) >= need;
            }
            ComparisonKind::RelativeEnergy => return self.evaluate_relative_energy(condition),
            ComparisonKind::ActivatingCardCost => {
                if let Some(act) = self.game_state.activating_card {
                    return self.evaluate_activating_cost(condition, act);
                }
            }
            ComparisonKind::OriginalScore => return self.evaluate_original_score(condition),
            ComparisonKind::FrontPosition => return self.evaluate_front_comparison(condition),
            ComparisonKind::PositionCost(position) => {
                return self.evaluate_position_cost(condition, position);
            }
            ComparisonKind::GenericNumeric => {}
        }

        let count = self.get_count_for_condition(condition);
        if condition.get_comparison_type() == Some("score") {
            let opp = self.get_count_for_target(condition, "opponent");
            log::debug!(target: "rabuka_engine::ability::condition::card",
                "[SCORE_CMP] location={:?} aggregate={:?} scope={:?} self_total={} opp_total={} op={:?}",
                condition.get_location(),
                condition.get_aggregate(),
                condition.get_scope(),
                count,
                opp,
                condition.get_operator()
            );
        }
        if let Some(values) = condition.get_values() {
            if condition.get_comparison_type() == Some("score") {
                let location = condition.get_location().unwrap_or("");
                let target = condition.get_target().unwrap_or("self");
                let Some(player) = self.try_resolve_condition_player(target) else {
                    return false;
                };
                let cards: SmallVec<[i16; 6]> = match ZoneId::from_str(location) {
                    Some(ZoneId::SuccessLiveZone) => player
                        .success_live_card_zone
                        .cards
                        .iter()
                        .copied()
                        .collect(),
                    Some(ZoneId::LiveCardZone) => {
                        player.live_card_zone.cards.iter().copied().collect()
                    }
                    _ => SmallVec::new(),
                };
                return cards.iter().any(|&cid| {
                    self.game_state
                        .card_database
                        .get_card(cid)
                        .and_then(|c| c.score)
                        .is_some_and(|s| values.contains(&s))
                });
            }
            // Generic 「A、Bのいずれかの場合」 membership — the ladder test 千砂都
            // `PL!SP-bp1-003-P` needs (「コストの合計が、10、20、30、40、50のいずれか」), and the
            // only shape `compare_counts` cannot express.
            //
            // NOTE this returns WITHOUT applying `negation`, unlike the ordinary path below
            // (which inverts at :153). Nothing in the corpus carries `values` and
            // `negation` together today, so this is latent rather than live — but a 「〜の
            // いずれでもない場合」 clause would parse into exactly this pair and silently lose
            // its negation. If you add one: apply `negation` here too, or route it through
            // the shared path below.
            return values.contains(&count);
        }

        let target_count = self.comparison_target_count(condition);
        if condition.get_cost_total().is_some() {
            return self.evaluate_cost_total(condition);
        }
        let result = compare_counts(condition.get_operator(), count, target_count);
        let result = if result
            && condition.get_card_type().is_some()
            && condition.get_location() == Some("revealed_cards")
            && !self.game_state.revealed_cards.is_empty()
            && count == 0
        {
            false
        } else {
            result
        };
        // Negation is applied ONCE, by evaluate_condition's
        // post-dispatch flip (condition/mod.rs) — the sole caller of
        // this evaluator. Applying it here too double-negated every
        // negated comparison condition (idx 226 Shioriko: surplus==0
        // verdict true inside, false at the sequential gate).
        let final_result = result;
        log::debug!(
            "[CMP_VERDICT] count={} target={} op={:?} negation={} pre_negation={}",
            count,
            target_count,
            condition.get_operator(),
            condition.get_negation().unwrap_or(false),
            result,
        );
        #[cfg(not(feature = "no_std"))]
        if crate::ability::log::debug_enabled() {
            let op_str = condition.get_operator().unwrap_or(">=");
            super::super::log::push_cond_verdict(
                condition,
                &format!("実際={}, 期待={}{}", count, op_str, target_count),
                final_result,
            );
        }
        final_result
    }

    fn evaluate_relative_energy(&self, condition: &Condition) -> bool {
        let Some(me) =
            self.try_resolve_condition_player(condition.get_target().unwrap_or("self"))
        else {
            return false;
        };
        let Some(opp) = self.try_resolve_condition_opponent() else {
            return false;
        };
        let mine = me.energy_zone.active_count() as i32;
        let theirs = opp.energy_zone.active_count() as i32;
        let ahead = (theirs - mine).max(0);
        let n = condition.get_count().unwrap_or(0);
        let op = condition.get_operator().unwrap_or(">=");
        log::debug!(target: "rabuka_engine::ability::condition::card",
            "[ENERGY_REL] mine={} theirs={} ahead={} n={} op={}",
            mine,
            theirs,
            ahead,
            n,
            op
        );
        compare_counts(Some(op), u8::try_from(ahead).unwrap_or(u8::MAX), n)
    }

    fn evaluate_activating_cost(&self, condition: &Condition, act: i16) -> bool {
        let printed = self.printed_cost(act);
        let effective = self.effective_condition_cost(act);
        let threshold = condition.get_count().unwrap_or(0);
        let op = condition.get_operator().unwrap_or(">=");
        log::debug!(target: "rabuka_engine::ability::condition::card",
            "[COST_SELF] card={} printed={} effective={} threshold={} op={}",
            act,
            printed,
            effective,
            threshold,
            op
        );
        compare_counts(Some(op), effective, threshold)
    }

    fn evaluate_original_score(&self, condition: &Condition) -> bool {
        let Some(player) =
            self.try_resolve_condition_player(condition.get_target().unwrap_or("self"))
        else {
            return false;
        };
        let location = condition.get_location().unwrap_or("");
        let ids: Vec<i16> = match ZoneId::from_str(location) {
            Some(ZoneId::LiveCardZone) => player.live_card_zone.cards.to_vec(),
            Some(ZoneId::SuccessLiveZone) => player.success_live_card_zone.cards.to_vec(),
            _ => Vec::new(),
        };
        let card_db = &self.game_state.card_database;
        let op = condition.get_operator();
        ids.iter().any(|&id| {
            let original = card_db.get_card(id).and_then(|c| c.score).unwrap_or(0);
            let current = self.game_state.mods.effective_score(id, original);
            compare_counts(op, current, original)
        })
    }

    fn evaluate_position_cost(&self, condition: &Condition, position: &str) -> bool {
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let card_db = &self.game_state.card_database;
        let Some(card_id) = util::card_at_position(player, position) else {
            return false;
        };
        if let Some(groups) = self.group_names(condition) {
            if !util::card_matches_any_group(card_db, card_id, groups) {
                return false;
            }
        }
        if let Some(ref ct) = condition.get_card_type() {
            if !util::card_matches_type(card_db, card_id, Some(ct)) {
                return false;
            }
        }
        let card_cost = self.printed_cost(card_id);
        let threshold = if condition.get_comparison_target() == Some(ComparisonTarget::Opponent) {
            let Some(opponent) = self.try_resolve_condition_opponent() else {
                return false;
            };
            util::card_at_position(opponent, position)
                .map(|id| self.printed_cost(id))
                .unwrap_or(0)
        } else {
            condition.get_count().unwrap_or(0)
        };
        let operator = condition.get_operator().unwrap_or(">=");
        compare_counts(Some(operator), card_cost, threshold)
    }

    fn comparison_target_count(&self, condition: &Condition) -> u8 {
        if let Some(ref comparison_target) = condition.get_comparison_target() {
            if *comparison_target == ComparisonTarget::Opponent {
                return self.get_count_for_target(condition, "opponent");
            }
            if *comparison_target == ComparisonTarget::Self_
                && matches!(condition.get_comparison_type(), Some("cost" | "score"))
            {
                return self.comparison_self_count(condition);
            }
            if condition.get_resource_type().is_some() {
                return self.get_count_for_target(condition, comparison_target.as_str());
            }
            return condition
                .get_count()
                .unwrap_or(comparison_default_count(condition));
        }
        match condition.get_comparison_type() {
            Some("cost") => {
                let entry_choice = self.comparison_entry_choice();
                condition
                    .get_cost_limit()
                    .or(condition.get_count())
                    .or(entry_choice)
                    .unwrap_or(0)
            }
            Some("score") => condition.get_count().unwrap_or(0),
            _ => self
                .comparison_entry_choice()
                .or(condition.get_count())
                .unwrap_or(comparison_default_count(condition)),
        }
    }

    fn comparison_entry_choice(&self) -> Option<u8> {
        self.game_state
            .ability_queue
            .current_entry()
            .and_then(|e| match &e.conditional_choice {
                Some(ConditionalChoice::Str(s)) => s.parse::<u8>().ok(),
                _ => None,
            })
    }

    fn comparison_self_count(&self, condition: &Condition) -> u8 {
        let target = condition.get_target().unwrap_or("self");
        // `None` -> 0 (not `get_count_for_target`, which would re-resolve
        // through the legacy scratch path internally). The caller compares
        // against this 0 threshold, so an unresolved target can still pass
        // a `>=`-style comparison — refused properly only where the
        // evaluator's return type can express it.
        let Some(player) = self.try_resolve_condition_player(target) else {
            return 0;
        };
        let Some(act_id) = self.activating_card_id else {
            return self.get_count_for_target(condition, target);
        };
        let ctype = condition.get_comparison_type().unwrap_or("cost");
        if !player.stage.stage.contains(&act_id) {
            return self.get_count_for_target(condition, target);
        }
        let base = self
            .game_state
            .card_database
            .get_card(act_id)
            .and_then(|c| c.cost)
            .or_else(|| {
                self.game_state
                    .card_database
                    .get_card(act_id)
                    .and_then(|c| c.score)
            })
            .unwrap_or(0);
        if ctype == "cost" {
            self.game_state.mods.effective_cost(act_id, base)
        } else {
            base
        }
    }

    fn evaluate_cost_total(&self, condition: &Condition) -> bool {
        let total = condition.get_cost_total().unwrap_or(0);
        let operator = condition
            .get_cost_total_operator()
            .map(|o| o.as_str())
            .or(condition.get_operator())
            .unwrap_or("=");
        let target = condition.get_target().unwrap_or("self");
        let sum_cost: i32 = if condition.get_source() == Some("preceding_moved")
            || condition.get_source() == Some("previous_moved_cards")
            || condition.get_location().is_none()
        {
            self.sum_condition_costs(condition, self.moved_cards)
        } else {
            let Some(player) = self.try_resolve_condition_player(target) else {
                return false;
            };
            let location = condition.get_location().unwrap_or(ZoneId::Stage.to_str());
            let card_ids: SmallVec<[i16; 8]> = match ZoneId::from_str(location) {
                Some(ZoneId::Stage) => player
                    .stage
                    .stage
                    .iter()
                    .filter(|&&id| id != -1)
                    .copied()
                    .collect(),
                Some(ZoneId::Hand) => player.hand.cards.iter().copied().collect(),
                Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                    player.waitroom.cards.iter().copied().collect()
                }
                _ => SmallVec::new(),
            };
            self.sum_condition_costs(condition, &card_ids)
        };
        let result = compare_counts(
            Some(operator),
            crate::constants::saturate_u8(sum_cost),
            total,
        );
        log::debug!(
            "[COST_TOTAL] sum={} threshold={} operator={} result={} location={:?} target={}",
            sum_cost,
            total,
            operator,
            result,
            condition.get_location(),
            condition.get_target().unwrap_or("self"),
        );
        result
    }

    fn sum_condition_costs(&self, condition: &Condition, cards: &[i16]) -> i32 {
        // `i32` because the result is compared against a parsed threshold and
        // a wide card list must not itself be the thing that overflows. Each
        // per-card value is already a saturated `u8`.
        cards
            .iter()
            .filter(|&&id| self.matches_condition_groups_and_type(condition, id))
            .map(|&id| i32::from(self.effective_condition_cost(id)))
            .sum()
    }

    pub(crate) fn evaluate_front_comparison(&self, condition: &Condition) -> bool {
        let master_id = match self.activating_card_id {
            Some(id) => id,
            None => return false,
        };
        let Some(master_player) = self.try_resolve_condition_player("self") else {
            return false;
        };
        let master_idx = match master_player
            .stage
            .stage
            .iter()
            .position(|&id| id == master_id)
        {
            Some(idx) => idx,
            None => return false,
        };
        let master_area = util::pos_to_area(master_idx);
        let front_area = master_area.front_area();
        let front_idx = front_area.to_index();
        let Some(opponent) = self.try_resolve_condition_opponent() else {
            return false;
        };
        let front_card_id = opponent.stage.stage[front_idx];
        if front_card_id == -1 {
            return false;
        }
        let master_cost = self.effective_condition_cost(master_id);
        let front_cost = self.effective_condition_cost(front_card_id);
        compare_counts(condition.get_operator(), front_cost, master_cost)
    }

    pub(crate) fn evaluate_all_cost_comparison_condition(&self, condition: &Condition) -> bool {
        let Some(self_player) = self.try_resolve_condition_player("self") else {
            return false;
        };
        let Some(opp_player) = self.try_resolve_condition_opponent() else {
            return false;
        };
        let get_stage_costs = |player: &crate::player::Player| -> Vec<u8> {
            player
                .stage
                .stage
                .iter()
                .filter(|&&id| id != -1)
                .map(|&id| self.effective_condition_cost(id))
                .collect()
        };
        let mut opp_costs = get_stage_costs(opp_player);
        let self_costs = get_stage_costs(self_player);
        opp_costs.sort_unstable();
        let max_opp = opp_costs.last().copied().unwrap_or(0);
        let operator = condition.get_operator().unwrap_or(">");
        self_costs
            .iter()
            .any(|&sc| compare_counts(Some(operator), sc, max_opp))
    }

    pub(crate) fn evaluate_highest_cost_on_stage_condition(&self, condition: &Condition) -> bool {
        let position = match condition.get_position().and_then(|p| p.get_position()) {
            Some(p) => p,
            None => return false,
        };
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let card_at_pos = match util::card_at_position(player, position) {
            Some(id) => id,
            None => return false,
        };
        let pos_cost = self.effective_condition_cost(card_at_pos);
        let operator = condition.get_operator().unwrap_or(">");
        player
            .stage
            .stage
            .iter()
            .filter(|&&id| id != -1 && id != card_at_pos)
            .all(|&id| compare_counts(Some(operator), pos_cost, self.effective_condition_cost(id)))
    }
}


/// Entry point for effect executors: the stage members on BOTH sides that have
/// strictly more hearts than every other member. See
/// [`ConditionContext::most_hearts_recipients`].
pub(crate) fn most_hearts_on_both_stages(
    gs: &crate::game_state::GameState,
) -> Vec<i16> {
    super::ConditionContext::new(gs).most_hearts_recipients()
}
