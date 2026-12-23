//! Shared GBA deck builder ordering logic.
//!
//! THE navigation tables the GBA deck builder scrolls (`GBA_SERIES_LIST`,
//! `GBA_RARITY_LIST`), plus a card-number-prefix ordering for callers that
//! only hold a card number.
//!
//! `platforms/gba/src/deck_builder.rs` imports the two lists from here, and
//! `tools/reorder_for_gba.py` parses them out of this file, so the menu and the
//! reorder tool cannot drift from each other.

#[cfg(feature = "no_std")]
extern crate alloc;

#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};

/// The GBA deck builder's navigation order over card GROUPS.
///
/// Keyed by `Card::group` (see `map_series_to_group`), which is what the menu
/// filters on. Order is the builder's historical layout, kept because it is the
/// menu users scroll.
pub const GBA_SERIES_LIST: &[&str] = &[
    "μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空", "PR", "Other",
];

/// The GBA deck builder's rarity order (card-number suffix). ONE list - the
/// platform used to keep its own copy.
pub const GBA_RARITY_LIST: &[&str] = &[
    "N", "N＋", "R", "R＋", "SR", "SR＋", "SEC", "P", "P＋", "PR", "PR＋", "L", "PE＋", "SECL", "SRE",
    "SD", "SD2",
];

/// Card-number PREFIX order (the text before the first '-'), for callers that
/// have a card number and no group.
///
/// This is NOT the GBA menu order - that is [`GBA_SERIES_LIST`], keyed by group
/// name, and `series_priority` can never match a menu entry. The labels are the
/// MEASURED dominant `series` per prefix (cards/cards.json, 2026-12-18).
pub const SERIES_ORDER: &[&str] = &[
    "PL!",      // ラブライブ！ (μ’s)                 553
    "PYHN",     // ラブライブ！ (alternate prefix)      1
    "PL!SP",    // ラブライブ！スーパースター!! (Liella!)  657
    "PL!S",     // ラブライブ！サンシャイン!! (Aqours)      592
    "PL!SIM",   // ラブライブ！サンシャイン!! (alt)         1
    "PL!N",     // ラブライブ！虹ヶ咲学園スクールアイドル同好会  692
    "PL!HS",    // ラブライブ！蓮ノ空女学院スクールアイドルクラブ 468
    "IKZL",     // イキヅライブ！ LOVELIVE! BLUEBIRD          2
    "LL",       // joint multi-group cards              37
    "LL!",      // joint multi-group cards (alt)         5
    "PR",       // Promo
    "Other",    // Everything else
];

/// Priority of a GROUP in the GBA menu (lower = earlier). Unknown groups sort
/// after every listed one.
pub fn group_priority(group: &str) -> usize {
    GBA_SERIES_LIST
        .iter()
        .position(|&s| s == group)
        .unwrap_or(GBA_SERIES_LIST.len())
}

/// Get sort priority for a card-number PREFIX (lower = earlier).
pub fn series_priority(series: &str) -> usize {
    SERIES_ORDER.iter().position(|&s| s == series).unwrap_or(SERIES_ORDER.len())
}

/// Get sort priority for a rarity (lower = earlier = fewer Up presses).
///
/// Uses the GBA menu's list; a rarity it does not carry sorts last, with every
/// other unlisted rarity.
pub fn rarity_priority(rarity: &str) -> usize {
    GBA_RARITY_LIST
        .iter()
        .position(|&r| r == rarity)
        .unwrap_or(GBA_RARITY_LIST.len())
}

/// Extract series prefix from card_no (e.g., "PL!-BP1-001-R" -> "PL!").
pub fn extract_series(card_no: &str) -> &str {
    card_no.split('-').next().unwrap_or("")
}

/// Extract rarity suffix from card_no (e.g., "PL!-BP1-001-R" -> "R").
pub fn extract_rarity(card_no: &str) -> &str {
    card_no.split('-').next_back().unwrap_or("")
}

/// Extract base card number without rarity (e.g., "PL!-BP1-001-R" -> "PL!-BP1-001").
/// Optimal sort key for GBA deck builder navigation.
/// Minimizes D-pad presses by grouping by (series_priority, rarity_priority, card_no).
pub fn gba_sort_key(card_no: &str) -> (usize, usize, String) {
    let series = extract_series(card_no);
    let rarity = extract_rarity(card_no);
    (series_priority(series), rarity_priority(rarity), card_no.to_string())
}

/// Sort a deck's card list for optimal GBA navigation.
pub fn sort_deck_for_gba(cards: &mut [(String, u8)]) {
    cards.sort_by_key(|a| gba_sort_key(&a.0));
}
