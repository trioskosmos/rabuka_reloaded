//! Common gate and check functions for ability resolution.
//! Extracts repeated patterns from resolver.rs into reusable, composable units.

use crate::ability::types::Choice;
use crate::card::{Ability, AbilityEffect};
use crate::game_state::GameState;
use smallvec::SmallVec;

#[cfg(feature = "no_std")]
use alloc::{
    format,
    string::{String, ToString},
};

/// Typed reason a gate stopped ability resolution.
///
/// Previously `GateResult::Stop` carried two English prose strings and the
/// resolver compared them by equality (`result_type == "skipped"`,
/// `reason == "optional cost not paid"`) to decide control flow. Enum variants
/// make that decision exhaustive; `result_type()` / `reason()` only render the
/// canonical strings for the rule log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateOutcome {
    UseLimit { used: u8, limit: u8 },
    ActivationKeywords,
    PostCostPosition,
    OptionalCostNotPaid,
    NonStackable,
    IncompletePlacement,
}

impl GateOutcome {
    pub fn result_type(self) -> &'static str {
        match self {
            Self::ActivationKeywords | Self::PostCostPosition => "position_fail",
            Self::UseLimit { .. }
            | Self::OptionalCostNotPaid
            | Self::NonStackable
            | Self::IncompletePlacement => "skipped",
        }
    }

    pub fn is_skipped(self) -> bool {
        self.result_type() == "skipped"
    }

    pub fn reason(self) -> String {
        match self {
            Self::UseLimit { used, limit } => {
                format!("Ability already used {} of {} times this turn", used, limit)
            }
            Self::ActivationKeywords => "Activation keywords not satisfied".to_string(),
            Self::PostCostPosition => "position requirement not met".to_string(),
            Self::OptionalCostNotPaid => "optional cost not paid".to_string(),
            Self::NonStackable => "non-stackable effect already active".to_string(),
            Self::IncompletePlacement => "placement incomplete (Q118)".to_string(),
        }
    }
}

/// Result of a gate check — either continue or stop with a typed outcome.
#[derive(Debug, Clone, PartialEq)]
pub enum GateResult {
    Continue,
    Stop(GateOutcome),
}

impl GateResult {
    #[inline]
    pub fn stop(outcome: GateOutcome) -> Self {
        Self::Stop(outcome)
    }

    #[inline]
    pub fn is_stop(&self) -> bool { matches!(self, Self::Stop(_)) }
}

/// Gate function signatures, as plain `fn` pointers rather than `dyn Fn`.
///
/// The gate lists below are compile-time constants, so the old
/// `CompositeGate::new(vec![Box::new(..), ..])` was allocating one `Vec`
/// plus one `Box` per gate on *every* ability resolution and every effect
/// execution — six allocations per `resolve_ability`, three per
/// `run_effect` — and then calling through a trait object, which stopped
/// the gate bodies from ever being inlined. A `&[fn(..)]` is a static and
/// the calls are direct.
pub type AbilityGateFn =
    fn(&mut crate::ability::resolver::AbilityResolver, &mut GameState, &Ability) -> GateResult;
pub type EffectGateFn =
    fn(&mut crate::ability::resolver::AbilityResolver, &mut GameState, &AbilityEffect) -> GateResult;

/// Run an ability gate list, stopping at the first gate that stops.
#[inline]
pub fn check_ability_gates(
    gates: &[AbilityGateFn],
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
) -> GateResult {
    for &gate in gates {
        let result = gate(resolver, gs, ability);
        if result.is_stop() {
            return result;
        }
    }
    GateResult::Continue
}

/// Run an effect gate list, stopping at the first gate that stops.
#[inline]
pub fn check_effect_gates(
    gates: &[EffectGateFn],
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> GateResult {
    for &gate in gates {
        let result = gate(resolver, gs, effect);
        if result.is_stop() {
            return result;
        }
    }
    GateResult::Continue
}

/// Check use limit gate.
#[inline]
pub fn use_limit_gate(
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
) -> GateResult {
    let Some(card_id) = resolver.session.activating_card_id else { return GateResult::Continue };
    let Some(use_limit) = ability.use_limit else { return GateResult::Continue };
    let ability_index = resolver.session.current_ability_index.unwrap_or(0);
    
    let used = gs.ability_uses_used(card_id, ability_index);
    if used >= use_limit {
        GateResult::stop(GateOutcome::UseLimit { used, limit: use_limit })
    } else {
        GateResult::Continue
    }
}

/// Check activation keywords (Center/LeftSide/RightSide/Turn1/Turn2/Debut/LiveStart/LiveSuccess/PositionChange/FormationChange).
#[inline]
pub fn activation_keywords_gate(
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
) -> GateResult {
    let Some(card_id) = resolver.session.activating_card_id else { return GateResult::Continue };
    let position = gs.find_card_stage_position(card_id);
    
    let binding = vec![];
    let keywords = ability.keywords.as_ref().unwrap_or(&binding);
    if resolver.check_keywords(gs, keywords, position) {
        GateResult::Continue
    } else {
        GateResult::stop(GateOutcome::ActivationKeywords)
    }
}

/// Check post-cost position keywords gate.
#[inline]
pub fn post_cost_position_gate(
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
) -> GateResult {
    let Some(card_id) = resolver.session.activating_card_id else { return GateResult::Continue };
    
    // We need to check position keywords after cost payment
    // Use a simplified check here
    let position = gs.find_card_stage_position(card_id);
    let binding = vec![];
    let keywords = ability.keywords.as_ref().unwrap_or(&binding);
    
    // Only check position-related keywords post-cost.
    // §4.15: at most three keywords qualify (Center /
    // LeftSide / RightSide), so a SmallVec holds them
    // inline — the previous `Vec` allocated on every
    // gate call, including the common no-keyword case.
    let mut position_keywords: SmallVec<[crate::card::Keyword; 3]> =
        SmallVec::new();
    for k in keywords {
        if matches!(
            k,
            crate::card::Keyword::Center
                | crate::card::Keyword::LeftSide
                | crate::card::Keyword::RightSide
        ) {
            position_keywords.push(k.clone());
        }
    }

    if !position_keywords.is_empty()
        && !resolver.check_keywords(gs, &position_keywords, position)
    {
        GateResult::stop(GateOutcome::PostCostPosition)
    } else {
        GateResult::Continue
    }
}

/// Check optional cost skip gate.
#[inline]
pub fn optional_cost_skip_gate(
    _resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    _ability: &Ability,
) -> GateResult {
    let cost_was_skipped = gs
        .ability_queue
        .current_entry()
        .is_some_and(|e| e.cost.optional_result == Some(false));
    
    if cost_was_skipped {
        if let Some(entry) = gs.ability_queue.current_entry_mut() {
            entry.effect_started = true;
        }
        GateResult::stop(GateOutcome::OptionalCostNotPaid)
    } else {
        GateResult::Continue
    }
}

/// Check non-stackable effect gate.
#[inline]
pub fn non_stackable_gate(
    _resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> GateResult {
    if !effect.non_stackable.unwrap_or(false) {
        return GateResult::Continue;
    }
    let effect_key = format!("{}:{}", effect.action, effect.text);
    if gs.non_stackable_effects.iter().any(|x| x == &effect_key) {
        GateResult::stop(GateOutcome::NonStackable)
    } else {
        gs.non_stackable_effects.push(effect_key);
        GateResult::Continue
    }
}

/// Check incomplete placement gate (Q118).
#[inline]
pub fn incomplete_placement_gate(
    _resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    effect: &AbilityEffect,
) -> GateResult {
    let placement_incomplete = gs
        .ability_queue
        .current_entry()
        .and_then(|e| e.cost.optional_moves_all_moved)
        == Some(false);
    
    if placement_incomplete && matches!(effect.action, crate::ability::enums::ActionType::DrawCard | crate::ability::enums::ActionType::DrawUntilCount) {
        GateResult::stop(GateOutcome::IncompletePlacement)
    } else {
        GateResult::Continue
    }
}

/// Pre-cost gates (run before cost payment).
pub const PRE_COST_GATES: &[AbilityGateFn] = &[use_limit_gate, activation_keywords_gate];

/// Post-cost gates (run after cost payment, before effect).
pub const POST_COST_GATES: &[AbilityGateFn] = &[post_cost_position_gate, optional_cost_skip_gate];

/// Effect execution gates (run before each effect).
pub const EFFECT_GATES: &[EffectGateFn] = &[incomplete_placement_gate];

/// Unified use limit recording logic.
/// 
/// Parameters:
/// - `phase`: when to record - "early" (before effect), "pending" (on choice), "final" (after effect)
/// - `cost_already_paid`: whether cost was already paid in a previous resolution
/// - `is_conditional_optional`: whether this is a ConditionalOnOptional effect
/// - `is_optional_effect`: whether the effect itself is optional
/// - `choice_target`: the target of pending choice (for "pending" phase)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseLimitPhase {
    Early,
    Pending,
    Final,
}

#[inline]
pub fn record_use_limit(
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
    ability_key: Option<(i16, usize, u8)>,
    cost_already_paid: bool,
    phase: UseLimitPhase,
    choice_target: Option<&str>,
) -> Option<bool> {
    let Some(ref key) = ability_key else { return None };

    let is_conditional_optional = ability
        .effect
        .as_ref()
        .is_some_and(|e| e.action == crate::ability::enums::ActionType::ConditionalOnOptional);
    let is_optional_effect = ability
        .effect
        .as_ref()
        .is_some_and(|e| e.optional.unwrap_or(false));

    match phase {
        UseLimitPhase::Early => {
            // Early recording: only for non-conditional, non-optional, no pending choice, cost not paid.
            // The verdict is returned so downstream gates can skip
            // re-evaluating the same condition against unchanged state
            // (the same effect was gated up to 3x per resolution).
            if cost_already_paid || resolver.awaiting.choice.is_some() || is_conditional_optional || is_optional_effect {
                return None;
            }
            let can_activate = ability.effect.as_ref().is_none_or(|e| resolver.can_activate_effect(gs, e));
            if can_activate && ability.use_limit.is_some() {
                gs.record_ability_use(*key);
            }
            Some(can_activate)
        }
        UseLimitPhase::Pending => {
            if ability.use_limit.is_none() { return None; }
            // On pending choice: skip for conditional_optional and optional position choices
            let skip_use_limit = matches!(
                choice_target,
                Some("conditional_optional") | Some("position|destination") if is_optional_effect
            );
            if !skip_use_limit {
                gs.record_ability_use(*key);
            }
            None
        }
        UseLimitPhase::Final => {
            if ability.use_limit.is_none() { return None; }
            // Final recording: after effect execution
            let can_activate = ability.effect.as_ref().is_none_or(|e| resolver.can_activate_effect(gs, e));
            let should_record = if cost_already_paid && is_conditional_optional {
                // For ConditionalOnOptional where cost was already paid, record regardless of can_activate
                true
            } else {
                can_activate
            };
            if should_record {
                gs.record_ability_use(*key);
            }
            None
        }
    }
}

/// Handle pending choice from cost or effect execution.
/// 
/// `is_cost_choice`: true for cost choices, false for effect choices
#[inline]
pub fn handle_pending_choice(
    resolver: &mut crate::ability::resolver::AbilityResolver,
    gs: &mut GameState,
    ability: &Ability,
    ability_key: Option<(i16, usize, u8)>,
    cost_already_paid: bool,
    is_cost_choice: bool,
) -> bool {
    // Called twice per ability resolution; the early-out below means this is
    // almost always free, so its cost is only interesting when it is not.
    #[cfg(not(feature = "no_std"))]
    let _timer = crate::timer::Timer::start("resolve::handle_pending_choice");
    if resolver.awaiting.choice.is_none() {
        return false;
    }

    if is_cost_choice && !cost_already_paid {
        // …unless a SequentialCost is still half-paid: `pay_cost_inner` yields
        // as soon as a sub-cost creates a choice and records `cost_paid_index`,
        // so marking the whole cost paid here would strand the remaining
        // sub-costs (they would never run) and let the effect resolve for free.
        // Leaving it false lets the resume path re-enter `pay_ability_cost`
        // at `cost_paid_index` — see `finalize_choice` / `resume_sequential_cost`.
        if !gs.ability_queue.has_unpaid_sequential_sub_cost() {
            gs.ability_queue.mark_cost_paid();
        }
    }

    if !is_cost_choice {
        let is_paid = cost_already_paid || gs.ability_queue.current_cost_settled();
        if is_paid {
            if let Some(entry) = gs.ability_queue.current_entry_mut() {
                entry.effect_started = true;
            }
        }

        // Handle use limit recording for pending choices
        if !cost_already_paid {
            let choice_target = resolver.awaiting.choice.as_ref().and_then(|c| match c {
                Choice::SelectTarget { target, .. } => Some(target.as_str()),
                _ => None,
            }).map(|s| s.to_string());
            // Pending phase returns None by design (it records inline and
            // has no verdict to thread) — named binding, not a discard.
            let _pending_verdict = if let Some(target) = choice_target {
                record_use_limit(resolver, gs, ability, ability_key, cost_already_paid, UseLimitPhase::Pending, Some(&target))
            } else {
                record_use_limit(resolver, gs, ability, ability_key, cost_already_paid, UseLimitPhase::Pending, None)
            };
        }
    }

    resolver.store_pending_choice(gs);
    true
}