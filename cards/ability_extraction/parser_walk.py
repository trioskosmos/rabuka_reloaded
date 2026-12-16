"""Post-processing walkers/normalizers for ability_extraction (P3, D56).

A9 complete (D94-D97): every band that lived here now lives in its
own leaf module — parser_walk_tail (post-walk fixups),
parser_walk_helpers (clause-text helpers + propagation schema),
parser_walk_propagators (text-context/heart/link propagators), and
parser_walk_core (defaults/position/flags + the `_walk` driver).
This file is now header + re-exports only, so parser.py /
parser_finalize import sites are unchanged. No bind() is needed:
walk bands use no parser.py-injected names.
"""
# A9/D94: post-walk fixup band lives in parser_walk_tail; re-exported
# here so parser.py / parser_finalize import sites are unchanged.
from parser_walk_tail import (
    _MEMBER_COUNT_GRANT_RE,
    _canonicalize_dynamic_counts,
    _energy_state_option,
    _fix_select_self_and_other,
    _fold_discard_shuffle_deck_bottom,
    _fold_select_shuffle_deck_bottom,
    _fw_int,
    _infer_baton_placement_source,
    _mark_live_total_clamp,
    _mark_live_total_score,
    _mark_same_name_success_zone_selects,
    _mark_success_pile_difference,
    _mark_under_card_gain,
    _restore_chosen_heart_gain,
    _restore_distinct_names_condition,
    _split_gain_ability_heart,
    _split_look_three_way,
    _split_mixed_state_change,
    _split_parallel_picks,
    _stamp_mid_sentence_duration,
    _state_energy_is_object,
    _type_member_count_gain_target,
    _type_position_target_member_gains,
    _walk_split_look,
    _walk_split_mixed,
)
from parser_walk_helpers import (
    _ANAPHORIC_SUBJECT_MARKERS,
    _BLOCKED_FOR_ACTION,
    _CONTEXT_FIELDS,
    _clean_action_list,
    _condition_clause_prefixes,
    _has_position_keywords,
    _is_anaphoric_clause,
    _own_clause_text,
    _propagation_allowed,
    _walk_ensure_text,
    _walk_propagate_activation_position,
)
from parser_walk_propagators import (
    _CLAUSE_SEPARATORS,
    _accepts_group_filter,
    _bind_condition_to_moved_count,
    _bind_condition_to_revealed_count,
    _condition_text,
    _group_names_from_context,
    _normalize_heart_ids,
    _text_after_condition,
    _walk_extract_heart_colors,
    _walk_propagate_all_and_targets,
    _walk_propagate_sequential_links,
    _walk_propagate_text_context_fields,
)
from parser_walk_core import (
    _COUNTED_CONDITION_TYPES,
    _GREATER_WORDS,
    _LESSER_WORDS,
    _WALK_CHILD_KEYS,
    _fix_unqualified_group_card_move,
    _infer_comparison_operator,
    _infer_unbounded_comparison_operator,
    _walk,
    _walk_cleanup_text,
    _walk_propagate_flags,
    _walk_propagate_position,
    _walk_set_defaults,
)

# Clause-text helpers band moved verbatim to parser_walk_helpers.py
# (A9/D95) and re-exported at the imports.
# Text-context/heart/link propagator band moved verbatim to
# parser_walk_propagators.py (A9/D96) and re-exported at the imports.
# Defaults/position/flags + _walk band moved verbatim to
# parser_walk_core.py (A9/D97) and re-exported at the imports.
# Post-walk fixup band moved verbatim to parser_walk_tail.py (A9/D94)
# and re-exported at the imports.


