//! Filter construction helpers (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so paths are unchanged).

use super::{CardFilter, DistinctType};
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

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
