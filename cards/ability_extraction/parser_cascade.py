"""Effect handler cascade for ability_extraction (P3 extraction, D61).

A9 complete (D74-D80): every handler band that lived here now lives in
its own leaf module — parser_cascade_tail (field setters + dispatch
tail), parser_cascade_conditional (activation/conditional
alternatives), parser_conditional_effects (generic conditionals),
parser_cascade_result (result conditionals + connector sequentials),
parser_cascade_sequential (conditional sequentials + choice),
parser_cascade_furthermore (furthermore/implicit sequentials), and
parser_cascade_select (select enrichment + look/followup). This file
is now header + re-exports + lazy delegates only, so parser.py /
parser_effect_rules import sites are unchanged. Each band module
carries its own lazy delegates (X12).
"""
# A9/D74: tail band (field setters + dispatch handlers) lives in
# parser_cascade_tail; re-exported here so parser.py / parser_effect_rules
# import sites are unchanged.
from parser_cascade_conditional import (
    ABILITY_RESOLVE_MARKER,
    ALTERNATIVE_MARKER,
    CONDITIONAL_SEQUENTIAL_MARKER,
    EACH_TIME_MARKER,
    _answer_choice_options,
    _character_gain,
    _finish_each_time,
    _inherit_condition_context,
    _make_cost_mod_action,
    _matches_answer_choice,
    _matches_kore_niyori_case,
    _matches_opponent_action,
    _matches_opponent_after_conditional,
    _set_answer_choice,
    _set_choose_self_opponent,
    _set_kore_niyori_case,
    _set_opponent_action,
    _set_opponent_after_conditional,
    _try_activation_history_tiers,
    _try_activation_suffix,
    _try_answer_choice,
    _try_character_specific,
    _try_choose_self_opponent,
    _try_conditional_alternative,
    _try_cost_modification,
    _try_cost_set_from_reference,
    _try_each_time,
    _try_energy_ahead_alternative,
    _try_kore_niyori_case,
    _try_opponent_action,
    _try_opponent_after_conditional,
)
from parser_cascade_select import (
    _ANY_NUMBER_DECK_MODES,
    _CARD_POOL_ACTIONS,
    _COND_FOLLOWUP_RE,
    _FOLLOWUP_INHERITED_FIELDS,
    _LOOK_SOURCE_EXCLUDED_ZONES,
    _SCORE_THRESHOLD_RE,
    _SCORE_THRESHOLD_RE_BELOW,
    _SELECT_DESTINATION_PHRASES,
    _SELECT_POOL_ACTIONS,
    _SONOGO_SPLIT_RE,
    _add_heart_color_threshold,
    _add_or_card_types_if_needed,
    _add_score_threshold,
    _apply_card_property_filter,
    _apply_conditional_followup,
    _apply_or_select_criteria,
    _build_look_select_actions,
    _build_look_select_actions_inner,
    _build_look_select_with_followup,
    _build_or_destination_followup,
    _build_reveal_leg,
    _build_select_with_followup,
    _enrich_card_pool_filters,
    _enrich_from_text,
    _extract_select_card_filters,
    _fill_select_count_and_type,
    _look_action_for,
    _set_reveal_until_chosen_card,
    _split_cond_followup,
    _try_any_number_to_deck,
    _try_heart_select_reveal,
    _try_look_and_select,
    _try_reveal_until_chosen_card,
)
from parser_cascade_furthermore import (
    _furthermore_parts,
    _matches_furthermore,
    _matches_sequential_duration,
    _rest_to_discard_node,
    _set_furthermore,
    _set_reveal_until_live,
    _set_sequential_duration,
    _split_furthermore_depth0,
    _try_compound_select,
    _try_furthermore,
    _try_implicit_sequential,
    _try_reveal_until_live,
    _try_self_and_other,
    _try_sequential_duration,
)
from parser_cascade_sequential import (
    _SELECT_STATED_DESTINATIONS,
    _resolve_preceding_moved_condition,
    _select_move_step,
    _split_select_and_energy_payment,
    _try_choice,
    _try_conditional_sequential,
    _try_sequential,
)
from parser_cascade_result import (
    PLACEMENT_MARKERS,
    _SHI_SEQUENTIAL_MARKER,
    _TE_SEQUENTIAL_MARKER,
    _fix_placement_condition,
    _matches_shi_sequential,
    _matches_sou_shinakatta,
    _matches_te_sequential,
    _set_shi_sequential,
    _set_sou_shinakatta,
    _set_te_sequential,
    _split_shi_sequential,
    _split_te_sequential,
    _try_kore_niyori_result,
    _try_shi_sequential,
    _try_sou_shinakatta,
    _try_te_sequential,
    _try_unless_effect,
)
from parser_conditional_effects import (
    _matches_kore_niyori_cascade,
    _set_choice_per_unit_multiplier,
    _set_kore_niyori_cascade,
    _try_ability_activation,
    _try_baton_touch_effect,
    _try_conditional,
    _try_kore_niyori_cascade,
    _try_period_conditional,
)
from parser_cascade_tail import (
    _matches_both_discard_until,
    _rule_name,
    _set_blade_conversion,
    _set_blade_count_set,
    _set_blade_equal_gain,
    _set_blade_same_thing_gain,
    _set_both_discard_until,
    _set_cannot_play_fields,
    _set_global_modifier_fields,
    _set_grant_blade_heart_fields,
    _set_re_yell,
    _set_restriction_fields,
    _try_both_discard_until,
    _try_cannot_play,
    _try_duration_effect,
    _try_heart_choice,
    _try_optional_state_change_consequence,
    _try_play_baton_touch,
    _try_re_yell,
    _try_success_zone_score_ref,
    _try_two_step_zone_move,
)

def parse_action(*args, **kwargs):
    """Lazy delegate to parser.py's parse_action (X12 bind()
    elimination: resolves the circular import at call time)."""
    from parser import parse_action as _impl

    return _impl(*args, **kwargs)


def parse_condition(*args, **kwargs):
    """Lazy delegate to parser.py's parse_condition (X12)."""
    from parser import parse_condition as _impl

    return _impl(*args, **kwargs)


def parse_effect(*args, **kwargs):
    """Lazy delegate to parser.py's parse_effect (X12)."""
    from parser import parse_effect as _impl

    return _impl(*args, **kwargs)


# Conditional/alternative band moved verbatim to
# parser_cascade_conditional.py (A9/D74) and re-exported at the imports.
# Enrich/select/look band moved verbatim to parser_cascade_select.py
# (A9/D80) and re-exported at the imports. This file is now header +
# re-exports + bind only.


# Furthermore/sequential band moved verbatim to
# parser_cascade_furthermore.py (A9/D79) and re-exported at the imports.


# Conditional-sequential/choice band moved verbatim to
# parser_cascade_sequential.py (A9/D78) and re-exported at the imports.


# Generic conditional band moved verbatim to
# parser_conditional_effects.py (A9/D76); re-exported at the imports.
# Placement/result/unless/shi-te band moved verbatim to
# parser_cascade_result.py (A9/D77) and re-exported at the imports.


# Tail band (field setters + dispatch handlers) moved verbatim to
# parser_cascade_tail.py (A9/D74) and re-exported below at the imports.


