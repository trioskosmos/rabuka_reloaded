//! Explicit condition-route dispatch (§2.2).
//!
//! Every `Location`, `Comparison`, `Resource` and `State` condition carries a
//! parser-emitted `ConditionRoute` (stamped at extraction by
//! `cards/ability_extraction/parser_routes.py`, including the enclosing
//! effect's position overlay for an effect-root condition). This module is the
//! ONE place the engine maps that typed route onto an evaluator; it never
//! inspects sibling fields to decide which evaluator runs.
//!
//! The precedence chains that used to live here (`negation` polarity on the
//! plain-location path vs. double negation on the count path, moved-card
//! sources forcing the count path, `values`-without-`operator` meaning both,
//! position overlays flipping comparison routes, …) are now owned by the
//! parser. A missing route (hand-built condition, or an old wire value) or a
//! route from another family fails closed with an error log.

use super::ConditionContext;
use crate::card::{Condition, ConditionRoute};

impl<'a> ConditionContext<'a> {
    /// Routes a `Comparison` condition to its parser-selected evaluator.
    pub(super) fn route_comparison_condition(&self, condition: &Condition) -> bool {
        let is_both =
            condition.get_target() == Some("both") || condition.get_scope() == Some("both");
        match condition.condition_route() {
            Some(ConditionRoute::ComparisonSelectedStatSuperlative) => {
                log::debug!("[ROUTE] selected-stat superlative");
                self.evaluate_selected_stat_greater_than_all(condition, is_both)
            }
            Some(ConditionRoute::ComparisonBladeSuperlative) => {
                log::debug!("[ROUTE] selected-blade superlative");
                self.evaluate_blade_greater_than_all(condition, is_both)
            }
            Some(ConditionRoute::ComparisonBoth) => self.evaluate_both_condition(condition),
            Some(ConditionRoute::ComparisonHighestCostOnStage) => {
                self.evaluate_highest_cost_on_stage_condition(condition)
            }
            Some(ConditionRoute::ComparisonAllCost) => {
                self.evaluate_all_cost_comparison_condition(condition)
            }
            Some(ConditionRoute::ComparisonGeneric) => self.evaluate_comparison_condition(condition),
            other => {
                log::error!(
                    "[ROUTE] comparison condition has non-comparison/missing route {:?} — failing closed",
                    other
                );
                false
            }
        }
    }

    /// Routes a `Location` condition to its parser-selected evaluator.
    pub(super) fn route_location_condition(&self, condition: &Condition) -> bool {
        match condition.condition_route() {
            Some(ConditionRoute::LocationPlain) => self.evaluate_location_condition(condition),
            Some(ConditionRoute::LocationCardCount) => self.evaluate_card_count_condition(condition),
            Some(ConditionRoute::LocationMultiLocation) => {
                self.evaluate_multi_location_condition(condition)
            }
            other => {
                log::error!(
                    "[ROUTE] location condition has non-location/missing route {:?} — failing closed",
                    other
                );
                false
            }
        }
    }

    /// Routes a `Resource` condition to its parser-selected evaluator.
    pub(super) fn route_resource_condition(&self, condition: &Condition) -> bool {
        match condition.condition_route() {
            Some(ConditionRoute::ResourceResource) => self.evaluate_resource_condition(condition),
            Some(ConditionRoute::ResourceCardBlade) => self.evaluate_card_blade_condition(condition),
            other => {
                log::error!(
                    "[ROUTE] resource condition has non-resource/missing route {:?} — failing closed",
                    other
                );
                false
            }
        }
    }

    /// Routes a `State` condition to its parser-selected evaluator.
    pub(super) fn route_state_condition(&self, condition: &Condition) -> bool {
        match condition.condition_route() {
            Some(ConditionRoute::StateStateChange) => {
                self.evaluate_state_change_condition(condition)
            }
            Some(ConditionRoute::StateEnergyState) => self.evaluate_energy_state_condition(condition),
            Some(ConditionRoute::StateStageState) => self.evaluate_state_condition(condition),
            other => {
                log::error!(
                    "[ROUTE] state condition has non-state/missing route {:?} — failing closed",
                    other
                );
                false
            }
        }
    }
}
