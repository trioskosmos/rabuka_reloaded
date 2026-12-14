//! Ability activation gates + filter-matching vocabulary (E4 split from
//! `util.rs` along its section headers; re-exported from `util`).

#[cfg(feature = "no_std")]
use alloc::string::ToString;

use crate::ability::enums::Zone;
use crate::card::Ability;

// ============== ABILITY FILTER MATCHING ==============
/// What an ability filter that names a kind of trigger but lists no triggers
/// degrades to. See `card_passes_ability_filter`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unconstrained {
    /// The filter cannot reject anything in that state.
    Pass,
    /// The card must still have some ability.
    RequireAbility,
}

// ============== ABILITY ACTIVATION GATES ==============
// Shared predicates for "can this ability be offered/activated": used by
// action generation (game_setup.rs) AND activation handling
// (turn/actions). ONE definition — the engine must never offer an action
// it would then refuse to execute (or vice versa).

/// Whether a 「…場合のみ起動できる」 activation gate is satisfied right now.
///
/// The parser emits this as `effect.activation_condition_parsed`, and the RESOLVER already
/// honours it — `AbilityResolver::can_activate_effect`
/// (`ability/resolver.rs:586-624`) refuses to run the effect when the gate fails, and only
/// while the cost is still unpaid. Nothing consulted it when deciding whether to *offer*
/// the action, so `PL!-bp4-002-SEC` was listed as activatable against an EMPTY success
/// live card zone and its printed restriction did nothing. The card was strictly
/// over-powered: 手札を2枚控え室に置く buys a μ's live from the waitroom, unrestricted.
///
/// Returns true when the ability has no activation gate, or when it has one and it holds.
///
/// The position overlay is merged exactly as the resolver does it, via the shared
/// `condition_needs_position_overlay` predicate, so the offer path and the resolve path
/// cannot drift into disagreeing about which abilities are legal.
pub fn ability_activation_gate_holds(
    game_state: &crate::game_state::GameState,
    ability: &Ability,
) -> bool {
    let Some(effect) = ability.effect.as_deref() else {
        return true;
    };
    let Some(activation_condition) = effect.activation_condition_parsed_any() else {
        return true;
    };
    let ctx = crate::ability::condition::ConditionContext::new(game_state);
    // The position overlay is a pure function of the ability's
    // own data (activation condition + effect position), so the
    // merged tree is cached on the `Ability` (see
    // `activation_overlay`) instead of being deep-cloned here on
    // every action-generation pass — a `Condition` is a recursive
    // tree with a `Box<ConditionCommon>` per node, so the clone
    // was 10-30 allocations per activatable ability per pass.
    #[cfg(not(feature = "no_std"))]
    if let Some(merged) = ability.activation_overlay_condition() {
        return ctx.evaluate_condition(merged.as_ref());
    }
    #[cfg(feature = "no_std")]
    if crate::ability::resolver::AbilityResolver::condition_needs_position_overlay(
        activation_condition,
        effect,
    ) {
        let mut merged_cond = crate::Arc::new(activation_condition.clone());
        let merged_cond = crate::Arc::make_mut(&mut merged_cond);
        if let Some(pos) = effect.position_any() {
            merged_cond.set_position(pos.clone());
        } else if let Some(act_pos) = effect.activation_position_any() {
            merged_cond.set_activation_position(act_pos.to_string());
        }
        return ctx.evaluate_condition(merged_cond);
    }
    ctx.evaluate_condition(activation_condition)
}

/// Main/Activation/Auto-with-cost/BatonTouch triggers make an ability
/// activatable in the main phase.
pub fn ability_trigger_can_activate(ability: &Ability) -> bool {
    ability.has_trigger(crate::triggers::TriggerKind::Main)
        || ability.has_trigger(crate::triggers::TriggerKind::Activation)
        || (ability.has_trigger(crate::triggers::TriggerKind::Auto) && ability.cost.is_some())
        || ability.has_trigger(crate::triggers::TriggerKind::BatonTouch)
}

/// Turn-limit gate: true while the ability may still be used this turn.
pub fn ability_under_use_limit(
    game_state: &crate::game_state::GameState,
    key: &(i16, usize, u8),
    use_limit: u8,
) -> bool {
    let used = game_state
        .turn_limited_abilities_used
        .get(key)
        .copied()
        .unwrap_or(0);
    used < use_limit
}

/// True when the ability activates from the discard pile
/// (activation_condition_parsed with location = discard). The stage scan
/// skips these; the discard scan requires them.
pub fn activates_from_discard(ability: &Ability) -> bool {
    ability
        .effect
        .as_ref()
        .and_then(|e| e.activation_condition_parsed_any())
        .is_some_and(|c| {
            Zone::from_str(c.get_location().unwrap_or("")) == Some(Zone::Discard)
        })
}

pub fn activates_from_hand(ability: &Ability) -> bool {
    ability
        .effect
        .as_ref()
        .and_then(|e| e.activation_condition_parsed_any())
        .is_some_and(|c| {
            Zone::from_str(c.get_location().unwrap_or("")) == Some(Zone::Hand)
        })
}

/// Effective activation cost (printed, payable): mandatory unpayable costs
/// are withheld by the caller, optional-payment ones stay offered.
pub fn ability_effective_cost(
    game_state: &crate::game_state::GameState,
    ability: &Ability,
    groups: u8,
) -> (u8, u8) {
    match ability.cost.as_ref() {
        Some(c) => (
            c.energy_cost_total(),
            game_state.effective_activation_cost_for(c, groups),
        ),
        None => (0, 0),
    }
}
