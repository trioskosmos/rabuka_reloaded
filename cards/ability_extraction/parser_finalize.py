"""Finalization helpers A for ability_extraction (P3 extraction, D58).

Leaf module: imports parser_utils / parser_text / parser_defaults /
parser_walk / parser_fields only, plus lazy-delegate entries from
parser.py (X12: parse_ability/parse_effect/_normalize_parsed_effect and the
condition-handler helpers _card_property_from_icons /
_check_ability_gain_from_text / _mark_activated_this_turn). Band moved
line-identical from parser.py (post-_normalize_parsed_effect helpers
through _propagate_context's predecessor).
"""

import copy
import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    ALL_HEART_ICON,
    BLADE_ICON,
    HAS_SCORE_ICON,
    _is_real_condition,
    as_int,
    as_int_mixed,
    iter_dict_nodes,
    make_sequential,
    normalize_fullwidth_digits,
    walk_dict_tree,
)
from parser_text import (
    _is_real_action,
    _strip_icon_annotations,
    extract_location,
    normalize,
)
from parser_defaults import _fill_defaults, _fill_per_unit_extras
from parser_walk import _own_clause_text, _walk_propagate_sequential_links
from parser_fields import _quoted_names, detect_note_positions
from parser_validate import _validate_effect
from parser_vocab import _heart_ids
from parser_perunit import _per_unit_count_type, _per_unit_filters
from parser_corpus import (
    _fix_chosen_heart_or_look_choice,
    _fix_cost_moved_live_two_legs,
    _fix_heart_recolour_changed_gate,
    _fix_selected_member_superlatives,
    _fix_selected_vs_self_or_gate,
)
# A9/D81: wire/cost-shape tail lives in parser_wire; re-exported here so
# parser.py / parser_fields / parser_enrich / parser_perunit import
# sites are unchanged.
from parser_cor import (
    _CORPUS_FIXES,
    _PROPERTY_NEGATION_ZERO_RE,
    _SONO_MEMBER_COST_COND_RE,
    _bind_sono_member_condition,
    _cor_chosen_colour_absence_gate,
    _cor_cost_waited_delayed_restriction,
    _cor_different_name_selected_exclusion,
    _cor_followup_self_cost_pass,
    _cor_included_heart_colors_intersection,
    _cor_member_with_energy_under,
    _cor_revealed_to_bottom_then_look,
    _cor_single_member_cost_pick,
    _cor_split_primary_select_cost,
    _cor_surplus_heart_revert,
    _fix_conditional_on_result,
    _fix_conditional_on_result_pass,
    _fix_cor_restructure,
    _fix_distinct_cost_per_unit,
    _fix_named_character_exclusion,
    _fix_score_increase_cap,
    _fix_surplus_heart_per_unit,
    _insert_implicit_single_member_cost_pick,
    _repair_corpus,
    _split_property_negation,
)
from parser_propagate import (
    _ALL_LOOKED_CARDS_ON_DECK_RE,
    _CHAIN_KIND_BY_ACTION,
    _adopt_baton_touch_source,
    _adopt_looked_at_source,
    _adopt_selected_source,
    _apply_recursive_fixes,
    _fix_both_characters_condition,
    _fix_condition_enrichment,
    _fix_paid_energy_per_unit,
    _fix_reveal_per_unit_sentence,
    _fix_sequential_chain,
    _infer_missing_action,
    _propagate_context,
)
from parser_characters import (
    _ALT_INHERITED_KEYS,
    _ALT_INHERITED_KEYS_WITH_VALUES,
    _NESTED_EFFECT_KEYS,
    _PROPAGATE_CHILD_KEYS,
    _clean_gain_resource,
    _clean_per_unit_source,
    _compound_location,
    _enrich_characters,
    _infer_baton_touch,
    _infer_heart_source,
    _propagate_compound_locations,
    _split_to_joined_character_lists,
    _to_joined_character_names,
)
from parser_enrich_tail import (
    _ACTION_INFERENCE_RULES,
    _fix_auto_condition,
    _fix_both_target_to_self,
    _fix_compound_gain_split,
    _fix_primary_negation,
    _fix_spurious_sequential_change_state,
    _infer_effect_action,
    _prefix_condition_reparse,
    _stamp_allow_occupied_stage,
)
from parser_postfix import (
    _REFERENCE_NAME_MARKERS,
    _drop_unsupported_child_location,
    _fix_member_selection_target,
    _fix_reference_name_distinction,
    _inherit_elliptical_history_steps,
    _is_elliptical_count_step,
    _mark_activated_this_turn_nodes,
    _post_fix_cost_and_select,
    _propagate_compound_branch_context,
)
from parser_gain import (
    _COLLAPSE_FIELDS,
    _GAIN_ICON_LABELS,
    _collapse_position_change_into_gain,
    _collapse_position_changes,
    _collapsed_steps,
    _collect_gain,
    _enrich_gain_abilities,
    _inherit_missing_fields,
    _propagate_elided_condition_location,
    _type_count_as_multiple,
    _type_replacement_appearance,
    _unleak_gain_ability_target,
)
from parser_wire import (
    _COST_ACTION_NAMES,
    _REVEALED_LIVE_CARD_RE,
    _SELF_APPEARANCE_PATTERNS,
    _TRIGGER_EVENT_DEAD_KEYS,
    _WIRE_ENUM_ALIASES,
    _clean,
    _dedupe_trigger_event,
    _merge_parenthetical,
    _normalize_cost_shape,
    _normalize_wire_enums,
    _propagate_ability_cap,
    _propagate_optional,
    _prune_dead_event_keys,
    _strip_coo_child_optional,
    _strip_self_appearance_card_type,
)

def parse_ability(*args, **kwargs):
    """Lazy delegate to parser.py's parse_ability (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_ability as _impl

    return _impl(*args, **kwargs)


def parse_action(*args, **kwargs):
    """Lazy delegate to parser.py's parse_action (X12)."""
    from parser import parse_action as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def _normalize_parsed_effect(*args, **kwargs):
    """Lazy delegate to parser.py's _normalize_parsed_effect (X12)."""
    from parser import _normalize_parsed_effect as _impl

    return _impl(*args, **kwargs)


def _card_property_from_icons(*args, **kwargs):
    """Lazy delegate to parser.py's _card_property_from_icons (X12)."""
    from parser import _card_property_from_icons as _impl

    return _impl(*args, **kwargs)


def _check_ability_gain_from_text(*args, **kwargs):
    """Lazy delegate to parser.py's _check_ability_gain_from_text (X12)."""
    from parser import _check_ability_gain_from_text as _impl

    return _impl(*args, **kwargs)


def _mark_activated_this_turn(*args, **kwargs):
    """Lazy delegate to parser.py's _mark_activated_this_turn (X12)."""
    from parser import _mark_activated_this_turn as _impl

    return _impl(*args, **kwargs)


def _try_implicit_sequential(*args, **kwargs):
    """Lazy delegate to parser.py's _try_implicit_sequential (X12)."""
    from parser import _try_implicit_sequential as _impl

    return _impl(*args, **kwargs)


# B1 band moved verbatim to parser_cor.py (A9/D87) and
# re-exported at the imports.
# Collapse/gain band moved verbatim to parser_gain.py (A9/D82) and
# re-exported at the imports.
# Post-fix member-selection band moved verbatim to parser_postfix.py
# (A9/D83) and re-exported at the imports.
# Characters/propagate band moved verbatim to parser_characters.py
# (A9/D85) and re-exported at the imports.
# Finalize B remainder (context propagation + COR wrapper) follows.
# Propagate/recursive band moved verbatim to parser_propagate.py
# (A9/D86) and re-exported at the imports.
# Condition-enrichment tail moved verbatim to parser_enrich_tail.py
# (A9/D84) and re-exported at the imports.
# B7 COR band moved verbatim to parser_cor.py (A9/D87) and
# re-exported at the imports.
# Wire/cost-shape tail moved verbatim to parser_wire.py (A9/D81) and
# re-exported at the imports.
# Validation tables + _validate_effect moved to parser_validate.py (P3).



