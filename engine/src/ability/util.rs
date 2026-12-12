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

pub mod cost;
pub mod distinct;
pub mod duration;
pub mod revealed;
pub mod filter;
pub mod predicates;
pub mod gates;
pub mod utility;
pub mod filter_build;
pub mod query;
pub mod zones;
pub mod per_unit;
pub mod hearts;
pub mod labels;
pub mod selection;
pub use duration::{parse_duration, push_temporary_effect};
pub use hearts::{constant_per_unit_units, constant_per_unit_zone, distinct_cost_units, heart_gain_per_entry, is_all_heart_type, HEART_ALL_KEY};
pub use labels::{card_plural, card_type_label, card_type_label_ja, energy_plural, member_plural};
pub use selection::{classify_selection, get_selection_indices, resolve_selection, zone_remove_at_indices, InsufficientBehavior, SelectionOutcome};

// Labels, heart gains and constant per_unit live in `util/{labels,hearts}`.
// (Bodies moved out; re-exported at the top of this file.)

pub use gates::{
    ability_activation_gate_holds, ability_effective_cost, ability_trigger_can_activate,
    ability_under_use_limit, activates_from_discard, activates_from_hand,
};
pub(crate) use gates::Unconstrained;

pub use cost::{
    baton_grant_adjustment, calculate_play_cost_reduction, compute_play_cost, find_modify_cost,
    target_player_index, target_player_label,
};
pub(crate) use cost::is_play_time_cost;

pub use predicates::{
    activation_position_index, BatonTouchProtection, CANONICAL_GROUPS, card_group_bits,
    card_group_options, card_has_group_outside, card_has_orange_blade_heart,
    card_holds_blade_heart_color, card_matches_all_heart_colors, card_matches_any_group,
    card_matches_characters, card_matches_cost_limit, card_matches_cost_limit_op,
    card_matches_cost_limit_op_for, card_matches_cost_limit_op_for_mods,
    card_matches_group_str, card_matches_group_str_card, card_matches_group_str_with_card,
    card_matches_heart_colors, card_matches_name_constraint, card_matches_type, DistinctNamesResult,
    card_matches_type_for, card_name_matches_group, has_cannot_baton_touch_protection,
    is_choosable_heart_color, is_constant_cannot_play, KNOWN_GROUPS,
    max_distinct_group_names, max_distinct_names, orientation_matches_state,
    STANDALONE_GROUP_UNITS, start_ability_activation_suppressed,
};
pub(crate) use predicates::eq_canonical_name;

pub use filter::{
    effect_uses_selected_cards, filter_current_blade, resolve_excluded_names,
    resolve_excluded_names_with_selection, CardFilter,
};

pub use filter_build::{filter_from_parts, filter_from_parts_full};
pub use query::{
    card_at_position, count_matching, count_matching_distinct,
    count_matching_distinct_with_mods, count_matching_iter,
    count_matching_iter_with_mods, count_matching_with_mods,
    dedupe_by_normalized_name, expand_constituent_candidates, filter_distinct,
    matching_ids, matching_ids_filtered, matching_ids_with_mods,
    matching_indices, qualifying_constituent_names, stage_position_index,
};
pub use zones::{
    active_energy_indices, count_in_zone, get_zone_card_count, zone_card_ids, zone_cards,
    zone_cards_occupied,
};

pub use utility::{
    card_printed_place_restriction, compare_counts, compare_with_operator, move_card,
    move_cards, place_card_in_zone_checked, place_card_in_zone_checked_player,
    pos_to_area, remove_card_from_zone, resolve_indices_to_ids, stage_first_empty,
};


pub use per_unit::{
    calculate_per_unit_multiplier, resolve_discard_per_unit_count, resolve_per_unit_count,
    resolve_per_unit_count_with_mods, resolve_per_unit_score_sum, resolve_per_unit_score_sum_with_mods,
};
pub(crate) use per_unit::{
    count_filtered, count_filtered_with_mods, moved_member_included_colours, resolve_per_unit,
    resolve_per_unit_matching_count, under_member_cards, CountSource, PerUnitRequest,
    GainCountRequest, CONSTANT_PROFILE, DRAW_PROFILE, GAIN_PROFILE,
};

pub(crate) use revealed::{
    revealed_cards_for_seat, revealed_cards_of, revealed_history_for_seat,
};


pub use distinct::{apply_distinct_filter, count_distinct_member_name_units};
pub(crate) use distinct::distinct_should_dedupe;

// Duration helpers and selection primitives live in
// `util/duration.rs` and `util/selection.rs` (re-exported above).
