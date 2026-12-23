"""JSON key -> Rust accessor fragment, shared by the field-coverage scripts.

`audit_field_coverage.py` and `archive/rank_field_gaps.py` are the same idea:
map a key in an ability's cost/effect JSON to the accessor a test would read it
through, then count a key as asserted when the raw key name or its accessor
appears in a test file. They used to carry separate copies of this map and the
copies had already diverged (`discard_remaining` / `cost_limit_operator` were
only in one, `stage_select_intent` / `post_debut` only in the other), so a field
the audit called "never asserted" could be silently considered asserted by the
ranking, purely because of which copy was edited.

One map, here. A key with no entry is matched by its own name (see the
consumers' `ACCESSOR.get(k, k)`), so only keys needing a different fragment
belong in this table.
"""

ACCESSOR = {
    "distinct": "distinct_any",
    "state_change": "state_change_any",
    "any_number": "any_number_any",
    "cost_limit": "cost_limit_any",
    "group_names": "group_names_any",
    "card_names": "card_names_any",
    "exclude_group_names": "exclude_group_names_any",
    "per_unit": "per_unit_any",
    "source": "source",
    "destination": "destination",
    "target": "target",
    "operation": "operation_any",
    "value": "value_any",
    "duration": "duration_any",
    "cost_total": "cost_total",
    "characters": "characters_any",
    "self_cost": "self_cost_any",
    "self_target": "self_target",
    "all": "all_any",
    "max": "max",
    "optional": "optional",
    "position": "position",
    "unit": "unit",
    "type": "type",
    "text": "text",
    "count": "count",
    "card_type": "card_type_any",
    "kind": "kind",
    "location": "location",
    "all_members": "all_members",
    "per_group": "per_group",
    "per_group_count": "per_group_count",
    "alternative_count_type": "alternative_count_type_any",
    "same_unit_name": "same_unit_name_any",
    "count_from": "count_from",
    "condition": "condition",
    "choice_condition": "choice_condition",
    "trigger_event": "get_trigger_event",
    "state": "state_any",
    # The real accessor (core/card/effect.rs) - the rank script had it, the
    # audit did not, so the audit reported these as never asserted.
    "discard_remaining": "discard_remaining_any",
    "cost_limit_operator": "cost_limit_operator_any",
    # The real field name. `stage_select` (the old fragment) can never match
    # `stage_select_intent` because `_` is a word character, so `\bstage_select\b`
    # does not match it.
    "stage_select_intent": "stage_select_intent",
    # Currently absent from both the corpus and the engine; kept so a
    # reappearing field is still checked under the same name.
    "post_debut": "post_debut",
    "alternative_condition": "alternative_condition",
    "choice_type": "choice_type_any",
    "choice_options": "choice_options_any",
    "options": "options_any",
}
