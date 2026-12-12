"""Validation tables + structural validators extracted from parser.py (P3).

Leaf module: imports nothing from parser, so parser can import it at the
top with the other sibling modules. Behaviour is verbatim from the former
parser.py block (regen-hash identical after the move).
"""

# Required field validators per action type.
# Only list fields the engine cannot default: count falls back to
# count_or(1)/dynamic_count/all paths, and modify_required_hearts reads
# value_or_count (value OR count), so requiring "count" there was a false
# positive that drowned the real signals.
_VALIDATORS = {
    "gain_resource": {"required": ["resource"]},
    "move_cards": {"required": ["source", "destination"]},
    "modify_score": {"required": ["operation", "value"]},
    "modify_required_hearts": {"required": ["heart_colors"]},
    "change_state": {"required": ["state_change"]},
}

# Known action names that the Rust engine and bytecode compiler accept.
# Anything not in this set will trigger a warning during extraction.
_KNOWN_ACTIONS = {
    "activate_ability",
    "change_state",
    "choose_target_player",
    "conditional_on_optional",
    "replacement_appear_wait",
    "count_as_multiple",
    "conditional_on_result",
    "discard_until_count",
    "do_nothing",
    "draw_card",
    "draw_until_count",
    "gain_ability",
    "gain_ability_from_source",
    "gain_resource",
    # ver.1.09 (PL!-bp8-023 Snow halation): ActionType::GrantBladeHeart is
    # implemented by execute_grant_blade_heart / dispatch.rs; leaving it out of
    # the whitelist made every extraction print a spurious "Unknown action type".
    "grant_blade_heart",
    "invalidate_ability",
    "look_at",
    "modify_cost",
    "modify_required_hearts",
    "modify_required_hearts_global",
    "modify_score",
    "modify_yell_count",
    "modify_yell_source",
    "move_cards",
    "pay_energy",
    "perform_yell",
    "place_energy_under_member",
    "play_baton_touch",
    "position_change",
    "re_yell",
    "reduce_live_card_set_limit",
    "repeat_procedure",
    "restriction",
    "reveal",
    "reveal_until_live_card",
    "select",
    "select_cards",
    "select_number",
    "set_blade_count",
    "set_blade_type",
    "set_card_identity",
    "set_heart_type",
    "transform_heart_colors",
    "specify_heart_color",
    "suppress_ability_trigger",
    "conditional_alternative",
    # Compound / structural types
    "sequential",
    "choice",
    "look_and_select",
    # Legacy / alias names accepted by the engine
    "draw",
    "look",
    "reveal_effect",
    "modify_required_hearts_success",
    "set_cost",
    "set_cost_to_use",
    "activation_cost",
    "activation_restriction",
    "all_blade_timing",
    "shuffle",
    "custom",
    # Special / internal
    "conditional_optional",
    "set_card_identity_all_regions",
}

# Known condition types that the Rust engine and bytecode compiler accept.
_KNOWN_CONDITIONS = {
    "card_count_condition",
    "location_condition",
    "comparison_condition",
    "group_condition",
    "movement_condition",
    "temporal_condition",
    "appearance_condition",
    "state_condition",
    "energy_state_condition",
    "position_condition",
    "or_condition",
    "and_condition",
    "end_condition",
    "highest_cost_on_stage_condition",
    "state_change_condition",
    "card_blade_condition",
    "all_cost_comparison_condition",
    "ability_filter_condition",
    "has_moved",
    "not_moved",
    "opponent_live_success",
    "no_excess_heart",
    # Compound / structural
    "compound",
    "or_condition",
    # Legacy / alias names
    "both_condition",
    "complex_condition",
    "otherwise_condition",
    "action_success_condition",
    "revealed_condition",
    "member_state",
    "zone_placement_condition",
    "position_change_condition",
    "opponent_choice_condition",
    "any_of_condition",
    "all_revealed_match_heart_color",
    "stage_members_share_heart_colour",
    "score_threshold_condition",
    "choice_condition",
}


def _validate_condition_types(cond, context=""):
    """Recursively validate condition types."""
    if not isinstance(cond, dict):
        return
    ctype = cond.get("type", "")
    if not ctype or ctype not in _KNOWN_CONDITIONS:
        raise ValueError(
            f"Unsupported condition type {ctype!r} in {context or '(root)'}"
        )
    for key in ("cause", "condition"):
        nested = cond.get(key)
        if nested is not None:
            if isinstance(nested, list):
                for sub in nested:
                    _validate_condition_types(sub, context)
            else:
                _validate_condition_types(nested, context)
    for sub in cond.get("conditions", []):
        _validate_condition_types(sub, context)


def _validate_effect(eff, context=""):
    """Check required fields, known action names, and condition types. Non-fatal warnings."""
    import logging

    _log = logging.getLogger("parser")
    if not isinstance(eff, dict):
        return
    action = eff.get("action", eff.get("type", ""))
    if action and action not in _KNOWN_ACTIONS:
        _log.warning("Unknown action type '%s' in %s", action, context or "(root)")

    rules = _VALIDATORS.get(action)
    if rules:
        for field in rules["required"]:
            if field not in eff or eff[field] is None:
                _log.warning(
                    "Action '%s' missing required field '%s' in %s",
                    action,
                    field,
                    context or "(root)",
                )

    cond = eff.get("condition")
    if cond is not None:
        _validate_condition_types(cond, context)
    # Also check alternative_condition, choice_condition
    for cond_key in (
        "alternative_condition",
        "choice_condition",
        "result_condition",
        "activation_condition_parsed",
    ):
        sub_cond = eff.get(cond_key)
        if isinstance(sub_cond, dict):
            _validate_condition_types(sub_cond, context)

    for sub_key in (
        "actions",
        "options",
        "primary_effect",
        "followup_action",
        "optional_action",
        "conditional_action",
        "look_action",
        "select_action",
        "opponent_action",
    ):
        sub = eff.get(sub_key)
        if isinstance(sub, dict):
            _validate_effect(sub, context)
        elif isinstance(sub, list):
            for item in sub:
                _validate_effect(item, context)
