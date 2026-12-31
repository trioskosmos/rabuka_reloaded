"""Parser-owned condition route classification (§2.2).

The `Condition` enum has four families whose *evaluator* used to be chosen at
runtime by sniffing which sibling keys happened to be present
(`comparison_condition` -> five evaluators, `location_condition` -> three,
`resource_condition` -> two, `state_condition` -> three). The precedence rules
depend on details the printed clause does not repeat — e.g. `negation` means
property polarity on the plain-location path and double negation on the count
path, and a moved-card source forces the count path even for `no_blade_heart`.

The parser knows all of that when it builds the IR, so it classifies each
condition ONCE here and stamps `condition_route` onto the node. The engine then
dispatches on that typed discriminant (`engine/src/core/card/condition.rs::
ConditionRoute`) instead of re-deriving precedence from field presence.

The route is computed from the condition's own fields PLUS the enclosing
effect's position overlay for an effect-root condition (`effect.condition` /
`effect.activation_condition_parsed`): at evaluation time the engine overlays
`effect.filter().position` onto an unpositioned root condition, and that can
flip a comparison between `generic` / `highest_cost_on_stage` / `all_cost`.
Only the root receives the overlay; nested sub-conditions do not.

Wire strings are the `ConditionRoute` variant names; the Rust side is
`ConditionRoute::from_wire`. `engine/tests/test_modules/characterization/
condition_route_wire_consistency_test.rs` checks every decoded condition of the
four families carries a family-matching route.
"""

from __future__ import annotations

# Condition `type` spellings (serde renames + aliases) per route family.
COMPARISON_TYPES = frozenset({
    "comparison_condition",
    "both_condition",
    "all_cost_comparison_condition",
    "highest_cost_on_stage_condition",
})
LOCATION_TYPES = frozenset({
    "card_count_condition",
    "location_condition",
})
RESOURCE_TYPES = frozenset({
    "resource_condition",
    "card_blade_condition",
})
STATE_TYPES = frozenset({
    "state_condition",
    "energy_state_condition",
    "state_change_condition",
})

ROUTE_FAMILY = {
    **{t: "comparison" for t in COMPARISON_TYPES},
    **{t: "location" for t in LOCATION_TYPES},
    **{t: "resource" for t in RESOURCE_TYPES},
    **{t: "state" for t in STATE_TYPES},
}

COMPARISON_ROUTES = frozenset({
    "selected_stat_superlative",
    "blade_superlative",
    "both",
    "highest_cost_on_stage",
    "all_cost",
    "generic",
})
LOCATION_ROUTES = frozenset({"plain", "card_count", "multi_location"})
RESOURCE_ROUTES = frozenset({"resource", "card_blade"})
STATE_ROUTES = frozenset({"state_change", "energy_state", "stage_state"})

ROUTES_BY_FAMILY = {
    "comparison": COMPARISON_ROUTES,
    "location": LOCATION_ROUTES,
    "resource": RESOURCE_ROUTES,
    "state": STATE_ROUTES,
}

# Keys whose value is a Condition owned by an effect; those roots receive the
# effect's position overlay (`ConditionContext::with_effect_context`).
_EFFECT_CONDITION_KEYS = ("condition", "activation_condition_parsed")


def _trigger_event(cond: dict) -> dict:
    te = cond.get("trigger_event")
    return te if isinstance(te, dict) else {}


def _effective_source(cond: dict) -> str | None:
    """Mirror `Condition::get_source`: common field, then trigger_event."""
    src = cond.get("source")
    if isinstance(src, str):
        return src
    te_src = _trigger_event(cond).get("source")
    return te_src if isinstance(te_src, str) else None


def _effective_state(cond: dict, key: str) -> str | None:
    """Mirror `Condition::get_from_state` / `get_to_state`."""
    val = cond.get(key)
    if isinstance(val, str):
        return val
    te_val = _trigger_event(cond).get(key)
    return te_val if isinstance(te_val, str) else None


def _distinct_is_true(value) -> bool:
    """Mirror `DistinctInfo::is_distinct` (bool true, or non-empty non-'false' string)."""
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        return value != "false" and value != ""
    return False


def _comparison_route(cond: dict, has_position: bool) -> str:
    """Mirror the old `ConditionContext::comparison_route` precedence chain."""
    if cond.get("heart_greater_than_all") is True or cond.get("cost_greater_than_all") is True:
        return "selected_stat_superlative"
    if cond.get("blade_greater_than_all") is True:
        return "blade_superlative"
    if cond.get("values") is not None and cond.get("operator") is None:
        return "both"
    if (
        has_position
        and cond.get("count") is None
        and cond.get("position_compare") is None
        and cond.get("comparison_target") is None
    ):
        return "highest_cost_on_stage"
    if (
        cond.get("comparison_type") == "cost"
        and not has_position
        and cond.get("count") is None
        and cond.get("values") is None
        and cond.get("comparison_target") in (None, "self")
        and cond.get("all") is True
    ):
        return "all_cost"
    return "generic"


def _location_route(cond: dict) -> str:
    """Mirror the old `ConditionContext::location_route` precedence chain."""
    moved_source = _effective_source(cond) in ("preceding_moved", "previous_moved_cards")
    if cond.get("card_property") == "no_blade_heart" and not moved_source:
        return "plain"
    if cond.get("count") is not None or moved_source:
        if _distinct_is_true(cond.get("distinct")) and cond.get("locations") is not None:
            return "multi_location"
        return "card_count"
    return "plain"


def _resource_route(cond: dict) -> str:
    if cond.get("resource_type") is not None:
        return "resource"
    return "card_blade"


def _state_route(cond: dict) -> str:
    if (
        _effective_state(cond, "from_state") is not None
        or _effective_state(cond, "to_state") is not None
    ):
        return "state_change"
    if cond.get("energy_state") is not None:
        return "energy_state"
    return "stage_state"


def route_for_condition(cond: dict, overlay_position: bool = False) -> str | None:
    """Return the wire route string for a condition node, or None if not a route family."""
    ctype = cond.get("type")
    family = ROUTE_FAMILY.get(ctype) if isinstance(ctype, str) else None
    if family is None:
        return None
    if family == "comparison":
        # Mirror `ConditionContext::position`: own position wins; an appearance
        # node with `positions_characters` blocks the overlay; otherwise the
        # effect-root overlay supplies the effective position.
        if cond.get("position") is not None:
            has_position = True
        elif cond.get("positions_characters") is not None:
            has_position = False
        else:
            has_position = overlay_position
        return _comparison_route(cond, has_position)
    if family == "location":
        return _location_route(cond)
    if family == "resource":
        return _resource_route(cond)
    return _state_route(cond)


def _effect_overlays_condition(effect: dict) -> bool:
    """Mirror `ConditionEffectContext::from_effect` + `root_overlay`:
    an effect position is overlaid on its root condition unless the effect's
    position comparison (a target filter) blocks it.
    """
    return effect.get("position") is not None and effect.get("position_compare") is None


def _walk(node, overlay_position: bool = False) -> None:
    if isinstance(node, dict):
        ctype = node.get("type")
        is_condition = (
            isinstance(ctype, str)
            and ctype in ROUTE_FAMILY
            and "action" not in node
        )
        if is_condition:
            route = route_for_condition(node, overlay_position)
            if route is not None:
                node["condition_route"] = route
            # Nested sub-conditions never receive the root overlay.
            for key, value in node.items():
                if key == "trigger_event":
                    continue
                _walk(value, False)
            return
        # Non-condition node (an effect, a wrapper, a condition container).
        effect_overlay = _effect_overlays_condition(node)
        for key, value in node.items():
            if key == "trigger_event":
                continue
            if key in _EFFECT_CONDITION_KEYS:
                _walk(value, effect_overlay)
            else:
                _walk(value, False)
    elif isinstance(node, list):
        for item in node:
            _walk(item, False)


def stamp_condition_routes(ability: dict) -> None:
    """Stamp `condition_route` onto every route-family condition in one ability tree."""
    _walk(ability)


def missing_or_invalid_routes(node) -> list[str]:
    """Diagnostic walk: return descriptions of route-family conditions without a valid route."""
    issues: list[str] = []

    def visit(current) -> None:
        if isinstance(current, dict):
            ctype = current.get("type")
            family = ROUTE_FAMILY.get(ctype) if isinstance(ctype, str) else None
            if family is not None and "action" not in current:
                route = current.get("condition_route")
                if route not in ROUTES_BY_FAMILY[family]:
                    issues.append(f"{ctype}: condition_route={route!r}")
                for key, value in current.items():
                    if key != "trigger_event":
                        visit(value)
                return
            for key, value in current.items():
                if key != "trigger_event":
                    visit(value)
        elif isinstance(current, list):
            for item in current:
                visit(item)

    visit(node)
    return issues
