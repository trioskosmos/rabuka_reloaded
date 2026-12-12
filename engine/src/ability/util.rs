use crate::core::constants::CountCast;
use super::enums::{ActionType, Zone};
use crate::card::{
    parse_heart_color, Ability, AbilityEffect, AbilityFilter, Card, CardDatabase, DistinctType,
    Operator,
};
use crate::core::types::ArcStr;
use crate::{HashMap, HashSet};
#[cfg(feature = "no_std")]
use alloc::{
    borrow::Cow,
    string::{String, ToString},
    vec::Vec,
};
use smallvec::SmallVec;
#[cfg(not(feature = "no_std"))]
use std::borrow::Cow;

pub mod duration;
pub mod hearts;
pub mod labels;
pub mod selection;
pub use duration::{parse_duration, push_temporary_effect};
pub use hearts::{constant_per_unit_units, constant_per_unit_zone, distinct_cost_units, heart_gain_per_entry, is_all_heart_type, HEART_ALL_KEY};
pub use labels::{card_plural, card_type_label, card_type_label_ja, energy_plural, member_plural};
pub use selection::{classify_selection, get_selection_indices, resolve_selection, zone_remove_at_indices, InsufficientBehavior, SelectionOutcome};

// Labels, heart gains and constant per_unit live in `util/{labels,hearts}`.
// (Bodies moved out; re-exported at the top of this file.)

// ============== EFFECT SOURCE INSPECTION ==============
/// Whether this effect draws its cards from the selected-card pool, at any
/// depth. Recurses through `compound.actions` because a sequential or
/// conditional step that reads the pool inherits the property from its parent.
///
/// This was duplicated byte-for-byte in `choice.rs` and `cost/handlers.rs`;
/// both call sites are in the same ability-resolution flow, so a divergence
/// would have been a silent behavioural split.
pub fn effect_uses_selected_cards(effect: &AbilityEffect) -> bool {
    effect.source == Some(Zone::SelectedCards)
        || effect
            .compound_branch()
            .and_then(|c| c.actions.as_ref())
            .is_some_and(|actions| {
                actions
                    .iter()
                    .any(|action| effect_uses_selected_cards(action))
            })
}

// ============== ABILITY FILTER MATCHING ==============
/// What an ability filter that names a kind of trigger but lists no triggers
/// degrades to. See `card_passes_ability_filter`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unconstrained {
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

// ============== MODIFY COST ==============

pub fn find_modify_cost<'a>(
    effect: &'a crate::card::AbilityEffect,
    op: Option<&str>,
    loc: Option<&str>,
) -> Option<&'a crate::card::AbilityEffect> {
    if effect.action == crate::ability::enums::ActionType::ModifyCost
        && op.is_none_or(|o| effect.operation_any() == Some(o))
        && loc.is_none_or(|l| effect.location_any() == Some(l))
    {
        return Some(effect);
    }
    if effect.action == ActionType::Sequential {
        if let Some(actions) = effect.actions() {
            for sub in actions.iter().map(|b| b.as_ref()) {
                if let Some(found) = find_modify_cost(sub, op, loc) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn play_cost_reduction_matches(
    effect: &crate::card::AbilityEffect,
    card_id: i16,
    card: &crate::card::Card,
    card_db: &CardDatabase,
    effective_cost: u8,
) -> bool {
    let group_matches = effect
        .group_names_any()
        .as_ref()
        .and_then(|gn| {
            gn.first()
                .map(|g| card_matches_group_str(card_db, card_id, Some(g)))
        })
        .unwrap_or(true);
    if !group_matches {
        return false;
    }
    // Q295/Q305 — 「コストが10の…カード」 means the cost as it stands at the
    // point this aura is applied, which may already have been reduced by an
    // earlier section (the played card's own hand-size aura). Reading the
    // PRINTED cost here made Chisato's −2 unreachable on exactly the cards the
    // ruling is about.
    if let Some(limit) = effect.cost_limit_any() {
        if effective_cost != limit {
            return false;
        }
    }
    if !cost_threshold_met(card, effect, effective_cost) {
        return false;
    }
    if let Some(ct) = effect.card_type_any() {
        if *ct != crate::card::CardType::Member {
            return false;
        }
    }
    // ability_filter: e.g. "no_ability" means only reduce cost for members
    // whose abilities list is empty.
    if effect.ability_filter_any().as_deref() == Some("no_ability")
        && !card.abilities.is_empty() {
            return false;
        }
    true
}

fn per_unit_cost_reduction(
    effect: &crate::card::AbilityEffect,
    stage: &crate::core::zones::Stage,
    hand_count: usize,
    card_db: &CardDatabase,
) -> u8 {
    let pul_binding = effect.per_unit_location_any();
    let loc_binding = effect.location_any();
    let count_zone = pul_binding.or(loc_binding).unwrap_or("hand");

    let raw_count = if count_zone == "stage" && effect.group_names_any().is_some() {
        let group_name = effect.group_name();
        stage
            .stage
            .iter()
            .filter(|&&id| id != -1)
            .filter(|&&id| card_matches_group_str(card_db, id, group_name))
            .count()
    } else {
        hand_count
    };

    let per_unit_count = effect.per_unit_count_any().unwrap_or(1).max(1) as usize;
    let exclude_self = effect.exclude_self_any().unwrap_or(false);
    let effective = if exclude_self {
        raw_count.saturating_sub(1)
    } else {
        raw_count
    };
    let value = effect.value_any().unwrap_or(1);
    (effective / per_unit_count).u8_count() * value
}

/// Zone the EFFECT's affected cards live in, for the self-referential gate:
/// 「手札にあるこのメンバーカードのコストは２減る」 (source `hand`) only
/// modifies the card while it IS in hand — a staged copy must not carry the
/// text as an aura onto whatever is being played. Absent `source` means the
/// parser did not need to state a zone (unconditional), so no gate applies.
fn self_effect_zone_ok(
    effect: &crate::card::AbilityEffect,
    owner_zone: &str,
) -> bool {
    if effect.self_target_any() != Some(true) {
        return true;
    }
    match effect.source_any() {
        None => true,
        Some(source) => source == owner_zone,
    }
}

pub fn calculate_play_cost_reduction(
    game_state: &crate::game_state::GameState,
    card_id: i16,
    card: &crate::card::Card,
    card_db: &CardDatabase,
) -> u8 {
    let player = game_state.active_player();
    let stage = &player.stage;
    let success_live_cards = &player.success_live_card_zone.cards;
    // Pre-removal hand: the caller computes before the card leaves the hand,
    // so the count is the plain length (the old post-removal `len() + 1`
    // reconstructs exactly this number).
    let hand_count = player.hand.cards.len();
    // A play-time 「コストは10になる」 override is the cost auras compare
    // against (Q305); without it the printed cost would be used and Chisato's
    // `-2` (cost_limit: 10) would not reach a card set to 10.
    let effective_base = game_state
        .mods
        .get_cost_modifier_set(card_id)
        .filter(|&v| v != 0)
        .map(|v| crate::constants::saturate_u8(i32::from(v)))
        .unwrap_or_else(|| card.cost.unwrap_or(0));

    // One context for all three sections: `skip_phase_gate` because 常時
    // payment conditions are not phase-restricted, and `activating_card_id`
    // so `check_self` shapes (「このメンバーカード」) judge against the card
    // being played rather than against `game_state.activating_card`.
    let mut ctx = crate::ability::condition::ConditionContext::new_with_self(
        game_state,
        Some(player),
    );
    ctx.skip_phase_gate = true;
    ctx.activating_card_id = Some(card_id);

    // ── 1. Scan the played card's own abilities for a self-reduction ──────────
    // NOTE: the condition MUST be evaluated here. These four abilities print
    // 「…かぎり、手札にあるこのメンバーカードのコストは２減る」 with the
    // clause in `effect.condition`; skipping it charged the −2 even when the
    // clause was false (defect D15, proven by
    // `conditional_self_reduction_payment_test`).
    let mut cost_reduction: u8 = 0;
    for ar in &card.abilities {
        // `peek()` — read-only, and this runs per hand card per play.
        let owned;
        let ability = crate::resolve_ability!(ar, owned);
        if let Some(ref effect) = ability.effect {
            if let Some(mod_cost) = find_modify_cost(effect, Some("subtract"), Some("hand")) {
                if !play_cost_reduction_matches(
                    mod_cost,
                    card_id,
                    card,
                    card_db,
                    effective_base,
                ) {
                    continue;
                }
                // The card is in hand at payment: a self-effect whose source
                // zone is not `hand` (e.g. 「ステージにいるこのメンバー…」)
                // cannot discount it.
                if !self_effect_zone_ok(mod_cost, "hand") {
                    continue;
                }
                if !ctx.allows(mod_cost) {
                    continue;
                }
                if mod_cost.per_unit_any().unwrap_or(false) {
                    cost_reduction = per_unit_cost_reduction(mod_cost, stage, hand_count, card_db);
                } else {
                    let reduction = mod_cost.value_any().unwrap_or(1);
                    cost_reduction = cost_reduction.max(reduction);
                }
                break;
            }
        }
    }

    // ── 2. Scan stage cards for cost-reduction auras that apply to card_id ───
    for &stage_id in &stage.stage {
        if stage_id == -1 {
            continue;
        }
        // 「このカードが…」 (check_self) in an aura's condition refers to the
        // aura's OWN card, so each scan activates as the card being scanned —
        // e.g. [636] μ's live 「このカードが自分の成功ライブカード置き場に
        // あるかぎり」 must judge the live card, never the card being played.
        ctx.activating_card_id = Some(stage_id);
        if let Some(stage_card) = card_db.get_card(stage_id) {
            if let Some(r) = scan_abilities_for_cost_reduction(
                &stage_card.abilities,
                card_id,
                card,
                card_db,
                stage,
                hand_count,
                true, // enforce hand-condition guard (the aura card is on stage, not in hand)
                "stage",
                &ctx,
                effective_base.saturating_sub(cost_reduction),
            ) {
                // Stack: sum reductions from all qualifying stage cards
                cost_reduction += r;
            }
        }
    }

    // ── 3. Scan succeeded live cards for cost-reduction auras ─────────────────
    // Always scanned (the old `if cost_reduction == 0` gate silently masked a
    // qualifying success-zone reduction whenever §1/§2 had found one, so a
    // card like [636] μ's “cost ≥ 17 −2” never applied alongside a stage
    // reduction). Within the success zone the FIRST qualifying effect wins —
    // that is what 「この効果は重複しない」 prints — while stacking across
    // zones matches §2's documented sum behaviour.
    for &live_id in success_live_cards {
        ctx.activating_card_id = Some(live_id);
        if let Some(live_card) = card_db.get_card(live_id) {
            if let Some(r) = scan_abilities_for_cost_reduction(
                &live_card.abilities,
                card_id,
                card,
                card_db,
                stage,
                hand_count,
                false, // live cards have no hand-condition guard
                "success_live_card_zone",
                &ctx,
                effective_base.saturating_sub(cost_reduction),
            ) {
                cost_reduction += r;
                break;
            }
        }
    }

    cost_reduction
}

/// 「このカードをプレイする際…」 / 「このカードのプレイに際し…」 — the cost change
/// belongs to the ACT of playing, not to the card's constant state.
///
/// ONE definition, read by both halves of the mechanic:
/// * `core/game_state/modifiers.rs` uses it to keep the change OUT of the
///   constant pass (otherwise the discount shows whenever the board merely
///   matches, without anything ever being paid — docs/FINDINGS.md PLT); and
/// * `turn/phases.rs` uses it to decide which `modify_cost` the pre-play
///   payment step is responsible for.
///
/// Keyed on the effect's own text rather than a new wire field: the phrase IS
/// the rule, and a `play_time` flag would have to be threaded through the
/// effect encoder and decoder for the same information.
pub(crate) fn is_play_time_cost(effect: &crate::card::AbilityEffect) -> bool {
    let t = effect.text.as_ref();
    t.contains("プレイする際") || t.contains("プレイに際し")
}

/// Compute the full play cost for a member card being played from hand:
/// `base − self/stage/live-zone reductions`, then apply a constant
/// set-override ("このカードのコストはNになる") if present.
///
/// This is the single source of truth for play-cost — all three inputs
/// (reduction, set-override, base) are combined here so the flow is obvious
/// in one place instead of split across player.rs, phases.rs and game_setup.
///
/// Q155 (国木田花丸, PL!S-bp3-016-N) settles what is NOT here: the printed
/// 「ステージにいるこのメンバーのコストを＋１する」 raises the STAGED member's
/// own cost (read via `mods.get_cost_modifier` when that member is the baton
/// replacement), and the official answer says the played card's cost is NOT
/// increased (「いいえ、されません。この能力はステージにいる場合、コストが
/// ＋１されます。」). The old success-zone increase loop here contradicted it.
/// Q326 — 南ことり's 常時 grant gives a waited μ's member a baton discount of
/// `cost + 1`, but ONLY when it baton-touches a μ's member. The constant pass
/// records the grant per member in `mods.constant_baton_discount_grants`, so
/// this function returns the bonus when the arriving card matches the grant's
/// groups and 0 otherwise.
///
/// The bonus deliberately does NOT live in the additive cost modifier: that
/// field feeds `effective_cost`, and 「コストがそれぞれ異なる」 / 「コストN以下」
/// must keep seeing the member's real cost.
///
/// Reading the grant from the map (rather than from `source_id`'s own printed
/// text) is what makes the group test apply to every μ's member that GAINED the
/// ability, not just to ことり herself — she is the only card that prints it.
pub fn baton_grant_adjustment(
    gs: &crate::game_state::GameState,
    source_id: i16,
    arriver_id: i16,
) -> i16 {
    let Some(grant) = gs.mods.baton_discount_grant(source_id) else {
        return 0;
    };
    if gs.mods.get_orientation_modifier(source_id) != Some("wait") {
        return 0;
    }
    if grant.groups.is_empty() {
        return grant.bonus;
    }
    let arriver_matches = grant
        .groups
        .iter()
        .any(|g| card_matches_group_str(&gs.card_database, arriver_id, Some(g)));
    if arriver_matches { grant.bonus } else { 0 }
}

pub fn compute_play_cost(
    game_state: &crate::game_state::GameState,
    card_id: i16,
    card_db: &CardDatabase,
) -> u8 {
    let Some(card) = card_db.get_card(card_id) else {
        return 0;
    };
    let base_cost = card.cost.unwrap_or(0);
    // Q305 — a 「コストは10になる」 set-override is the cost that later
    // reductions price against; applying it AFTER the reductions made the
    // Chisato −2 unreachable and charged 10 where the print says 8.
    let set_override = game_state
        .mods
        .get_cost_modifier_set(card_id)
        .filter(|&v| v != 0 && v != i16::from(base_cost));
    let effective_base = set_override
        .map(|v| crate::constants::saturate_u8(i32::from(v)))
        .unwrap_or(base_cost);
    // Pre-removal hand: `calculate_play_cost_reduction` reads the same
    // `active_player()` state, so the per-unit counts match what the old
    // post-removal `len() + 1` reconstructed.
    let reduction = calculate_play_cost_reduction(game_state, card_id, card, card_db);
    let mut cost = effective_base.saturating_sub(reduction);
    // Constant cost INCREASE (「手札にあるこのメンバーカードのコストは…1増える」,
    // PL!N-bp8-005-*): the 常時 pass records the positive delta in the additive
    // cost modifier. Only the POSITIVE part is added here — reductions live in
    // the same additive field but are already priced by
    // `calculate_play_cost_reduction`, so re-adding their (negative) magnitude
    // would double-discount. Before BP08 no card printed a constant add on a
    // hand card, which is why this term never existed.
    let constant_add = game_state.mods.get_cost_modifier_additive(card_id).max(0);
    cost = cost.saturating_add(constant_add.u8_count());
    cost
}

/// Inner predicate shared across the three cost-reduction source scans.
/// Returns `Some(reduction)` if the first qualifying ModifyCost-subtract-hand
/// ability is found in `abilities`, or `None` if none match.
///
/// `hand_condition_guard`: when `true`, effects whose condition explicitly
/// requires `location == "hand"` are skipped (the aura card is on stage, not
/// in hand, so the condition is not met).
///
/// `owner_zone`: the zone the CARDS BEING SCANNED occupy (`"stage"` for §2,
/// `"success_live_card_zone"` for §3). A self-referential effect
/// (`self_target`, 「このメンバーカード…」) whose `source` names a different
/// zone is skipped: the scanned copy is not where the text requires it, so
/// the text is inactive for it and must not act as an aura onto the card
/// being played (the §2 double-count of D15: a staged 星空凛's own
/// 「手札にあるこのメンバーカード…−２」 used to discount an unrelated play).
#[allow(clippy::too_many_arguments)]
fn scan_abilities_for_cost_reduction(
    abilities: &[crate::ability::ability_store::AbilityRef],
    target_id: i16,
    target_card: &crate::card::Card,
    card_db: &CardDatabase,
    stage: &crate::core::zones::Stage,
    hand_count: usize,
    hand_condition_guard: bool,
    owner_zone: &str,
    ctx: &crate::ability::condition::ConditionContext,
    effective_cost: u8,
) -> Option<u8> {
    for ar in abilities {
        // `peek()` first: this loop runs once per hand card per stage slot per
        // ability — the hottest loop in action generation — and `resolve()`
        // costs an `Arc::clone` (an atomic RMW on a decode slot shared by every
        // worker thread) purely to read a few fields. The `resolve()` arm
        // covers a not-yet-decoded slot, and is the only path on `no_std`.
        //
        // Both arms bind the effect by value rather than holding a reference
        // across `resolve()`'s temporary `Arc`.
        let owned;
        let ability = crate::resolve_ability!(ar, owned);
        if let Some(ref effect) = ability.effect {
            if effect.action != ActionType::ModifyCost
                || effect.operation_any() != Some("subtract")
                || effect.location_any().and_then(Zone::from_str) != Some(Zone::Hand)
            {
                continue;
            }
            // Self-text zone gate: see `self_effect_zone_ok` / `owner_zone`.
            if !self_effect_zone_ok(effect, owner_zone) {
                continue;
            }
            // Skip if the effect requires the aura-source to be in hand
            // (the card is on stage/live zone so this condition can't be met).
            if hand_condition_guard {
                if let Some(ref cond) = effect.condition {
                    if cond.get_location() == Some("hand") {
                        continue;
                    }
                }
            }
            // Evaluate the full condition (wait state, success-zone group,
            // temporal move, …) — this used to be handled only by a bespoke
            // wait-state block, leaving every other clause blind.
            if !ctx.allows(effect) {
                continue;
            }
            // Group filter: the played card must belong to the aura's group.
            let group_matches = effect
                .group_names_any()
                .map(|gns| card_matches_any_group(card_db, target_id, gns))
                .unwrap_or(true);
            if !group_matches {
                continue;
            }
            // Exact cost-limit guard (e.g. "only for cost-N cards"). Q295/Q305:
            // compare the cost AFTER earlier reductions, not the printed one.
            if let Some(limit) = effect.cost_limit_any() {
                if effective_cost != limit {
                    continue;
                }
            }
            if !cost_threshold_met(target_card, effect, effective_cost) {
                continue;
            }
            // Card-type guard: only applies to member/card types
            if let Some(ct) = effect.card_type_any() {
                if *ct != crate::card::CardType::Member {
                    continue;
                }
            }
            // ability_filter: e.g. "no_ability" means only reduce cost for
            // members whose abilities list is empty (the TARGET card, not
            // the stage card providing the aura).
            if effect.ability_filter_any().as_deref() == Some("no_ability")
                && !target_card.abilities.is_empty() {
                    continue;
                }
            let reduction = if effect.per_unit_any().unwrap_or(false) {
                per_unit_cost_reduction(effect, stage, hand_count, card_db)
            } else {
                effect.value_any().unwrap_or(1)
            };
            return Some(reduction);
        }
    }
    None
}

fn cost_threshold_met(
    _card: &crate::card::Card,
    effect: &crate::card::AbilityEffect,
    effective_cost: u8,
) -> bool {
    match (
        effect.original_count_any(),
        effect.original_operator_any().as_deref(),
    ) {
        (Some(threshold), Some(op)) => {
            let cost = effective_cost;
            // An operator we do not know is a parser gap, not a threshold that
            // failed, so it accepts rather than filtering the card out.
            let met = compare_with_operator(op, cost, threshold).unwrap_or(true);
            if !met {
                return false;
            }
        }
        (Some(threshold), None) if effective_cost != threshold => {
            return false;
        }
        _ => {}
    }
    true
}

/// Returns 0 for player1, 1 for player2 based on target and ability master.
pub fn target_player_index(target: &str, master: Option<&str>) -> Option<u8> {
    match (target, master) {
        ("self", Some("player2") | Some("p2")) => Some(1),
        ("self", _) => Some(0),
        ("opponent", Some("player2") | Some("p2")) => Some(0),
        ("opponent", _) => Some(1),
        (t, _) => {
            // Try to parse player label
            if t.eq_ignore_ascii_case("player1") || t == "p1" {
                Some(0)
            } else if t.eq_ignore_ascii_case("player2") || t == "p2" {
                Some(1)
            } else {
                None
            }
        }
    }
}

pub fn target_player_label(target: &str, master: Option<&str>) -> &'static str {
    match (target, master) {
        ("self", Some("player2") | Some("p2")) => "P2",
        ("self", _) => "P1",
        ("opponent", Some("player2") | Some("p2")) => "P1",
        ("opponent", _) => "P2",
        (_, _) => "P1",
    }
}

// ============== INDIVIDUAL CARD PREDICATES ==============

/// `_for` twin of [`card_matches_type`] taking the already-looked-up card.
///
/// `CardFilter::matches` tests up to ten filter fields against ONE candidate and
/// used to call `db.get_card(id)` inside each helper — ten SipHash computations
/// and ten dependent L1 misses for the same key. Looking the card up once and
/// threading it here removes nine of them.
///
/// `None` means no type was asked for, so nothing can fail to match. An
/// UNRECOGNISED string is a different thing: it used to take the same `_ => true`
/// arm, which made an unknown filter match EVERY card.
#[inline]
pub fn card_matches_type_for(
    card: Option<&crate::core::card::Card>,
    card_type_filter: Option<&str>,
) -> bool {
    // Normalise first. The canonical vocabulary written by the parser is
    // live_card / member_card / energy_card / card, but the value also arrives from
    // engine-synthesised filters and test fixtures, and the corpus is not the only
    // writer: observed spellings include "member", "Member" and "". Matching on the
    // exact string made every one of those a fall-through case, and the fall-through
    // decided whether they matched.
    let filter = card_type_filter.map(str::trim);
    match filter {
        Some(f) if f.eq_ignore_ascii_case("live_card") => card.is_some_and(|c| c.is_live()),
        Some(f) if f.eq_ignore_ascii_case("member_card") || f.eq_ignore_ascii_case("member") => {
            card.is_some_and(|c| c.is_member())
        }
        Some(f) if f.eq_ignore_ascii_case("energy_card") => card.is_some_and(|c| c.is_energy()),
        // 「カード」 names no restriction, so it matches whatever the card is. An
        // EMPTY string is the same statement written by a filter that was populated
        // but never filled in.
        Some(f) if f.eq_ignore_ascii_case("card") || f.is_empty() => true,
        None => true,
        Some(other) => {
            // Fail CLOSED, and say so.
            //
            // "I do not know what this means" is not "it matches", and a wrong
            // target is worse than no target: it yields a plausible-looking game
            // state that no assertion in the suite can distinguish from a correct
            // one. PL!N-bp7-028-L Cooking with Love's
            // 「自分のステージにいるすべてのグループのメンバーはheart01を得る」 reached
            // this arm as `card_type: "member"` and so applied to anything on the
            // stage, not just members.
            log::warn!("[CARD_TYPE] unrecognised card_type filter {other:?}; matching nothing");
            false
        }
    }
}

pub fn card_matches_type(
    card_db: &CardDatabase,
    card_id: i16,
    card_type_filter: Option<&str>,
) -> bool {
    card_matches_type_for(card_db.get_card(card_id), card_type_filter)
}

/// Whether a card whose current orientation modifier is `orientation` matches a
/// requested `state` ("active"/"wait"/"rest"). Cards with no modifier are
/// treated as active (the default orientation).
#[inline]
pub fn orientation_matches_state(orientation: Option<&str>, state: &str) -> bool {
    orientation.map_or(state == "active", |o| o == state)
}

/// Like `card_matches_group_str` but returns a vec of (reason, result) pairs
/// for each check so callers can log detailed diagnostics. Disabled by default;
/// enable via `RABUKA_DEBUG_GROUP=1`.
#[cfg(feature = "no_std")]
fn debug_group_match(
    _card_db: &CardDatabase,
    _card_id: i16,
    _group_name: Option<&str>,
    _result: bool,
) {
}

#[cfg(not(feature = "no_std"))]
fn debug_group_match(card_db: &CardDatabase, card_id: i16, group_name: Option<&str>, result: bool) {
    static DEBUG_GROUP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !log::log_enabled!(log::Level::Trace)
        || !*DEBUG_GROUP.get_or_init(|| std::env::var("RABUKA_DEBUG_GROUP").as_deref() == Ok("1"))
    {
        return;
    }
    let card = card_db.get_card(card_id);
    let card_name = card.as_ref().map(|c| c.name.as_ref()).unwrap_or("?");
    let series = card.as_ref().map(|c| c.series.as_ref()).unwrap_or("?");
    let unit = card.as_ref().and_then(|c| c.unit.as_deref()).unwrap_or("?");
    let checks = match group_name {
        Some(g) => {
            let gn = norm_group_name(g);
            card.as_ref()
                .map(|c| {
                    let unit_ok = norm_group_name(c.unit.as_deref().unwrap_or("")).as_ref() == gn.as_ref();
                    let group_ok = c.group.as_ref() == g;
                    let name_ok = card_db
                        .get_card_names(card_id)
                        .iter()
                        .any(|n| norm_group_name(n).as_ref().contains(gn.as_ref()));
                    let series_ok =
                        !c.series.contains('\n') && card_series_matches_group(&c.series, g);
                    format!(
                        "unit={} ser={} grp={:?} | unit_ok={} grp_ok={} name_ok={} series_ok={}",
                        unit, series, c.group, unit_ok, group_ok, name_ok, series_ok
                    )
                })
                .unwrap_or_default()
        }
        None => String::new(),
    };
    log::trace!(
        "[GROUP_MATCH] card={}[{}] group={:?} result={} {}",
        card_name,
        card_id,
        group_name,
        result,
        checks
    );
}

/// Normalize full-width/half-width exclamation marks so that group names like
/// "みらくらぱーく！" match unit fields using either ！(U+FF01) or !(U+0021).
/// Also normalize µ (micro sign U+00B5) to μ (mu U+03BC) for μ's group matching.
/// Single source of truth shared by group matching and its debug logger.
fn norm_group_name(s: &str) -> Cow<'_, str> {
    let has_ff01 = s.contains('\u{FF01}');
    let has_mu = s.contains('\u{00B5}');
    if has_ff01 || has_mu {
        let mut r = if has_ff01 {
            s.replace('\u{FF01}', "!")
        } else {
            s.to_string()
        };
        if has_mu {
            r = r.replace('\u{00B5}', "\u{03BC}");
        }
        Cow::Owned(r)
    } else {
        Cow::Borrowed(s)
    }
}

/// Compare two names ignoring whitespace, without allocating.
///
/// The corpus spells one unit group two ways — `lily white` on some cards and
/// `lilywhite` on others (e.g. `PL!-pb1-029-SRL` vs `PL!-PR-004-PR` 園田海未) — so a
/// raw `==` silently excluded every card with the unspaced spelling from any
/// `『lily white』` filter. `CardDatabase::normalize_name` already strips whitespace;
/// this is the allocation-free form of the same rule, for a hot path.
///
/// Full-width spaces and the `！`/`µ` variants are handled separately by
/// `norm_group_name`; this only covers spacing.
fn eq_ignoring_whitespace(a: &str, b: &str) -> bool {
    let mut ai = a.chars().filter(|c| !c.is_whitespace());
    let mut bi = b.chars().filter(|c| !c.is_whitespace());
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

/// Allocation-free form of
/// `card_db.get_card_names(card_id).iter().any(|n| n.contains(gn) || <full-width fold>)`.
///
/// `get_card_names` costs 4+ heap allocations (a `String` from `normalize_name`, a
/// `String` from `.replace('＆', "&")`, a `Vec`, and one `String` per name part),
/// and this predicate sits in the FOURTH disjunct of `card_matches_group_str` —
/// so it is reached precisely when the cheaper unit/group/whitespace checks
/// missed, i.e. on the common scan path.
///
/// `get_card_names` computes `normalize_name(name).replace('＆', "&").split('&')`.
/// `normalize_name` returns the name UNCHANGED when it contains no whitespace,
/// and `.replace` is a no-op when there is no full-width '＆'. So whenever the
/// name has neither, the parts are exactly `name.split('&')` and the whole
/// construction collapses to a borrow. Anything else takes the original
/// allocating path so the semantics stay byte-identical.
///
/// `card` is passed in because the caller has already looked it up — this used
/// to be a second `get_card` hash probe per call.
#[inline]
pub fn card_name_matches_group(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
    gn: &str,
) -> bool {
    let name = card.name.as_ref();
    if !name.contains(char::is_whitespace) && !name.contains('＆') {
        return name.split('&').any(|n| {
            n.contains(gn)
                || ((n.contains('\u{FF01}') || n.contains('\u{00B5}'))
                    && norm_group_name(n).as_ref().contains(gn))
        });
    }
    // Multi-name card: the parts are `name_key.split('&')`, which is
    // exactly what `get_card_names` returns — but it collects them
    // into a `Vec` first. Iterating the split directly is the same
    // predicate with no per-(card, group) allocation. `card_db` and
    // `card_id` stay in the signature: the caller already resolved
    // the card, so neither is needed to re-derive the parts.
    let _ = (card_db, card_id);
    card.name_key.split('&').any(|n| {
        n.contains(gn)
            || ((n.contains('\u{FF01}') || n.contains('\u{00B5}'))
                && norm_group_name(n).as_ref().contains(gn))
    })
}

pub fn card_matches_group_str(
    card_db: &CardDatabase,
    card_id: i16,
    group_name: Option<&str>,
) -> bool {
    let result = match group_name {
        Some(g) => card_db
            .get_card(card_id)
            .is_some_and(|c| card_matches_group_str_card(card_db, c, card_id, g)),
        None => true,
    };
    debug_group_match(card_db, card_id, group_name, result);
    result
}

/// Card-resolved form of [`card_matches_group_str`] for callers that
/// already hold the `Option<&Card>` from a single `get_card` probe
/// (`CardFilter::matches` binds it once for every field check).
/// Identical semantics — including the debug log — minus the per-group
/// hash probe of the same key, which `check_group` used to pay once
/// for `group`, once per `groups` entry and once per
/// `exclude_group_names` entry.
pub fn card_matches_group_str_with_card(
    card_db: &CardDatabase,
    card: Option<&Card>,
    card_id: i16,
    group_name: Option<&str>,
) -> bool {
    let result = match group_name {
        Some(g) => card.is_some_and(|c| card_matches_group_str_card(card_db, c, card_id, g)),
        None => true,
    };
    debug_group_match(card_db, card_id, group_name, result);
    result
}

/// Card-resolved form of [`card_matches_group_str`]: identical
/// matching, but the caller has already looked the card up.
///
/// `GameState::distinct_stage_groups` tests each of the three stage
/// members against all five canonical groups, so resolving the card
/// once per member (3 hash probes) instead of once per (member,
/// group) pair (15 probes) is the difference between 3 and 15
/// lookups per call — and that predicate sits on the action-generation
/// hot path (~52 calls per game).
#[inline]
pub fn card_matches_group_str_card(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
    group_name: &str,
) -> bool {
    let gn = norm_group_name(group_name);
    let unit = card.unit.as_deref().unwrap_or("");
    let unit_match = unit == gn.as_ref()
        // Spacing-insensitive: the corpus spells some units both ways
        // (`lily white` / `lilywhite`), and a raw == made a
        // `『lily white』` filter skip every unspaced card.
        || eq_ignoring_whitespace(unit, gn.as_ref())
        || ((unit.contains('\u{FF01}') || unit.contains('\u{00B5}')) && norm_group_name(unit).as_ref() == gn.as_ref());
    unit_match
        || card.group.as_ref() == group_name
        || !card.group.is_empty() && eq_ignoring_whitespace(&card.group, group_name)
        || card_name_matches_group(card_db, card, card_id, gn.as_ref())
        // Multi-name cards (e.g. 渡辺曜&鬼塚夏美&大沢瑠璃乃) should match
        // group names through any of their constituent series (Q105).
        // Example: LL-bp2-001-R+ matches "Aqours" via ラブライブ！サンシャイン!!
        //
        // NOTE this is a MEMBERSHIP test, not an exclusivity test. A Saint Snow
        // card does belong to 『Aqours』 by this predicate (its series line says
        // so, and Q303 does not dispute membership — it disputes 「Aqoursのみ」).
        // The exclusivity half lives in `card_has_group_outside`, which the
        // 「〜のみ」 clause consults; see `evaluate_all_members_condition`.
        || card_series_matches_group(&card.series, gn.as_ref())
        // Constant `set_card_identity` ("treated as") abilities give the
        // card additional group memberships in all zones. Examples:
        //   AURORA FLOWER (PL!HS-bp5-018-L) is "スリーズブーケ" /
        //   "DOLLCHESTRA" / "みらくらぱーく！" everywhere.
        || card.abilities.iter().any(|ar| {
            // `peek()` first: this walk runs for every (card, group)
            // pair on the action-generation path, and `resolve()` costs
            // an `Arc::clone` (an atomic RMW on the decode slot shared
            // by every worker thread) purely to read a few fields. The
            // `resolve()` arm covers a not-yet-decoded slot.
            let owned;
            let ability = crate::resolve_ability!(ar, owned);
            ability.effect.as_ref().is_some_and(|eff| {
                eff.action == ActionType::SetCardIdentity
                    && eff.identities_any().as_ref().is_some_and(|ids| {
                        ids.iter().any(|id| id == gn.as_ref() || ((id.contains('\u{FF01}') || id.contains('\u{00B5}')) && norm_group_name(id).as_ref() == gn.as_ref()))
                    })
            })
        })
}

/// The five canonical groups `GameState::distinct_stage_groups` counts.
///
/// Defined here — beside the matching predicate and the load-time index
/// that both depend on it — so the runtime counter and the
/// [`CardDatabase::card_group_bits`] bitset can never drift apart.
pub const CANONICAL_GROUPS: [&str; 5] = ["μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"];

/// Dense per-card bitset over [`CANONICAL_GROUPS`]: bit `i` is set when
/// `card_matches_group_str_card` matches canonical group `i`.
///
/// `distinct_stage_groups` runs once per main-phase action generation and
/// once per activatable ability (via `effective_activation_cost` and the
/// mandatory-cost pre-check), and each call re-ran the full
/// `card_matches_group_str_card` match — string normalization plus a
/// `SetCardIdentity` ability walk — for every (stage member, group) pair.
/// Group membership is a pure function of the card's printed data (name,
/// unit, group, series, and its printed `SetCardIdentity` abilities; gained
/// abilities live in a separate `GameState` map this predicate never reads),
/// so it is computed once at load and stored as one byte per card id.
///
/// Built by calling the same `card_matches_group_str_card` the runtime used,
/// so the bitset is definitionally identical to the on-the-fly result —
/// `distinct_stage_groups` ORs these bytes instead of re-deriving them.
pub fn card_group_bits(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
) -> u8 {
    let mut bits = 0u8;
    for (i, group) in CANONICAL_GROUPS.iter().enumerate() {
        if card_matches_group_str_card(card_db, card, card_id, group) {
            bits |= 1u8 << i;
        }
    }
    bits
}

/// Returns true if `card_id` matches ANY group in `groups`, or if `groups` is
/// empty (meaning no group filter). This replaces the repeated pattern:
///   `effect.group_names.as_ref().and_then(|gn| gn.first().map(|g| card_matches_group_str(...)))`
/// across ~35 handler call-sites.
pub fn card_matches_any_group(card_db: &CardDatabase, card_id: i16, groups: &[String]) -> bool {
    groups.is_empty()
        || groups
            .iter()
            .any(|g| card_matches_group_str(card_db, card_id, Some(g)))
}

/// Map an `activation_position` token ("left"/"left_side"/"center"/
/// "right"/"right_side") to the stage slot index. Single source of truth;
/// callers decide their own policy for unknown tokens.
pub fn activation_position_index(p: &str) -> Option<usize> {
    match p.trim() {
        "left" | "left_side" => Some(0),
        "center" => Some(1),
        "right" | "right_side" => Some(2),
        _ => None,
    }
}

/// A stage member's `cannot_baton_touch` restrictions, resolved once.
///
/// `has_cannot_baton_touch_protection` walks `resolved_abilities()`, and each
/// step calls `AbilityRef::resolve()`. On std builds that hits the per-slot
/// `OnceLock<Arc<Ability>>` cache, so a warm ability is an `Arc::clone` — but
/// that is still an atomic refcount bump plus a walk of the effect's fields,
/// and action generation paid it once per (hand card × stage slot). On `no_std`
/// builds there is no cache at all, so each step re-decodes the ability and
/// this hoist is worth more there.
///
/// Either way the question depends on the incoming card only through a
/// group-membership test, so the ability walk has no business being inside the
/// hand-card loop. This type splits the two halves: the walk runs once per
/// stage slot, and the per-hand-card step is a group lookup against pre-decoded
/// strings.
///
/// The group names are copied out because the `Arc` is dropped when the walk
/// ends; a card carries a handful of restrictions, so copying them is far
/// cheaper than re-walking.
///
/// Measured on `profile_target` (5000 seeded games, min of 3): 25.57 s → 24.57 s,
/// about 4% of total runtime. A `bench_micro` run on a single fixed state shows
/// a far larger ratio (~1203 ns → 807 ns on `generate_possible_actions`), but
/// that state is unrepresentative — it has an unusually small share of the work
/// — so the whole-program number is the one to believe.
#[derive(Debug, Clone, Default)]
pub struct BatonTouchProtection {
    /// A restriction with no `exclude_group_names` blocks every incoming card.
    unconditional: bool,
    /// Each conditional restriction's exclude groups. Such a restriction does
    /// NOT block an incoming card that matches its own groups.
    exclude_groups: Vec<Vec<String>>,
}

impl BatonTouchProtection {
    /// Decode this member's restrictions. The expensive step — call it once
    /// per stage slot, not once per candidate incoming card.
    pub fn of(existing_card: &crate::card::Card) -> Self {
        let mut unconditional = false;
        let mut exclude_groups = Vec::new();
        for ability in existing_card.resolved_abilities() {
            let Some(ef) = ability.effect.as_ref() else {
                continue;
            };
            if ef.restriction_type_any() != Some("cannot_baton_touch") {
                continue;
            }
            match ef.exclude_group_names_any() {
                Some(groups) => exclude_groups.push(groups.to_vec()),
                None => unconditional = true,
            }
        }
        Self {
            unconditional,
            exclude_groups,
        }
    }

    /// The empty set — for an empty stage slot, which cannot block anything.
    #[inline]
    pub fn none() -> Self {
        Self::default()
    }

    /// ver.1.09 / PL!HS-bp8-005 (徒町小鈴): a hand member carrying a 常時
    /// `restriction_type = "cannot_play"` effect cannot be played while that
    /// effect's condition holds (「自分のステージに『DOLLCHESTRA』のメンバーが
    /// いないかぎり、このカードをプレイできない」).
    ///
    /// True when this member carries no `cannot_baton_touch` restriction at
    /// all, which is the common case. Lets a caller skip the per-card test
    /// without touching `card_db`.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !self.unconditional && self.exclude_groups.is_empty()
    }

    /// Does this member block an incoming card?
    ///
    /// Equivalent to `any(ability: is cannot_baton_touch ∧ incoming not in that
    /// ability's exclude groups)`, just with the ability walk hoisted out.
    #[inline]
    pub fn blocks(&self, card_db: &CardDatabase, incoming_card_id: i16) -> bool {
        if self.unconditional {
            return true;
        }
        self.exclude_groups
            .iter()
            .any(|groups| !card_matches_any_group(card_db, incoming_card_id, groups))
    }
}

/// ver.1.09 / PL!HS-bp8-005 (徒町小鈴): a hand member carrying a 常時
/// `restriction_type = "cannot_play"` effect cannot be played while that
/// effect's condition holds (「自分のステージに『DOLLCHESTRA』のメンバーが
/// いないかぎり、このカードをプレイできない」).
///
/// The restriction is printed ON THE CARD ITSELF, so it is in force while
/// that card is still in HAND. `recalculate_constants` derives
/// `GameState::constant_cannot_play_members` from STAGE SLOTS only, which
/// means a hand-resident 常時 never reaches that set: gating on it alone made
/// this card playable with an empty stage. The printed 常時 trigger is
/// therefore the authoritative source here; the registration set remains an
/// additional source for runtime-gained 常時 (`gain_ability`).
///
/// Either way the condition is re-evaluated against live state at gate time,
/// so staging or removing a 『DOLLCHESTRA』 member opens/closes the gate
/// immediately, without waiting for a constant pass. A `cannot_play` effect
/// without a condition is an unconditional gate.
pub fn is_constant_cannot_play(
    game_state: &crate::game_state::GameState,
    card_id: i16,
) -> bool {
    // O(1) dense array check: 99.9% of cards carry no `cannot_play` restriction,
    // so skip `get_card`, `hand.contains`, `ConditionContext`, and `resolved_abilities`.
    if !game_state.card_database.has_cannot_play_ability(card_id) {
        return false;
    }
    let Some(card) = game_state.card_database.get_card(card_id) else {
        return false;
    };
    let registered = game_state.constant_cannot_play_members.contains(&card_id);
    let self_player: Option<&crate::player::Player> =
        if game_state.player1.hand.cards.contains(&card_id) {
            Some(&game_state.player1)
        } else if game_state.player2.hand.cards.contains(&card_id) {
            Some(&game_state.player2)
        } else {
            None
        };
    let ctx = crate::ability::condition::ConditionContext::new_with_self(game_state, self_player);
    for ability in card.resolved_abilities() {
        let Some(ef) = ability.effect.as_ref() else {
            continue;
        };
        if ef.restriction_type_any() != Some("cannot_play") {
            continue;
        }
        // A printed 常時 restriction applies straight from the hand. Other
        // printed kinds still need an explicit constant registration.
        if !registered && !ability.has_trigger(crate::triggers::TriggerKind::Constant) {
            continue;
        }
        let holds = match ef.condition.as_deref() {
            Some(cond) => ctx.evaluate_condition(cond),
            None => true,
        };
        if holds {
            return true;
        }
    }
    false
}

/// ver.1.09 / PL!HS-bp8-007-P (セラス 柳田 リリエンフェルト):
/// 「自分のステージにアクティブ状態の「桂城 泉」がいるかぎり、自分と相手の
/// ステージにいるコスト4以下のメンバーの{{kidou.png|起動}}能力は起動できない」.
///
/// A 常時 `restriction_type = "block_start_abilities"` effect. Unlike the
/// `cannot_activate` family (a per-member AUTO-activation ban owned by the
/// constants pass), this is a live, conditional, stage-wide lock on MANUAL 起動
/// activations, bounded by a cost limit and applying to BOTH players' stages.
/// The printed condition is re-evaluated here against live state every time an
/// activation is offered or executed, so removing / waiting 桂城 泉 — or
/// swapping the cost-4 member — reopens the activations without waiting for a
/// `recalculate_constants` pass.
///
/// A 常時 can be live from the stage OR from hand in this ruleset (the hand cost
/// aura on PL!N-bp8-005-P is one), so both zones are scanned for sources.
/// Runtime-gained 常時 (`gain_ability`) count too.
pub fn start_ability_activation_suppressed(
    game_state: &crate::game_state::GameState,
    card_id: i16,
) -> bool {
    let db = &game_state.card_database;
    let Some(target_card) = db.get_card(card_id) else {
        return false;
    };
    if !target_card.is_member() {
        return false;
    }
    let p1 = &game_state.player1;
    let p2 = &game_state.player2;
    // 「自分と相手のステージにいる…メンバー」 — only stage members are locked.
    if !p1.stage.stage.contains(&card_id) && !p2.stage.stage.contains(&card_id) {
        return false;
    }

    let has_any_gained = !game_state.gained_card_abilities.is_empty();
    let locks = |ability: &crate::card::Ability, owner: Option<&crate::player::Player>| -> bool {
        if !ability.has_trigger(crate::triggers::TriggerKind::Constant) {
            return false;
        }
        let Some(ef) = ability.effect.as_ref() else {
            return false;
        };
        if ef.restriction_type_any() != Some("block_start_abilities") {
            return false;
        }
        // `self` inside the condition is the CONTROLLER of the restricting
        // card — 「自分のステージに…桂城 泉がいる」 belongs to its owner,
        // not to the player whose 起動 ability is being blocked.
        let ctx = crate::ability::condition::ConditionContext::new_with_self(game_state, owner);
        let holds = match ef.condition.as_deref() {
            Some(cond) => ctx.evaluate_condition(cond),
            None => true,
        };
        if !holds {
            return false;
        }
        let op = ef.cost_limit_operator_any().map(|o| o.as_str());
        card_matches_cost_limit_op(db, card_id, ef.cost_limit_any(), op)
    };

    for player in [p1, p2] {
        for source_cid in player.stage.stage.iter().chain(player.hand.cards.iter()).copied() {
            if source_cid == -1 {
                continue;
            }
            // O(1) dense array check: skip non-restricting cards without
            // allocating a `Vec` or resolving any abilities.
            let check_printed = db.has_block_start_ability(source_cid);
            let gained_slice = if has_any_gained {
                game_state.gained_card_abilities.get(&source_cid)
            } else {
                None
            };
            if !check_printed && gained_slice.is_none() {
                continue;
            }
            if check_printed {
                if let Some(source_card) = db.get_card(source_cid) {
                    for ability in source_card.resolved_abilities() {
                        if locks(&ability, Some(player)) {
                            return true;
                        }
                    }
                }
            }
            if let Some(gained) = gained_slice {
                for ability in gained {
                    if locks(ability, Some(player)) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Returns true if `existing_card` (the member already on the stage area)
/// prevents a baton touch by `incoming_card_id` — i.e. it has a
/// `cannot_baton_touch` restriction that is not excluded by the incoming
/// card's groups. Single source of truth shared by hand-play validation,
/// double-baton play, and action generation.
///
/// Callers that test many incoming cards against the SAME member should build
/// a [`BatonTouchProtection`] once instead — see its docs for why.
pub fn has_cannot_baton_touch_protection(
    card_db: &CardDatabase,
    incoming_card_id: i16,
    existing_card: &crate::card::Card,
) -> bool {
    BatonTouchProtection::of(existing_card).blocks(card_db, incoming_card_id)
}

/// Canonical group list — exactly the groups recognized by
/// `card_series_matches_group`. ONE definition: probing loops (e.g. the
/// different_group_names filter in move_cards.rs) iterate this instead of
/// re-hardcoding the names.
pub const KNOWN_GROUPS: [&str; 5] = ["μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"];

/// Units that are a GROUP in their own right, and therefore do not inherit the
/// franchise group their `series` line names.
///
/// 『Saint Snow』 is the case the rulebook answers: official QA Q303 rules that
/// 「『Saint Snow』は『Aqours』ではないグループであるため」, yet every Saint Snow
/// card prints `series: ラブライブ！サンシャイン!!` — the same line
/// [`card_series_matches_group`] reads to answer 「Aqours」. A series-only
/// matcher cannot tell コワレヤスキ from SELF CONTROL!!.
///
/// Composite units are matched per component, so `Aqours/Saint Snow`
/// (PL!S-bp5-023-L Awaken the power) is a member too: the card is Aqours AND
/// Saint Snow, which makes it not 「Aqoursのみ」.
///
/// Deliberately a short explicit list rather than a heuristic. Every other
/// sub-unit in the corpus (Printemps, BiBi, lily white, CYaRon！, AZALEA,
/// Guilty Kiss, スリーズブーケ, DOLLCHESTRA, みらくらぱーく！, A-RISE) IS a
/// refinement of its franchise group — Q302 rules exactly that for Aqours —
/// and treating them as separate groups would break 「『Aqours』のみ」 for every
/// Aqours live card.
pub const STANDALONE_GROUP_UNITS: [&str; 1] = ["Saint Snow"];

/// Does this printed `unit` name a group of its own (see
/// [`STANDALONE_GROUP_UNITS`])?  Composite units are split on `/` first.
#[inline]
fn unit_names_own_group(unit: &str) -> bool {
    unit.split('/')
        .any(|part| STANDALONE_GROUP_UNITS.contains(&part.trim()))
}

/// Does `card_id` belong to a group OUTSIDE `allowed`?
///
/// This is the exclusivity half of a 「〜のみ」 clause, and it is deliberately
/// separate from [`card_matches_group_str`] — which answers *membership*.
///
/// Official QA Q303: 「自分のライブカード置き場にあるカードが『Aqours』のみ」
/// is NOT satisfied when the zone holds `PL!S-bp5-023-L Awaken the power`
/// (unit `Aqours/Saint Snow`), because 「『Saint Snow』は『Aqours』ではない
/// グループである」.  Meanwhile Q302 says a 『Guilty Kiss』 live card DOES
/// satisfy it: a sub-unit is a refinement of its franchise group, not a second
/// group.
///
/// The two rulings therefore need a notion of "the groups a card belongs to":
///
/// * its canonical franchise groups ([`CANONICAL_GROUPS`], resolved through the
///   same series/name/unit matching every other group test uses), plus
/// * any group its printed `unit` names as a group of its own
///   ([`STANDALONE_GROUP_UNITS`]).
///
/// A sub-unit is NOT in that set — that is exactly what Q302 establishes — so
/// コワレヤスキ's group set is `{Aqours}` and it passes 「Aqoursのみ」, while
/// SELF CONTROL!!'s is `{Aqours, Saint Snow}` and it does not.
pub fn card_has_group_outside(
    card_db: &CardDatabase,
    card_id: i16,
    allowed: &[String],
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    // Exclusivity is only meaningful when the clause names a FRANCHISE group or
    // a standalone group. 「すべて『Printemps』」 / 「すべて『BiBi』」 name a
    // sub-unit, and every card in a sub-unit clause is judged against that
    // sub-unit alone — asking whether it also belongs to μ's would reject every
    // Printemps card, which is not what those clauses say. The distinction is
    // exactly Q302's: a sub-unit refines its group rather than competing with it.
    let allowed_names_a_group = allowed.iter().any(|a| {
        CANONICAL_GROUPS.contains(&a.as_str()) || STANDALONE_GROUP_UNITS.contains(&a.as_str())
    });
    if !allowed_names_a_group {
        return false;
    }
    // Canonical franchise groups this card belongs to, minus the allowed ones.
    for g in CANONICAL_GROUPS {
        if !allowed.iter().any(|a| a.as_str() == g)
            && card_matches_group_str_card(card_db, card, card_id, g)
        {
            return true;
        }
    }
    // Units that are groups in their own right, likewise minus the allowed ones.
    let unit = card.unit.as_deref().unwrap_or("");
    unit.split('/').map(str::trim).any(|part| {
        STANDALONE_GROUP_UNITS.contains(&part)
            && !allowed.iter().any(|a| a.as_str() == part)
    })
}

fn card_series_matches_group(series: &str, group: &str) -> bool {
    if group == "μ's" {
        // For μ's, check each series line individually to handle multi-series
        // joint cards (e.g. LL-bp3-001-R+ 園田海未&津島善子&天王寺璃奈 whose
        // series includes a bare "ラブライブ！" line among other group lines).
        return series.split('\n').any(|line| {
            line.contains("ラブライブ！")
                && !line.contains("サンシャイン")
                && !line.contains("虹ヶ咲")
                && !line.contains("スーパースター")
                && !line.contains("蓮ノ空")
        });
    }
    match group {
        "Aqours" => series.contains("サンシャイン"),
        "虹ヶ咲" => series.contains("虹ヶ咲"),
        "Liella!" => series.contains("スーパースター"),
        "蓮ノ空" => series.contains("蓮ノ空"),
        _ => false,
    }
}

pub fn card_group_options(card_db: &CardDatabase, card_id: i16) -> Vec<String> {
    let Some(card) = card_db.get_card(card_id) else {
        return Vec::new();
    };
    let mut options = Vec::new();
    for group in KNOWN_GROUPS {
        if card_matches_group_str(card_db, card_id, Some(group)) {
            options.push(group.to_string());
        }
    }
    if !card.group.is_empty() && !options.iter().any(|g| g == card.group.as_ref()) {
        options.push(card.group.to_string());
    }
    for ability_ref in &card.abilities {
        // Borrow, don't own — read-only effect field checks.
        let ability_owned;
        let ability = crate::resolve_ability!(ability_ref, ability_owned);
        let Some(ref effect) = ability.effect else {
            continue;
        };
        if effect.action != ActionType::SetCardIdentity {
            continue;
        }
        let Some(identities) = effect.identities_any() else {
            continue;
        };
        for identity in identities {
            if !identity.is_empty() && !options.iter().any(|g| g == identity) {
                options.push(identity.clone());
            }
        }
    }
    options
}

pub fn max_distinct_group_names(
    card_db: &CardDatabase,
    cards: &[i16],
    allowed_groups: Option<&[String]>,
) -> usize {
    let group_sets: Vec<Vec<String>> = cards
        .iter()
        .filter_map(|&card_id| {
            let options = card_group_options(card_db, card_id)
                .into_iter()
                .filter(|_group| {
                    allowed_groups.is_none_or(|allowed| {
                        allowed.iter().any(|candidate| {
                            card_matches_group_str(card_db, card_id, Some(candidate.as_str()))
                        })
                    })
                });
            let options: Vec<String> = options.collect();
            (!options.is_empty()).then_some(options)
        })
        .collect();
    let distinct = max_distinct_names(&group_sets).distinct;
    log::debug!(
        "[DISTINCT_GROUPS] cards={:?} allowed={:?} options={:?} distinct={}",
        cards,
        allowed_groups,
        group_sets,
        distinct
    );
    distinct
}

pub fn card_matches_characters(
    card_db: &CardDatabase,
    card_id: i16,
    characters: Option<&[String]>,
) -> bool {
    match characters {
        Some(names) if !names.is_empty() => {
            // Needles are canonicalised once, at generation time
            // (`parser_utils.squash_name_needles`), and `get_card_names` returns
            // `name_key` parts, so both sides are raw strings. This used to run
            // `normalize_name` over every needle per call — one allocation each,
            // 3 names x 20 candidates = 60 allocations to filter one zone.
            let card_names = card_db.get_card_names(card_id);
            names
                .iter()
                .any(|cn| card_names.iter().any(|part| part.contains(cn.as_str())))
        }
        _ => true,
    }
}

pub fn card_matches_cost_limit(
    card_db: &CardDatabase,
    card_id: i16,
    cost_limit: Option<u8>,
) -> bool {
    card_matches_cost_limit_op(card_db, card_id, cost_limit, None)
}

pub fn card_matches_cost_limit_op(
    card_db: &CardDatabase,
    card_id: i16,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
) -> bool {
    card_matches_cost_limit_op_for(card_db.get_card(card_id), cost_limit, comparison)
}

/// `_for` twin of [`card_matches_cost_limit_op`] taking the already-looked-up
/// card — see [`card_matches_type_for`] for why. `matches` calls this three
/// times (`cost_limit`, `cost_limit_min`, `cost_limit_max`), so it was three
/// probes of the same key.
#[inline]
pub fn card_matches_cost_limit_op_for(
    card: Option<&crate::core::card::Card>,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
) -> bool {
    card_matches_cost_limit_op_for_mods(card, 0, cost_limit, comparison, None)
}

/// [`card_matches_cost_limit_op_for`] with effective (modifier-applied) cost
/// when `mods` is supplied (E2): the same clause must answer the same way in
/// `CardFilter` and in the condition paths, so condition/effect callers that
/// hold the `GameModifiers` pass them instead of re-checking a gate after
/// the printed-cost match.
#[inline]
pub fn card_matches_cost_limit_op_for_mods(
    card: Option<&crate::core::card::Card>,
    id: i16,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> bool {
    match cost_limit {
        Some(limit) => card
            .and_then(|c| {
                // Use score for live cards, cost for members
                c.cost.or(c.score)
            })
            .map(|value| {
                let value = mods.map_or(value, |m| m.effective_cost(id, value));
                compare_with_operator(comparison.unwrap_or("<="), value, limit)
                    // "min" is a card-text-only spelling of ">=" that the
                    // canonical table does not carry, so it is mapped here.
                    .or_else(|| (comparison == Some("min")).then_some(value >= limit))
                    // An operator this engine does not know keeps the `<=`
                    // reading: a cost cap defaults to a ceiling.
                    .unwrap_or(value <= limit)
            })
            .unwrap_or(false),
        None => true,
    }
}

pub fn card_matches_heart_colors(
    card_db: &CardDatabase,
    card_id: i16,
    heart_colors: &[String],
) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    // Fail CLOSED for an id absent from the database (including the -1 empty-slot
    // sentinel): an unknown card cannot be shown to carry a printed heart, so it
    // must not satisfy a heart-colour predicate. The old `is_none_or` accepted it,
    // which let a stale/invalid id inflate any 「heartNNを持つ」 count.
    let Some(card) = card_db.get_card(card_id) else {
        log::debug!(
            "[HEART_COLOR_MATCH] unknown card id={} -> false (fail closed)",
            card_id
        );
        return false;
    };
    let result = heart_colors.iter().any(|color| {
        let hc = parse_heart_color(color);
        card.base_heart.as_ref().map_or(
            card.need_heart
                .as_ref()
                .is_some_and(|need| need.hearts.contains_key(&hc)),
            |base| base.hearts.contains_key(&hc),
        )
    });
    result
}

/// Does this card hold any of `wanted` as a PRINTED blade heart?
///
/// Blade hearts live in `Card::blade_heart`, which is a different pool from the
/// `base_heart` that `card_matches_heart_colors` reads. A condition naming a
/// blade-heart ICON — 「{{blade_heart05.png|b_heart05}}を持つカードが5枚以上」
/// (PL!-bp8-022-L) — must therefore NOT go through the ordinary heart filter:
/// `b_heart05` parses to `Heart05`, so the filter would silently count cards
/// with a printed BASE heart05 instead, and pass on the wrong set.
///
/// Orange (`b_heart08`) additionally has a GRANT path — Snow halation ab#0 hands
/// it to cost<=4 members that have no blade heart — so the caller passes
/// `orange_grant` for that colour only.
///
/// A card that prints a blade heart of a DIFFERENT colour never qualifies, and
/// never picks up the orange grant either: the grant only reaches members that
/// have no blade heart at all.
pub fn card_holds_blade_heart_color(
    card_db: &CardDatabase,
    card_id: i16,
    wanted: &[crate::card::HeartColor],
    orange_grant: bool,
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    if let Some(ref bh) = card.blade_heart {
        return bh.hearts.keys().any(|c| wanted.contains(c));
    }
    orange_grant
        && wanted.contains(&crate::card::HeartColor::Orange)
        && card.is_member()
        && card.cost.unwrap_or(0) <= 4
}

/// ver.1.09 (PL!-bp8-023 Snow halation ab#0/ab#1): does this card count as
/// holding the orange blade heart (b_heart08)?
///
/// Kept as the named predicate the Snow halation tests call, but it is now a
/// thin wrapper: [`card_holds_blade_heart_color`] owns the rule, so the printed
/// case and the granted case can never drift apart from the other colours.
pub fn card_has_orange_blade_heart(
    card_db: &CardDatabase,
    card_id: i16,
    grant_active: bool,
) -> bool {
    card_holds_blade_heart_color(
        card_db,
        card_id,
        &[crate::card::HeartColor::Orange],
        grant_active,
    )
}

/// Rule 2.1.1.4 — the legal set for a player CHOOSING a heart colour is
/// 桃/赤/黄/緑/青/紫.  Orange can never be chosen, and the wildcard `all` icon
/// is not a colour to choose either (rule 8.3.16.1.1 converts it later).
///
/// Official QA **Q286**: 「能力で「好きなハートの色」を選ぶとき[橙ハート]を選ぶ
/// ことはできますか？」 → いいえ。
///
/// This is a filter, not a parser: every `SelectHeartColor` prompt funnels its
/// candidate list through it so no future card text can offer a colour the
/// rules forbid.
pub fn is_choosable_heart_color(token: &str) -> bool {
    matches!(
        parse_heart_color(token),
        crate::card::HeartColor::Heart01
            | crate::card::HeartColor::Heart02
            | crate::card::HeartColor::Heart03
            | crate::card::HeartColor::Heart04
            | crate::card::HeartColor::Heart05
            | crate::card::HeartColor::Heart06
    )
}

/// Like `card_matches_heart_colors` but uses AND logic: card must have ALL listed
/// heart colors, not just any one. Used when `require_all_heart_colors` is true.
pub fn card_matches_all_heart_colors(
    card_db: &CardDatabase,
    card_id: i16,
    heart_colors: &[String],
) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    // Fail CLOSED, matching `card_matches_heart_colors`: an id absent from the
    // database cannot be shown to hold ALL named hearts. The old `is_none_or`
    // accepted it, so an unknown id satisfied every require-all predicate.
    let Some(card) = card_db.get_card(card_id) else {
        log::debug!(
            "[ALL_HEART_COLOR_MATCH] unknown card id={} -> false (fail closed)",
            card_id
        );
        return false;
    };
    let result = heart_colors.iter().all(|color| {
        let hc = parse_heart_color(color);
        card.base_heart.as_ref().map_or(
            card.need_heart
                .as_ref()
                .is_some_and(|need| need.hearts.contains_key(&hc)),
            |base| base.hearts.contains_key(&hc),
        )
    });
    result
}

/// Compare a canonical `name_key` against a possibly uncanonical name needle
/// without allocating. Whitespace and full-width '＆' are the only differences
/// the parser's `needle_key` canonicalisation can leave between the two sides.
fn eq_canonical_name(canonical: &str, needle: &str) -> bool {
    let mut a = canonical
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '＆' { '&' } else { c });
    let mut b = needle
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '＆' { '&' } else { c });
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

pub fn card_matches_name_constraint(
    card_db: &CardDatabase,
    card_id: i16,
    name_constraint: Option<&str>,
) -> bool {
    match name_constraint {
        Some(name) => {
            // `get_card_names` returns `name_key` parts and the needle is
            // canonicalised at generation time, so this is a raw comparison.
            // The needle used to be re-normalised here — one allocation per
            // call, rebuilding a string the corpus already had.
            card_db
                .get_card_names(card_id)
                .iter()
                .any(|cn| *cn == name)
        }
        None => true,
    }
}

/// Result of computing the maximum distinct name count across a set of cards,
/// where each multi-name card contributes exactly ONE of its constituent names
/// (the player chooses optimally).  Computed exactly via bitmask DP.
#[derive(Debug, Copy, Clone)]
pub struct DistinctNamesResult {
    /// Maximum number of distinct names achievable by choosing one name per card.
    pub distinct: usize,
    /// Whether a collision-free assignment exists (all cards can pick a unique name).
    pub collision: bool,
}

/// Optimal search for the best name assignment across cards.
///
/// Each entry in `name_sets` is the list of constituent names for one card
/// (multi-name cards produce multiple entries via get_card_names, single-name
/// cards produce one entry). Picks exactly one name per card.
///
/// Exact algorithm: layered bitmask DP over the deduplicated name universe
/// with domination pruning (a mask that is a superset of another always
/// yields an equal-or-better final count, so non-maximal masks are dropped).
/// This replaces the previous exhaustive DFS (exponential in cards, cloning a
/// HashSet per node) and the >12-card greedy fallback that provably
/// undercounted. Greedy survives only as a safety net for pathological
/// universes (> 128 unique names, where the bitmask no longer fits).
pub fn max_distinct_names<S: AsRef<str>, C: AsRef<[S]>>(name_sets: &[C]) -> DistinctNamesResult {
    if name_sets.is_empty() {
        return DistinctNamesResult {
            distinct: 0,
            collision: false,
        };
    }
    // A card with no names means no complete assignment exists — mirrors the
    // degenerate behavior of the old DFS (zero leaves reached).
    if name_sets.iter().any(|ns| ns.as_ref().is_empty()) {
        return DistinctNamesResult {
            distinct: 0,
            collision: true,
        };
    }

    // Map the name universe to bit positions; build each card's option mask.
    //
    // A `SmallVec` + linear find, not a `HashMap`: the caller is a condition
    // evaluation, the universe is at most (cards × names) = 9 entries on the
    // stage and 18 on a full board, so hashing every probe costs more than
    // scanning nine `&str`s — and this removed the map's allocation, which was
    // paid on every evaluation of a name-distinct condition.
    let mut ids: SmallVec<[(&str, u32); 16]> = SmallVec::new();
    let mut option_masks: SmallVec<[u128; 8]> = SmallVec::new();
    let mut universe_len = 0u32;
    for names in name_sets {
        let mut mask = 0u128;
        for name in names.as_ref() {
            let name = name.as_ref();
            let id = match ids.iter().find(|(n, _)| *n == name) {
                Some(&(_, id)) => id,
                None => {
                    let id = universe_len;
                    universe_len += 1;
                    ids.push((name, id));
                    id
                }
            };
            mask |= 1u128 << id;
        }
        option_masks.push(mask);
    }

    if universe_len > 128 {
        // Pathological universe — bitmask DP impossible. First-fit greedy
        // keeps the engine running but MAY UNDERCOUNT; say so loudly.
        log::warn!(
            "max_distinct_names: {} unique names exceeds 128-bit mask; \
             falling back to greedy (result may undercount)",
            universe_len
        );
        return max_distinct_names_greedy(name_sets);
    }

    let n_cards = option_masks.len();
    // Frontier = antichain of maximal reachable picked-masks. Inline: a stage
    // name check is 3 cards × 3 names, so the frontier stays in the SmallVec.
    let mut frontier: SmallVec<[u128; 16]> = SmallVec::new();
    frontier.push(0u128);
    for mask in &option_masks {
        let mut next: SmallVec<[u128; 16]> = SmallVec::with_capacity(frontier.len());
        for &f in &frontier {
            // Each candidate extends the frontier mask by one of the card's names.
            let mut rest = *mask;
            while rest != 0 {
                let bit = rest & (!rest + 1); // lowest set bit
                rest &= !bit;
                next.push(f | bit);
            }
        }
        prune_dominated(&mut next);
        frontier = next;
    }

    let best = frontier
        .iter()
        .map(|m| m.count_ones() as usize)
        .max()
        .unwrap_or(0);
    let collision_free_exists = frontier
        .iter()
        .any(|m| m.count_ones() as usize == n_cards);
    DistinctNamesResult {
        distinct: best,
        collision: !collision_free_exists,
    }
}

/// Removes any mask that is a strict subset of another mask in the list.
/// Dominated masks can never lead to a better outcome (picking a superset now
/// dominates every future continuation), so they are safe to drop.
fn prune_dominated(masks: &mut SmallVec<[u128; 16]>) {
    masks.sort_unstable();
    masks.dedup();
    let mut kept: SmallVec<[u128; 16]> = SmallVec::with_capacity(masks.len());
    'outer: for &m in masks.iter() {
        for &k in kept.iter() {
            if k & m == m {
                continue 'outer; // m ⊆ k → dominated
            }
        }
        // m may dominate entries already kept.
        // SmallVec's `retain` hands the closure `&mut u128` (Vec hands `&u128`).
        kept.retain(|k| m & *k != *k);
        kept.push(m);
    }
    *masks = kept;
}

/// First-fit greedy fallback. Correct only when a collision-free assignment
/// exists trivially; otherwise the distinct count can be an undercount.
fn max_distinct_names_greedy<S: AsRef<str>, C: AsRef<[S]>>(name_sets: &[C]) -> DistinctNamesResult {
    let mut seen: HashSet<&str> = HashSet::default();
    let mut had_collision = false;
    for names in name_sets {
        let mut picked = false;
        for name in names.as_ref() {
            if seen.insert(name.as_ref()) {
                picked = true;
                break;
            }
        }
        if !picked {
            // All names already in set — take the first (already seen).
            if let Some(first) = names.as_ref().first() {
                seen.insert(first.as_ref());
            }
            had_collision = true;
        }
    }
    DistinctNamesResult {
        distinct: seen.len(),
        collision: had_collision,
    }
}

// ============== UNIFIED FILTER STRUCT ==============

/// Unified card filter: all fields are Optional — None = match anything.
#[derive(Default, Clone)]
pub struct CardFilter<'a> {
    pub card_type: Option<&'a str>,
    pub group: Option<&'a str>,
    pub groups: Option<&'a [String]>,
    pub cost_limit: Option<u8>,
    pub cost_operator: Option<&'a str>,
    /// Discrete set of allowed cost values (OR) — e.g. "コストが10か20" → [10, 20].
    pub cost_values: Option<&'a Vec<u8>>,
    /// Minimum cost bound for range filters (e.g. cost >= 4)
    pub cost_limit_min: Option<u8>,
    /// Maximum cost bound for range filters (e.g. 「コスト4以上9以下」 -> 9)
    pub cost_limit_max: Option<u8>,
    /// Sum-total cost constraint — checked post-selection, not in per-card matches()
    pub cost_total: Option<u8>,
    pub cost_total_operator: Option<&'a str>,
    /// "元々持つブレード" — printed/base blade value filter (checked in matches()).
    pub original_blade_limit: Option<u8>,
    pub original_blade_operator: Option<&'a str>,
    /// 「元々持つハートの数がN以下」 — the SUM of the card's printed (base) hearts,
    /// compared against a bound. Printed hearts are static card data, so unlike the
    /// current-blade bound this is checkable in matches(). Used by
    /// 「相手のステージにいる元々持つハートの数が1つ以下のメンバー」 (PL!-pb2-006).
    pub original_heart_total: Option<u8>,
    pub original_heart_total_operator: Option<&'a str>,
    /// "ブレードをNつ以上持つ" (no 元々) — CURRENT blade total filter (base or
    /// set + additive modifiers). Cannot be evaluated in matches() (no mods
    /// access), so it is applied as a post-filter by the caller via
    /// filter_current_blade().
    pub current_blade_limit: Option<u8>,
    pub current_blade_operator: Option<&'a str>,
    pub characters: Option<&'a Vec<String>>,
    pub exclude_characters: Option<&'a Vec<String>>,
    pub heart_colors: &'a [String],
    /// When true, card must match ALL heart_colors (AND).
    /// When false, card matches ANY heart_colors (OR, default).
    pub require_all_heart_colors: bool,
    /// Minimum count per heart color (e.g. 2 for "heart05を2個以上").
    pub heart_color_count: Option<u8>,
    pub need_heart_total: Option<u8>,
    pub need_heart_operator: Option<&'a str>,
    pub need_heart_color: Option<&'a str>,
    pub name_fragments: Option<&'a Vec<String>>,
    pub distinct: Option<DistinctType>,
    pub exclude_self: Option<i16>,
    /// Group names to exclude from matching (e.g. 「スリーズブーケ」以外)
    pub exclude_group_names: Option<&'a [String]>,
    /// Card IDs to exclude from matching (e.g. previously selected by a prior sequential action)
    pub exclude_cards: Option<&'a [i16]>,
    /// Card names to exclude from matching (resolved at runtime from
    /// exclude_by_name_source on the AbilityEffect).
    pub exclude_names: Option<&'a Vec<String>>,
    /// Ability filter: "no_ability" / "has_ability" / "no_ability_type"
    pub ability_filter: Option<&'a str>,
    /// Trigger types to check when ability_filter is "no_ability_type"
    pub ability_filter_triggers: Option<&'a [String]>,
    /// OR'd ability filter branches — card passes if ANY branch matches.
    pub or_ability_filters: Option<&'a [crate::card::AbilityFilterBranch]>,
    /// Card property filter (e.g. "has_blade_heart")
    pub card_property: Option<&'a str>,
    /// Negate the card_property check (e.g. "does NOT have blade heart")
    pub negation: bool,
}

/// How many hearts of `color` a card carries, for a threshold test such as
/// 「heart05を2個以上」. Whichever of the printed base heart and the need heart
/// is larger counts, because either one satisfies the phrase.
fn heart_count_for_threshold(db: &CardDatabase, id: i16, color: &str) -> u8 {
    let hc = crate::card::parse_heart_color(color);
    let of = |hearts: Option<&crate::card::BaseHeart>| {
        hearts.map(|h| *h.hearts.get(&hc).unwrap_or(&0)).unwrap_or(0)
    };
    let card = db.get_card(id);
    let base = of(card.and_then(|c| c.base_heart.as_ref()));
    let need = of(card.and_then(|c| c.need_heart.as_ref()));
    base.max(need)
}

impl<'a> CardFilter<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn card_type(mut self, ct: &'a str) -> Self {
        self.card_type = Some(ct);
        self
    }
    pub fn card_type_opt(mut self, ct: Option<&'a str>) -> Self {
        self.card_type = ct;
        self
    }
    pub fn group(mut self, g: &'a str) -> Self {
        self.group = Some(g);
        self
    }
    pub fn heart_colors(mut self, hc: &'a [String]) -> Self {
        self.heart_colors = hc;
        self
    }
    pub fn distinct(mut self, d: DistinctType) -> Self {
        self.distinct = Some(d);
        self
    }
    pub fn original_blade_limit(mut self, obl: Option<u8>, obo: Option<&'a str>) -> Self {
        self.original_blade_limit = obl;
        self.original_blade_operator = obo;
        self
    }
    pub fn original_heart_total(mut self, oht: Option<u8>, oho: Option<&'a str>) -> Self {
        self.original_heart_total = oht;
        self.original_heart_total_operator = oho;
        self
    }
    pub fn exclude_self(mut self, id: i16) -> Self {
        self.exclude_self = Some(id);
        self
    }
    pub fn exclude_self_opt(mut self, id: Option<i16>) -> Self {
        self.exclude_self = id;
        self
    }

    /// Returns true if any filter field is set that could cause cards to be rejected.
    pub fn has_filter(&self) -> bool {
        self.card_type.is_some()
            || self.group.is_some()
            || self.groups.is_some()
            || self.exclude_group_names.is_some()
            || self.cost_limit.is_some()
            || self.cost_limit_min.is_some()
            || self.cost_limit_max.is_some()
            || self.characters.is_some()
            || self.exclude_characters.is_some()
            || !self.heart_colors.is_empty()
            || self.need_heart_total.is_some()
            || self.need_heart_color.is_some()
            || self.name_fragments.is_some()
            || self.original_blade_limit.is_some()
            || self.original_heart_total.is_some()
            || self.ability_filter.is_some()
            || self.ability_filter_triggers.is_some()
            || self.or_ability_filters.is_some()
            || self.card_property.is_some()
            || self.distinct.is_some()
    }

    fn check_exclude_self(&self, id: i16) -> bool {
        if let Some(exclude_id) = self.exclude_self {
            if id == exclude_id {
                log::debug!("[DBG matches] exclude_self id={} matched, excluding", id);
                return false;
            }
        }
        true
    }

    fn check_exclude_cards(&self, id: i16) -> bool {
        if let Some(ex) = self.exclude_cards {
            if ex.contains(&id) {
                return false;
            }
        }
        true
    }

    fn check_exclude_names(&self, db: &CardDatabase, id: i16) -> bool {
        if let Some(ex_names) = self.exclude_names {
            if let Some(card) = db.get_card(id) {
                let canonical_name = card.name_key.as_ref();
                if ex_names
                    .iter()
                    .any(|n| eq_canonical_name(canonical_name, n))
                {
                    return false;
                }
            }
        }
        true
    }

    fn check_group(&self, db: &CardDatabase, id: i16, card: Option<&Card>) -> bool {
        if let Some(g) = self.group {
            if !card_matches_group_str_with_card(db, card, id, Some(g)) {
                if let Some(gs) = self.groups {
                    if !gs.iter().any(|gn| card_matches_group_str_with_card(db, card, id, Some(gn))) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
        } else if let Some(gs) = self.groups {
            if !gs.iter().any(|gn| card_matches_group_str_with_card(db, card, id, Some(gn))) {
                return false;
            }
        }
        if let Some(ex_gns) = self.exclude_group_names {
            for g in ex_gns {
                if card_matches_group_str_with_card(db, card, id, Some(g.as_str())) {
                    return false;
                }
            }
        }
        true
    }

    fn check_heart_colors(&self, db: &CardDatabase, id: i16) -> bool {
        if !self.heart_colors.is_empty() {
            let matches = if self.require_all_heart_colors {
                card_matches_all_heart_colors(db, id, self.heart_colors)
            } else {
                card_matches_heart_colors(db, id, self.heart_colors)
            };
            if !matches {
                return false;
            }
        }
        // Heart color count threshold check (e.g. "heart05を2個以上").
        if let Some(min_count) = self.heart_color_count {
            let threshold = min_count;
            let meets = |color: &String| heart_count_for_threshold(db, id, color) >= threshold;
            // 「require_all」 means EVERY named colour must meet the count;
            // otherwise any one of them does.
            let passes = if self.require_all_heart_colors {
                self.heart_colors.iter().all(meets)
            } else {
                self.heart_colors.iter().any(meets)
            };
            if !passes {
                return false;
            }
        }
        // Heart threshold check.
        // Per Q149 (qa_data.json:1957-1958): "ハートの総数" = 基本ハート
        // (basic hearts counted regardless of color). Per Q172 (lines 1405-1406):
        // ability-granted hearts ARE included but blade hearts from yell are NOT.
        // total_hearts() returns base_heart (printed) for member cards, which
        // matches "基本ハート". Note: this does NOT include ability-granted
        // heart modifiers (heart_modifiers in GameModifiers) — those require
        // game-state access which CardFilter::matches() doesn't have.
        // Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application
        // order: printed base → set-to-value → add/subtract.
        if let Some(need_total) = self.need_heart_total {
            if let Some(color_str) = self.need_heart_color {
                // Per-color check (e.g. heart06 >= 3 for specific-color
                // live-card require conditions, not member base hearts).
                let color = crate::card::parse_heart_color(color_str);
                let card_amount = db
                    .get_card(id)
                    .and_then(|c| c.need_heart.as_ref())
                    .map(|nh| *nh.hearts.get(&color).unwrap_or(&0))
                    .unwrap_or(0);
                let op = self.need_heart_operator.unwrap_or(">=");
                if !compare_counts(Some(op), card_amount, need_total) {
                    return false;
                }
            } else {
                // Total sum check — use total_hearts() which returns base_heart
                // for member cards (the card's printed hearts) and falls back to
                // need_heart for live cards. need_heart_total() only checks the
                // live card cost field which is always 0 for members, so we use
                // total_hearts() instead. Per Q149 + Q172.
                let card_total = db.get_card(id).map(|c| c.total_hearts()).unwrap_or(0);
                let op = self.need_heart_operator.unwrap_or(">=");
                if !compare_counts(Some(op), card_total, need_total) {
                    return false;
                }
            }
        }
        true
    }

    /// Does `card` satisfy one ability-filter branch?
    ///
    /// `unconstrained` is what a branch that names a kind of trigger but lists
    /// no triggers degrades to. A standalone filter cannot reject anything in
    /// that state; a branch of an OR list still requires the card to have some
    /// ability, because the OTHER branches are what make the disjunction
    /// meaningful — otherwise 「能力を持たない、またはOO」 would accept any
    /// ability-less card for the wrong reason.
    fn card_passes_ability_filter(
        card: &Card,
        ability_filter: Option<&str>,
        triggers: Option<&[String]>,
        unconstrained: Unconstrained,
    ) -> bool {
        let has_ability = !card.abilities.is_empty();
        let unconstrained = match unconstrained {
            Unconstrained::Pass => true,
            Unconstrained::RequireAbility => has_ability,
        };
        let any_trigger = |wanted: &[String]| {
            card.abilities.iter().any(|ar| {
                // `with_ability`: pure boolean over one field read, so no
                // caller-declared storage and no `Arc::clone`.
                ar.with_ability(|ability| {
                    ability
                        .triggers
                        .as_ref()
                        .is_some_and(|t| wanted.iter().any(|w| t.starts_with(w.as_str())))
                })
            })
        };
        match ability_filter.unwrap_or("") {
            "no_ability" => !has_ability,
            "has_ability" => has_ability,
            "no_ability_type" => match triggers {
                Some(excluded) if !excluded.is_empty() => !any_trigger(excluded),
                _ => unconstrained,
            },
            "has_ability_type" => match triggers {
                Some(included) if !included.is_empty() => any_trigger(included),
                _ => unconstrained,
            },
            // An unrecognised filter name constrains nothing in either form.
            _ => true,
        }
    }

    fn check_ability_filter(&self, db: &CardDatabase, id: i16) -> bool {
        // ability_filter: filter by presence/absence of abilities or trigger types
        if let (Some(af), Some(card)) = (self.ability_filter, db.get_card(id)) {
            if !Self::card_passes_ability_filter(
                card,
                Some(af),
                self.ability_filter_triggers,
                Unconstrained::Pass,
            ) {
                return false;
            }
        }
        // or_ability_filters: card passes if ANY branch matches. NOTE this is
        // ANDed with the single ability_filter above, NOT a replacement for
        // it — both must pass. The parser therefore never emits both on one
        // node: `/cards/ability_extraction/parser.py::_apply_or_select_criteria`
        // pops the single filter when it writes the OR pair, because a naive
        // single read of an OR text (「能力を持たない」 + 「能力を持つ」 both
        // printed) would silently kill the branch it failed to parse
        // (PL!-bp6-002-P/R 絢瀬絵里).
        if let Some(branches) = self.or_ability_filters {
            if !branches.is_empty() {
                if let Some(card) = db.get_card(id) {
                    let passes_or = branches.iter().any(|branch| {
                        Self::card_passes_ability_filter(
                            card,
                            branch.ability_filter.as_deref(),
                            branch.ability_filter_triggers.as_deref(),
                            Unconstrained::RequireAbility,
                        )
                    });
                    if !passes_or {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn check_card_property(&self, db: &CardDatabase, id: i16) -> bool {
        if let Some(prop) = self.card_property {
            let has_property = match prop {
                "has_blade_heart" => db.get_card(id).is_some_and(|c| c.has_blade_heart()),
                "has_score_icon" => db.get_card(id).is_some_and(|c| c.has_score_icon()),
                "has_all_blade" => db.get_card(id).is_some_and(|c| c.has_all_blade()),
                "has_draw_icon" => db.get_card(id).is_some_and(|c| c.has_draw_icon()),
                "has_colourless_blade_heart" => {
                    db.get_card(id).is_some_and(|c| c.has_colourless_blade_heart())
                }
                // 「ブレードハートを持たない」 — polarity carried by the property itself,
                // so `negation` must stay false for it. See CardProperty::NoBladeHeart.
                "no_blade_heart" => db.get_card(id).is_some_and(|c| !c.has_blade_heart()),
                _ => false,
            };
            let passes = if self.negation {
                !has_property
            } else {
                has_property
            };
            if !passes {
                return false;
            }
        }
        true
    }

    /// Check whether a single card matches ALL present filter fields.
    /// Cost fields read the PRINTED cost; callers holding the game modifiers
    /// must use [`Self::matches_with_mods`] so the same clause cannot answer
    /// differently per path (E2).
    pub fn matches(&self, db: &CardDatabase, id: i16, skip_empty: bool) -> bool {
        self.matches_with_mods(db, id, skip_empty, None)
    }

    /// [`Self::matches`] with effective cost: when `mods` is supplied, the
    /// four cost fields (`cost_limit`, `cost_values`, `cost_limit_min/max`,
    /// `cost_total`) read `GameModifiers::effective_cost` over the printed
    /// base. Deliberately printed-only companions are untouched:
    /// `original_blade_limit`, `original_heart_total` (printed by definition,
    /// Q195) and `need_heart_total` inside `check_heart_colors`.
    pub fn matches_with_mods(
        &self,
        db: &CardDatabase,
        id: i16,
        skip_empty: bool,
        mods: Option<&crate::core::game_modifiers::GameModifiers>,
    ) -> bool {
        if skip_empty && id == -1 {
            return false;
        }
        if !self.check_exclude_self(id) {
            return false;
        }
        if !self.check_exclude_cards(id) {
            return false;
        }
        if !self.check_exclude_names(db, id) {
            return false;
        }
        // ONE database probe for every field check below. Previously each helper
        // re-ran `db.get_card(id)` — a SipHash plus a dependent L1 miss for the
        // SAME key, up to ten times per candidate. `Option<&Card>` is Copy, so
        // the single lookup is threaded through freely.
        let card = db.get_card(id);
        if let Some(ct) = self.card_type {
            if !card_matches_type_for(card, Some(ct)) {
                return false;
            }
        }
        if !self.check_group(db, id, card) {
            return false;
        }
        if let Some(lim) = self.cost_limit {
            if !card_matches_cost_limit_op_for_mods(card, id, Some(lim), self.cost_operator, mods) {
                return false;
            }
        }
        if let Some(vals) = self.cost_values {
            let card_cost = card
                .and_then(|c| c.cost.or(c.score))
                .map(|v| mods.map_or(v, |m| m.effective_cost(id, v)));
            if !card_cost.is_some_and(|v| vals.contains(&v)) {
                return false;
            }
        }
        if let Some(min) = self.cost_limit_min {
            if !card_matches_cost_limit_op_for_mods(card, id, Some(min), Some(">="), mods) {
                return false;
            }
        }
        if let Some(max) = self.cost_limit_max {
            if !card_matches_cost_limit_op_for_mods(card, id, Some(max), Some("<="), mods) {
                return false;
            }
        }
        if let Some(ch) = self.characters {
            if !card_matches_characters(db, id, Some(ch)) {
                return false;
            }
        }
        if let Some(ex_ch) = self.exclude_characters {
            if card_matches_characters(db, id, Some(ex_ch)) {
                return false;
            }
        }
        if !self.check_heart_colors(db, id) {
            return false;
        }
        if let Some(name) = self.name_fragments {
            if !card_matches_name_fragments(db, id, name) {
                return false;
            }
        }
        // "元々持つブレード" — checks the card's base/printed blade value
        // (card.blade from DB, no modifiers applied). Per Q195 (qa_data.json:1071-1074):
        // "元々持つブレードの数を変更した後、ブレードを得る効果が適用される" —
        // setting the original blade changes the base, then +blade effects stack
        // on top. Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines this order:
        // printed base → set-to-value → add/subtract.
        // For current/modified blade checks (e.g. "ブレードの合計"), use
        // evaluate_card_blade_condition() which sums base + blade_modifiers.
        // Per Q116 (lines 2487-2488): current total blade ≥ 10 condition uses
        // modified values.
        if let Some(bl) = self.original_blade_limit {
            // §6.12: `card` is already bound above —
            // this was a second probe of the same key.
            let card_blade = card.map(|c| c.blade).unwrap_or(0);
            if !compare_counts(self.original_blade_operator, card_blade, bl) {
                return false;
            }
        }
        // 「元々持つハートの数がN以下/つ以上」 — total PRINTED hearts. A member with
        // no printed hearts totals 0 and so satisfies 「1つ以下」.
        if let Some(hl) = self.original_heart_total {
            let total = card
                .and_then(|c| c.base_heart.as_ref())
                .map(|bh| bh.hearts.values().fold(0u8, |acc, n| acc.saturating_add(*n)))
                .unwrap_or(0);
            if !compare_counts(self.original_heart_total_operator, total, hl) {
                return false;
            }
        }
        // Per-card cost_total check — each individual card's cost must
        // satisfy the total-budget comparison (e.g. card.cost <= 4).
        if let Some(ct) = self.cost_total {
            if let Some(op) = self.cost_total_operator {
                // §6.12: `card` is already bound above.
                // E2: cost_total is a CURRENT-cost check (its own from_effect
                // doc says modified cost) — apply mods when supplied; the
                // missing-cost sentinel stays 99.
                let card_cost = card
                    .and_then(|c| c.cost)
                    .map(|v| mods.map_or(v, |m| m.effective_cost(id, v)))
                    .unwrap_or(99);
                if !compare_counts(Some(op), card_cost, ct) {
                    return false;
                }
            }
        }
        if !self.check_ability_filter(db, id) {
            return false;
        }
        if !self.check_card_property(db, id) {
            return false;
        }
        true
    }

    pub fn matches_card(&self, db: &CardDatabase, id: i16) -> bool {
        self.matches(db, id, false)
    }

    pub fn matches_card_with_mods(
        &self,
        db: &CardDatabase,
        id: i16,
        mods: &crate::core::game_modifiers::GameModifiers,
    ) -> bool {
        self.matches_with_mods(db, id, false, Some(mods))
    }

    pub fn count(&self, cards: &[i16], db: &CardDatabase) -> u8 {
        cards
            .iter()
            .filter(|&&id| self.matches(db, id, false))
            .count().u8_count()
    }

    pub fn count_with_mods(
        &self,
        cards: &[i16],
        db: &CardDatabase,
        mods: &crate::core::game_modifiers::GameModifiers,
    ) -> u8 {
        cards
            .iter()
            .filter(|&&id| self.matches_with_mods(db, id, false, Some(mods)))
            .count().u8_count()
    }

    /// Build a full CardFilter from all AbilityEffect fields.
    ///
    /// This is the complete filter including heart thresholds (Q149/Q172:
    /// need_heart_total uses total_hearts() for member base_heart checks),
    /// blade limits (Q195: original_blade_limit checks card.blade from DB),
    /// cost totals (Q129: modified/current cost is used for cost conditions),
    /// ability filters, card properties, distinct, etc.
    /// Use filter_subset() only for minimal zone lookups.
    pub fn from_effect(effect: &'a crate::card::AbilityEffect) -> Self {
        let card_type = effect.card_type_any().map(|ct| ct.as_card_str());
        let group_names = effect.group_names_any();

        let cost_operator = effect.cost_limit_operator_any().map(Operator::as_str);
        let cost_total_operator = effect.cost_total_operator_any().map(Operator::as_str);
        let need_heart_operator = effect.need_heart_operator_any().map(Operator::as_str);
        let need_heart_color = effect.need_heart_color_any();
        let distinct = effect.distinct_any();
        let original_blade_operator = effect.blade_limit_operator_any().map(Operator::as_str);
        let ability_filter = effect.ability_filter_any().map(AbilityFilter::as_str);
        let card_property = effect.card_property_any();
        // An inclusion and an exclusion of the SAME group set cannot both be
        // satisfied, and when the extractor hoists a clause's group onto the effect that
        // also carries the clause's `exclude_group_names`, that is exactly what it
        // produces. 百生 吟子 (PL!HS-bp5-004) parses with both
        // `group_names: ["スリーズブーケ"]` and `exclude_group_names: ["スリーズブーケ"]`
        // on one effect object (cards/abilities.json:8144-8153), so `matches` demanded a
        // card be スリーズブケット AND not スリーズブケット: the candidate set was always
        // empty and the ability could never grant anything.
        //
        // The exclusion is the intended reading — the text is 『スリーズブーケ以外』, an
        // exclusion — so where the two sets are equal the inclusion is redundant and is
        // dropped. There is no card that is both, so no reading is lost; and a card that
        // is neither still fails the exclusion.
        let exclude_group_names = effect.exclude_group_names_any();
        let group_names = match (group_names, exclude_group_names) {
            (Some(included), Some(excluded)) if included == excluded => None,
            (included, _) => included,
        };
        CardFilter {
            card_type,
            group: group_names
                .as_ref()
                .and_then(|v| v.first())
                .map(|s| s.as_str()),
            groups: group_names.map(Vec::as_slice),
            cost_limit: effect.cost_limit_any(),
            cost_operator,
            cost_values: None,
            cost_limit_min: effect.cost_limit_min_any(),
            cost_limit_max: effect.cost_limit_max_any(),
            cost_total: effect.cost_total_any(),
            cost_total_operator,
            characters: effect.characters_any(),
            exclude_characters: effect.exclude_characters_any(),
            exclude_group_names: exclude_group_names.map(Vec::as_slice),
            heart_colors: effect.heart_colors_any(),
            require_all_heart_colors: effect.require_all_heart_colors_any().unwrap_or(false),
            heart_color_count: effect.heart_color_count_any(),
            need_heart_total: effect.need_heart_total_any(),
            need_heart_operator,
            need_heart_color,
            name_fragments: if effect.card_names_any().is_none_or(|v| v.is_empty()) {
                None
            } else {
                effect.card_names_any()
            },
            distinct,
            exclude_self: if effect.exclude_self_any().unwrap_or(false) {
                Some(-1)
            } else {
                None
            },
            original_blade_operator: if effect.original_value_any().unwrap_or(false) {
                original_blade_operator
            } else {
                None
            },
            original_blade_limit: if effect.original_value_any().unwrap_or(false) {
                effect.blade_limit_any()
            } else {
                None
            },
            current_blade_operator: if effect.original_value_any().unwrap_or(false) {
                None
            } else {
                original_blade_operator
            },
            current_blade_limit: if effect.original_value_any().unwrap_or(false) {
                None
            } else {
                effect.blade_limit_any()
            },
            // 「元々持つハート」 only ever means the printed total, so this is not
            // gated on `original_value` the way the blade bounds are.
            original_heart_total: effect.heart_total_limit_any(),
            original_heart_total_operator: effect.heart_total_operator_any().or(Some("<=")),
            exclude_cards: None,
            exclude_names: None,
            ability_filter,
            ability_filter_triggers: effect.ability_filter_triggers_any().map(|v| &**v),
            or_ability_filters: effect.or_ability_filters_any().map(|v| &**v),
            card_property,
            negation: effect.negation_any().unwrap_or(false),
        }
    }

    /// Whether this filter needs a post-`matches()` current-blade check.
    pub fn has_current_blade_filter(&self) -> bool {
        self.current_blade_limit.is_some()
    }
}

/// Card names that `CardFilter::exclude_names` should drop for `effect`,
/// resolved from `exclude_by_name_source` on the effect.
///
/// This is the single resolution point for that field. Every site that builds
/// a stage filter from an effect must route through it, so a source kind the
/// site does not itself care about is still honoured rather than dropped —
/// the three call sites previously each matched on the string inline and two
/// of them only knew `"preceding_moved"`, which silently overcounted
/// 「このメンバーと名前の異なる」 clauses carried by a gain or target effect.
///
/// * `"preceding_moved"` — cards moved by an earlier step of this ability
///   (「このカードで移動した…」): their printed names are the exclusion.
/// * `"activating_card"` — the card executing the effect. Used by
///   「このメンバーと名前の異なる」 (米女メイ PL!SP-pb2-018-R / -P＋, rulings
///   Q281/Q282): the printed comparison target is THIS member, so every stage
///   card sharing the source's name drops out while other copies stay in.
/// * `"selected"` — the member picked by an earlier step of this ability
///   (「そのメンバーと名前の異なる」 on SUNNY DAY SONG PL!-bp8-024-L). The
///   printed comparison target is the selected member, not the activating
///   card, so callers with a resolver selection pass it in explicitly.
///
/// Callers apply the result through `CardFilter::exclude_names`, which
/// compares names ignoring whitespace. An empty vec means "set nothing".
pub fn resolve_excluded_names(
    gs: &crate::game_state::GameState,
    effect: &AbilityEffect,
    preceding_moved: &[i16],
) -> Vec<String> {
    resolve_excluded_names_with_selection(gs, effect, preceding_moved, &[])
}

/// Same as [`resolve_excluded_names`], with the resolver's current selection
/// available for the `"selected"` source. Kept as a separate entry point so
/// the three existing callers without a selection stay unchanged.
pub fn resolve_excluded_names_with_selection(
    gs: &crate::game_state::GameState,
    effect: &AbilityEffect,
    preceding_moved: &[i16],
    selected: &[i16],
) -> Vec<String> {
    match effect.exclude_by_name_source_any() {
        Some("preceding_moved") => preceding_moved
            .iter()
            .filter_map(|&cid| gs.card_database.get_card(cid).map(|c| c.name.to_string()))
            .collect(),
        Some("activating_card") => gs
            .activating_card
            .and_then(|aid| gs.card_database.get_card(aid))
            .map(|c| c.name.to_string())
            .into_iter()
            .collect(),
        Some("selected") => {
            let db = &gs.card_database;
            let names: Vec<String> = selected
                .iter()
                .filter_map(|&cid| {
                    db.get_card(cid).map(|c| {
                        // Q331 — a DUO prints two names but the rules treat it as
                        // EITHER one for the whole ability. Using the compound
                        // name here would exclude neither half, so SUNNY DAY SONG
                        // would count both opponent names as "different" and
                        // grant +2 blades where the print says +1. Pick one
                        // canonical constituent consistently; single-name cards
                        // are unchanged. (The corpus has one card on this path,
                        // and its ruling's scenario is symmetric in the choice.)
                        db.get_card_names(cid)
                            .first()
                            .map(|n| (*n).to_string())
                            .unwrap_or_else(|| c.name.to_string())
                    })
                })
                .collect();
            log::debug!("[EXCLUDE_NAMES] selected source names={:?}", names);
            names
        }
        other => {
            if other.is_some() {
                log::warn!(
                    "[EXCLUDE_NAMES] unknown exclude_by_name_source {:?} on {} — no names excluded",
                    other,
                    effect.effect_type().unwrap_or("<none>")
                );
            }
            Vec::new()
        }
    }
}

/// Filter member candidates by their CURRENT blade total (base or set +
/// additive modifiers), matching "ブレードをNつ以上持つ" (no 元々) semantics.
/// `matches()` cannot evaluate this (no modifier access), so the gain/change
/// resolution calls this post-filter after computing candidates.
pub fn filter_current_blade(
    candidates: Vec<i16>,
    gs: &crate::game_state::GameState,
    blade_limit: Option<u8>,
    blade_operator: Option<&str>,
) -> Vec<i16> {
    let Some(bl) = blade_limit else {
        return candidates;
    };
    let op = blade_operator.unwrap_or(">=");
    candidates
        .into_iter()
        .filter(|&cid| {
            let base = gs.card_database.get_card(cid).map(|c| c.blade).unwrap_or(0);
            let total = gs.mods.effective_blade(cid, base);
            compare_counts(Some(op), total, bl)
        })
        .collect()
}

fn card_matches_name_fragments(db: &CardDatabase, id: i16, fragments: &[String]) -> bool {
    db.get_card(id).is_some_and(|card| {
        // Both sides canonical: `name_key` at load, `card_names` at parse time.
        let norm_name = card.name_key.as_ref();
        fragments
            .iter()
            .all(|f| norm_name.contains(f.as_str()))
    })
}

// ============== FILTER CONSTRUCTION HELPERS ==============

/// Build a CardFilter from common fields used across effect/cost handlers.
pub fn filter_from_parts<'a>(
    card_type: Option<&'a str>,
    group: Option<&'a str>,
    cost_limit: Option<u8>,
    cost_operator: Option<&'a str>,
    characters: Option<&'a Vec<String>>,
    exclude_characters: Option<&'a Vec<String>>,
    exclude_self: Option<i16>,
) -> CardFilter<'a> {
    CardFilter {
        card_type,
        group,
        cost_limit,
        cost_operator,
        characters,
        exclude_characters,
        exclude_self,
        ..CardFilter::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn filter_from_parts_full<'a>(
    card_type: Option<&'a str>,
    group: Option<&'a str>,
    cost_limit: Option<u8>,
    cost_operator: Option<&'a str>,
    characters: Option<&'a Vec<String>>,
    name_fragments: Option<&'a Vec<String>>,
    distinct: Option<DistinctType>,
    exclude_self: Option<i16>,
    cost_total: Option<u8>,
    cost_total_operator: Option<&'a str>,
    exclude_characters: Option<&'a Vec<String>>,
) -> CardFilter<'a> {
    CardFilter {
        card_type,
        group,
        cost_limit,
        cost_operator,
        cost_total,
        cost_total_operator,
        characters,
        name_fragments,
        distinct,
        exclude_self,
        exclude_characters,
        ..CardFilter::default()
    }
}

// ============== QUERY FUNCTIONS ==============

/// Return indices into `cards` where cards match the filter.
pub fn matching_indices(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> Vec<usize> {
    cards
        .iter()
        .enumerate()
        .filter(|(_, &id)| filter.matches(db, id, skip_empty))
        .map(|(i, _)| i)
        .collect()
}

/// Return card IDs from `cards` that match the filter.
pub fn matching_ids(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> Vec<i16> {
    cards
        .iter()
        .filter(|&&id| filter.matches(db, id, skip_empty))
        .copied()
        .collect()
}

pub fn matching_ids_filtered(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
    target_count: Option<u8>,
    distinct: Option<DistinctType>,
    exclude_ids: Option<&[i16]>,
) -> Vec<i16> {
    let mut filter = filter.clone();
    if let Some(ids) = exclude_ids {
        filter.exclude_cards = Some(ids);
    }
    let mut results = matching_ids(cards, db, &filter, skip_empty);
    if let Some(d) = distinct {
        results = apply_distinct_filter(&results, Some(d), db);
        // After distinct dedup, also exclude results whose names match any
        // excluded card's name (e.g. "different name from that member").
        if let Some(ids) = exclude_ids {
            if !ids.is_empty() {
                let excluded_names: HashSet<String> = ids
                    .iter()
                    .filter_map(|id| db.get_card(*id).map(|c| c.name.to_string()))
                    .collect();
                if !excluded_names.is_empty() {
                    results.retain(|id| {
                        db.get_card(*id)
                            .is_none_or(|c| !excluded_names.contains(c.name.as_ref()))
                    });
                }
            }
        }
    }
    if let Some(tc) = target_count {
        results.truncate(tc as usize);
    }
    results
}

/// Count cards matching the filter.
///
/// `UnderMember` is a `Vec<Vec<i16>>` (cards tucked under each stage
/// member), so it has no flat slice to hand over; that path used to
/// `collect()` a temporary `Vec<i16>` on every call — one heap allocation
/// per zone count, on a condition that fires every time an ability
/// counts cards under members. The body therefore lives in the
/// iterator-generic [`count_matching_iter`] and the slice overload is a
/// one-line forward, so both shapes count without collecting.
pub fn count_matching(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> u8 {
    count_matching_iter(cards.iter().copied(), db, filter, skip_empty)
}

/// Allocation-free counting core of [`count_matching`]: counts ids from an
/// iterator, so 2-D zones (UnderMember) can flatten inline.
pub fn count_matching_iter<I: Iterator<Item = i16>>(
    cards: I,
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> u8 {
    cards
        .filter(|&id| filter.matches(db, id, skip_empty))
        .count()
        .u8_count()
}

/// Count cards matching a filter, deduplicating by card name when
/// `filter.distinct` is set. Distinct is a set-level operation and cannot be
/// expressed inside the per-card `matches()` predicate, so zone-wide per-unit
/// counts must go through this instead of `count_matching`.
pub fn count_matching_distinct(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> u8 {
    if filter.distinct.is_none() {
        return count_matching(cards, db, filter, skip_empty);
    }
    let matching: Vec<i16> = cards
        .iter()
        .filter(|&&id| filter.matches(db, id, skip_empty))
        .copied()
        .collect();
    // Joint-aware count for "名前の異なるカード" mechanics (Q278/Q279): ordinary cards
    // dedupe by name, and a joint (multi-name) card contributes one unit only when it
    // introduces a name not already present as a single-name card.
    if matches!(filter.distinct, Some(DistinctType::CardName)) {
        count_distinct_member_name_units(&matching, db).u8_count()
    } else {
        apply_distinct_filter(&matching, filter.distinct, db).len().u8_count()
    }
}

/// Map a stage position string to its array index (0=left, 1=center, 2=right).
/// Accepts English, Japanese, and shorthand forms.
pub fn stage_position_index(pos: &str) -> Option<usize> {
    match pos {
        "center" | "センターエリア" => Some(1),
        "left_side" | "左サイドエリア" | "left" => Some(0),
        "right_side" | "右サイドエリア" | "right" => Some(2),
        _ => None,
    }
}

pub fn card_at_position(player: &crate::player::Player, pos: &str) -> Option<i16> {
    let idx = stage_position_index(pos)?;
    let card_id = player.stage.stage.get(idx).copied().unwrap_or(-1);
    if card_id != -1 {
        Some(card_id)
    } else {
        None
    }
}

/// Deduplicate `items` by each card's normalized name, keeping first
/// occurrences. Cards missing from the database are kept. Single shared
/// implementation of the distinct-by-card-name pattern previously copied at
/// filter_distinct / apply_distinct_filter / the move_cards take path.
pub fn dedupe_by_normalized_name<T: Copy>(
    items: &[T],
    card_id: impl Fn(&T) -> i16,
    db: &CardDatabase,
) -> Vec<T> {
    let mut seen = HashSet::<ArcStr>::default();
    items
        .iter()
        .filter(|item| {
            db.get_card(card_id(item))
                .map(|c| seen.insert(c.name_key.clone()))
                .unwrap_or(true)
        })
        .copied()
        .collect()
}

/// Constituent names of `card_id` that belong to `groups` (Q359):
/// a constituent qualifies when some SINGLE-name print of that character
/// matches one of the groups — multi-name cards match several groups
/// through their series, so the instance alone cannot say which of its
/// constituents the group owns (渡辺曜 is Aqours; her LL cardmates are
/// not). Empty `groups` admits every constituent.
/// The set of single-name constituents owned by `groups` (E5): one DB
/// scan, built once per pool expansion instead of per name per
/// candidate. `None` means "no group restriction" (admit everything).
fn qualifying_name_set(
    db: &CardDatabase,
    groups: &[String],
) -> Option<HashSet<String>> {
    if groups.is_empty() {
        return None;
    }
    let mut set = HashSet::default();
    for (idx, slot) in db.cards.iter().enumerate() {
        let Some(c) = slot else { continue };
        // Single-name prints only: a multi-name card matches several
        // groups through its series and cannot say which constituent
        // the group owns.
        if c.name_key.contains('&') {
            continue;
        }
        let Ok(cid) = i16::try_from(idx) else {
            continue;
        };
        if groups
            .iter()
            .any(|g| card_matches_group_str(db, cid, Some(g)))
        {
            set.insert(c.name_key.to_string());
        }
    }
    Some(set)
}

pub fn qualifying_constituent_names(
    db: &CardDatabase,
    card_id: i16,
    groups: &[String],
) -> Vec<ArcStr> {
    let set = qualifying_name_set(db, groups);
    db.get_card_names(card_id)
        .into_iter()
        .filter(|name| set.as_ref().is_none_or(|s| s.contains(*name)))
        .map(ArcStr::from)
        .collect()
}

/// Expand a name-choice candidate pool to constituent granularity
/// (Q359): each candidate instance is emitted once per qualifying
/// constituent name, deduplicated BY CONSTITUENT (first instance wins as
/// the representative). Single-name cards pass through unchanged, so
/// option counts for single-name decks are exactly as before; a
/// multi-name card contributes one entry per group-owned constituent —
/// never a composite-name entry.
pub fn expand_constituent_candidates(
    db: &CardDatabase,
    candidates: &[i16],
    groups: &[String],
) -> Vec<i16> {
    // One qualifying-set scan for the whole pool (E5), then a pure
    // set-membership filter per constituent.
    let qualifying = qualifying_name_set(db, groups);
    let mut seen = HashSet::<ArcStr>::default();
    let mut out = Vec::new();
    for &cid in candidates {
        for name in db.get_card_names(cid) {
            if qualifying
                .as_ref()
                .is_some_and(|s| !s.contains(name))
            {
                continue;
            }
            if seen.insert(ArcStr::from(name)) {
                out.push(cid);
            }
        }
    }
    out
}

/// Deduplicate by card name when `filter.distinct` is set.
/// Returns indices into `cards`, deduplicated by card name.
pub fn filter_distinct(
cards: &[i16],
db: &CardDatabase,
filter: &CardFilter,
skip_empty: bool,
) -> Vec<usize> {
let ids: Vec<usize> = matching_indices(cards, db, filter, skip_empty);
if !distinct_should_dedupe(filter.distinct) {
return ids;
}
dedupe_by_normalized_name(&ids, |&i| cards[i], db)
}

// ============== ZONE HELPERS ==============

/// Resolve a named zone to an immutable card slice.
pub fn zone_cards<'a>(player: &'a crate::player::Player, zone: &str) -> &'a [i16] {
    // Try to parse as typed Zone enum for safety
    let zone_enum = Zone::from_str(zone);

    match zone_enum {
        Some(Zone::Stage) => &player.stage.stage,
        Some(Zone::Hand) => &player.hand.cards,
        Some(Zone::Deck) | Some(Zone::DeckTop) | Some(Zone::DeckBottom) => &player.main_deck.cards,
        Some(Zone::Discard) | Some(Zone::Waitroom) => &player.waitroom.cards,
        Some(Zone::EnergyZone) | Some(Zone::Energy) => &player.energy_zone.cards,
        Some(Zone::EnergyDeck) => &player.energy_deck.cards,
        Some(Zone::LiveCardZone) => &player.live_card_zone.cards,
        Some(Zone::SuccessLiveZone) => &player.success_live_card_zone.cards,
        // UnderMember is a 2D structure (Vec<Vec<i16>>) and cannot be
        // returned as a flat slice. Callers must use resolve_per_unit_count
        // or direct iteration instead.
        // SuccessLiveZone cards are already handled above.
        Some(Zone::UnderMember) => &[], // Use resolve_per_unit_count instead
        // Legacy string matches for strings that don't parse to Zone enum
        None => &[],
        // All other Zone variants not explicitly listed above
        _ => &[],
    }
}

/// Return owned card IDs from a named zone (avoids borrow issues).
pub fn zone_card_ids(player: &crate::player::Player, zone: &str) -> Vec<i16> {
    zone_cards(player, zone).to_vec()
}

/// `zone_cards`, minus the `-1` placeholders that pad an unoccupied
/// `stage` slot — the allocation-free iterator form of the old
/// `zone_card_ids_occupied` (§6.2).
///
/// Stage is a fixed 3-slot array holding `-1` for empty positions, so every
/// caller that counts or sums "cards in the stage" must drop them or it counts
/// vacant slots as cards. Callers that genuinely want the raw 3 entries (e.g.
/// checking whether the centre slot is occupied) must use `zone_cards`
/// directly — the placeholder is meaningful there.
pub fn zone_cards_occupied<'a>(
    player: &'a crate::player::Player,
    zone: &str,
) -> impl Iterator<Item = i16> + 'a {
    let strip = crate::ability::enums::Zone::from_str(zone)
        == Some(crate::ability::enums::Zone::Stage);
    zone_cards(player, zone)
        .iter()
        .copied()
        .filter(move |&id| !(strip && id == -1))
}

/// Indices of ACTIVE energy cards. Positional convention: cards
/// `[0..active_count]` are active, the rest waited. Shared by every energy
/// menu so offerable sets can't diverge per call site.
pub fn active_energy_indices(player: &crate::player::Player) -> Vec<usize> {
    (0..player.energy_zone.active_count() as usize).collect()
}

/// Count cards matching filter in a zone for a given player.
pub fn count_in_zone(
    player: &crate::player::Player,
    zone: &str,
    filter: &CardFilter,
    card_db: &CardDatabase,
) -> u8 {
    // §4.13: the same zone string was parsed
    // twice here; parse it once.
    let zone_enum = Zone::from_str(zone);
    if zone_enum == Some(Zone::UnderMember) {
        // Flatten the 2-D under-cards structure straight into the counter
        // instead of collecting a temporary Vec first (one heap
        // allocation per call eliminated — see `count_matching_iter`).
        return count_matching_iter(
            player
                .stage
                .under_cards
                .iter()
                .flat_map(|sv| sv.iter())
                .copied(),
            card_db,
            filter,
            false,
        );
    }
    count_matching(
        zone_cards(player, zone),
        card_db,
        filter,
        zone_enum == Some(Zone::Stage),
    )
}

// ============== UTILITY ==============

/// Compare `actual` against `expected` under a card-text comparison operator.
///
/// This is the one place the operator spellings are known. Every comparison in
/// the engine routes through it, so adding a spelling — or fixing one — is a
/// single edit instead of one per call site, and an operator two sites spell
/// differently can no longer mean two different things.
///
/// Returns `None` when the operator is not one this engine knows. That is a
/// parser gap rather than a comparison that came out false, and the call sites
/// disagree about what to do about it, so the choice is left to the caller
/// (see `compare_counts` for the common "treat unknown as met" policy).
pub fn compare_with_operator(operator: &str, actual: u8, expected: u8) -> Option<bool> {
    match operator {
        ">=" => Some(actual >= expected),
        ">" => Some(actual > expected),
        "<=" => Some(actual <= expected),
        "<" => Some(actual < expected),
        "=" | "==" | "exact" => Some(actual == expected),
        "!=" => Some(actual != expected),
        _ => None,
    }
}

/// `compare_with_operator` for counts, defaulting to ">=" and treating an
/// unrecognised operator as met (a parser gap must not silently disable an
/// ability).
pub fn compare_counts(operator: Option<&str>, actual: u8, expected: u8) -> bool {
    compare_with_operator(operator.unwrap_or(">="), actual, expected).unwrap_or(true)
}

pub fn remove_card_from_zone(
    player: &mut crate::player::Player,
    card_id: i16,
    zone: &str,
    card_db: &CardDatabase,
) -> (bool, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    match Zone::from_str(zone) {
        Some(Zone::Hand) => {
            if let Some(pos) = player.hand.cards.iter().position(|&id| id == card_id) {
                player.hand.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(Zone::Stage) => {
            if let Some(pos) = player.stage.stage.iter().position(|&id| id == card_id) {
                // Rule 10.5.3-10.5.4: the under-cards are
                // recycled to the waitroom / energy deck. This
                // `Player`-only helper has no `GameState` handle,
                // so the movement events for those placements are
                // returned for the `GameState`-aware caller to
                // push via `record_under_card_recycling`.
                let (_removed, member_under, energy_under) =
                    player.remove_member_from_stage_with_recycling(pos, card_db);
                return (true, member_under, energy_under);
            }
        }
        Some(Zone::Energy) => {
            if let Some(pos) = player
                .energy_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                player.energy_zone.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(Zone::Discard) | Some(Zone::Waitroom) => {
            if let Some(pos) = player.waitroom.cards.iter().position(|&id| id == card_id) {
                player.waitroom.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(Zone::Deck) => {
            if let Some(pos) = player.main_deck.cards.iter().position(|&id| id == card_id) {
                player.main_deck.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(Zone::LiveCardZone) => {
            if let Some(pos) = player
                .live_card_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                player.live_card_zone.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        Some(Zone::SuccessLiveZone) => {
            if let Some(pos) = player
                .success_live_card_zone
                .cards
                .iter()
                .position(|&id| id == card_id)
            {
                player.success_live_card_zone.cards.remove(pos);
                return (true, SmallVec::new(), SmallVec::new());
            }
        }
        _ => {}
    }
    (false, SmallVec::new(), SmallVec::new())
}

/// Move one card between zones, **always through the checked writer**.
///
/// This used to be `move_card(&mut Player, …)`, which meant it could reach the
/// raw `place_card_in_zone` and therefore bypass `can_place_card_in_zone`. It
/// now takes `&mut GameState` + a player target so every move — single or
/// batch, from every effect and choice handler — goes through
/// `place_card_in_zone_checked`.
///
/// The under-cards (Rule 10.5.3-10.5.4) are recycled during the removal, so
/// they are returned for the caller to record via
/// `record_under_card_recycling` regardless of whether the destination place
/// then succeeds.
pub fn move_card(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_id: i16,
    src_zone: &str,
    dst_zone: &str,
    vacated_stage_area: Option<usize>,
    card_db: &CardDatabase,
) -> (bool, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    // The removal needs `&mut Player`; the placement needs `&GameState` too,
    // so the two halves are sequenced rather than overlapped.
    let (removed, member_under, energy_under) = {
        let player = gs.resolve_target_player_mut(player_target);
        remove_card_from_zone(player, card_id, src_zone, card_db)
    };
    if removed {
        let placed = place_card_in_zone_checked(
            gs,
            player_target,
            card_id,
            dst_zone,
            vacated_stage_area,
            false,
            1,
        );
        return (placed, member_under, energy_under);
    }
    (false, SmallVec::new(), SmallVec::new())
}

pub fn resolve_indices_to_ids(
    player: &crate::player::Player,
    zone: &str,
    indices: &[usize],
) -> Vec<i16> {
    let cards = zone_cards(player, zone);
    indices
        .iter()
        .filter_map(|&idx| cards.get(idx).copied())
        .collect()
}

/// Batch form of [`move_card`]. Every card in the batch goes through the same
/// checked writer, so a prohibited card is refused (and sent to the waitroom)
/// even when it is one of several cards being moved.
pub fn move_cards(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_ids: &[i16],
    src_zone: &str,
    dst_zone: &str,
    vacated_stage_area: Option<usize>,
    card_db: &CardDatabase,
) -> (usize, SmallVec<[i16; 4]>, SmallVec<[i16; 4]>) {
    let mut count = 0;
    let mut member_under = SmallVec::new();
    let mut energy_under = SmallVec::new();
    for &card_id in card_ids {
        let (moved, mu, eu) = move_card(
            gs,
            player_target,
            card_id,
            src_zone,
            dst_zone,
            vacated_stage_area,
            card_db,
        );
        member_under.extend(mu);
        energy_under.extend(eu);
        if moved {
            count += 1;
            // Physical transfer done: drop any revealed-snapshot entry
            // for this card so a later revealed-source effect cannot
            // copy it a second time (see `purge_revealed_snapshot`).
            gs.purge_revealed_snapshot(card_id);
        }
    }
    (count, member_under, energy_under)
}

/// Card-level half of the success-zone placement rule: does `card_id` print a
/// 常時 「〜に置くことができない」 restriction covering `zone`?
///
/// Needs only the card database, deliberately — a caller that already holds
/// `&mut Player` cannot borrow `&GameState`, but it can always reach the
/// database. Pair it with `GameState::zone_placement_prohibited` (the other
/// half) and feed both to [`placement_allowed`].
///
/// LiveCardZone and SuccessLiveZone are treated as the same place for the
/// purpose of a printed restriction, because the live area is where a card
/// waits to be sent to the success zone.
pub fn card_printed_place_restriction(
    card_db: &CardDatabase,
    card_id: i16,
    zone: &str,
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    for ar in &card.abilities {
        // Borrow, don't own — read-only trigger/effect field checks.
        let ability_owned;
        let ability = crate::resolve_ability!(ar, ability_owned);
        if !crate::game_state::GameState::ability_matches_trigger(
            &ability,
            &crate::game_state::AbilityTrigger::Constant,
        ) {
            continue;
        }
        let Some(ref effect) = ability.effect else {
            continue;
        };
        let restricted_to = effect.restricted_destination_any().or(effect.destination.map(|d| d.to_str()));
        if effect.action != crate::ability::enums::ActionType::Restriction
            || effect.restriction_type_any() != Some("cannot_place")
        {
            continue;
        }
        let rz = restricted_to.and_then(Zone::from_str);
        let cz = Zone::from_str(zone);
        if rz == cz
            || rz == Some(Zone::LiveCardZone) && cz == Some(Zone::SuccessLiveZone)
            || rz == Some(Zone::SuccessLiveZone) && cz == Some(Zone::LiveCardZone)
        {
            log::debug!(
                "Card {} cannot be placed in {} due to constant ability restriction",
                card.card_no,
                zone
            );
            return true;
        }
    }
    false
}

/// **The rule, in one place.** A card may be written into `destination` only if
/// neither the card itself (printed 常時 restriction) nor the game (runtime
/// prohibition) bars it.
///
/// Only the success live card zone is gated: every other destination in this
/// engine is unrestricted, and the printed clause is about being sent to the
/// success zone in the first place.
fn placement_allowed(
    printed_blocked: bool,
    zone_prohibited: bool,
    destination: &str,
) -> bool {
    if Zone::from_str(destination) != Some(Zone::SuccessLiveZone) {
        return true;
    }
    !printed_blocked && !zone_prohibited
}

/// Rule 8.4.7 / Q125 / 逃走迷走メビウスループ — **the only way to write a card
/// into a zone from an ability, when you have the `GameState`.**
///
/// A card barred from the success live card zone must not be placed there by
/// ANY route: the printed 常時 restriction on PL!S-bp2-024-L (Q125:
/// 「このカードは成功ライブカード置き場に置くことができない。」) and the turn-long
/// prohibition from 逃走迷走メビウスループ both live in `can_place_card_in_zone`.
/// That predicate was correct from the start; what kept breaking was *call
/// sites that never asked it* — the live-check picker, the replacement prompt,
/// the move pipeline, and every effect that said 「成功ライブカード置き場に置く」.
///
/// So the raw writer below is PRIVATE to this module: a new effect cannot reach
/// it, and therefore cannot skip the check. A refused card goes to the waitroom,
/// which is the engine's existing convention for an unplaceable destination
/// (see the stage-full fallback in `place_card_in_zone`).
pub fn place_card_in_zone_checked(
    gs: &mut crate::game_state::GameState,
    player_target: &str,
    card_id: i16,
    destination: &str,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    // Both facts are computed before the `&mut Player` borrow is taken; the
    // verdict itself comes from `placement_allowed`, so this path and the
    // `&mut Player` path below can never disagree.
    let printed_blocked = card_printed_place_restriction(&gs.card_database, card_id, destination);
    let zone_prohibited = gs.zone_placement_prohibited(destination);
    let allowed = placement_allowed(printed_blocked, zone_prohibited, destination);
    let player = gs.resolve_target_player_mut(player_target);
    if !allowed {
        log::debug!(
            "[PLACE_BLOCKED] card={} dest={} target={} — cannot_place restriction, card goes to waitroom",
            card_id,
            destination,
            player_target
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    place_card_in_zone(player, card_id, destination, vacated_stage_area, is_max, count)
}

/// Same rule as [`place_card_in_zone_checked`], for callers that already hold a
/// `&mut Player` and therefore cannot hand over the `GameState`.
///
/// The caller supplies the two halves of the rule as it found them:
/// `card_db` for the printed restriction, and `zone_prohibited` (from
/// `GameState::zone_placement_prohibited`, sampled *before* the `&mut Player`
/// borrow) for the runtime one. Both funnel into the same
/// [`placement_allowed`], so this is not a second copy of the rule.
pub fn place_card_in_zone_checked_player(
    player: &mut crate::player::Player,
    card_id: i16,
    destination: &str,
    card_db: &CardDatabase,
    zone_prohibited: bool,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    let printed_blocked = card_printed_place_restriction(card_db, card_id, destination);
    if !placement_allowed(printed_blocked, zone_prohibited, destination) {
        log::debug!(
            "[PLACE_BLOCKED] card={} dest={} (player-scope) — cannot_place restriction, card goes to waitroom",
            card_id,
            destination
        );
        player.waitroom.add_card(card_id);
        return false;
    }
    place_card_in_zone(player, card_id, destination, vacated_stage_area, is_max, count)
}

/// Place a card in the given destination zone, handling all zone types.
/// Returns true if the card was placed, false if skipped (stage full with max).
///
/// **Private on purpose — the only two callers are the checked writers above.**
///
/// This is the raw zone writer. It knows nothing about placement restrictions,
/// so exposing it is exactly how the Q125 rule got skipped in four places.
/// Reach it through `place_card_in_zone_checked` (you have the `GameState`) or
/// `place_card_in_zone_checked_player` (you already hold a `&mut Player`);
/// both consult `placement_allowed`.
fn place_card_in_zone(
    player: &mut crate::player::Player,
    card_id: i16,
    destination: &str,
    vacated_stage_area: Option<usize>,
    is_max: bool,
    count: usize,
) -> bool {
    match Zone::from_str(destination) {
        Some(Zone::Hand) => {
            player.hand.add_card(card_id);
            true
        }
        Some(Zone::Discard) | Some(Zone::Waitroom) => {
            player.waitroom.add_card(card_id);
            true
        }
        Some(Zone::Stage) | Some(Zone::EmptyArea) => {
            let empty_slots: Vec<usize> = (0..3).filter(|&i| player.stage.stage[i] == -1).collect();
            if is_max && empty_slots.len() < count {
                return false;
            }
            if let Some(pos) = stage_first_empty(&player.stage.stage) {
                player.stage.stage[pos] = card_id;
                // Rule 9.6.2.1.2.1: Card deployed to stage, track it.
                player.track_deployment(card_id);
            } else {
                // Stage full — return card to discard instead of hand
                player.waitroom.add_card(card_id);
            }
            true
        }
        Some(Zone::Deck) | Some(Zone::DeckTop) => {
            let idx = vacated_stage_area
                .unwrap_or(0)
                .min(player.main_deck.cards.len());
            player.main_deck.cards.insert(idx, card_id);
            true
        }
        Some(Zone::DeckBottom) => {
            player.main_deck.cards.push(card_id);
            true
        }
        Some(Zone::Energy) => {
            player.energy_zone.cards.push(card_id);
            true
        }
        Some(Zone::EnergyDeck) => {
            player.energy_deck.cards.push(card_id);
            true
        }
        Some(Zone::LiveCardZone) => {
            player.live_card_zone.cards.push(card_id);
            true
        }
        Some(Zone::SuccessLiveZone) => {
            player.success_live_card_zone.cards.push(card_id);
            true
        }
        Some(Zone::SameArea) => {
            log::debug!(
                "[TRACE_SAME_AREA] card={} vacated={:?} stage_before={:?} first_empty={:?}",
                card_id,
                vacated_stage_area,
                player.stage.stage,
                stage_first_empty(&player.stage.stage)
            );
            if let Some(pos) = vacated_stage_area {
                if pos < 3 && player.stage.stage[pos] == -1 {
                    player.stage.stage[pos] = card_id;
                    player.track_deployment(card_id);
                } else if let Some(ep) = stage_first_empty(&player.stage.stage) {
                    player.stage.stage[ep] = card_id;
                    player.track_deployment(card_id);
                } else {
                    player.hand.add_card(card_id);
                }
            } else if let Some(ep) = stage_first_empty(&player.stage.stage) {
                player.stage.stage[ep] = card_id;
                player.track_deployment(card_id);
            } else {
                player.hand.add_card(card_id);
            }
            log::debug!("[TRACE_SAME_AREA] stage_after={:?}", player.stage.stage);
            true
        }
        Some(Zone::UnderMember) => {
            // Rule 4.5.5: Place card under a member
            // Fallback: prefer center, then left, then right
            let target_idx = if let Some(pos) = vacated_stage_area {
                pos
            } else if player.stage.stage[1] != -1 {
                1
            } else if player.stage.stage[0] != -1 {
                0
            } else if player.stage.stage[2] != -1 {
                2
            } else {
                player.waitroom.add_card(card_id);
                return true;
            };
            let area = pos_to_area(target_idx);
            player.stage.place_under_card(area, card_id);
            true
        }
        _ => {
            if destination.is_empty() {
                player.waitroom.add_card(card_id);
            } else {
                player.hand.add_card(card_id);
            }
            true
        }
    }
}

pub fn stage_first_empty(stage: &[i16; 3]) -> Option<usize> {
    if stage[1] == -1 {
        Some(1)
    } else if stage[0] == -1 {
        Some(0)
    } else if stage[2] == -1 {
        Some(2)
    } else {
        None
    }
}

/// Single source of truth for stage slot index → area. Delegates to
/// [`MemberArea::from_index`]; the `RightSide` fallback preserves the
/// historical `_ => RightSide` arm for out-of-range indices.
pub fn pos_to_area(pos: usize) -> crate::zones::MemberArea {
    crate::zones::MemberArea::from_index(pos).unwrap_or(crate::zones::MemberArea::RightSide)
}

/// For per_unit_type="discard": count recently-moved cards matching a filter,
/// falling back to last_cost_discard_count when no recent moves are tracked.
/// This is the correct behavior for both draw and gain_resource — they should
/// count only cards moved by the current cost/effect batch, not the full waitroom.
pub fn resolve_discard_per_unit_count(
    recently_moved: Option<&SmallVec<[i16; 4]>>,
    last_discard_count: u8,
    card_db: &CardDatabase,
    filter: &CardFilter,
) -> u8 {
    if let Some(moved) = recently_moved {
        count_matching(moved, card_db, filter, false)
    } else {
        last_discard_count
    }
}

// ============== PER-UNIT CALCULATION ==============

/// Dress Code (PL!N-bp8-028-L): the heart COLOURS of the member card just
/// moved to the waitroom, intersected with the union of heart colours held by
/// the target player's stage members.
///
/// Returns `(all_included, included_count)`. `all_included` gates the printed
/// 「すべて含まれる場合」; `included_count` is the per-unit multiplier for
/// 「その含まれるハートの色1つにつき」. Both sides read printed colours from
/// `base_heart` — the clause is about which colours the member card HAS, not
/// about how many heart icons are on stage.
pub(crate) fn moved_member_included_colours(
    gs: &crate::game_state::GameState,
    moved: &[i16],
    target: &str,
) -> (bool, usize) {
    let db = &gs.card_database;
    let mut moved_colours: crate::HashSet<crate::card::HeartColor> = crate::HashSet::default();
    for &id in moved {
        let Some(card) = db.get_card(id) else { continue };
        if !card.is_member() {
            continue;
        }
        if let Some(base) = &card.base_heart {
            for (color, count) in &base.hearts {
                if *count > 0 {
                    moved_colours.insert(*color);
                }
            }
        }
    }
    if moved_colours.is_empty() {
        return (false, 0);
    }
    let player = gs.resolve_target_player(target);
    let mut stage_colours: crate::HashSet<crate::card::HeartColor> = crate::HashSet::default();
    for &id in player.stage.stage.iter() {
        if id == -1 {
            continue;
        }
        let Some(card) = db.get_card(id) else { continue };
        if !card.is_member() {
            continue;
        }
        if let Some(base) = &card.base_heart {
            for (color, count) in &base.hearts {
                if *count > 0 {
                    stage_colours.insert(*color);
                }
            }
        }
    }
    let included = moved_colours
        .iter()
        .filter(|&&c| stage_colours.contains(&c))
        .count();
    (included == moved_colours.len(), included)
}

pub fn calculate_per_unit_multiplier(
    per_unit: bool,
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    state_filter: Option<&str>,
    group_names: Option<&[String]>,
) -> u8 {
    if !per_unit {
        return 1;
    }
    let stage_count = |state: Option<&str>| -> u8 {
        player
            .stage
            .stage
            .iter()
            .filter(|&&c| c != -1)
            .filter(|&&cid| match state {
                Some(s) => orientation_modifiers
                    .get(&cid)
                    .map_or(s == "active", |o| o.as_str() == s),
                None => true,
            })
            .count().u8_count()
    };
    match per_unit_type {
        Some("member") | Some("members") => stage_count(state_filter),
        // 「エネルギーカードが下にある『虹ヶ咲』のメンバー1人につき」
        // (PL!N-bp8-025-L 虹色Passions！): the unit is a MEMBER that HOLDS an
        // energy card under it — not a member, and not an energy card.
        //
        // Both wrong readings were previously expressible and both were tried:
        // `per_unit_type: "member"` counts every staged member and ignores the
        // stack entirely, while the `card_type: "energy_card"` filter that came
        // with it names an ENERGY card while the zone named is the stage, so it
        // selected nothing. `under_cards` is indexed by stage slot, so the slot
        // that owns the energy is the member the clause asks about.
        // `group_names` is applied HERE and nowhere else in this function: the
        // clause is 「『虹ヶ咲』のメンバー1人につき」, so the group belongs to the
        // UNIT, not to the cards being drawn. Measured before the fix — a
        // Liella! member with an energy under it still drew a card, because the
        // multiplier only asked "is there an energy under this slot".
        //
        // Scoped to this unit on purpose: the bare `member` arm below is used by
        // 29 other cards whose group (if any) is filtered at a different layer,
        // and changing that here would silently narrow them.
        Some("member_with_energy_under") | Some("energy_under_member") => player
            .stage
            .stage
            .iter()
            .enumerate()
            .filter(|&(_, &cid)| cid != -1)
            .filter(|&(_, &cid)| match group_names {
                Some(groups) if !groups.is_empty() => groups
                    .iter()
                    .any(|g| card_matches_group_str(card_db, cid, Some(g.as_str()))),
                _ => true,
            })
            .filter(|&(slot, _)| {
                player.stage.under_cards.get(slot).is_some_and(|under| {
                    under
                        .iter()
                        .any(|&u| card_db.get_card(u).is_some_and(|c| c.is_energy()))
                })
            })
            .count().u8_count(),
        Some("hand") | Some("card") => player.hand.cards.len().u8_count(),
        Some("energy") => player.energy_zone.cards.len().u8_count(),
        Some("live_card_zone") => player.live_card_zone.cards.len().u8_count(),
        Some("discard") => player.waitroom.cards.len().u8_count(),
        Some("under_member") | Some("下") => player
            .stage
            .under_cards
            .iter()
            .map(|sv| sv.len())
            .sum::<usize>()
            .u8_count(),
        _ => 1,
    }
}

/// Resolve per-unit count with optional card type / group / heart color filtering.
/// Returns the effective count multiplier.
#[allow(clippy::too_many_arguments)]
pub fn resolve_per_unit_count(
    per_unit: bool,
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
) -> u8 {
    if !per_unit {
        return 1;
    }
    // heart_colors: count unique heart colors across matching stage cards
    if per_unit_type == Some("heart_colors") {
        let mut colors_found: HashSet<crate::card::HeartColor> = HashSet::default();
        let stage_cards = zone_cards(player, Zone::Stage.to_str());
        for &cid in stage_cards {
            if filter.matches(card_db, cid, true) {
                if let Some(card) = card_db.get_card(cid) {
                    for color_str in heart_colors {
                        let hc = parse_heart_color(color_str);
                        let has = card
                            .base_heart
                            .as_ref()
                            .is_some_and(|bh| bh.hearts.contains_key(&hc))
                            || card
                                .need_heart
                                .as_ref()
                                .is_some_and(|nh| nh.hearts.contains_key(&hc));
                        if has {
                            colors_found.insert(hc);
                        }
                    }
                }
            }
        }
        return colors_found.len().u8_count();
    }

    let zone = match per_unit_zone(per_unit_type) {
        Some(z) => z,
        None => return 1,
    };
    if Zone::from_str(zone) == Some(Zone::UnderMember) {
        let cards = under_member_cards(player, host_card_id);
        count_filtered(&cards, card_db, filter, heart_colors, false)
    } else {
        let mut cards: Vec<i16> = zone_cards(player, zone).to_vec();
        // Apply state filter (wait/active) for stage cards
        let is_stage = Zone::from_str(zone) == Some(Zone::Stage);
        if is_stage {
            if let Some(state) = state_filter {
                cards.retain(|&cid| {
                    orientation_matches_state(
                        orientation_modifiers.get(&cid).map(|o| o.as_str()),
                        state,
                    )
                });
            }
            // CardFilter::from_effect encodes exclude_self as the -1
            // sentinel ("the activating card"), which matches() can
            // never resolve — the host id passed by the caller is the
            // concrete card to drop from a stage count (「ほかの…」).
            if filter.exclude_self == Some(-1) {
                if let Some(host) = host_card_id {
                    cards.retain(|&cid| cid != host);
                }
            }
        }
        count_filtered(&cards, card_db, filter, heart_colors, is_stage)
    }
}

/// Which zone a per-unit clause counts over. `None` means the clause names no zone
/// this engine can count, and the caller treats the count as 1.
fn per_unit_zone(per_unit_type: Option<&str>) -> Option<&'static str> {
    Some(match per_unit_type {
        Some("stage") | Some("member") | Some("members") => Zone::Stage.to_str(),
        Some("hand") | Some("card") => Zone::Hand.to_str(),
        Some("under_member") => Zone::UnderMember.to_str(),
        Some("discard") => Zone::Waitroom.to_str(),
        // 「自分のエネルギーデッキのカード1枚につき」 (PL!N-bp8-005-*): the
        // energy deck is a first-class per-unit counting zone.
        Some("energy_deck") => Zone::EnergyDeck.to_str(),
        Some("live_card_zone") => Zone::LiveCardZone.to_str(),
        Some("success_live_zone") | Some("success_live_card_zone") => Zone::SuccessLiveZone.to_str(),
        _ => return None,
    })
}

/// The SUM of the printed scores of the cards a per-unit clause matches, for
/// 「…のスコアの合計Nにつき」.
///
/// This is a different quantity from a card tally: four score-1 lives are 4 cards
/// but only 4 points, and 「合計5につき」 must not fire on them. Reuses the same zone
/// resolution and the same filter as the tally so the two agree on WHICH cards.
pub fn resolve_per_unit_score_sum(
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
) -> u8 {
    let Some(zone) = per_unit_zone(per_unit_type) else {
        return 0;
    };
    let cards: Vec<i16> = if Zone::from_str(zone) == Some(Zone::UnderMember) {
        under_member_cards(player, host_card_id)
    } else {
        let mut cards: Vec<i16> = zone_cards(player, zone).to_vec();
        if Zone::from_str(zone) == Some(Zone::Stage) {
            if let Some(state) = state_filter {
                cards.retain(|&cid| {
                    orientation_matches_state(
                        orientation_modifiers.get(&cid).map(|o| o.as_str()),
                        state,
                    )
                });
            }
        }
        cards
    };
    let matching: Vec<i16> = cards
        .iter()
        .copied()
        .filter(|&cid| filter.matches(card_db, cid, Zone::from_str(zone) == Some(Zone::Stage)))
        .collect();
    let total: u32 = matching
        .iter()
        .filter_map(|&cid| card_db.get_card(cid).and_then(|c| c.score))
        .map(u32::from)
        .sum();
    // A score total across a live's worth of cards cannot overflow u8, but clamp
    // rather than wrap: a wrapped small number would silently grant fewer blades.
    total.min(u32::from(u8::MAX)) as u8
}

/// The cards sitting under a member: one member's under-cards when the caller
/// knows which member's ability this is, otherwise every member's.
///
/// The scoping matters. 「このメンバーの下に置かれているカード1枚につき」 counts
/// ONE member's under-cards; falling back to the whole field would multiply
/// the effect by every member on stage.
fn under_member_cards(player: &crate::player::Player, host_card_id: Option<i16>) -> Vec<i16> {
    let host_slot = host_card_id
        .and_then(|host| player.stage.stage.iter().position(|&id| id == host))
        .filter(|&idx| idx < player.stage.under_cards.len());
    match host_slot {
        Some(idx) => player.stage.under_cards[idx].iter().copied().collect(),
        None => player
            .stage
            .under_cards
            .iter()
            .flat_map(|under| under.iter())
            .copied()
            .collect(),
    }
}

/// The revealed cards belonging to one seat, in reveal order.
///
/// Reveals are stored once on the [`GameState`] because a single yell can reveal
/// cards for either player; the owner travels beside them in `revealed_card_meta`.
/// `wanted_seat` of `None` means the clause did not scope by player, so every
/// reveal is returned. An index whose owner is unrecorded is **kept**: fixtures
/// and a few legacy paths fill `revealed_cards` directly, and dropping those
/// cards would silently zero every count instead of failing loudly.
///
/// This is the single owner-filtering policy for reveals — the condition side
/// (`ConditionContext::revealed_cards_scoped_to`) delegates here rather than
/// keeping a second copy.
pub(crate) fn revealed_cards_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> Vec<i16> {
    gs.revealed_cards
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            match (
                wanted_seat,
                gs.revealed_card_meta.get(*index).and_then(|m| m.owner),
            ) {
                (Some(want), Some(owner)) => owner == want,
                _ => true,
            }
        })
        .map(|(_, &card_id)| card_id)
        .collect()
}

/// [`revealed_cards_for_seat`] for an effect's `target` string.
///
/// `self` / `opponent` resolve through the same player lookup the effects use, so
/// a 「エールにより公開された自分のカード」 clause counts the requester's reveals
/// and not the opponent's. An unrecognised target scopes to nobody, matching the
/// condition-side helper.
pub(crate) fn revealed_cards_of(
    gs: &crate::game_state::GameState,
    target: &str,
) -> Vec<i16> {
    let wanted_seat = match target {
        "self" | "opponent" => Some(gs.seat_index_by_id(&gs.resolve_target_player(target).id)),
        _ => None,
    };
    revealed_cards_for_seat(gs, wanted_seat)
}

/// The full reveal HISTORY for one seat (E9): initial-yell snapshot +
/// re-yell snapshot + the live pool (owner-filtered through
/// [`revealed_cards_for_seat`]) + that seat's cheer buffer. The history
/// vectors carry no owner meta (plain id lists), so those segments stay
/// unfiltered — callers with a stricter gate (movement cause player)
/// apply it on top. `None` seat = unscoped: both cheer buffers.
pub(crate) fn revealed_history_for_seat(
    gs: &crate::game_state::GameState,
    wanted_seat: Option<u8>,
) -> SmallVec<[i16; 12]> {
    let mut out: SmallVec<[i16; 12]> = SmallVec::new();
    out.extend(gs.initial_yell_revealed_cards.iter().copied());
    out.extend(gs.re_yell_revealed_cards.iter().copied());
    out.extend(revealed_cards_for_seat(gs, wanted_seat).iter().copied());
    match wanted_seat {
        Some(0) => out.extend(gs.player1_cheer_revealed_cards.iter().copied()),
        Some(1) => out.extend(gs.player2_cheer_revealed_cards.iter().copied()),
        _ => {
            out.extend(gs.player1_cheer_revealed_cards.iter().copied());
            out.extend(gs.player2_cheer_revealed_cards.iter().copied());
        }
    }
    out
}

/// How many of `cards` the effect's filter admits. When the effect named no
/// heart colours the filter alone decides; when it did, a card must also carry
/// one of them.
pub(crate) fn count_filtered(
    cards: &[i16],
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    is_stage: bool,
) -> u8 {
    if heart_colors.is_empty() {
        return count_matching_distinct(cards, card_db, filter, is_stage);
    }
    let matching: Vec<i16> = cards
        .iter()
        .filter(|&&id| {
            filter.matches(card_db, id, is_stage)
                && card_matches_heart_colors(card_db, id, heart_colors)
        })
        .copied()
        .collect();
    let matching = apply_distinct_filter(&matching, filter.distinct, card_db);
    matching.len().u8_count()
}

// ============== DISTINCT FILTERING ==============

#[inline]
pub(crate) fn distinct_should_dedupe(distinct: Option<DistinctType>) -> bool {
    matches!(
        distinct,
        Some(DistinctType::CardName) | Some(DistinctType::True) | Some(DistinctType::Distinct)
    )
}

pub fn apply_distinct_filter(
    cards: &[i16],
    distinct: Option<DistinctType>,
    card_db: &CardDatabase,
) -> Vec<i16> {
    if !distinct_should_dedupe(distinct) {
        return cards.to_vec();
    }
    dedupe_by_normalized_name(cards, |&id| id, card_db)
}

/// Count of distinct names among member cards for a "名前の異なるメンバーカード1枚につき"
/// (per different-named member card) effect, handling JOINT (多種統合, name "A&B&C")
/// cards correctly. Matches official rulings Q278/Q279:
///   - each ordinary single-name card contributes its name once (dedup);
///   - a joint (multi-name) card ("A&...") adds one additional unit ONLY when it
///     introduces at least one name not already present as a single-name card.
///
///   Q278 (歩 + joint{歩,かのん,花帆}) = 2; Q279 (歩+かのん+花帆 + same joint) = 3,
///   because the joint's constituent names are already present as standalones.
pub fn count_distinct_member_name_units(cards: &[i16], card_db: &CardDatabase) -> usize {
    // `get_card_names` borrows from `card_db`, so the dedup sets hold
    // `&str` keys into the database instead of cloning every name into
    // an owned `String` — one allocation per card on the per-member
    // scan of 「名前の異なるメンバーカード1枚につき」 effects.
    let mut single_names: HashSet<&str> = HashSet::default();
    let mut joint_names: HashSet<ArcStr> = HashSet::default();
    let mut joints: Vec<Vec<&str>> = Vec::new();
    for &id in cards {
        let Some(card) = card_db.get_card(id) else { continue };
        let names = card_db.get_card_names(id);
        if names.len() > 1 {
            let full_name = card.name_key.clone();
            if joint_names.insert(full_name) {
                joints.push(names);
            }
        } else if let Some(name) = names.first() {
            single_names.insert(*name);
        }
    }
    let mut count = single_names.len();
    for names in &joints {
        if names
            .iter()
            .any(|part| !single_names.contains(*part))
        {
            count += 1;
        }
    }
    log::debug!(
        "[DISTINCT_MEMBER_NAMES] singles={} unique_joints={} units={}",
        single_names.len(),
        joint_names.len(),
        count
    );
    count
}

// ============== ZONE CARD COUNT ==============

pub fn get_zone_card_count(player: &crate::player::Player, zone: &str) -> usize {
    if Zone::from_str(zone) == Some(Zone::Stage) {
        return player.stage.stage.iter().filter(|&&c| c != -1).count();
    }
    if Zone::from_str(zone) == Some(Zone::UnderMember) {
        return player.stage.under_cards.iter().map(|sv| sv.len()).sum();
    }
    zone_cards(player, zone).len()
}

// Duration helpers and selection primitives live in
// `util/duration.rs` and `util/selection.rs` (re-exported above).
