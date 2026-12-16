"""Condition handlers for ability_extraction (P3 extraction, D60).

Leaf module: imports parser_utils / parser_text / parser_enrich /
parser_defaults / parser_vocab / parser_fields only, plus
lazy-delegate parse_condition/parse_effect from parser.py (X12).
Band moved line-identical from parser.py (the _try_* condition
handlers, CONDITION_PATTERNS table and _CONDITION_DISPATCH_ORDER);
TEMPORAL_PATTERNS/CONDITION_MARKERS/DURATION_MARKER/COMPOUND_OPERATOR
moved with it (parser.py re-imports).
"""

import re
from typing import Any, Dict, List, Optional, Tuple

from parser_utils import (
    ConditionPattern,
    ENERGY_ICON,
    HAS_SCORE_ICON,
    POSITION_KEYWORDS,
    as_int,
    detect_card_property,
    detect_position_matches,
    extract_all_groups,
    extract_card_type,
    extract_cost_limit,
    extract_cost_limit_with_operator,
    extract_operator,
    extract_target,
    note_swallowed_parse_error,
)
from parser_text import (
    _apply_phase_restriction,
    extract_location,
    extract_locations,
    extract_phase_gate,
    parse_complex_condition,
    split_condition_action,
)
from parser_enrich import (
    _contiguous_comparison_target,
    _extract_generic_fields,
    _extract_group_scope,
    _noun_comparison_target,
)
from parser_defaults import _CARD_PROPERTY_PHRASES
from parser_vocab import _heart_ids
from parser_fields import (
    _quoted_names,
    detect_exclude_self,
    detect_positions,
    set_cross_position_fields,
)
from parser_finalize import _infer_baton_touch, _infer_heart_source

def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


TEMPORAL_PATTERNS = [
    ("移動していない", "not_moved"),
    ("移動している", "has_moved"),
    ("ライブを成功させていた", "opponent_live_success"),
    ("余剰ハートを持たない", "no_excess_heart"),
]
CONDITION_MARKERS = ["場合、", "とき、", "なら、"]
DURATION_MARKER = "かぎり"
COMPOUND_OPERATOR = "かつ"

# A9/D88: late-dispatch tail band lives in parser_condh_tail;
# re-exported here (after the marker constants above, which the tail
# module imports back) so the registry and parser.py wiring are
# unchanged.
from parser_condh_movement import (
    _ZONE_CHANGE_PRESENT_RE,
    _ZONE_CHANGE_RE,
    _ZONE_CHANGE_VERBS,
    _ZONE_FROM_PHRASES,
    _ZONE_TO_PHRASES,
    _extract_place_restriction_destination,
    _fix_distributed_baton_arrival,
    _try_either_target,
    _try_movement,
    _try_zone_placement,
    _zone_named,
)
from parser_appearance import (
    _COMPARATIVE,
    _REVEAL_COMPARATORS,
    _matches_energy_state_condition,
    _matches_state_condition,
    _set_energy_state_condition,
    _set_state_condition,
    _try_appear_or_move,
    _try_appearance,
    _try_energy_state,
    _try_live_success_or_move,
    _try_revealed,
    _try_state,
)
from parser_condh_early import (
    _blade_count_match,
    _matches_blade_count_condition,
    _set_blade_count_condition,
    _try_blade_count,
    _try_character_each,
    _try_complex,
    _try_compound,
    _try_distinct,
    _try_dual_distinct,
    _try_this_turn_opponent_live_success,
)
from parser_condh_cardcount import (
    _enrich_card_count_condition,
    _try_card_count,
    _try_cost_override_condition,
    _try_hand_count_compound,
)
from parser_condh_temporal import (
    _HIGHEST_COST_ON_STAGE_RE,
    _STAGE_AREA_KEYWORDS,
    _STAGE_POSITION_IDS,
    _mark_activated_this_turn,
    _try_baton_touch,
    _try_both,
    _try_highest_cost_on_stage,
    _try_or,
    _try_phase_gate,
    _try_self_became_wait,
    _try_temporal_count,
    _try_temporal_this_turn,
    _try_temporal_turn_phase,
)
from parser_condh_tail import (
    _HEART_ICON_HELD_RE,
    _card_property_from_icons,
    _handle_position_change_fields,
    _is_whole_stage_formation_change,
    _try_ability_filter,
    _try_heart_possession,
    _try_live_mid,
    _try_opponent_choice,
    _try_otherwise,
    _try_position,
    _try_position_change,
    _try_state_change,
    _try_unless_pay,
    _try_zone_card_property,
)


# Early handlers band moved verbatim to parser_condh_early.py
# (A9/D89) and re-exported at the imports (after the marker constants).
# Card-count band moved verbatim to parser_condh_cardcount.py
# (A9/D92) and re-exported at the imports (after the marker constants).
# Stage/temporal band moved verbatim to parser_condh_temporal.py
# (A9/D93) and re-exported at the imports (after the marker constants).
# Movement/zone band moved verbatim to parser_condh_movement.py
# (A9/D91) and re-exported at the imports (after the marker constants).
# Appearance/state band moved verbatim to parser_appearance.py
# (A9/D90) and re-exported at the imports (after the marker constants).
# Late-dispatch tail band moved verbatim to parser_condh_tail.py
# (A9/D88) and re-exported at the imports (after the marker constants).
# ====================================================================
# CONDITION HANDLER REGISTRY (priority-ordered)
# ====================================================================
# Each entry: (name, priority_tier, handler_function).
# Priority tiers match the order in parse_condition's docstring.
# Handlers earlier in the list take precedence over later ones.
# Annotations show representative Japanese text → JSON type produced.
CONDITION_PATTERNS = [
    ConditionPattern("this_turn_opponent_live_success", 1, _try_this_turn_opponent_live_success),
    ConditionPattern("complex", 1, _try_complex),
    ConditionPattern("character_each", 1, _try_character_each),
    ConditionPattern("compound", 1, _try_compound),
    ConditionPattern("distinct", 1, _try_distinct),
    ConditionPattern("dual_distinct", 1, _try_dual_distinct),
    ConditionPattern("state_change", 2, _try_state_change),
    ConditionPattern("or", 2, _try_or),
    ConditionPattern("blade_count", 2, _try_blade_count),
    ConditionPattern("card_count", 3, _try_card_count),
    ConditionPattern("highest_cost_on_stage", 3, _try_highest_cost_on_stage),
    ConditionPattern("cost_override_condition", 3, _try_cost_override_condition),
    ConditionPattern("both", 3, _try_both),
    ConditionPattern("temporal_this_turn", 4, _try_temporal_this_turn),
    # 「自分のカードの効果によってウェイト状態になったとき」 — a STATE CHANGE, not a
    # count. Without this it fell through to a bare `comparison_condition` with
    # `count >= 1` and no type or location, which is VACUOUS: the enclosing
    # `or_condition` was therefore always satisfied, and PL!-pb2-021-N granted its
    # blade even when the member had neither paid a cost nor been waited.
    ConditionPattern("self_became_wait", 3, _try_self_became_wait),
    ConditionPattern("phase_gate", 4, _try_phase_gate),
    ConditionPattern("temporal_turn_phase", 4, _try_temporal_turn_phase),
    ConditionPattern("baton_touch", 4, _try_baton_touch),
    ConditionPattern("temporal_count", 4, _try_temporal_count),
    ConditionPattern("either_target", 5, _try_either_target),
    ConditionPattern("live_success_or_move", 5, _try_live_success_or_move),
    ConditionPattern("appear_or_move", 5, _try_appear_or_move),
    ConditionPattern("movement", 5, _try_movement),
    ConditionPattern("appearance", 5, _try_appearance),
    ConditionPattern("zone_placement", 5, _try_zone_placement),
    ConditionPattern("energy_state", 6, _try_energy_state),
    ConditionPattern("state", 6, _try_state),
    ConditionPattern("revealed", 6, _try_revealed),
    ConditionPattern("opponent_choice", 6, _try_opponent_choice),
    ConditionPattern("unless_pay", 6, _try_unless_pay),
    ConditionPattern("position_change", 7, _try_position_change),
    ConditionPattern("position", 7, _try_position),
    ConditionPattern("ability_filter", 7, _try_ability_filter),
    ConditionPattern("otherwise", 7, _try_otherwise),
    ConditionPattern("zone_card_property", 7, _try_zone_card_property),
    ConditionPattern("heart_possession", 7, _try_heart_possession),
    ConditionPattern("live_mid", 7, _try_live_mid),
]

# Conditions are ordered by TIER, not by list position: tier 1 clauses are the
# whole-sentence shapes, tier 7 the narrow fragments. The table is already in
# tier order, so registration index is the priority and the `tier` argument is
# documentation. (It used to drive `tier * 100 + index`, which silently breaks
# the tiering the moment the table passes 100 rows.)
#
# Rules whose clause shape must beat the whole-sentence handlers append to
# _CONDITION_DISPATCH_ORDER below; register all of them in one pass further
# down, once every handler is defined.
_CONDITION_DISPATCH_ORDER: List[Tuple[str, ConditionPattern]] = [
    (_rule.name, _rule) for _rule in CONDITION_PATTERNS
]
