"""Parser-owned canonical energy placement shape (R9).

`place_energy_under_member` is one printed action covering five distinct
runtime shapes. `engine/src/ability/effects/energy.rs` and C's
`h_place_energy_under_member_impl` used to re-derive which branch applies by
sniffing `source` / `destination` / `state_change` strings on every execution.
The parser knows the clause when it builds the IR, so it stamps
`energy_place_shape` once on each `place_energy_under_member` effect; both
engines dispatch on that typed discriminant and fail closed on a missing or
unknown shape.

Wire strings are the `EnergyPlaceShape` variant names in
`engine/src/core/card/effect.rs`; C mirrors them through
`tools/gen_wire_schema.py` into `rb_energy_place_shape_from_str`.
"""

from __future__ import annotations

SHAPES = frozenset({
    "energy_deck_to_wait",
    "under_member_to_empty_area",
    "energy_deck_to_under_member",
    "under_member_select",
    "energy_zone_to_under_member",
})


def energy_place_shape(node: dict) -> str | None:
    """Return the canonical shape for a `place_energy_under_member` effect."""
    if node.get("action") != "place_energy_under_member":
        return None
    source = node.get("source")
    dest = node.get("destination")
    state_change = node.get("state_change")
    if (
        source == "energy_deck"
        and dest in ("energy_zone", "energy")
        and state_change == "wait"
    ):
        return "energy_deck_to_wait"
    if source == "under_member" and dest == "empty_area":
        return "under_member_to_empty_area"
    if source == "energy_deck":
        return "energy_deck_to_under_member"
    if source == "under_member":
        return "under_member_select"
    return "energy_zone_to_under_member"


def stamp_energy_place_shapes(ability: dict) -> None:
    """Stamp `energy_place_shape` onto every energy placement effect."""

    def visit(node) -> None:
        if isinstance(node, dict):
            shape = energy_place_shape(node)
            if shape is not None:
                node["energy_place_shape"] = shape
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(ability)


def missing_or_invalid_shapes(node) -> list[str]:
    """Diagnostic walk: energy placement effects without a valid stamped shape."""
    issues: list[str] = []

    def visit(current) -> None:
        if isinstance(current, dict):
            if current.get("action") == "place_energy_under_member":
                shape = current.get("energy_place_shape")
                if shape not in SHAPES:
                    issues.append(
                        f"place_energy_under_member source={current.get('source')!r} "
                        f"destination={current.get('destination')!r} "
                        f"state_change={current.get('state_change')!r} "
                        f"energy_place_shape={shape!r}"
                    )
            for value in current.values():
                visit(value)
        elif isinstance(current, list):
            for item in current:
                visit(item)

    visit(node)
    return issues
