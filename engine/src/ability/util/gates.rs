//! Ability activation gates + filter-matching vocabulary (E4 split from
//! `util.rs` along its section headers; re-exported from `util`).

#[cfg(feature = "no_std")]
use alloc::string::ToString;

use crate::ability::enums::ZoneId;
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
    subject_card: i16,
) -> bool {
    // Only gated abilities pay the locate below (the inner fn's early
    // returns use the same facts); ungated abilities skip the zone scan.
    let gated = ability
        .effect
        .as_deref()
        .is_some_and(|e| e.activation_condition_parsed_any().is_some());
    if !gated {
        return true;
    }
    // A1: the gate's "self" is the ABILITY'S OWN card, whose owner the
    // caller knows (stage/discard subject). The pre-A1 ctx had no
    // subject: gs master was unset during offer generation, so "self"
    // conditions read player1 — offering (or withholding) the wrong
    // player's activation. Locate the subject; no owner ⇒ no self seat.
    let subject_player = game_state
        .locate_card(subject_card)
        .map(|(seat, _)| if seat == 0 { &game_state.player1 } else { &game_state.player2 });
    gate_holds_with_subject(game_state, ability, subject_card, subject_player)
}

/// [`ability_activation_gate_holds`] for callers that already know the
/// subject card's owner — action generation walks the active player's
/// own stage/waitroom, so the `locate_card` zone scan (worst case both
/// players' full zone lists) is pure waste there. Semantics are the
/// wrapper's with the locate step replaced by the caller's fact.
pub fn ability_activation_gate_holds_for_player(
    game_state: &crate::game_state::GameState,
    ability: &Ability,
    subject_card: i16,
    subject_player: Option<&crate::player::Player>,
) -> bool {
    gate_holds_with_subject(game_state, ability, subject_card, subject_player)
}

fn gate_holds_with_subject(
    game_state: &crate::game_state::GameState,
    ability: &Ability,
    subject_card: i16,
    subject_player: Option<&crate::player::Player>,
) -> bool {
    let Some(effect) = ability.effect.as_deref() else {
        return true;
    };
    let Some(activation_condition) = effect.activation_condition_parsed_any() else {
        return true;
    };
    let mut ctx =
        crate::ability::condition::ConditionContext::new_with_self(game_state, subject_player);
    ctx.activating_card_id = Some(subject_card);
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
            ZoneId::from_str(c.get_location().unwrap_or("")) == Some(ZoneId::Discard)
        })
}

pub fn activates_from_hand(ability: &Ability) -> bool {
    ability
        .effect
        .as_ref()
        .and_then(|e| e.activation_condition_parsed_any())
        .is_some_and(|c| {
            ZoneId::from_str(c.get_location().unwrap_or("")) == Some(ZoneId::Hand)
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
