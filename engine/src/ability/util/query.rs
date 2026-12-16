//! Filter query helpers (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so paths are unchanged).

#[cfg(feature = "no_std")]
use alloc::string::ToString;

use super::{
    apply_distinct_filter, card_matches_group_str, count_distinct_member_name_units,
    distinct_should_dedupe, CardDatabase, CardFilter, DistinctType,
};
use crate::core::constants::CountCast;
use crate::core::types::ArcStr;
use crate::HashSet;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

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
    matching_ids_with_mods(cards, db, filter, skip_empty, None)
}

/// [`matching_ids`] with effective cost when `mods` is supplied (E2).
pub fn matching_ids_with_mods(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> Vec<i16> {
    cards
        .iter()
        .filter(|&&id| filter.matches_with_mods(db, id, skip_empty, mods))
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

/// [`count_matching`] with effective cost when `mods` is supplied (E2).
pub fn count_matching_with_mods(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    count_matching_iter_with_mods(cards.iter().copied(), db, filter, skip_empty, mods)
}

/// Allocation-free counting core of [`count_matching`]: counts ids from an
/// iterator, so 2-D zones (UnderMember) can flatten inline.
pub fn count_matching_iter<I: Iterator<Item = i16>>(
    cards: I,
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
) -> u8 {
    count_matching_iter_with_mods(cards, db, filter, skip_empty, None)
}

/// [`count_matching_iter`] with effective cost when `mods` is supplied (E2).
pub fn count_matching_iter_with_mods<I: Iterator<Item = i16>>(
    cards: I,
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    cards
        .filter(|&id| filter.matches_with_mods(db, id, skip_empty, mods))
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
    count_matching_distinct_with_mods(cards, db, filter, skip_empty, None)
}

/// [`count_matching_distinct`] with effective cost when supplied (E2).
pub fn count_matching_distinct_with_mods(
    cards: &[i16],
    db: &CardDatabase,
    filter: &CardFilter,
    skip_empty: bool,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> u8 {
    if filter.distinct.is_none() {
        return count_matching_with_mods(cards, db, filter, skip_empty, mods);
    }
    let matching: Vec<i16> = cards
        .iter()
        .filter(|&&id| filter.matches_with_mods(db, id, skip_empty, mods))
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
pub fn qualifying_name_set(
    db: &CardDatabase,
    groups: &[String],
) -> Option<HashSet<String>> {
    if groups.is_empty() {
        return None;
    }
    // E5 (index path): walk distinct constituent names via the load-time
    // name index instead of every card slot. A name qualifies iff some
    // SINGLE-name print of it (name_key == the constituent) matches a
    // group — same predicate as the scan below, over far fewer candidates.
    if !db.name_to_ids.is_empty() {
        let mut set = HashSet::default();
        for (name, ids) in &db.name_to_ids {
            let qualifies = ids.iter().copied().filter(|&cid| {
                db.get_card(cid)
                    .is_some_and(|c| c.name_key.as_ref() == name.as_str())
            }).any(|cid| {
                groups
                    .iter()
                    .any(|g| card_matches_group_str(db, cid, Some(g)))
            });
            if qualifies {
                set.insert(name.clone());
            }
        }
        log::debug!("[E5_NAME_INDEX] groups={:?} qualifying_names={}", groups, set.len());
        return Some(set);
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
    qualifying_constituent_names_with_set(db, card_id, &set)
}

/// [`qualifying_constituent_names`] against a precomputed
/// [`qualifying_name_set`], for callers resolving several cards under
/// one group restriction (the set is a pure function of the DB and the
/// groups, so recomputing it per card only repeats the same DB scan).
pub fn qualifying_constituent_names_with_set(
    db: &CardDatabase,
    card_id: i16,
    set: &Option<HashSet<String>>,
) -> Vec<ArcStr> {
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



