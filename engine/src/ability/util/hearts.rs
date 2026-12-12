// Heart-gain + constant per_unit helpers.
//
// Extracted from `ability/util.rs`. These centralize the "distribute total
// across the color multiset" rule and the per_unit zone/units resolution that
// was previously copy-pasted between blade/heart paths.
use crate::core::constants::CountCast;

use super::super::enums::Zone;
use crate::card::CardDatabase;
use crate::{HashMap, HashSet};
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// Distribute a multi-color heart gain across its color multiset.
///
/// A heart gain is described by a multiset `heart_colors` (one token per
/// granted heart, e.g. `heart02 heart02`) and a `total` number of hearts to
/// grant. Historically the engine granted `total` to EACH color, so a
/// one-of-each ability (`heart02/heart04/heart05`) became three-of-each.
///
/// We instead distribute `total` evenly across the multiset: each entry
/// receives `total / len(heart_colors)`. Because the parser sets
/// `count == len(heart_colors)`, this reduces to granting exactly 1 to each
/// entry (e.g. `[heart02, heart02]` with total 2 → 1 of heart02, total 2).
pub fn heart_gain_per_entry(total: i32, heart_colors: &[String]) -> i32 {
    let len = heart_colors.len().max(1);
    total / len.i32_count()
}

/// `heart_type == "all"` means wildcard any-color heart. The constant-heart
/// map stores it as `"heart00"` (HeartColor::Heart00 placeholder) while the
/// GainAbility path stores it as `"all"`. Keep the string check centralized.
pub fn is_all_heart_type(effect: &crate::card::AbilityEffect) -> bool {
    effect.heart_type_any() == Some("all")
}
pub const HEART_ALL_KEY: &str = "heart00";

/// Resolve the zone string for a constant per_unit gain. Mirrors the
/// `loc_b.or(per_b).unwrap_or(Hand)` logic duplicated in `modifiers.rs`.
pub fn constant_per_unit_zone(effect: &crate::card::AbilityEffect) -> &str {
    let loc_b = effect.location_any();
    let per_b = effect.per_unit_type_any();
    loc_b.or(per_b).unwrap_or(Zone::Hand.to_str())
}

/// Number of DISTINCT effective costs among the cards a per-unit clause counts.
///
/// 「コストの異なるメンバーカード1枚につき」 (PL!-bp8-009-P 矢澤にこ) is the
/// same distinctness template as 「名前の異なる…1枚につき」: three stacked cards
/// sharing one cost are ONE unit, not three. `per_unit_aggregate:
/// "distinct_cost"` selects this aggregate instead of a plain card tally.
///
/// Costs are EFFECTIVE (printed + constant modifiers), exactly as
/// `ConditionContext::modified_cost` reads them for `distinct: "cost"`
/// conditions, so a cost-changing aura cannot smuggle in extra units.
/// Under-member stacks are HOST-SCOPED — 「このメンバーの下に置かれている」 —
/// via the same `under_member_cards` helper the tally path uses.
pub fn distinct_cost_units(
    effect: &crate::card::AbilityEffect,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    mods: &crate::core::game_modifiers::GameModifiers,
    host_card_id: i16,
) -> u8 {
    let zone = constant_per_unit_zone(effect);
    let mut filter = effect.filter_subset();
    filter.exclude_self = Some(host_card_id);
    let cards: Vec<i16> = if Zone::from_str(zone) == Some(Zone::UnderMember) {
        super::under_member_cards(player, Some(host_card_id))
    } else {
        super::zone_cards(player, zone).to_vec()
    };
    let mut seen: HashSet<u8> = HashSet::default();
    for cid in cards {
        if cid == -1 || !filter.matches_with_mods(card_db, cid, true, Some(mods)) {
            continue;
        }
        let Some(card) = card_db.get_card(cid) else {
            continue;
        };
        seen.insert(mods.effective_cost(cid, card.cost.unwrap_or(0)));
    }
    seen.len().u8_count()
}

/// Compute the `units` part of a constant per_unit gain (before `base`).
/// This is the `resolve_per_unit_count / per_unit_count + max cap` stanza
/// that was copy-pasted between blade/heart constant paths in `modifiers.rs`.
pub fn constant_per_unit_units(
    effect: &crate::card::AbilityEffect,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    mods: &crate::core::game_modifiers::GameModifiers,
    host_card_id: i16,
    host_cost: u8,
) -> i16 {
    let zone = constant_per_unit_zone(effect);
    let mut filter = effect.filter_subset();
    filter.exclude_self = Some(host_card_id);
    // 「このメンバーのコストNにつき」 measures the HOST member's effective cost,
    // not a tally of cards in a zone. `per_unit_zone` has no entry for "cost"
    // (it is not a zone), so the generic tally would return 1 and the divisor
    // would silently zero the whole effect out. PL!HS-bp8-002-P 村野さやか
    // prints 「このメンバーのコスト５につき、ブレードを得る」 — cost 15 grants
    // three blades, cost 4 grants none.
    let per_count = if effect.per_unit_type_any() == Some("cost") {
        host_cost
    // 「コストの異なる…1枚につき」 counts DISTINCT COSTS, not cards. Must
    // precede the tally branch: `per_unit_type` still names a zone here.
    } else if effect.per_unit_aggregate_any().as_deref() == Some("distinct_cost") {
        distinct_cost_units(effect, player, card_db, mods, host_card_id)
    // 「…のスコアの合計Nにつき」 counts a POINTS total, not a card tally: four
    // score-1 lives are 4 cards but only 4 points, and 「合計5につき」 must not fire
    // on them. Same zone, same filter, same host scoping as the tally below, so the
    // two always agree on WHICH cards are in scope.
    } else if effect.per_unit_aggregate_any().as_deref() == Some("score") {
        // Printed-cost tally (Q298): per-unit filters read printed cost
        // even though `mods` is in scope for distinct_cost above.
        super::resolve_per_unit_score_sum(
            Some(zone),
            player,
            card_db,
            &filter,
            effect.state_any(),
            orientation_modifiers,
            Some(host_card_id),
        )
    } else {
        super::resolve_per_unit_count(
            true,
            Some(zone),
            player,
            card_db,
            &filter,
            &[],
            effect.state_any(),
            orientation_modifiers,
            Some(host_card_id),
        )
    };
    // `i16` because this is a unit COUNT feeding a modifier product, not a
    // score. The divisor is `.max(1)` so it can never be zero, and both
    // operands are `u8`, so the quotient is always in `i16` range — the
    // `try_from` is belt-and-braces against a future wider `per_count`.
    let mut units = i16::from(
        per_count / effect.per_unit_count_any().unwrap_or(1).max(1),
    );
    if effect.max.unwrap_or(false) {
        if let Some(cap) = effect.count_any() {
            units = units.min(i16::from(cap));
        }
    }
    log::debug!(
        "[CONST_PER_UNIT] host={} player={} zone={} state={:?} target={:?} raw_count={} per_unit_divisor={:?} units={} capped={}",
        host_card_id,
        player.id,
        zone,
        effect.state_any(),
        effect.target_any(),
        per_count,
        effect.per_unit_count_any(),
        per_count as i32 / effect.per_unit_count_any().unwrap_or(1).max(1) as i32,
        units
    );
    units
}
