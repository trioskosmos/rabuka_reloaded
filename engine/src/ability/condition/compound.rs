use super::stage_has_any_member;
use super::ConditionContext;
use crate::ability::debug::AbDebug;
use crate::ability::enums::ZoneId;
use crate::card::{Condition, ConditionType};
#[cfg(feature = "no_std")]
use alloc::{boxed::Box, vec::Vec};

impl<'a> ConditionContext<'a> {
    pub(crate) fn evaluate_condition_list(
        &self,
        conditions: &[Box<Condition>],
        operator: &str,
    ) -> (usize, bool) {
        let mut passed = 0usize;
        let mut all_pass = true;
        let mut any_pass = false;
        for condition in conditions {
            let result = self.evaluate_condition(condition);
            if result {
                passed += 1;
            } else {
                all_pass = false;
            }
            any_pass |= result;
        }
        let final_result = match operator {
            "and" => all_pass,
            "or" => any_pass,
            _ => {
                log::warn!("[COMPOUND_COND] unknown operator '{operator}' — failing closed");
                false
            }
        };
        (passed, final_result)
    }

    pub(crate) fn any_of_matches(&self, condition_type: &str) -> bool {
        // `None` (unresolvable self) refuses only the master-dependent arms
        // below (`false`); the phase arms never read `master` and keep
        // their verdict, as before.
        let master = self.try_resolve_condition_player("self");
        match condition_type {
            "has_member" => master.is_some_and(stage_has_any_member),
            "has_energy" => master.is_some_and(|m| !m.energy_zone.cards.is_empty()),
            "has_hand" => master.is_some_and(|m| !m.hand.cards.is_empty()),
            "has_blade_heart" => master.is_some_and(|m| m.stage.stage.iter().any(|&id| {
                id != crate::constants::EMPTY_SLOT
                    && self
                        .game_state
                        .card_database
                        .get_card(id)
                        .map(|c| c.has_blade_heart())
                        .unwrap_or(false)
            })),
            // No `any_of` list in the corpus names this (the parser never emits
            // `any_of` at all), but the `_ =>` arm logs and returns false, so leaving
            // it out would turn a future `any_of: ["no_blade_heart"]` into a silent
            // "no member qualifies".
            "no_blade_heart" => master.is_some_and(|m| m.stage.stage.iter().any(|&id| {
                id != crate::constants::EMPTY_SLOT
                    && self
                        .game_state
                        .card_database
                        .get_card(id)
                        .map(|c| !c.has_blade_heart())
                        .unwrap_or(false)
            })),
            "has_live_card" => master.is_some_and(|m| !m.live_card_zone.cards.is_empty()),
            "is_active_phase" => matches!(
                self.game_state.current_phase,
                crate::game_state::Phase::Active
            ),
            "is_main_phase" => matches!(
                self.game_state.current_phase,
                crate::game_state::Phase::Main
            ),
            _ => {
                log::debug!("Unknown any_of condition type: {}", condition_type);
                false
            }
        }
    }

    /// Cards that satisfy one character-scoped child of a compound AND.
    ///
    /// Kept to the exact filter the location evaluator uses for the same
    /// condition (including the self-exclusion and the revealed-card buffers),
    /// so the distinctness verdict below cannot disagree with the verdict that
    /// let the child pass in the first place.
    fn location_character_matches(&self, child: &Condition) -> Vec<i16> {
        let Some(location) = child.get_location() else {
            return Vec::new();
        };
        let mut filter = child.filter_subset();
        if child.get_exclude_self().unwrap_or(false) {
            filter.exclude_self = self.activating_card_id;
        }
        let db = &self.game_state.card_database;
        let cards = match ZoneId::from_str(location) {
            Some(ZoneId::RevealedCards) => self.revealed_cards_scoped(child),
            _ => self
                .try_resolve_condition_player(child.get_target().unwrap_or("self"))
                .map_or_else(Vec::new, |player| {
                    crate::ability::util::zone_cards(player, location).to_vec()
                }),
        };
        cards
            .into_iter()
            .filter(|&id| id != -1 && filter.matches_with_mods(db, id, true, Some(&self.game_state.mods)))
            .collect()
    }

    /// 「「星空 凛」と「小泉花陽」がいる場合」 names TWO members. A compound AND
    /// of character-scoped location conditions must therefore find a DIFFERENT
    /// card for each child: a single DUO card printing both names is treated as
    /// EITHER one (Q314), so it can satisfy one child, never both.
    ///
    /// Only the three corpus shapes where every child is a character-scoped
    /// location condition opt into this; every other compound keeps its plain
    /// boolean AND.
    fn distinct_character_compound(&self, children: &[Box<Condition>]) -> Option<bool> {
        if children.is_empty()
            || children.iter().any(|c| {
                c.condition_type() != Some(ConditionType::LocationCondition)
                    || c.get_characters().is_none_or(|v| v.is_empty())
                    || c.get_location().is_none()
            })
        {
            return None;
        }
        let matches: Vec<Vec<i16>> = children
            .iter()
            .map(|child| self.location_character_matches(child))
            .collect();
        // Greedy fails on the exact case the ruling is about: DUO+RIN satisfies
        // 「凛いる」 with either card but 「花陽いる」 only with the DUO. Try the
        // alternatives so a card that is needed by a later child is not spent by
        // an earlier one. At most three children exist in the corpus.
        fn assign(matches: &[Vec<i16>], child: usize, used: &mut Vec<i16>) -> bool {
            if child == matches.len() {
                return true;
            }
            for &id in &matches[child] {
                if used.contains(&id) {
                    continue;
                }
                used.push(id);
                if assign(matches, child + 1, used) {
                    return true;
                }
                used.pop();
            }
            false
        }
        let verdict = assign(&matches, 0, &mut Vec::new());
        log::debug!(
            "[COMPOUND_DISTINCT] {} children satisfied by distinct cards = {}",
            children.len(),
            verdict
        );
        Some(verdict)
    }

    pub(crate) fn evaluate_compound_condition(&self, condition: &Condition) -> bool {
        if let Some(conditions) = condition.get_conditions() {
            let mut dbg = AbDebug::new();
            dbg.p(
                "COMPOUND",
                format_args!(
                    "{} sub-conditions, operator={}",
                    conditions.len(),
                    condition.get_operator().unwrap_or("and")
                ),
            );
            let op = condition.get_operator().unwrap_or("and");
            log::debug!(
                "[COMPOUND_EVAL] operator={} children={:?}",
                op,
                conditions
                    .iter()
                    .map(|child| child.condition_type())
                    .collect::<Vec<_>>()
            );
            #[cfg(not(feature = "no_std"))]
            let before = crate::ability::log::buffer_len();
            let (passed_count, result) = self.evaluate_condition_list(conditions, op);
            let result = if result && op == "and" {
                self.distinct_character_compound(conditions).unwrap_or(result)
            } else {
                result
            };
            #[cfg(not(feature = "no_std"))]
            let children = crate::ability::log::drain_verdicts_since(before);
            dbg.p(
                "COMPOUND",
                format_args!(
                    "→ {}/{} passed = {}",
                    passed_count,
                    conditions.len(),
                    if result { "PASS" } else { "FAIL" }
                ),
            );
            // The `format!` must sit INSIDE the gate: `push_cond_verdict`
            // discards its arguments when debug is off, but the caller still
            // paid a heap allocation to build `actual` on every compound
            // evaluation. Compound conditions run on the trigger scan, which
            // makes that one of the most frequent dead allocations in the
            // engine.
            #[cfg(not(feature = "no_std"))]
            if crate::ability::log::debug_enabled() {
                super::push_cond_verdict(
                    condition,
                    &format!("{}/{}", passed_count, conditions.len()),
                    result,
                    children,
                );
            }
            result
        } else {
            // Fail closed (D40): a MISSING conditions array is a parser
            // gap, unlike a present-but-empty list (vacuous `and` via
            // `evaluate_condition_list`). Corpus compound nodes all
            // carry the array (audited); pre-D40 this returned true.
            log::warn!("[COMPOUND] no conditions array — failing closed");
            #[cfg(not(feature = "no_std"))]
            super::push_cond_verdict(condition, "no conditions", false, vec![]);
            false
        }
    }

    pub(crate) fn evaluate_or_condition(&self, condition: &Condition) -> bool {
        if let Some(conditions) = condition.get_conditions() {
            #[cfg(not(feature = "no_std"))]
            let before = crate::ability::log::buffer_len();
            #[cfg_attr(feature = "no_std", allow(unused_variables))]
            let (cnt, result) = self.evaluate_condition_list(conditions, "or");
            #[cfg(not(feature = "no_std"))]
            let children = crate::ability::log::drain_verdicts_since(before);
            #[cfg(not(feature = "no_std"))]
            if crate::ability::log::debug_enabled() {
                super::push_cond_verdict(
                    condition,
                    &format!("{}/{} any", cnt, conditions.len()),
                    result,
                    children,
                );
            }
            result
        } else {
            // Missing array fails closed, as in the compound arm above
            // (a present-but-empty list still yields `any_pass = false`
            // through the list evaluator).
            log::warn!("[COMPOUND] or-condition with no conditions array — failing closed");
            false
        }
    }

    pub(crate) fn evaluate_any_of_condition(&self, condition: &Condition) -> bool {
        if let Some(any_of) = condition.get_any_of() {
            any_of
                .iter()
                .any(|condition_type| self.any_of_matches(condition_type))
        } else {
            // No `any_of` list is ever emitted today; a missing one is
            // a parser gap, not a pass (D40, same policy as above).
            log::warn!("[COMPOUND] any_of condition with no any_of array — failing closed");
            false
        }
    }
}
