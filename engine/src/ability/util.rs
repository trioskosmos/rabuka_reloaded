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
    filter_current_blade, resolve_excluded_names, resolve_excluded_names_with_selection, CardFilter,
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
    active_energy_indices, count_in_zone, zone_card_ids, zone_cards, zone_cards_occupied,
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


pub use distinct::{apply_distinct_filter, count_distinct_member_name_units};
pub(crate) use distinct::distinct_should_dedupe;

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
