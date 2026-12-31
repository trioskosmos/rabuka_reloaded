//! Play-cost modification (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so paths are unchanged).

use super::{card_matches_any_group, card_matches_group_str, compare_counts};
use crate::ability::enums::{ActionType, ZoneId};
use crate::card::{Ability, AbilityEffect, CardDatabase};
use crate::core::constants::CountCast;
use crate::core::player::Seat;
#[cfg(feature = "no_std")]
use alloc::borrow::Cow;
#[cfg(not(feature = "no_std"))]
use std::borrow::Cow;

// ============== MODIFY COST ==============

pub fn find_modify_cost<'a>(
    effect: &'a crate::card::AbilityEffect,
    op: Option<crate::card::Operation>,
    loc: Option<&str>,
) -> Option<&'a crate::card::AbilityEffect> {
    if effect.action == crate::ability::enums::ActionType::ModifyCost
        && op.is_none_or(|o| effect.operation_typed() == Some(o))
        && loc.is_none_or(|l| effect.filter().location.as_deref() == Some(l))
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
    let group_matches = effect.filter().group_names.as_deref()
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
    if let Some(limit) = effect.filter().cost_limit {
        if effective_cost != limit {
            return false;
        }
    }
    if !cost_threshold_met(card, effect, effective_cost) {
        return false;
    }
    if let Some(ct) = effect.filter().card_type.as_ref() {
        if *ct != crate::card::CardType::Member {
            return false;
        }
    }
    // ability_filter: e.g. "no_ability" means only reduce cost for members
    // whose abilities list is empty.
    if effect.filter().ability_filter.as_deref() == Some("no_ability")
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
    let pul_binding = effect.filter().per_unit_location.as_deref();
    let loc_binding = effect.filter().location.as_deref();
    let count_zone = pul_binding.or(loc_binding).unwrap_or("hand");

    let raw_count = if count_zone == "stage" && effect.filter().group_names.as_deref().is_some() {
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

    let per_unit_count = effect.filter().per_unit_count.unwrap_or(1).max(1) as usize;
    let exclude_self = effect.filter().exclude_self.unwrap_or(false);
    let effective = if exclude_self {
        raw_count.saturating_sub(1)
    } else {
        raw_count
    };
    let value = effect.filter().value.unwrap_or(1);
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
    if effect.filter().self_target != Some(true) {
        return true;
    }
    match effect.source.map(|z| z.as_str()) {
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
            if let Some(mod_cost) =
                find_modify_cost(effect, Some(crate::card::Operation::Subtract), Some("hand"))
            {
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
                if mod_cost.filter().per_unit.unwrap_or(false) {
                    cost_reduction = per_unit_cost_reduction(mod_cost, stage, hand_count, card_db);
                } else {
                    let reduction = mod_cost.filter().value.unwrap_or(1);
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

/// Whether this `modify_cost` is a PLAY-TIME cost change rather than a passive
/// constant.
///
/// ONE definition, read by both halves of the mechanic:
/// * `core/game_state/modifiers.rs` keeps the change OUT of the constant pass
///   (otherwise the discount shows whenever the board merely matches, without
///   anything ever being paid); and
/// * `turn/phases.rs` decides which `modify_cost` the pre-play payment step
///   owns and whether it is a reduction or an alternate set-cost.
///
/// The printed phrase is parsed into `play_time_cost` by the parser, so the
/// engine never re-sniffs text or guesses from a field shape.
pub(crate) fn is_play_time_cost(effect: &crate::card::AbilityEffect) -> bool {
    effect.filter().play_time_cost.as_deref().is_some()
}

// ============== EFFECTIVE ACTIVATION COST ==============

/// Board facts that price one activation, resolved once from the payer.
///
/// This is the ONLY input the effective-cost evaluator reads besides the
/// ability itself, so offer generation, affordability and payment cannot
/// disagree about which modifiers apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivationCostFacts {
    /// Distinct group names among the payer's stage members (drives the
    /// parser-promoted `cost_reduction_per_group` and the legacy per-unit
    /// `group_name` discount).
    pub groups_on_stage: u8,
    /// Cards in the payer's success live card zone. `None` when the payer
    /// cannot be resolved — the success-live discount then fails closed
    /// instead of pricing the wrong player's zone.
    pub success_live_count: Option<u8>,
}

impl ActivationCostFacts {
    /// Facts for a known payer: distinct stage groups + success-live count.
    pub fn for_player(gs: &crate::game_state::GameState, player: &crate::player::Player) -> Self {
        Self {
            groups_on_stage: gs.distinct_stage_groups(&player.id),
            success_live_count: Some(player.success_live_card_zone.cards.len().u8_count()),
        }
    }

    /// Facts for a payer that could not be resolved: zero groups and a
    /// fail-closed success-live count (no reduction).
    pub fn unresolvable() -> Self {
        Self {
            groups_on_stage: 0,
            success_live_count: None,
        }
    }
}

/// A declarative per-unit activation-cost reduction found in an ability's
/// effect tree (`modify_cost` with `per_unit`).
///
/// The parser promotes the energy-per-group shape to
/// `cost_reduction_per_group` on the cost itself; this enum covers the
/// shapes that remain in the effect tree. Both are DECLARATIONS about the
/// cost — the evaluator below materialises them, and they never execute as
/// card-cost modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivationCostDiscount {
    /// 「グループ名1種類につきE減る」 — reduce a pay_energy step's energy by
    /// `(groups / per_unit_count) * amount`.
    EnergyPerGroup { per_unit_count: u8, amount: u8 },
    /// 「成功ライブカード置き場のカード1枚につき、控え室に置く手札の数が
    /// 1枚減る」 — reduce a `move_cards` cost's count by
    /// `(success_live_count / per_unit_count) * amount`.
    SuccessLiveMoveCount { per_unit_count: u8, amount: u8 },
}

/// True when `effect` is a declarative activation-cost reduction leaf (the
/// `per_unit` `modify_cost` shape the effective-cost evaluator materialises
/// into the cost tree).
///
/// Such leaves are DECLARATIONS, not card-cost executors: the parser promotes
/// the `group_name` shape onto the cost and removes the step, and the
/// remaining success-live shape is priced by `effective_activation_cost`.
/// `execute_modify_cost` must skip them — running one as a card-cost modifier
/// would double-apply the reduction to unrelated cards.
pub(crate) fn is_activation_cost_declaration(effect: &AbilityEffect) -> bool {
    if effect.action != ActionType::ModifyCost
        || effect.operation_typed() != Some(crate::card::Operation::Subtract)
        || !effect.filter().per_unit.unwrap_or(false)
    {
        return false;
    }
    matches!(
        effect.filter().per_unit_type.as_deref(),
        Some("group_name")
            | Some("success_live_card_zone")
            | Some("success_live_zone")
            | Some("live_card_zone")
            | Some("live_zone")
    )
}

/// Classify the per-unit `modify_cost` leaf in `ability.effect`, if any.
fn activation_cost_discount(ability: &Ability) -> Option<ActivationCostDiscount> {
    let effect = ability.effect.as_ref()?;
    let mod_cost = find_modify_cost(effect, None, None)?;
    if !is_activation_cost_declaration(mod_cost) {
        return None;
    }
    let per_unit_count = mod_cost.filter().per_unit_count.unwrap_or(1).max(1);
    let amount = mod_cost.count.unwrap_or(1);
    match mod_cost.filter().per_unit_type.as_deref() {
        Some("group_name") => Some(ActivationCostDiscount::EnergyPerGroup {
            per_unit_count,
            amount,
        }),
        Some("success_live_card_zone")
        | Some("success_live_zone")
        | Some("live_card_zone")
        | Some("live_zone") => Some(ActivationCostDiscount::SuccessLiveMoveCount {
            per_unit_count,
            amount,
        }),
        _ => None,
    }
}

/// Materialise `cost_reduction_per_group` into a cloned cost tree.
///
/// Each `pay_energy` step is reduced by `per_group × groups`, clamped at
/// zero per step (海未 bp5-004 Q228: 4E − groups×1 can reach 0). A compound
/// activation cost carries the flag on each pay step, so the reduction is
/// materialised step by step rather than on the compound root. Returns
/// `None` when the cost carries no reduction (no clone paid).
fn apply_cost_reduction_per_group(cost: &AbilityEffect, groups: u8) -> Option<AbilityEffect> {
    if cost.cost_reduction_per_group.is_none() {
        return None;
    }
    if cost.action == ActionType::PayEnergy {
        let printed = cost.filter().energy_count.or(cost.count).unwrap_or(0);
        let reduction = cost
            .cost_reduction_per_group
            .unwrap_or(0)
            .saturating_mul(groups);
        let mut adjusted = cost.clone();
        adjusted.set_energy_count(Some(printed.saturating_sub(reduction)));
        return Some(adjusted);
    }
    if cost.action == ActionType::SequentialCost {
        let steps = cost.compound_branch().and_then(|c| c.actions.as_ref())?;
        let mut adjusted_steps = Vec::with_capacity(steps.len());
        let mut any = false;
        for step in steps {
            match apply_cost_reduction_per_group(step, groups) {
                Some(reduced) => {
                    any = true;
                    adjusted_steps.push(crate::Arc::new(reduced));
                }
                None => adjusted_steps.push(step.clone()),
            }
        }
        if any {
            let mut adjusted = cost.clone();
            adjusted.compound_branch_mut().actions = Some(adjusted_steps);
            return Some(adjusted);
        }
    }
    None
}

/// Materialise a declarative per-unit discount into a cloned cost tree.
/// Returns `None` when the discount does not apply (wrong step kind, zero
/// reduction, or unresolvable payer) so the common path avoids a clone.
fn apply_activation_cost_discount(
    cost: &AbilityEffect,
    facts: ActivationCostFacts,
    discount: ActivationCostDiscount,
) -> Option<AbilityEffect> {
    match discount {
        ActivationCostDiscount::EnergyPerGroup {
            per_unit_count,
            amount,
        } => {
            if cost.action != ActionType::PayEnergy {
                return None;
            }
            let reduction =
                (facts.groups_on_stage / per_unit_count.max(1)) * amount;
            if reduction == 0 {
                return None;
            }
            let new_energy = cost.filter().energy_count
                .unwrap_or(0)
                .saturating_sub(reduction);
            let mut adjusted = cost.clone();
            adjusted.set_energy_count(Some(new_energy));
            Some(adjusted)
        }
        ActivationCostDiscount::SuccessLiveMoveCount {
            per_unit_count,
            amount,
        } => {
            if cost.action != ActionType::MoveCards {
                return None;
            }
            let Some(success_len) = facts.success_live_count else {
                log::error!(
                    "[COST_REDUCE_HAND] unresolvable payer — skipping success-zone per-unit reduction (wrong-player guard)"
                );
                return None;
            };
            let reduction = (success_len / per_unit_count.max(1)) * amount;
            if reduction == 0 {
                return None;
            }
            let new_count = cost.count.unwrap_or(0).saturating_sub(reduction);
            log::debug!(
                "[COST_REDUCE_HAND] success_len={} per_unit_cnt={} unit={} reduction={} new_count={}",
                success_len,
                per_unit_count,
                amount,
                reduction,
                new_count
            );
            let mut adjusted = cost.clone();
            adjusted.count = Some(new_count);
            Some(adjusted)
        }
    }
}

/// ONE effective-cost evaluator shared by offer generation, affordability,
/// and payment.
///
/// Returns the ability's cost tree with all activation-cost modifiers
/// materialised, or `None` when the ability has no cost. `Cow::Borrowed`
/// (no clone) when nothing applies — the overwhelming majority.
///
/// Precedence matches the historical charging path: a parser-promoted
/// `cost_reduction_per_group` wins over a per-unit `modify_cost` leaf.
pub fn effective_activation_cost<'a>(
    ability: &'a Ability,
    facts: ActivationCostFacts,
) -> Option<Cow<'a, AbilityEffect>> {
    let cost: &'a AbilityEffect = ability.cost.as_deref().map(|c| &**c)?;
    if let Some(adjusted) = apply_cost_reduction_per_group(cost, facts.groups_on_stage) {
        return Some(Cow::Owned(adjusted));
    }
    if let Some(discount) = activation_cost_discount(ability) {
        if let Some(adjusted) = apply_activation_cost_discount(cost, facts, discount) {
            return Some(Cow::Owned(adjusted));
        }
    }
    Some(Cow::Borrowed(cost))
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
                || effect.operation_typed() != Some(crate::card::Operation::Subtract)
                || effect.filter().location.as_deref().and_then(ZoneId::from_str) != Some(ZoneId::Hand)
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
            let group_matches = effect.filter().group_names.as_deref()
                .map(|gns| card_matches_any_group(card_db, target_id, gns))
                .unwrap_or(true);
            if !group_matches {
                continue;
            }
            // Exact cost-limit guard (e.g. "only for cost-N cards"). Q295/Q305:
            // compare the cost AFTER earlier reductions, not the printed one.
            if let Some(limit) = effect.filter().cost_limit {
                if effective_cost != limit {
                    continue;
                }
            }
            if !cost_threshold_met(target_card, effect, effective_cost) {
                continue;
            }
            // Card-type guard: only applies to member/card types
            if let Some(ct) = effect.filter().card_type.as_ref() {
                if *ct != crate::card::CardType::Member {
                    continue;
                }
            }
            // ability_filter: e.g. "no_ability" means only reduce cost for
            // members whose abilities list is empty (the TARGET card, not
            // the stage card providing the aura).
            if effect.filter().ability_filter.as_deref() == Some("no_ability")
                && !target_card.abilities.is_empty() {
                    continue;
                }
            let reduction = if effect.filter().per_unit.unwrap_or(false) {
                per_unit_cost_reduction(effect, stage, hand_count, card_db)
            } else {
                effect.filter().value.unwrap_or(1)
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
        effect.filter().original_count,
        effect.filter().original_operator.as_deref(),
    ) {
        (Some(threshold), Some(op)) => {
            let cost = effective_cost;
            let met = compare_counts(Some(op), cost, threshold);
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
/// An unresolvable master (`None`) now yields `None` (unknown seat) instead
/// of defaulting to P1: recorded-owner paths downstream treat unknown
/// owners permissively-but-logged, which beats silently attributing a
/// P2 reveal/cost to P1.
pub fn target_player_index(target: &str, master: Option<&str>) -> Option<u8> {
    // Both the master and the target go through the ONE seat-label decoder; an
    // unrecognised master fails closed instead of silently taking the "not P2"
    // branch and attributing a P2 cost/reveal to P1.
    let master_seat = master.and_then(Seat::from_label);
    match (target, master_seat) {
        ("self", Some(seat)) => Some(seat.index()),
        ("opponent", Some(seat)) => Some(seat.opponent().index()),
        ("self", None) | ("opponent", None) => None,
        (t, _) => Seat::from_label(t).map(|s| s.index()),
    }
}

/// Fail-closed seat label (`P1`/`P2`), `None` when the seat cannot be
/// resolved — same rule as `GameState::resolve_target_seat`. Log/display
/// paths use this so an unresolvable target never prints as a real seat.
pub fn try_target_player_label(target: &str, master: Option<&str>) -> Option<&'static str> {
    match target_player_index(target, master)? {
        0 => Some("P1"),
        _ => Some("P2"),
    }
}



