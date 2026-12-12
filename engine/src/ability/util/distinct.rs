//! Distinct-name filtering (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so existing paths are unchanged).

use super::{dedupe_by_normalized_name, CardDatabase, DistinctType};
use crate::core::types::ArcStr;
use crate::HashSet;
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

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

