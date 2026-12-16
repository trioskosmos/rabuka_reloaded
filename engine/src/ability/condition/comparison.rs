use super::{comparison_default_count, ConditionContext};
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::ability::queue::ConditionalChoice;
use crate::card::{
    ComparisonTarget, Condition, HeartColor,
};
use crate::core::constants::CountCast;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
use smallvec::SmallVec;

/// Every colour `get_heart_modifier` can be keyed by, in one place.
///
/// `check_original_heart_filter` sums ability-granted hearts over all of them on every
/// call; the list lived inline as an array literal, which meant the set of colours this
/// reads was invisible at the point where anyone would want to check it.
const ORIGINAL_HEART_COLORS: [HeartColor; 8] = [
    HeartColor::Heart01,
    HeartColor::Heart02,
    HeartColor::Heart03,
    HeartColor::Heart04,
    HeartColor::Heart05,
    HeartColor::Heart06,
    HeartColor::Heart00,
    HeartColor::All,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeartTotal {
    None,
    All,
    Value(u8),
}

/// Typed dispatch classification for `comparison_condition` nodes.
///
/// Replaces the ad-hoc `if` cascade in `evaluate_comparison_condition` so every
/// specialised comparison subject has an explicit variant and a single
/// `classify_comparison` priority table.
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

fn classify_comparison(condition: &Condition) -> ComparisonKind<'_> {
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
    if let Some(pos) = condition.get_position() {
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
        let kind = classify_comparison(condition);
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
                vec![],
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
        if let Some(groups) = condition.get_group_names() {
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


impl<'a> ConditionContext<'a> {
    fn get_card_total_hearts(&self, card_id: i16) -> HeartTotal {
        let card = match self.game_state.card_database.get_card(card_id) {
            Some(c) => c,
            None => return HeartTotal::None,
        };
        let base = match card.base_heart.as_ref() {
            Some(b) => b,
            None => return HeartTotal::None,
        };

        if base.hearts.contains_key(&HeartColor::Heart00)
            || base.hearts.contains_key(&HeartColor::All)
        {
            return HeartTotal::All;
        }

        let base_sum: u8 = base.hearts.values_sum();

        // `i16` accumulates the per-colour entries of ONE card. Each entry is
        // an `i16` already; the map holds a handful of colours, so this cannot
        // leave the modifier's own range in play.
        let modifier_total: i16 = self
            .game_state
            .mods
            .heart_modifiers
            .get(&card_id)
            .map(|hm| hm.values().map(|e| e.total()).sum())
            .unwrap_or(0);

        HeartTotal::Value(crate::constants::effective_stat(base_sum, modifier_total))
    }

    /// The total effective cost of a set of cards, saturating at 255.
    ///
    /// "Effective" means after the constant cost modifiers: a comparison the
    /// card text writes is about what the card actually costs in this state.
    pub(crate) fn total_effective_cost(&self, ids: &[i16]) -> u8 {
        ids.iter()
            .map(|&id| self.effective_condition_cost(id))
            .sum()
    }

    /// Stage members eligible as "others" for greater-than-all comparisons:
    /// non-empty slots matching `card_type`, minus `exclude_id`, optionally
    /// including the opponent's stage. Shared by the heart and blade variants.
    fn collect_other_stage_ids(
        &self,
        exclude_id: Option<i16>,
        card_type: Option<&str>,
        include_opponent: bool,
    ) -> Vec<i16> {
        let card_db = &self.game_state.card_database;
        let eligible = |player: &crate::player::Player| {
            player
                .stage
                .stage
                .iter()
                .filter(|&&cid| {
                    cid != -1
                        && Some(cid) != exclude_id
                        && util::card_matches_type(card_db, cid, card_type)
                })
                .copied()
                .collect::<Vec<i16>>()
        };
        let mut ids = self
            .try_resolve_condition_player("self")
            .map_or_else(Vec::new, |p| eligible(p));
        if include_opponent {
            if let Some(opp) = self.try_resolve_condition_player("opponent") {
                ids.extend(eligible(opp));
            }
        }
        ids
    }

    /// SELECTOR form of `evaluate_heart_greater_than_all`.
    ///
    /// 「自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを
    /// 持つメンバー」 (PL!N-bp8-031-L Eutopia) names recipients by a property,
    /// not by a zone/count. The comparison is strict over EVERY other member
    /// on BOTH stages, so a tie for the maximum grants the ability to nobody.
    /// Reuses `get_card_total_hearts` — including its `HeartTotal::All`
    /// wildcard rule — so the selector and the conditional form cannot drift.
    pub(crate) fn most_hearts_recipients(&self) -> Vec<i16> {
        let gs = self.game_state;
        let candidates: Vec<i16> = gs
            .player1
            .stage
            .stage
            .iter()
            .chain(gs.player2.stage.stage.iter())
            .copied()
            .filter(|&cid| {
                cid != -1
                    && gs
                        .card_database
                        .get_card(cid)
                        .is_some_and(|c| c.is_member())
            })
            .collect();
        let beats = |mine: HeartTotal, theirs: HeartTotal| match (mine, theirs) {
            (HeartTotal::All, HeartTotal::All) => false,
            (HeartTotal::All, _) => true,
            (_, HeartTotal::All) => false,
            (HeartTotal::Value(a), HeartTotal::Value(b)) => a > b,
            _ => false,
        };
        candidates
            .iter()
            .copied()
            .filter(|&cid| {
                let mine = self.get_card_total_hearts(cid);
                mine != HeartTotal::None
                    && candidates.iter().copied().all(|other| {
                        other == cid || beats(mine, self.get_card_total_hearts(other))
                    })
            })
            .collect()
    }

    pub(crate) fn evaluate_heart_greater_than_all(&self, condition: &Condition, is_both: bool) -> bool {

        let activating_id = match self.activating_card_id {
            Some(id) => id,
            None => return false,
        };

        let self_hearts = self.get_card_total_hearts(activating_id);
        if self_hearts == HeartTotal::None {
            return false;
        }

        // Note: the heart variant only drops the activator itself when the
        // condition explicitly says exclude_self — the blade variant always
        // excludes its reference member.
        let excl_self = condition.get_exclude_self().unwrap_or(false);
        let exclude_id = if excl_self {
            self.activating_card_id
        } else {
            None
        };
        let other_ids = self.collect_other_stage_ids(
            exclude_id,
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );

        if other_ids.is_empty() {
            return true;
        }

        for &other_id in &other_ids {
            let other_hearts = self.get_card_total_hearts(other_id);
            let self_wins = match (&self_hearts, &other_hearts) {
                (HeartTotal::All, HeartTotal::All) => false,
                (HeartTotal::All, _) => true,
                (_, HeartTotal::All) => false,
                (HeartTotal::Value(sh), HeartTotal::Value(oh)) => *sh > *oh,
                _ => false,
            };
            if !self_wins {
                return false;
            }
        }

        true
    }

    /// G11: "そのメンバーが、自分と相手のステージにいるほかのすべてのメンバー
    /// より多くのブレードを持つ場合" — the SELECTED member (from a preceding
    /// select step) has strictly MORE blade than every other stage member on
    /// both sides. Reference is the last selected card, not the activating card
    /// (which for a live-success live card is the live card itself).
    pub(crate) fn evaluate_blade_greater_than_all(&self, condition: &Condition, is_both: bool) -> bool {
        let reference_id = match self.selected_card_ids.last() {
            Some(&id) => id,
            None => return false,
        };
        let reference_blade = self
            .game_state
            .card_database
            .get_card(reference_id)
            .map(|c| c.blade)
            .unwrap_or(0);

        // The reference member itself is always excluded from the comparison.
        let other_ids = self.collect_other_stage_ids(
            Some(reference_id),
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );

        // No other members → the predicate is vacuously true.
        if other_ids.is_empty() {
            return true;
        }

        other_ids.iter().all(|&other_id| {
            self.game_state
                .card_database
                .get_card(other_id)
                .map(|c| c.blade)
                .unwrap_or(0)
                < reference_blade
        })
    }

    /// PL!-bp8-025-L にこぷり♡女子道: the SELECTED 矢澤にこ must strictly beat
    /// every other stage member on BOTH sides, first on hearts and then on
    /// effective cost. The blade leg reuses `evaluate_blade_greater_than_all`,
    /// which already reads the selected card; these two stats had no
    /// selected-reference superlative at all (the heart one read the
    /// activating LIVE card, which has no hearts, and the cost one required a
    /// board position). All three are strict: a tie grants no score.
    pub(crate) fn evaluate_selected_stat_greater_than_all(
        &self,
        condition: &Condition,
        is_both: bool,
    ) -> bool {
        let reference_id = match self.selected_card_ids.last() {
            Some(&id) => id,
            None => {
                log::debug!("[SUPERLATIVE] no selected reference -> false");
                return false;
            }
        };
        let other_ids = self.collect_other_stage_ids(
            Some(reference_id),
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );
        if other_ids.is_empty() {
            return true;
        }
        if condition.get_heart_greater_than_all() == Some(true) {
            let mine = self.get_card_total_hearts(reference_id);
            if mine == HeartTotal::None {
                return false;
            }
            return other_ids.iter().all(|&other| {
                let theirs = self.get_card_total_hearts(other);
                // A member with no printed heart entry (e.g. 朝香果林 PR) is
                // encoded as `None`, not `Value(0)`. The printed comparison is
                // about how many hearts the member HAS, so zero is zero.
                let theirs = if theirs == HeartTotal::None {
                    HeartTotal::Value(0)
                } else {
                    theirs
                };
                let wins = match (&mine, &theirs) {
                    (HeartTotal::All, HeartTotal::All) => false,
                    (HeartTotal::All, _) => true,
                    (_, HeartTotal::All) => false,
                    (HeartTotal::Value(a), HeartTotal::Value(b)) => a > b,
                    _ => false,
                };
                log::debug!(
                    "[SUPERLATIVE] heart ref={} mine={:?} other={} theirs={:?} wins={}",
                    reference_id,
                    mine,
                    other,
                    theirs,
                    wins
                );
                wins
            });
        }
        if condition.get_cost_greater_than_all() == Some(true) {
            let mine = self.effective_condition_cost(reference_id);
            return other_ids.iter().all(|&other| {
                let theirs = self.effective_condition_cost(other);
                let wins = mine > theirs;
                log::debug!(
                    "[SUPERLATIVE] cost ref={} mine={} other={} theirs={} wins={}",
                    reference_id,
                    mine,
                    other,
                    theirs,
                    wins
                );
                wins
            });
        }
        false
    }

    /// "元々持つブレード" — checks base/printed blade (card.blade from DB).
    /// Per Q195 (qa_data.json:1071-1074): "元々持つブレードの数を変更した後、
    /// ブレードを得る効果が適用される" — setting the original blade changes
    /// the base (Rules 9.9.1.4), then +blade effects stack on top (9.9.1.5).
    /// For current blade totals (e.g. "ブレードの合計"), Q116 (lines 2487-2488)
    /// confirms modified/current values are used instead.
    pub(crate) fn check_original_blade_filter(&self, condition: &Condition, card_id: i16) -> bool {
        if !condition.get_original_value().unwrap_or(false) {
            return true;
        }
        // Explicit per-card blade limit (「元々のブレードの数がNつ」): compare
        // the card's printed blade against blade_limit. This must run for
        // members too — the early return below only covers conditions whose
        // threshold rides on count/operator (heart-style comparisons).
        if let Some(limit) = condition.get_blade_limit() {
            let op = condition.get_blade_limit_operator().map(|o| o.as_str());
            let card_blade = self
                .game_state
                .card_database
                .get_card(card_id)
                .map(|c| c.blade)
                .unwrap_or(0);
            return compare_counts(op, card_blade, limit);
        }
        // For member cards, check_original_heart_filter handles the comparison
        if let Some(card) = self.game_state.card_database.get_card(card_id) {
            if card.is_member() {
                return true;
            }
        }
        if let Some(op) = condition.get_operator() {
            let threshold = condition.get_count().unwrap_or(0);
            let card_blade = self
                .game_state
                .card_database
                .get_card(card_id)
                .map(|c| c.blade)
                .unwrap_or(0);
            compare_counts(Some(op), card_blade, threshold)
        } else {
            true
        }
    }

    /// "元々持つハートの数より多い/少ない" — compare a member's current total hearts
    /// (base + heart modifiers from constant abilities) against its original base.
    ///
    /// Per Q172 (qa_data.json:1405-1406): "能力によって得たハートも含みます。
    /// ただし、エールによって得たブレードハートは含みません。" — ability-granted
    /// hearts ARE counted, but yell blade hearts are NOT.  The base comparison is
    /// against the card's printed hearts (total_hearts() = base_heart for members).
    /// Per Q149 (lines 1957-1958): "ハートの総数" = 基本ハート (basic hearts).
    /// This function sums heart_modifiers (ability-granted hearts) on top of
    /// base_hearts, then compares against base_hearts using the condition's operator.
    /// Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application order:
    /// printed base → set-to-value → add/subtract.
    pub(crate) fn check_original_heart_filter(&self, condition: &Condition, card_id: i16) -> bool {
        if !condition.get_original_value().unwrap_or(false) {
            return true;
        }
        let op = match condition.get_operator() {
            Some(o) => o,
            None => return true,
        };
        let card = match self.game_state.card_database.get_card(card_id) {
            Some(c) => c,
            None => return true,
        };
        if !card.is_member() {
            return true;
        }
        let base_hearts = card.total_hearts();
        let mut current_hearts = base_hearts;
        for color in ORIGINAL_HEART_COLORS {
            let modifier = self.game_state.mods.get_heart_modifier(card_id, color);
            if modifier > 0 {
                current_hearts += modifier.u8_count();
            }
        }
        let verdict = compare_counts(Some(op), current_hearts, base_hearts);
        log::debug!(
            "[ORIG_HEART] card={} base={} current={} op={:?} -> {}",
            card_id,
            base_hearts,
            current_hearts,
            op,
            verdict
        );
        verdict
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
