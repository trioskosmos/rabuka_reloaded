//! Per-unit tally resolution (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so existing paths are unchanged).
//! Precedence between moved-card/batch/scalar sources lives at the call
//! sites (E10); these fns keep their historical per-fn semantics.

use super::{
    apply_distinct_filter, card_matches_group_str, card_matches_heart_colors, count_matching,
    count_matching_distinct_with_mods, orientation_matches_state, zone_cards,
    CardDatabase, CardFilter,
};
use crate::ability::enums::Zone;
use crate::card::parse_heart_color;
use crate::core::constants::CountCast;
use crate::core::types::ArcStr;
use crate::{HashMap, HashSet};
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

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
    resolve_per_unit_count_with_mods(per_unit, per_unit_type, player, card_db, filter, heart_colors, state_filter, orientation_modifiers, host_card_id, None)
}

/// [`resolve_per_unit_count`] with effective cost when supplied (E2).
#[allow(clippy::too_many_arguments)]
pub fn resolve_per_unit_count_with_mods(
    per_unit: bool,
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    if !per_unit {
        return 1;
    }
    // heart_colors: count unique heart colors across matching stage cards
    if per_unit_type == Some("heart_colors") {
        let mut colors_found: HashSet<crate::card::HeartColor> = HashSet::default();
        let stage_cards = zone_cards(player, Zone::Stage.to_str());
        for &cid in stage_cards {
            if filter.matches_with_mods(card_db, cid, true, mods) {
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
    let (cards, is_stage) = per_unit_zone_cards(
        player, zone, state_filter, orientation_modifiers, host_card_id, filter, true,
    );
    count_filtered_with_mods(&cards, card_db, filter, heart_colors, is_stage, mods)
}

/// Shared zone + stage-state resolution for the per-unit tally and the
/// score-sum (E10). `drop_host_exclude` preserves the one documented
/// divergence: the tally drops the host when `exclude_self` is the -1
/// sentinel (「ほかの…」); the score-sum relies on `matches` alone.
#[allow(clippy::too_many_arguments)]
fn per_unit_zone_cards(
    player: &crate::player::Player,
    zone: &str,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
    filter: &CardFilter,
    drop_host_exclude: bool,
) -> (Vec<i16>, bool) {
    if Zone::from_str(zone) == Some(Zone::UnderMember) {
        return (under_member_cards(player, host_card_id), false);
    }
    let mut cards: Vec<i16> = zone_cards(player, zone).to_vec();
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
        if drop_host_exclude && filter.exclude_self == Some(-1) {
            if let Some(host) = host_card_id {
                cards.retain(|&cid| cid != host);
            }
        }
    }
    (cards, is_stage)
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
    resolve_per_unit_score_sum_with_mods(per_unit_type, player, card_db, filter, state_filter, orientation_modifiers, host_card_id, None)
}

/// [`resolve_per_unit_score_sum`] with effective cost when supplied (E2).
#[allow(clippy::too_many_arguments)]
pub fn resolve_per_unit_score_sum_with_mods(
    per_unit_type: Option<&str>,
    player: &crate::player::Player,
    card_db: &CardDatabase,
    filter: &CardFilter,
    state_filter: Option<&str>,
    orientation_modifiers: &HashMap<i16, crate::core::game_modifiers::CardOrientation>,
    host_card_id: Option<i16>,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    let Some(zone) = per_unit_zone(per_unit_type) else {
        return 0;
    };
    let (cards, is_stage) = per_unit_zone_cards(
        player, zone, state_filter, orientation_modifiers, host_card_id, filter, false,
    );
    let matching: Vec<i16> = cards
        .iter()
        .copied()
        .filter(|&cid| filter.matches_with_mods(card_db, cid, is_stage, mods))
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
pub(crate) fn under_member_cards(player: &crate::player::Player, host_card_id: Option<i16>) -> Vec<i16> {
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
    count_filtered_with_mods(cards, card_db, filter, heart_colors, is_stage, None)
}

/// [`count_filtered`] with effective cost when supplied (E2).
pub(crate) fn count_filtered_with_mods(
    cards: &[i16],
    card_db: &CardDatabase,
    filter: &CardFilter,
    heart_colors: &[String],
    is_stage: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    if heart_colors.is_empty() {
        return count_matching_distinct_with_mods(cards, card_db, filter, is_stage, mods);
    }
    let matching: Vec<i16> = cards
        .iter()
        .filter(|&&id| {
            filter.matches_with_mods(card_db, id, is_stage, mods)
                && card_matches_heart_colors(card_db, id, heart_colors)
        })
        .copied()
        .collect();
    let matching = apply_distinct_filter(&matching, filter.distinct, card_db);
    matching.len().u8_count()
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
