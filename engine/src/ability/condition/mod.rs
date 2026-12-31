use core::sync::atomic::Ordering;

#[cfg(feature = "no_std")]
use alloc::vec::Vec;

use super::debug::AbDebug;
use crate::ability::debug::ABILITY_DEBUG;
#[cfg(feature = "serde_support")]
use crate::ability::enums::ConditionType;
use crate::ability::enums::ZoneId;
use crate::ability::queue::ConditionalChoice;
#[cfg(not(feature = "no_std"))]
use crate::ability::log::push_cond_verdict;
use crate::core::constants::CountCast;
#[cfg(feature = "serde_support")]
use crate::card::CardState;
use crate::card::{Condition, PositionInfo};
use crate::game_state::Phase;
// `String` is used by ungated describe helpers, so it is imported for every
// `no_std` target. `ToString`/`Vec` here are only reached from the serde-gated
// debug describe paths, so they keep the narrower gate.
#[cfg(all(feature = "no_std", feature = "serde_support"))]
use alloc::{
    string::ToString,
    vec::Vec,
};
#[cfg(feature = "serde_support")]
use serde_json::json;

/// Which evaluator a `Comparison` condition routes to. The classifier
/// (`ConditionContext::comparison_route`) owns the precedence chain; the
/// router just matches on the named route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ComparisonRoute {
    SelectedStatSuperlative,
    BladeSuperlative,
    Both,
    HighestCostOnStage,
    AllCost,
    Generic,
}

/// Which evaluator a `Location` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocationRoute {
    Plain,
    CardCount,
    MultiLocation,
}

/// Which evaluator a `Resource` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResourceRoute {
    Resource,
    CardBlade,
}

/// Which evaluator a `State` condition routes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StateRoute {
    StateChange,
    EnergyState,
    StageState,
}

pub(crate) fn comparison_default_count(condition: &Condition) -> u8 {
    if condition.get_location().is_some() || condition.get_card_type().is_some() {
        1
    } else {
        0
    }
}

pub(crate) fn stage_has_any_member(player: &crate::player::Player) -> bool {
    player.stage.stage.iter().any(|&id| id != -1)
}

/// One definition of the 「{{center.png|センター}}」 activation-position gate:
/// is `activating_card_id` sitting in one of the comma-separated slots on
/// `player`'s stage? Used both by the condition gate and by the standalone
/// effect-level check (effects with `activation_position` but no condition).
pub(crate) fn activation_position_gate_holds(
    player: &crate::player::Player,
    activating_card_id: Option<i16>,
    act_pos: &str,
) -> bool {
    act_pos.split(',').any(|p| {
        let Some(idx) = crate::ability::util::stage_position_index(p) else {
            return false;
        };
        idx < player.stage.stage.len()
            && activating_card_id.is_some_and(|cid| player.stage.stage[idx] == cid)
    })
}

/// Whether a condition's `source` marker means "the cards in question are the
/// ones the preceding effect just moved", rather than naming a zone.
///
/// Card text produces both spellings for the same idea, so evaluators that
/// count over moved cards must accept either. Five sites in `condition/card.rs`
/// were spelling the pair out by hand; this is the one place that decides.
///
/// Note this is deliberately NOT the same test as `route_location_condition`,
/// which matches only `"preceding_moved"`. Widening that router to accept both
/// spellings would change which evaluator handles those conditions, so the
/// narrow check there is left alone.
pub(crate) fn is_moved_source(source: &str) -> bool {
    source == "preceding_moved" || source == "previous_moved_cards"
}

/// Effect-owned context that a condition needs to evaluate, supplied by the
/// executor instead of deep-cloning and patching the `Condition` tree.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConditionEffectContext<'a> {
    pub position: Option<&'a PositionInfo>,
    pub activation_position: Option<&'a str>,
    pub group_names: Option<&'a [String]>,
    /// When the effect carries a position comparison, it must not be overlaid
    /// onto the condition (that comparison is a target filter, not a gate on
    /// the activating card).
    pub position_compare: bool,
}

impl<'a> ConditionEffectContext<'a> {
    pub fn from_effect(effect: &'a crate::card::AbilityEffect) -> Self {
        Self {
            position: effect.position_any(),
            activation_position: effect.activation_position_any(),
            group_names: effect.group_names_any().map(|v| v.as_slice()),
            position_compare: effect.position_compare_any().is_some(),
        }
    }
}

/// Read-only context for evaluating ability conditions.
/// Extracted from AbilityResolver to reduce the god-struct surface.
pub struct ConditionContext<'a> {
    pub game_state: &'a crate::game_state::GameState,
    pub activating_card_id: Option<i16>,
    pub moved_cards: &'a [i16],
    pub selected_card_ids: &'a [i16],
    /// Constituent names chosen with `selected_card_ids` (Q359), parallel
    /// indices. Empty outside name-choice flows; name-match conditions
    /// prefer the last entry when present.
    pub selected_names: &'a [crate::core::types::ArcStr],
    /// Whether a position change occurred this turn (fallback for snapshot).
    pub position_change_occurred: bool,
    /// Cached player reference for "self" target — resolved once at creation.
    self_player: Option<&'a crate::player::Player>,
    /// When true, skip the phase gate check in `check_phase_gate`.
    /// Used by `recalculate_constants` so constant abilities with phase
    /// restrictions (e.g. "during active phase") are always tracked.
    pub skip_phase_gate: bool,
    /// Effect-owned context for the condition being evaluated.
    pub(crate) effect_context: Option<ConditionEffectContext<'a>>,
    /// Identity of the root condition; only the root receives the position
    /// overlay (sub-conditions were never patched in the cloned-tree form).
    /// Never dereferenced — only compared with `core::ptr::eq`.
    pub(crate) overlay_root: Option<*const Condition>,
}

impl<'a> ConditionContext<'a> {
    /// Attach the executing effect's context to this evaluation. The position
    /// overlay applies to `root` only; group names merge recursively.
    pub fn with_effect_context(
        &self,
        root: &Condition,
        effect: &'a crate::card::AbilityEffect,
    ) -> Self {
        Self {
            effect_context: Some(ConditionEffectContext::from_effect(effect)),
            overlay_root: Some(root as *const Condition),
            ..*self
        }
    }

    fn root_overlay(&self, condition: &Condition) -> Option<ConditionEffectContext<'a>> {
        self.effect_context.filter(|ctx| {
            !ctx.position_compare
                && self
                    .overlay_root
                    .is_some_and(|root| core::ptr::eq(root, condition))
        })
    }

    /// Effective position for `condition`: its own position, or the effect's
    /// position overlaid on an unpositioned root condition.
    pub fn position<'c>(&'c self, condition: &'c Condition) -> Option<&'c PositionInfo> {
        if let Some(pos) = condition.get_position() {
            return Some(pos);
        }
        if condition.get_positions_characters().is_some() {
            return None;
        }
        self.root_overlay(condition).and_then(|ctx| ctx.position)
    }

    /// Effective activation-position gate for `condition`.
    pub fn activation_position<'c>(&'c self, condition: &'c Condition) -> Option<&'c str> {
        if let Some(pos) = condition.get_activation_position() {
            return Some(pos);
        }
        if condition.get_position().is_some() || condition.get_positions_characters().is_some() {
            return None;
        }
        self.root_overlay(condition).and_then(|ctx| {
            if ctx.position.is_some() {
                None
            } else {
                ctx.activation_position
            }
        })
    }

    /// Effective group names for `condition`: its own names, or the effect's
    /// names merged into nodes that filter by appearance or distinctness.
    pub fn group_names<'c>(&'c self, condition: &'c Condition) -> Option<&'c [String]> {
        let own = condition.get_group_names().filter(|g| !g.is_empty());
        if own.is_some() {
            return own;
        }
        let needs_merge =
            condition.condition_type() == Some(crate::ability::enums::ConditionType::AppearanceCondition)
                || condition.get_distinct().is_some_and(|d| d.is_distinct());
        if needs_merge {
            self.effect_context.and_then(|ctx| ctx.group_names)
        } else {
            None
        }
    }
}

impl<'a> ConditionContext<'a> {
    fn resolve_self_player(
        gs: &'a crate::game_state::GameState,
    ) -> Option<&'a crate::player::Player> {
        // Queue entry first: the owner is recorded there even when the
        // activating card sits in a transient buffer (looked-at pool,
        // ordering lists) that no zone scan can find. Then locate_card
        // (all zones incl. decks/under-cards) replaces the narrower
        // contains_card scan, which missed deck-resident owners.
        if let Some(entry) = gs.ability_queue.current_entry() {
            // Seat labels too ("p1"/"player1"), not just exact ids — the
            // gs-side resolver accepts both spellings (A1).
            match gs.try_seat_index_by_id(&entry.player_id) {
                Some(0) => return Some(&gs.player1),
                Some(_) => return Some(&gs.player2),
                None => {}
            }
        }
        gs.activating_card.and_then(|cid| {
            gs.locate_card(cid).map(|(seat, _)| {
                if seat == 0 {
                    &gs.player1
                } else {
                    &gs.player2
                }
            })
        })
    }

    fn build(
        game_state: &'a crate::game_state::GameState,
        moved_cards: &'a [i16],
        selected_card_ids: &'a [i16],
        self_player: Option<&'a crate::player::Player>,
    ) -> Self {
        ConditionContext {
            game_state,
            activating_card_id: game_state.activating_card,
            moved_cards,
            selected_card_ids,
            selected_names: &[],
            position_change_occurred: game_state.position_change_occurred_this_turn,
            self_player,
            skip_phase_gate: false,
            effect_context: None,
            overlay_root: None,
        }
    }

    pub fn new(game_state: &'a crate::game_state::GameState) -> Self {
        Self::build(game_state, &[], &[], Self::resolve_self_player(game_state))
    }

    pub fn new_with_self(
        game_state: &'a crate::game_state::GameState,
        self_player: Option<&'a crate::player::Player>,
    ) -> Self {
        Self::build(game_state, &[], &[], self_player)
    }

    pub fn with_moved_cards(
        game_state: &'a crate::game_state::GameState,
        moved_cards: &'a [i16],
    ) -> Self {
        Self::build(
            game_state,
            moved_cards,
            &[],
            Self::resolve_self_player(game_state),
        )
    }

    pub fn with_moved_and_selected(
        game_state: &'a crate::game_state::GameState,
        moved_cards: &'a [i16],
        selected_card_ids: &'a [i16],
    ) -> Self {
        Self::build(
            game_state,
            moved_cards,
            selected_card_ids,
            Self::resolve_self_player(game_state),
        )
    }

    /// Q359 variant carrying the constituent names chosen alongside the
    /// selected cards (parallel indices into `selected_card_ids`).
    pub fn with_moved_selected_names(
        game_state: &'a crate::game_state::GameState,
        moved_cards: &'a [i16],
        selected_card_ids: &'a [i16],
        selected_names: &'a [crate::core::types::ArcStr],
    ) -> Self {
        let mut ctx = Self::build(
            game_state,
            moved_cards,
            selected_card_ids,
            Self::resolve_self_player(game_state),
        );
        ctx.selected_names = selected_names;
        ctx
    }

    /// The `previous_selected` projection (E8): picked ids + chosen
    /// constituent names, with the lockstep guard applied in ONE place
    /// (`PreviousSelected::last_with_chosen`).
    pub(crate) fn previous_selected(&self) -> crate::ability::resolver::PreviousSelected<'_> {
        crate::ability::resolver::PreviousSelected {
            ids: self.selected_card_ids,
            chosen_names: self.selected_names,
        }
    }

    /// Returns true if the effect has no condition, or if its condition passes.
    /// Intended as a single-expression guard in sequential and handler loops:
    ///   `if !ConditionContext::new(gs).allows(action) { continue; }`
    /// replaces the repeated 4-line inline check pattern.
    #[inline]
    pub fn allows(&self, effect: &crate::card::AbilityEffect) -> bool {
        effect
            .condition
            .as_ref()
            .is_none_or(|c| self.evaluate_condition(c))
    }
}

impl<'a> ConditionContext<'a> {
    /// True when the gated ability's owner (`self_player`) is the active player.
    /// Unknown owner fails closed: the legacy both-arms-pass meant
    /// 「自分のメインフェイズ」and「相手のメインフェイズ」restrictions were
    /// silently ignored in ownerless contexts. `resolve_self_player` now
    /// finds the owner via the queue entry / locate_card, so a remaining
    /// `None` is a genuine transient-buffer card whose gate cannot be
    /// decided — abstaining (false) beats inverting the restriction.
    fn owner_is_active(&self) -> bool {
        match self.self_player {
            Some(p) => p.id == self.game_state.active_player().id,
            None => {
                log::warn!("[PHASE_GATE] owner_is_active: unknown owner fails closed (activating_card={:?})", self.activating_card_id);
                false
            }
        }
    }

    /// True when the owner is NOT the active player. Unknown owner fails
    /// closed (see `owner_is_active`).
    fn owner_is_opponent(&self) -> bool {
        match self.self_player {
            Some(p) => p.id != self.game_state.active_player().id,
            None => {
                log::warn!("[PHASE_GATE] owner_is_opponent: unknown owner fails closed (activating_card={:?})", self.activating_card_id);
                false
            }
        }
    }

    /// Phase gate: checks whether the condition's phase restriction (if any) is
    /// satisfied.  Handles "自分のメインフェイズ" (self's main phase),
    /// "相手のメインフェイズ" (opponent's main phase), and plain
    /// "メインフェイズ" (any main phase).
    pub fn check_phase_gate(&self, condition: &Condition) -> bool {
        if self.skip_phase_gate {
            return true;
        }
        let te = condition.get_trigger_event();
        let Some(phase) = condition
            .get_phase()
            .or_else(|| te.and_then(|t| t.phase.as_deref()))
        else {
            return true; // no phase restriction
        };
        // Phase membership only — owner matching is shared below.
        let phase_ok = match phase {
            "main" | "main_phase" => self.game_state.current_phase == Phase::Main,
            "active_phase" => self.game_state.current_phase == Phase::Active,
            "live_phase" => self.game_state.current_phase.is_live_phase(),
            _ => {
                // Corpus spellings audited (main/active_phase/live_phase
                // only); anything else is a parser gap, not a pass.
                log::warn!("[PHASE_GATE] unknown phase '{phase}' — failing closed");
                false
            }
        };
        if !phase_ok {
            return false;
        }
        match condition
            .get_phase_target()
            .or_else(|| te.and_then(|t| t.phase_target.as_deref()))
        {
            Some("self") => self.owner_is_active(),
            Some("opponent") => self.owner_is_opponent(),
            _ => true,
        }
    }

    /// Routes a `Comparison` condition to its sub-evaluator: both-value,
    /// highest-cost-on-stage, all-cost comparison, or generic comparison.
    fn route_comparison_condition(&self, condition: &Condition) -> bool {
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
    fn comparison_route(&self, condition: &Condition) -> ComparisonRoute {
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
    fn is_both_condition(condition: &Condition) -> bool {
        condition.get_values().is_some() && condition.get_operator().is_none()
    }

    /// highest_cost_on_stage_condition: position set, no count, no
    /// position_compare, and NO comparison_target (a set comparison_target,
    /// e.g. "opponent", means cross-player comparison instead).
    fn is_highest_cost_on_stage(&self, condition: &Condition) -> bool {
        self.position(condition).is_some()
            && condition.get_count().is_none()
            && condition.get_position_compare().is_none()
            && condition.get_comparison_target().is_none()
    }

    /// all_cost_comparison_condition: cost comparison, no position/count/values,
    /// comparison_target is either None or Self_, AND all=true.
    fn is_all_cost_comparison(&self, condition: &Condition) -> bool {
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
    fn route_location_condition(&self, condition: &Condition) -> bool {
        match self.location_route(condition) {
            LocationRoute::Plain => self.evaluate_location_condition(condition),
            LocationRoute::MultiLocation => self.evaluate_multi_location_condition(condition),
            LocationRoute::CardCount => self.evaluate_card_count_condition(condition),
        }
    }

    /// The single precedence chain deciding which `Location` evaluator runs.
    fn location_route(&self, condition: &Condition) -> LocationRoute {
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
    fn route_resource_condition(&self, condition: &Condition) -> bool {
        match self.resource_route(condition) {
            ResourceRoute::Resource => self.evaluate_resource_condition(condition),
            ResourceRoute::CardBlade => self.evaluate_card_blade_condition(condition),
        }
    }

    fn resource_route(&self, condition: &Condition) -> ResourceRoute {
        if condition.get_resource_type().is_some() {
            ResourceRoute::Resource
        } else {
            ResourceRoute::CardBlade
        }
    }

    /// Routes a `State` condition: from/to transitions, energy orientation,
    /// or plain stage state.
    fn route_state_condition(&self, condition: &Condition, has_energy_state: bool) -> bool {
        match self.state_route(condition, has_energy_state) {
            StateRoute::StateChange => self.evaluate_state_change_condition(condition),
            StateRoute::EnergyState => self.evaluate_energy_state_condition(condition),
            StateRoute::StageState => self.evaluate_state_condition(condition),
        }
    }

    fn state_route(&self, condition: &Condition, has_energy_state: bool) -> StateRoute {
        if condition.get_from_state().is_some() || condition.get_to_state().is_some() {
            StateRoute::StateChange
        } else if has_energy_state {
            StateRoute::EnergyState
        } else {
            StateRoute::StageState
        }
    }

    /// 優木せつ菜: 「それらのメンバーが持つハートの中にその色のハートがない場合」.
    ///
    /// The colour is chosen at runtime by `specify_heart_color` and lives in
    /// `conditional_choice`, so the parsed condition can only carry this flag.
    /// Counts the matching group members on the target stage and checks the
    /// chosen colour against their CURRENT hearts (copy / recolour / override
    /// / additive layers), not just the printed base, so a heart granted
    /// earlier in the live correctly closes the gate.
    pub(crate) fn evaluate_no_heart_color_from_choice(&self, condition: &Condition) -> bool {
        let chosen = self
            .game_state
            .ability_queue
            .current_entry()
            .and_then(|e| match &e.conditional_choice {
                Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                _ => None,
            });
        let Some(chosen) = chosen else {
            log::debug!("[HEART_ABSENCE] no conditional_choice -> false");
            return false;
        };
        let color: crate::card::HeartColor = chosen
            .parse()
            .unwrap_or(crate::card::HeartColor::Heart00);
        let Some(player) =
            self.try_resolve_condition_player(condition.get_target().unwrap_or("self"))
        else {
            return false;
        };
        // `specify_heart_color` stores the chosen colour as a `heart_override`
        // on the activating card so a later gain_resource can read it. That
        // override is bookkeeping, not a heart the member actually HAS, so it
        // must not close the printed absence gate (the card that specified the
        // colour is one of the members being inspected).
        let mut overrides = self.game_state.mods.heart_override.clone();
        if let Some(cid) = self.activating_card_id {
            if overrides.get(&cid).is_some_and(|(c, _)| *c == color) {
                overrides.remove(&cid);
            }
        }
        let groups = self.group_names(condition);
        let mut members = 0usize;
        let mut has_color = false;
        for &id in player.stage.stage.iter() {
            if id == crate::constants::EMPTY_SLOT {
                continue;
            }
            let card = match self.game_state.card_database.get_card(id) {
                Some(c) => c,
                None => continue,
            };
            if !card.is_member() {
                continue;
            }
            if let Some(groups) = groups {
                if !groups.is_empty()
                    && !groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(
                            &self.game_state.card_database,
                            id,
                            Some(g),
                        )
                    })
                {
                    continue;
                }
            }
            members += 1;
            let mut hearts = crate::core::stats_pipeline::member_original_hearts(
                &self.game_state.card_database,
                id,
                &overrides,
                &self.game_state.mods.heart_copy,
                &self.game_state.mods.heart_color_multiplier,
            );
            if let Some(mods) = self.game_state.mods.heart_modifiers.get(&id) {
                crate::core::stats_pipeline::apply_additive_heart_mods(
                    &mut hearts,
                    mods.iter().map(|(c, e)| (*c, e.total())),
                );
            }
            if hearts.get(&color).copied().unwrap_or(0) > 0 {
                has_color = true;
            }
        }
        let need = condition.get_count().unwrap_or(1) as usize;
        let verdict = members >= need && !has_color;
        log::debug!(
            "[HEART_ABSENCE] chosen={} members={} need={} has_color={} -> {}",
            chosen,
            members,
            need,
            has_color,
            verdict
        );
        verdict
    }

    /// Flag-encoded condition semantics, scoped to the variant that defines
    /// them. The parser encodes these as a boolean flag on `ConditionCommon`
    /// of one specific condition family; matching on the variant here keeps a
    /// stray flag on an unrelated node from hijacking evaluation.
    fn evaluate_variant_flag_condition(&self, condition: &Condition) -> Option<bool> {
        match condition {
            Condition::Location { .. } => {
                if condition.get_no_heart_color_from_choice().unwrap_or(false) {
                    return Some(self.evaluate_no_heart_color_from_choice(condition));
                }
                if condition.get_all_moved_heart_colors_included().unwrap_or(false) {
                    return Some(self.evaluate_all_moved_heart_colors_included(condition));
                }
            }
            Condition::Comparison { .. } => {
                if condition.get_changed_hearts_from_recolour().unwrap_or(false) {
                    return Some(self.evaluate_changed_hearts_from_recolour(condition));
                }
            }
            _ => {}
        }
        // 「合計N色のハートを持つ」: a total-heart tally over a non-stage zone.
        // The parser emits this on comparison/location/score_threshold
        // conditions; Temporal evaluates its own heart colours.
        if !matches!(condition, Condition::Temporal { .. })
            && condition.get_aggregate() == Some("total")
            && condition.get_heart_colors().is_some_and(|c| !c.is_empty())
            && ZoneId::from_str(condition.get_location().unwrap_or("")) != Some(ZoneId::Stage)
        {
            let location = condition.get_location().unwrap_or("");
            let target = condition.get_target().unwrap_or("self");
            if let Some(result) = self
                .try_resolve_condition_player(target)
                .and_then(|p| self.check_aggregate_total(condition, p, location))
            {
                return Some(result);
            }
        }
        None
    }

    /// 「これによりNつ以上のハートが〜になった場合」: count the hearts changed
    /// by the most recent recolour against the threshold.
    fn evaluate_changed_hearts_from_recolour(&self, condition: &Condition) -> bool {
        let changed = u32::from(self.game_state.mods.last_recolour_changed_count);
        let need = u32::from(condition.get_count().unwrap_or(1));
        let verdict = match condition.get_operator().map(|o| &*o) {
            Some(">") => changed > need,
            Some("=") => changed == need,
            Some("<") => changed < need,
            Some("<=") => changed <= need,
            _ => changed >= need,
        };
        log::debug!(
            "[RECOLOUR_COUNT] changed={} need={} op={:?} -> {}",
            changed,
            need,
            condition.get_operator().map(|o| &*o),
            verdict
        );
        verdict
    }

    /// 「そのメンバーカードが持つハートの色が、…すべてのメンバーが持つハートの色の
    /// 中にすべて含まれる場合」: every colour of the moved batch is present on
    /// the target stage's members.
    fn evaluate_all_moved_heart_colors_included(&self, condition: &Condition) -> bool {
        let moved: Vec<i16> = if self.moved_cards.is_empty() {
            self.game_state
                .recently_moved_cards()
                .unwrap_or_default()
                .to_vec()
        } else {
            self.moved_cards.to_vec()
        };
        let target = condition.get_target().unwrap_or("self");
        let (all, included) =
            crate::ability::util::moved_member_included_colours(self.game_state, &moved, target);
        log::debug!(
            "[HEART_INCLUSION] moved={:?} all={} included={}",
            moved,
            all,
            included
        );
        all
    }

    pub fn evaluate_condition(&self, condition: &Condition) -> bool {
        // A known-bad node aborts before any flag check or gate: it must never
        // produce a "maybe meaningful" verdict from incidental common fields.
        if matches!(condition, Condition::Unsupported { .. }) {
            log::warn!("[CONDITION] Unsupported condition kind — failing closed");
            return false;
        }
        if let Some(verdict) = self.evaluate_variant_flag_condition(condition) {
            return verdict;
        }

        let mut dbg = AbDebug::new();
        // Snapshot buffer before compound/or so children can be collected
        #[cfg(not(feature = "no_std"))]
        let before = crate::ability::log::buffer_len();
        // Handle compound/or first — they push their own verdicts with children
        //
        // This deliberately returns before the negation post-processing below, so a
        // top-level `negation` on a compound is NOT applied. That is safe because no card
        // in the corpus can produce one: 「Aがない、またはBがない」 parses to an `or` whose
        // LEGS each carry their own negation (applied by the child), and the whole-corpus
        // survey found zero 「でない」 / 「でない、または」 phrasings and zero disjunctions
        // with two or more negated legs.
        //
        // So this is a stated invariant, not an accident — and it is enforced from the
        // parser side by
        // `test_ability_invariants.py::test_or_condition_has_no_hoisted_qualifiers`, which
        // rejects a parent `negation` on any `compound`/`or_condition`. The day a card
        // genuinely needs a negated disjunction that test fails, and engine support can be
        // added then, deliberately and with a card to test against, rather than carrying an
        // unreachable branch that only ever executes under a hand-written Condition.
        if let Condition::Compound { .. } = condition {
            if condition.get_operator() == Some("or") {
                let r = self.evaluate_or_condition(condition);
                return r;
            }
            let r = self.evaluate_compound_condition(condition);
            return r;
        }
        // Phase gate: check phase/phase_target restrictions. This must run
        // BEFORE individual type evaluators so the gate applies universally.
        // Compound/or conditions handle phase internally via sub-condition
        // gates — the top-level gate is skipped for them above.
        if !self.check_phase_gate(condition) {
            return false;
        }
        // activation_position gate: a requirement on the ACTIVATING card's own stage
        // slot — the 「{{center.png|センター}}」 / 「{{left.png|左}}」 icon at the head of an
        // ability — as opposed to `position`, which constrains the zone the condition
        // inspects. Like the phase gate above, and for the same reason, this has to run
        // BEFORE the type dispatch so it applies to every condition type.
        //
        // It used to be checked only inside the location evaluator, which made it
        // unreachable for every other type. 高坂穂乃果's 「{{center.png|センター}}自分のライブ
        // カード置き場に『µ's』のカードがある場合…」 parses to a `group_condition`, so her
        // centre gate never ran: playing her live in a side area still granted the
        // blade 「すべての『μ's』のメンバーはブレードを得る」 to every qualifying member.
        // She is the shape, not the only case — any card whose position icon rides on a
        // non-location condition was ungated.
        //
        // The player is resolved as `self` rather than from the condition's own
        // `target`: the activating card is by definition on the activating player's
        // stage, so a condition with `target: "opponent"` would otherwise test the
        // activating card against the opponent's slots and always fail.
        if let Some(act_pos) = self.activation_position(condition) {
            let passes = self
                .try_resolve_condition_player("self")
                .is_some_and(|player| {
                    activation_position_gate_holds(
                        player,
                        self.activating_card_id,
                        act_pos,
                    )
                });
            if !passes {
                return false;
            }
        }
        // For all other types: run evaluator, then push generic verdict
        let result: bool = match condition {
            Condition::Appearance { .. } => self.evaluate_appearance_condition(condition),
            Condition::Comparison { .. } => self.route_comparison_condition(condition),
            Condition::Location { .. } => self.route_location_condition(condition),
            Condition::Resource { .. } => self.route_resource_condition(condition),
            Condition::Group { .. } => self.evaluate_group_condition(condition),
            Condition::PositionCond { .. } => self.evaluate_position_condition(condition),
            Condition::Temporal { .. } => self.evaluate_temporal_condition(condition),
            Condition::Movement { .. } => self.evaluate_movement_condition(condition),
            Condition::State { energy_state, .. } => {
                self.route_state_condition(condition, energy_state.is_some())
            }
            Condition::AbilityFilter { .. } => self.evaluate_ability_filter_condition(condition),
            Condition::AnyOf { .. } => self.evaluate_any_of_condition(condition),
            Condition::ScoreThreshold { .. } => self.evaluate_score_threshold_condition(condition),
            Condition::Choice { .. } => self.evaluate_choice_condition(condition),
            Condition::OpponentChoice { .. } => self.evaluate_opponent_choice_condition(condition),
            Condition::OpponentLiveSuccess { .. } => {
                self.evaluate_opponent_live_success_condition(condition)
            }
            Condition::Complex { .. } => self.evaluate_complex_condition(condition),
            Condition::NoExcessHeart { .. } => self.evaluate_no_excess_heart_condition(condition),
            Condition::AlwaysTrue { .. } => true,
            Condition::AllRevealedMatchHeartColor { .. } => {
                self.evaluate_all_revealed_match_heart_color(condition)
            }
            Condition::StageMembersShareHeartColour { .. } => {
                self.evaluate_stage_members_share_heart_colour(condition)
            }
            // Unreachable: `evaluate_condition` fails closed on Unsupported
            // before any flag check or gate. Kept for exhaustive matching.
            Condition::Unsupported { .. } => false,
            Condition::Compound { .. } => {
                // The decoder CAN produce top-level Compound (variant 0 →
                // build_compound). The pre-dispatch above normally handles it,
                // but route defensively instead of panicking from card data.
                if condition.get_operator() == Some("or") {
                    self.evaluate_or_condition(condition)
                } else {
                    self.evaluate_compound_condition(condition)
                }
            }
        };

        // One `common()` bind for the whole post-dispatch guard. Every
        // `condition.get_X()` is `self.common().and_then(|c| c.X)`, and
        // `common()` is a 21-arm match on the discriminant followed by a `Box`
        // deref — so the guard below used to re-match the same discriminant it
        // had just matched in the dispatch `match`, once per field read.
        // `get_heart_type` and `get_ability_filter` are variant-specific and
        // still go through their own accessors.
        let common = condition.common();

        let is_plain_location =
            matches!(condition, Condition::Location { .. }) && common.and_then(|c| c.count).is_none();

        let final_result = if common.and_then(|c| c.negation).unwrap_or(false)
            && !(matches!(condition, Condition::Location { .. })
                && common.and_then(|c| c.card_property.as_ref()).is_some())
            && !(matches!(condition, Condition::Movement { .. })
                && common.and_then(|c| c.card_property.as_ref()).is_some())
            && !(is_plain_location && condition.get_heart_type() == Some("all"))
            && !(is_plain_location
                && common.and_then(|c| c.location.as_deref()) == Some("revealed_cards")
                && self.game_state.revealed_cards.is_empty())
        {
            !result
        } else {
            result
        };
        // Push ONE verdict per condition with actual game state value.
        // Skip if the sub-type-specific evaluator already pushed a verdict
        // (e.g. comparison_condition, card_count_condition).
        #[cfg(not(feature = "no_std"))]
        {
            if crate::ability::log::debug_enabled()
                && crate::ability::log::buffer_len() <= before
            {
                let actual = self.describe_condition_actual(condition);
                push_cond_verdict(condition, &actual, final_result, vec![]);
            }
        }
        if ABILITY_DEBUG.load(Ordering::Relaxed) {
            let thresh = if matches!(condition, Condition::Comparison { .. }) {
                condition.get_count().unwrap_or(0)
            } else {
                1
            };
            let dbg_actual = if result {
                condition.get_count().unwrap_or(1)
            } else {
                0
            };
            dbg.condition(condition, dbg_actual, thresh, final_result);
        }

        if let Some(filter) = condition.get_ability_filter() {
            // MovementCondition handles ability_filter internally (applies to
            // the baton-touch source/replaced member, not the activating card).
            if !matches!(condition, Condition::Movement { .. }) {
                let filtered =
                    self.evaluate_ability_filter_condition_with_card_check(condition, filter);
                if !filtered {
                    return false;
                }
            }
        }

        final_result
    }

    /// Evaluates whether all cards in the revealed zone match the specified heart color.
    /// Reads the chosen heart color from conditional_choice (set by specify_heart_color action).
    /// Member cards must have the color in base_heart; live cards must have it in need_heart.
    pub fn evaluate_all_revealed_match_heart_color(&self, condition: &Condition) -> bool {
        let chosen_color = self.game_state.ability_queue.current_entry().and_then(|e| {
            match &e.conditional_choice {
                Some(ConditionalChoice::Str(s)) => Some(s.clone()),
                _ => None,
            }
        });
        let color = match chosen_color {
            Some(ref c) => c.clone(),
            None => {
                if let Some(cid) = self.activating_card_id {
                    if let Some(&override_color) =
                        self.game_state.mods.heart_color_multiplier.get(&cid)
                    {
                        format!("{}", override_color)
                    } else {
                        return false;
                    }
                } else {
                    return false;
                }
            }
        };
        let cards = &self.game_state.revealed_cards;
        let count = condition.get_count().unwrap_or(1).usize_count();
        let operator = condition.get_operator().unwrap_or(">=");
        let card_db = &self.game_state.card_database;

        let matching = cards
            .iter()
            .filter(|&&cid| {
                crate::ability::util::card_matches_heart_colors(card_db, cid, core::slice::from_ref(&color))
            })
            .count()
            .u8_count();

        crate::ability::util::compare_counts(Some(operator), matching, count.u8_count())
    }

    /// 「それらのメンバーが同じ色のハートを持つ場合」 — the stage members matching this
    /// condition's filters share at least one BASE heart colour.
    ///
    /// The set is chosen exactly as a `group_condition`/`card_count_condition`
    /// would choose it (target player, group filter, member card type), then the
    /// members' printed base-heart colour sets are intersected. An empty stage,
    /// or a stage where no single colour appears on every member, fails.
    ///
    /// Base hearts, not current hearts: the printed text says 「同じ色のハートを
    /// 持つ」 about the members themselves, and modifiers belong to effects that
    /// this gate is checking, not to the property it tests.
    pub fn evaluate_stage_members_share_heart_colour(&self, condition: &Condition) -> bool {
        let target = condition.get_target().unwrap_or("self");
        let Some(player) = self.try_resolve_condition_player(target) else {
            return false;
        };
        let groups = self.group_names(condition).unwrap_or(&[]);
        let card_db = &self.game_state.card_database;
        let members: Vec<i16> = player
            .stage
            .stage
            .iter()
            .copied()
            .filter(|&cid| cid != -1)
            .filter(|&cid| {
                card_db.get_card(cid).is_some_and(|c| {
                    c.is_member()
                        && (groups.is_empty()
                            || groups.iter().any(|g| {
                                crate::ability::util::card_matches_group_str(card_db, cid, Some(g))
                            }))
                })
            })
            .collect();
        log::debug!(
            "[SHARED_COLOUR] target={} groups={:?} members={:?}",
            target,
            groups,
            members
        );
        if members.is_empty() {
            return false;
        }
        // 「…が3人以上おり、かつ、それらのメンバーが…」 — the count clause rides on the
        // same set, so it is checked here rather than as a sibling compound leg.
        if let Some(count) = condition.get_count() {
            if members.len() < count as usize {
                log::debug!(
                    "[SHARED_COLOUR] only {} matching members, need {}",
                    members.len(),
                    count
                );
                return false;
            }
        }
        // Intersect the printed base-heart colour sets.
        let mut shared: Option<Vec<crate::card::HeartColor>> = None;
        for cid in &members {
            let Some(card) = card_db.get_card(*cid) else { return false };
            let Some(ref bh) = card.base_heart else { return false };
            let colours: Vec<crate::card::HeartColor> = bh.hearts.keys().copied().collect();
            shared = Some(match shared {
                None => colours,
                Some(prev) => prev
                    .into_iter()
                    .filter(|c| colours.contains(c))
                    .collect(),
            });
            if shared.as_ref().is_some_and(|s| s.is_empty()) {
                log::debug!("[SHARED_COLOUR] no common colour after card {}", cid);
                return false;
            }
        }
        let has_shared = shared.is_some_and(|s| !s.is_empty());
        log::debug!("[SHARED_COLOUR] verdict={}", has_shared);
        has_shared
    }

    /// Evaluate condition and return structured actual value for debug display.
    /// Same as evaluate_condition but also returns the measured runtime value
    /// (count, score, bool, etc.) that was compared against the condition threshold.
    /// Used by the /api/debug/conditions endpoint — purely read-only.
    #[cfg(feature = "serde_support")]
    pub fn evaluate_condition_debug(&self, condition: &Condition) -> (bool, serde_json::Value) {
        let passed = self.evaluate_condition(condition);
        let actual_str = self.describe_condition_actual(condition);
        let count = self.get_count_for_condition(condition);
        let ct = condition.condition_type();
        let threshold = match ct {
            Some(ConditionType::ComparisonCondition) => condition.get_count().unwrap_or(0),
            Some(ConditionType::ScoreThresholdCondition) => condition.get_count().unwrap_or(0),
            Some(ConditionType::CardCountCondition) => condition.get_count().unwrap_or(1),
            Some(ConditionType::CardBladeCondition) => condition.get_count().unwrap_or(1),
            _ => condition.get_count().unwrap_or(0),
        };
        (
            passed,
            json!({
                "measure": actual_str,
                "threshold": threshold,
                "count": count,
            }),
        )
    }

    /// Query game state to produce a human-readable "actual" string for this condition.
    /// This runs immediately after evaluation (game state is fresh).
    #[cfg(feature = "serde_support")]
    fn describe_condition_actual(&self, condition: &Condition) -> String {
        let ct = condition.condition_type();
        match ct {
            Some(ConditionType::AppearanceCondition) => self.describe_appearance_actual(condition),
            Some(ConditionType::ComparisonCondition) => {
                let count = self.get_count_for_condition(condition);
                format!("{}", count)
            }
            Some(ConditionType::BothCondition) => {
                let count = self.get_count_for_condition(condition);
                let vals = condition
                    .get_values()
                    .map(|v| format!("{:?}", v))
                    .unwrap_or_default();
                format!("count={}, values={}", count, vals)
            }
            Some(ConditionType::CardCountCondition) => {
                let count = self.get_count_for_condition(condition);
                format!("{}", count)
            }
            Some(ConditionType::CardBladeCondition) => {
                if let Some(op) = condition.get_operator() {
                    format!(
                        "{} {} {}",
                        "ブレード",
                        op,
                        condition.get_count().unwrap_or(1)
                    )
                } else {
                    String::new()
                }
            }
            Some(ConditionType::GroupCondition) => {
                let player =
                    self.try_resolve_condition_player(condition.get_target().unwrap_or("self"));
                let loc = condition.get_location().unwrap_or("stage");
                let ids: Vec<i16> = match ZoneId::from_str(loc) {
                    Some(ZoneId::Stage) => player.map_or_else(Vec::new, |p| {
                        p.stage
                            .stage
                            .iter()
                            .filter(|&&id| id != -1)
                            .copied()
                            .collect()
                    }),
                    _ => vec![],
                };
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name.to_string())
                    })
                    .collect();
                if names.is_empty() {
                    "不在".into()
                } else {
                    format!("在籍=[{}]", names.join(","))
                }
            }
            Some(ConditionType::PositionCondition) => {
                let player =
                    self.try_resolve_condition_player(condition.get_target().unwrap_or("self"));
                let ids: Vec<(usize, &i16)> = player.map_or_else(Vec::new, |p| {
                    p.stage
                        .stage
                        .iter()
                        .enumerate()
                        .filter(|(_, &id)| id != -1)
                        .collect()
                });
                if ids.is_empty() {
                    "不在".into()
                } else {
                    let pos_names = ["左", "中", "右"];
                    let desc: Vec<String> = ids
                        .iter()
                        .map(|(i, &id)| {
                            let name = self
                                .game_state
                                .card_database
                                .get_card(id)
                                .map(|c| c.name.to_string())
                                .unwrap_or_default();
                            format!("{}:{}", pos_names[*i], name)
                        })
                        .collect();
                    desc.join(", ")
                }
            }
            Some(ConditionType::LocationCondition) => {
                let loc = condition.get_location().unwrap_or("");
                if let Some(pos) = condition.get_position() {
                    let pos_str = pos.get_position().unwrap_or("?");
                    format!("位置={}", pos_str)
                } else {
                    loc.to_string()
                }
            }
            Some(ConditionType::StateCondition) => {
                let state = condition.get_state().map(|s| s.as_str()).unwrap_or("状態");
                let target = condition.get_target().unwrap_or("self");
                let player = self.try_resolve_condition_player(target);
                let resource_type = condition.get_resource_type();
                if resource_type == Some("energy") {
                    let active = player.map_or(0, |p| p.energy_zone.active_count());
                    let total = player.map_or(0, |p| p.energy_zone.cards.len());
                    format!("エネルギー active={}/{}", active, total)
                } else {
                    let loc = condition.get_location().unwrap_or("stage");
                    let stage_cards: Vec<i16> = match ZoneId::from_str(loc) {
                        Some(ZoneId::Stage) => player.map_or_else(Vec::new, |p| {
                            p.stage
                                .stage
                                .iter()
                                .filter(|&&id| id != -1)
                                .copied()
                                .collect()
                        }),
                        _ => vec![],
                    };
                    let matching = stage_cards
                        .iter()
                        .filter(|&&cid| {
                            crate::ability::util::orientation_matches_state(
                                self.game_state.mods.get_orientation_modifier(cid),
                                state,
                            )
                        })
                        .count();
                    format!(
                        "{}状態のメンバー={}枚 (ステージ計{}枚)",
                        state,
                        matching,
                        stage_cards.len()
                    )
                }
            }
            Some(ConditionType::MovementCondition) => {
                let mov = condition.get_movement().unwrap_or("?");
                let count = self
                    .game_state
                    .recently_moved_cards()
                    .as_ref()
                    .map(|v| v.len())
                    .unwrap_or(0);
                format!("移動={}, 移動枚数={}", mov, count)
            }
            Some(ConditionType::TemporalCondition) => {
                let appeared = self.game_state.cards_appeared_this_turn.len();
                let moved = self.game_state.cards_moved_this_turn.len();
                format!("登場={}, 移動={}", appeared, moved)
            }
            Some(ConditionType::NoExcessHeart) => {
                if self.no_excess_heart_flag(condition.get_target().unwrap_or("self")) {
                    "余剰ハートなし".into()
                } else {
                    "余剰ハートあり".into()
                }
            }
            Some(ConditionType::AnyOfCondition) => {
                if let Some(ref any_of) = condition.get_any_of() {
                    format!("条件={:?}", any_of)
                } else {
                    String::new()
                }
            }
            Some(ConditionType::ChoiceCondition) => {
                if let Some(opts) = condition.get_options() {
                    format!("選択肢={}個", opts.len())
                } else {
                    "選択肢なし".into()
                }
            }
            Some(ConditionType::EnergyStateCondition) => condition
                .get_state()
                .map(CardState::as_str)
                .map(|s| format!("エネルギー状態={}", s))
                .unwrap_or_default(),
            Some(ConditionType::StateChangeCondition) => {
                let from = condition.get_from_state().unwrap_or("?");
                let to = condition.get_to_state().unwrap_or("?");
                format!("状態変化: {}→{}", from, to)
            }
            Some(ConditionType::AllCostComparisonCondition) => {
                let op = condition.get_operator().unwrap_or(">");
                format!("全コスト比較{}?", op)
            }
            Some(ConditionType::ScoreThresholdCondition) => {
                let op = condition.get_operator().unwrap_or(">=");
                format!("スコア{} {}?", op, condition.get_count().unwrap_or(1))
            }
            Some(ConditionType::ResourceCondition) => {
                format!("資源={}", condition.get_resource_type().unwrap_or("?"))
            }
            _ => String::new(),
        }
    }

    #[cfg(feature = "serde_support")]
    fn describe_appearance_actual(&self, condition: &Condition) -> String {
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);
        let location = condition.get_location().unwrap_or("");

        // Check position constraints first
        let mut position_str = String::new();
        if let Some(pos) = condition.get_position() {
            position_str = format!("位置={}", pos.get_position().unwrap_or("?"));
        } else if let Some(ref act_pos) = condition.get_activation_position() {
            let card_id = self.activating_card_id;
            let ok = player.is_some_and(|pl| {
                act_pos.split(',').any(|p| {
                    let Some(idx) = crate::ability::util::stage_position_index(p) else {
                        return true;
                    };
                    idx < pl.stage.stage.len()
                        && card_id.is_some()
                        && pl.stage.stage[idx] == card_id.unwrap()
                })
            });
            if ok {
                position_str = format!("位置=OK({})", act_pos);
            } else {
                let actual_pos = card_id
                    .and_then(|id| {
                        player.and_then(|pl| {
                            pl.stage
                                .stage
                                .iter()
                                .position(|&c| c == id)
                                .map(|i| ["左", "中", "右"][i])
                        })
                    })
                    .unwrap_or("?");
                position_str = format!("位置=不適合(現在{}、期待{})", actual_pos, act_pos);
            }
        }

        match ZoneId::from_str(location) {
            Some(ZoneId::Stage) => {
                let stage_ids: Vec<i16> = player.map_or_else(Vec::new, |p| {
                    p.stage
                        .stage
                        .iter()
                        .filter(|&&id| id != -1)
                        .copied()
                        .collect()
                });
                if stage_ids.is_empty() {
                    return format!("不在 {}", position_str).trim().to_string();
                }
                // Card side reads the precomputed key; needles are canonical
                // from the parser, so nothing below normalises.
                let stage_names: Vec<crate::core::types::ArcStr> = stage_ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name_key.clone())
                    })
                    .collect();
                // Check character match. `chars` is squashed at generation time
                // and `stage_names` is `name_key`, so no normalisation here.
                if let Some(chars) = condition.get_characters() {
                    for ch in chars {
                        let found = stage_names.iter().any(|n| n.contains(ch.as_str()));
                        if !found {
                            return format!("{}不在 {}", ch, position_str).trim().to_string();
                        }
                    }
                    // All matched — check cost_reference
                    if let Some(ref ref_char) = condition.get_cost_reference_character() {
                        let subject = &chars[0];
                        let cost_of_named = |want: &str| {
                            stage_ids
                                .iter()
                                .filter_map(|&cid| {
                                    let card = self.game_state.card_database.get_card(cid)?;
                                    let n = &card.name_key;
                                    n.contains(want).then_some(card.cost).flatten()
                                })
                                .next()
                        };
                        let sub_cost = cost_of_named(subject);
                        let ref_cost = cost_of_named(ref_char);
                        let op = condition
                            .get_cost_reference_operator()
                            .map(|o| o.as_str())
                            .unwrap_or(">");
                        let cost_part = match (sub_cost, ref_cost) {
                            (Some(sc), Some(rc)) => format!(
                                "{}コスト({}) {} {}コスト({})",
                                subject, sc, op, ref_char, rc
                            ),
                            (Some(sc), None) => {
                                format!("{}コスト({}) {} {} (不在)", subject, sc, op, ref_char)
                            }
                            (None, Some(rc)) => {
                                format!("{}(不在) {} {}コスト({})", subject, op, ref_char, rc)
                            }
                            (None, None) => format!("{}も{}も不在", subject, ref_char),
                        };
                        let cost_part = if position_str.is_empty() {
                            cost_part
                        } else {
                            format!("{} {}", cost_part, position_str)
                        };
                        return cost_part;
                    }
                }
                // No cost reference, or no characters named: the roster itself is
                // the description. Both branches are the same text.
                let names: Vec<String> = stage_ids
                    .iter()
                    .filter_map(|&cid| {
                        self.game_state
                            .card_database
                            .get_card(cid)
                            .map(|c| c.name.to_string())
                    })
                    .collect();
                if position_str.is_empty() {
                    format!("在籍=[{}]", names.join(", "))
                } else {
                    format!("在籍=[{}] {}", names.join(", "), position_str)
                }
            }
            Some(ZoneId::Hand) => {
                format!("手札={}枚", player.map_or(0, |p| p.hand.cards.len()))
            }
            Some(ZoneId::Discard) => format!(
                "控え室={}枚",
                player.map_or(0, |p| p.waitroom.cards.len())
            ),
            _ => String::new(),
        }
    }
}

mod card;
mod ability_filter;
mod appearance;
mod card_count;
mod group;
mod location;
mod movement;
mod comparison;
pub(crate) use comparison::most_hearts_on_both_stages;
mod compound;
mod predicates;
mod state;
