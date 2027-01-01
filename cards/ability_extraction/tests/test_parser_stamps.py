"""
tests/test_parser_stamps.py

Parser-owned route/mode stamping (§2.2 condition routes, §5.2 per-unit mode):
`parser_routes.py` and `parser_per_unit.py` replace the runtime field-shape
precedence chains in `ability/condition/routes.rs` and
`ability/util/per_unit.rs`. These tests pin the stamping on hand-built IR
trees — the parser knows the clause when it builds the IR, so the stamp must
cover every route-family condition / per-unit effect and the classifier must
agree with the old precedence on the documented cases.

Run: python cards/ability_extraction/tests/test_parser_stamps.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from parser_per_unit import (
    is_constant_trigger,
    missing_or_invalid_modes,
    mode_for_effect,
    stamp_per_unit_modes,
)
from parser_energy import (
    SHAPES,
    energy_place_shape,
    missing_or_invalid_shapes,
    stamp_energy_place_shapes,
)
from parser_routes import (
    missing_or_invalid_routes,
    route_for_condition,
    stamp_condition_routes,
)


# ── §2.2 condition routes ────────────────────────────────────────────────


def test_condition_routes_cover_all_four_families():
    assert route_for_condition({"type": "location_condition", "count": 1}) == "card_count"
    assert route_for_condition({"type": "location_condition"}) == "plain"
    assert route_for_condition({"type": "comparison_condition"}) == "generic"
    assert route_for_condition({"type": "resource_condition", "resource_type": "heart"}) == "resource"
    assert route_for_condition({"type": "state_condition"}) == "stage_state"
    # Not a route family -> no stamp.
    assert route_for_condition({"type": "group_condition"}) is None


def test_condition_route_overlay_flips_highest_cost_on_stage():
    node = {"type": "comparison_condition", "comparison_type": "cost"}
    assert route_for_condition(node, overlay_position=False) == "generic"
    assert route_for_condition(node, overlay_position=True) == "highest_cost_on_stage"


def test_condition_route_moved_source_forces_count_even_for_no_blade_heart():
    node = {
        "type": "location_condition",
        "card_property": "no_blade_heart",
        "source": "preceding_moved",
    }
    assert route_for_condition(node) == "card_count"
    plain = {"type": "location_condition", "card_property": "no_blade_heart"}
    assert route_for_condition(plain) == "plain"


def test_condition_route_stamp_walks_nested_conditions():
    ability = {
        "effect": {
            "action": "choice",
            "condition": {
                "type": "comparison_condition",
                "conditions": [
                    {"type": "location_condition", "count": 2},
                    {"type": "state_condition", "energy_state": "active"},
                ],
            },
        }
    }
    stamp_condition_routes(ability)
    cond = ability["effect"]["condition"]
    assert cond["condition_route"] == "generic"
    assert cond["conditions"][0]["condition_route"] == "card_count"
    assert cond["conditions"][1]["condition_route"] == "energy_state"
    assert missing_or_invalid_routes(ability) == []


# ── §5.2 per-unit modes ──────────────────────────────────────────────────


CONSTANT = "\u5e38\u6642"  # 常時


def test_per_unit_gain_modes_mirror_old_precedence():
    assert mode_for_effect(
        {"action": "gain_resource", "per_unit": True, "per_unit_type": "card"}, False
    ) == "tally"
    assert mode_for_effect(
        {"action": "gain_resource", "per_unit": True, "per_unit_aggregate": "score"}, False
    ) == "score_sum"
    assert mode_for_effect(
        {"action": "gain_resource", "per_unit": True, "per_unit_type": "revealed_cards"}, False
    ) == "revealed_filtered"
    assert mode_for_effect(
        {
            "action": "gain_resource",
            "per_unit": True,
            "per_unit_type": "discard",
            "per_unit_source": "previous_moved_cards",
        },
        False,
    ) == "discard_batch_this"
    assert mode_for_effect(
        {"action": "gain_resource", "per_unit": True, "per_unit_type": "discard"}, False
    ) == "discard_batch_tracked"


def test_per_unit_draw_and_constant_modes():
    assert mode_for_effect(
        {"action": "draw_card", "per_unit": True, "per_unit_type": "member"}, False
    ) == "draw_member"
    assert mode_for_effect(
        {
            "action": "draw_card",
            "per_unit": True,
            "per_unit_type": "member",
            "per_unit_source": "this_cost_waited",
        },
        False,
    ) == "this_cost_waited"
    assert mode_for_effect(
        {"action": "modify_cost", "per_unit": True, "per_unit_type": "cost"}, True
    ) == "host_cost"
    assert mode_for_effect(
        {"action": "gain_resource", "per_unit": True, "per_unit_aggregate": "distinct_cost"},
        True,
    ) == "distinct_cost"


def test_per_unit_stamp_walks_and_uses_constant_trigger():
    ability = {
        "triggers": CONSTANT,
        "effect": {
            "action": "sequential",
            "per_unit": True,
            "per_unit_type": "under_member",
            "per_unit_aggregate": "distinct_cost",
            "actions": [
                {"action": "modify_cost", "per_unit": True, "per_unit_type": "under_member"},
            ],
        },
    }
    stamp_per_unit_modes(ability)
    assert ability["effect"]["per_unit_mode"] == "distinct_cost"
    assert ability["effect"]["actions"][0]["per_unit_mode"] == "tally"
    assert missing_or_invalid_modes(ability) == []
    assert is_constant_trigger("live_start, " + CONSTANT)
    assert not is_constant_trigger("debut")


def test_per_unit_unstamped_node_is_reported():
    ability = {"resolved": [{"action": "gain_resource", "per_unit": True}]}
    issues = missing_or_invalid_modes(ability)
    assert len(issues) == 1 and "per_unit_mode=None" in issues[0]


# ── R9 canonical energy placement shapes ────────────────────────────────


def test_energy_place_shape_classifies_all_five_shapes():
    assert energy_place_shape({
        "action": "place_energy_under_member",
        "source": "energy_deck",
        "destination": "energy_zone",
        "state_change": "wait",
    }) == "energy_deck_to_wait"
    assert energy_place_shape({
        "action": "place_energy_under_member",
        "source": "under_member",
        "destination": "empty_area",
    }) == "under_member_to_empty_area"
    assert energy_place_shape({
        "action": "place_energy_under_member",
        "source": "energy_deck",
        "destination": "under_member",
    }) == "energy_deck_to_under_member"
    assert energy_place_shape({
        "action": "place_energy_under_member",
        "source": "under_member",
        "destination": "discard",
    }) == "under_member_select"
    assert energy_place_shape({
        "action": "place_energy_under_member",
        "source": "energy_zone",
        "destination": "under_member",
    }) == "energy_zone_to_under_member"
    # Other actions carry no energy shape.
    assert energy_place_shape({"action": "draw_card"}) is None


def test_energy_place_stamp_walks_and_gate_reports_missing():
    ability = {
        "effect": {
            "action": "sequential",
            "actions": [
                {"action": "place_energy_under_member", "source": "energy_deck",
                 "destination": "energy_zone", "state_change": "wait"},
                {"action": "place_energy_under_member", "source": "energy_zone",
                 "destination": "under_member"},
            ],
        }
    }
    stamp_energy_place_shapes(ability)
    shapes = [a["energy_place_shape"] for a in ability["effect"]["actions"]]
    assert shapes == ["energy_deck_to_wait", "energy_zone_to_under_member"]
    assert set(shapes) <= SHAPES
    assert missing_or_invalid_shapes(ability) == []
    ability["effect"]["actions"][1].pop("energy_place_shape")
    issues = missing_or_invalid_shapes(ability)
    assert len(issues) == 1 and "energy_place_shape=None" in issues[0]


if __name__ == "__main__":
    from _runner import run_module

    run_module(globals())
