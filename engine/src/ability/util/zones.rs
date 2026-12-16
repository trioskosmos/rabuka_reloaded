//! Zone slice resolution helpers (E4 split from `util.rs` along its
//! section headers; re-exported from `util` so paths are unchanged).

use super::{count_matching, count_matching_iter, CardDatabase, CardFilter};
use crate::ability::enums::ZoneId;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

// ============== ZONE HELPERS ==============

/// Resolve a named zone to an immutable card slice.
pub fn zone_cards<'a>(player: &'a crate::player::Player, zone: &str) -> &'a [i16] {
    // Try to parse as typed Zone enum for safety
    let zone_enum = ZoneId::from_str(zone);

    match zone_enum {
        Some(ZoneId::Stage) => &player.stage.stage,
        Some(ZoneId::Hand) => &player.hand.cards,
        Some(ZoneId::Deck) | Some(ZoneId::DeckTop) | Some(ZoneId::DeckBottom) => &player.main_deck.cards,
        Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => &player.waitroom.cards,
        Some(ZoneId::EnergyZone) | Some(ZoneId::Energy) => &player.energy_zone.cards,
        Some(ZoneId::EnergyDeck) => &player.energy_deck.cards,
        Some(ZoneId::LiveCardZone) => &player.live_card_zone.cards,
        Some(ZoneId::SuccessLiveZone) => &player.success_live_card_zone.cards,
        // UnderMember is a 2D structure (Vec<Vec<i16>>) and cannot be
        // returned as a flat slice. Callers must use resolve_per_unit_count
        // or direct iteration instead.
        // SuccessLiveZone cards are already handled above.
        Some(ZoneId::UnderMember) => &[], // Use resolve_per_unit_count instead
        // Legacy string matches for strings that don't parse to Zone enum
        None => {
            log::warn!("[ZONE_CARDS] unknown zone '{zone}' — returning empty slice");
            &[]
        }
        // All other Zone variants not explicitly listed above: known
        // zones with no flat slice (revealed/selected pools, stage
        // sub-areas, ...) — callers that pass these generically count 0.
        _ => {
            log::debug!("[ZONE_CARDS] zone '{zone}' has no flat slice — returning empty");
            &[]
        }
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
    let strip = crate::ability::enums::ZoneId::from_str(zone)
        == Some(crate::ability::enums::ZoneId::Stage);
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
    let zone_enum = ZoneId::from_str(zone);
    if zone_enum == Some(ZoneId::UnderMember) {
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
        zone_enum == Some(ZoneId::Stage),
    )
}

// ============== ZONE CARD COUNT ==============

pub fn get_zone_card_count(player: &crate::player::Player, zone: &str) -> usize {
    if ZoneId::from_str(zone) == Some(ZoneId::Stage) {
        return player.stage.stage.iter().filter(|&&c| c != -1).count();
    }
    if ZoneId::from_str(zone) == Some(ZoneId::UnderMember) {
        return player.stage.under_cards.iter().map(|sv| sv.len()).sum();
    }
    zone_cards(player, zone).len()
}

