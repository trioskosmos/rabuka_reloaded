//! Explicit, typed condition-route classifiers (§2.2). One precedence table
//! per condition family decides which evaluator handles a parsed condition;
//! dispatch in `mod.rs` matches on these named routes rather than repeating
//! field-shape predicates at the call site.
//!
//! Until the parser emits distinct condition types on the wire, the classifiers
//! still derive the route from field presence — but the derivation now lives in
//! ONE place with total, named return types.

use super::ConditionContext;
use super::is_moved_source;
use crate::card::Condition;

/// Which evaluator a `Comparison` condition routes to. The classifier
/// (`ConditionContext::comparison_route`) owns the precedence chain; the
/// router just matches on the named route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ComparisonRoute {
    SelectedStatSuperlative,
    BladeSuperlative,
    Both,
    HighestCostOnStage,
    AllCost,
    Generic,
}

/// Which evaluator a `Location` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LocationRoute {
    Plain,
    CardCount,
    MultiLocation,
}

/// Which evaluator a `Resource` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResourceRoute {
    Resource,
    CardBlade,
}

/// Which evaluator a `State` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StateRoute {
    StateChange,
    EnergyState,
    StageState,
}

impl<'a> ConditionContext<'a> {

    /// Routes a `Comparison` condition to its sub-evaluator: both-value,
    /// highest-cost-on-stage, all-cost comparison, or generic comparison.
    pub(super) fn route_comparison_condition(&self, condition: &Condition) -> bool {
        let is_both =
            condition.get_target() == Some("both") || condition.get_scope() == Some("both");
        match self.comparison_route(condition) {
            ComparisonRoute::SelectedStatSuperlative => {
                log::debug!("[ROUTE] selected-stat superlative");
                self.evaluate_selected_stat_greater_than_all(condition, is_both)
            }
            ComparisonRoute::BladeSuperlative => {
                log::debug!("[ROUTE] selected-blade superlative");
                self.evaluate_blade_greater_than_all(condition, is_both)
            }
            ComparisonRoute::Both => self.evaluate_both_condition(condition),
            ComparisonRoute::HighestCostOnStage => {
                self.evaluate_highest_cost_on_stage_condition(condition)
            }
            ComparisonRoute::AllCost => self.evaluate_all_cost_comparison_condition(condition),
            ComparisonRoute::Generic => self.evaluate_comparison_condition(condition),
        }
    }

    /// The single precedence chain deciding which `Comparison` evaluator runs.
    pub(super) fn comparison_route(&self, condition: &Condition) -> ComparisonRoute {
        // Superlatives over the SELECTED card are emitted as
        // `comparison_condition` (bp7-028, bp8-025). They must be decided here,
        // before the generic numeric path: without a count operand that path
        // reads a missing bound as 0 and answers from an unrelated tally.
        if condition.get_heart_greater_than_all().unwrap_or(false)
            || condition.get_cost_greater_than_all().unwrap_or(false)
        {
            return ComparisonRoute::SelectedStatSuperlative;
        }
        if condition.get_blade_greater_than_all().unwrap_or(false) {
            return ComparisonRoute::BladeSuperlative;
        }
        if Self::is_both_condition(condition) {
            return ComparisonRoute::Both;
        }
        if self.is_highest_cost_on_stage(condition) {
            return ComparisonRoute::HighestCostOnStage;
        }
        if self.is_all_cost_comparison(condition) {
            return ComparisonRoute::AllCost;
        }
        ComparisonRoute::Generic
    }

    /// both_condition: has values but NO operator and NO comparison_type.
    pub(super) fn is_both_condition(condition: &Condition) -> bool {
        condition.get_values().is_some() && condition.get_operator().is_none()
    }

    /// highest_cost_on_stage_condition: position set, no count, no
    /// position_compare, and NO comparison_target (a set comparison_target,
    /// e.g. "opponent", means cross-player comparison instead).
    pub(super) fn is_highest_cost_on_stage(&self, condition: &Condition) -> bool {
        self.position(condition).is_some()
            && condition.get_count().is_none()
            && condition.get_position_compare().is_none()
            && condition.get_comparison_target().is_none()
    }

    /// all_cost_comparison_condition: cost comparison, no position/count/values,
    /// comparison_target is either None or Self_, AND all=true.
    pub(super) fn is_all_cost_comparison(&self, condition: &Condition) -> bool {
        condition.get_comparison_type() == Some("cost")
            && self.position(condition).is_none()
            && condition.get_count().is_none()
            && condition.get_values().is_none()
            && (condition.get_comparison_target().is_none()
                || condition.get_comparison_target() == Some(crate::card::ComparisonTarget::Self_))
            && condition.get_all().unwrap_or(false)
    }

    /// Routes a `Location` condition: counted (or preceding-moved) checks go to
    /// the card-count evaluator — or the combined-zone one for distinct
    /// multi-location conditions — while plain presence uses location.
    pub(super) fn route_location_condition(&self, condition: &Condition) -> bool {
        match self.location_route(condition) {
            LocationRoute::Plain => self.evaluate_location_condition(condition),
            LocationRoute::MultiLocation => self.evaluate_multi_location_condition(condition),
            LocationRoute::CardCount => self.evaluate_card_count_condition(condition),
        }
    }

    /// The single precedence chain deciding which `Location` evaluator runs.
    pub(super) fn location_route(&self, condition: &Condition) -> LocationRoute {
        // `no_blade_heart` must reach `evaluate_location_condition`, even when it also
        // carries a `count`. The plain card counter reads `negation` as PROPERTY
        // polarity (see `CardFilter::check_card_property`), which is the encoding the
        // `card_count_condition` family still uses — so sending this variant there
        // would negate it a second time and 「…を持たないカードが0枚」 would come out
        // as 「…を持つカードが1枚以上」 (PL!S-bp3-019-L).
        //
        // Deliberately narrow: `has_blade_heart` + `negation` stays on the count path,
        // where that polarity reading is what the 11 `card_count_condition` nodes
        // (and `preceding_moved` sources such as PL!SP-bp5-002) depend on.
        //
        // …but NOT when the counted set is the cards a preceding step MOVED.
        // `evaluate_location_condition` has no moved-source path at all, so a
        // `no_blade_heart` filter over 「それらの中に」 returned false
        // unconditionally (PL!N-bp8-030-L). `resolve_moved_cards_source` reads
        // `CardProperty::NoBladeHeart` as a per-card property, which is the same
        // polarity the printed clause means, so the count path is correct there.
        let moved_source = condition.get_source().is_some_and(is_moved_source);
        if condition.get_card_property() == Some(crate::card::CardProperty::NoBladeHeart)
            && !moved_source
        {
            return LocationRoute::Plain;
        }
        if condition.get_count().is_some() || moved_source {
            if condition.get_distinct().is_some_and(|d| d.is_distinct())
                && condition.get_locations().is_some()
            {
                LocationRoute::MultiLocation
            } else {
                LocationRoute::CardCount
            }
        } else {
            LocationRoute::Plain
        }
    }

    /// Routes a `Resource` condition to the resource or blade evaluator.
    pub(super) fn route_resource_condition(&self, condition: &Condition) -> bool {
        match self.resource_route(condition) {
            ResourceRoute::Resource => self.evaluate_resource_condition(condition),
            ResourceRoute::CardBlade => self.evaluate_card_blade_condition(condition),
        }
    }

    pub(super) fn resource_route(&self, condition: &Condition) -> ResourceRoute {
        if condition.get_resource_type().is_some() {
            ResourceRoute::Resource
        } else {
            ResourceRoute::CardBlade
        }
    }

    /// Routes a `State` condition: from/to transitions, energy orientation,
    /// or plain stage state.
    pub(super) fn route_state_condition(&self, condition: &Condition, has_energy_state: bool) -> bool {
        match self.state_route(condition, has_energy_state) {
            StateRoute::StateChange => self.evaluate_state_change_condition(condition),
            StateRoute::EnergyState => self.evaluate_energy_state_condition(condition),
            StateRoute::StageState => self.evaluate_state_condition(condition),
        }
    }

    pub(super) fn state_route(&self, condition: &Condition, has_energy_state: bool) -> StateRoute {
        if condition.get_from_state().is_some() || condition.get_to_state().is_some() {
            StateRoute::StateChange
        } else if has_energy_state {
            StateRoute::EnergyState
        } else {
            StateRoute::StageState
        }
    }
}
