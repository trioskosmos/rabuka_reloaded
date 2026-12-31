"""Parser-owned per-unit counting mode (§5.2).

The three per-unit chains in the engine (gain, constant, draw —
`engine/src/ability/util/per_unit.rs`) used to re-derive which counting
branch applies by sniffing sibling fields in chain-specific precedence
orders: `per_unit_aggregate`, `per_unit_source`, raw `per_unit_type`
strings, `activated_this_turn`, plus the executing action and whether
the ability is a constant (常時) ability.

The parser knows all of that when it builds the IR, so it classifies
each per-unit effect ONCE here and stamps `per_unit_mode` onto the node.
The chains then dispatch on that typed discriminant
(`engine/src/core/card/effect.rs::PerUnitMode`) instead of re-deriving
precedence from field presence. Runtime-gated sub-branches stay in the
engine under their mode: `waitroom_discard_batch` still checks
`last_discard_count > 0 || recently_moved.is_some()` at evaluation time,
and `draw_member` still resolves changed-state vs group-filtered stage
counts from live state. The stamp selects the branch family; the
evaluators still read live state.

Chain selection is a function of the node alone, verified against the
corpus: aggregate/source discriminators that only one chain honours
occur only in that chain's context (e.g. `distinct_cost` only on
constant abilities, `previous_moved_cards` overrides only where the
gain chain reads them). Sequential wrappers take their mode from their
wrapper fields against the descendant leaf actions; a `discard` wrapper
is `discard_batch_tracked` under both the gain and draw chains, so the
heterogeneous draw+gain wrapper stamps unambiguously.

Wire strings are the `PerUnitMode` variant names; the Rust side is
`PerUnitMode::from_wire`. `engine/tests/test_modules/characterization/
per_unit_mode_wire_consistency_test.rs` checks every decoded per-unit
effect carries a mode.
"""

from __future__ import annotations

MODES = frozenset({
    "tally",
    "score_sum",
    "distinct_cost",
    "host_cost",
    "member_with_energy_under",
    "activated_this_turn",
    "revealed_filtered",
    "paid_energy",
    "discard_batch_this",
    "discard_batch_tracked",
    "waitroom_discard_batch",
    "energy_deck_moved",
    "this_cost_waited",
    "draw_member",
    "raw_multiplier",
})


def is_constant_trigger(triggers: str | None) -> bool:
    """True when the ability's trigger label names a constant ability."""
    if not triggers:
        return False
    return any("常時" in tok for tok in triggers.replace("、", ",").split(","))


def _descendant_actions(node) -> set[str]:
    actions: set[str] = set()

    def visit(current) -> None:
        if isinstance(current, dict):
            action = current.get("action")
            if isinstance(action, str) and action:
                actions.add(action)
            for value in current.values():
                visit(value)
        elif isinstance(current, list):
            for item in current:
                visit(item)

    visit(node)
    return actions


def _gain_mode(node: dict, effective: str | None, raw: str | None) -> str:
    """Mirror `resolve_gain_per_unit` precedence (static parts).

    Source overrides are applied LAST in the engine and replace the base
    result, so statically-winning overrides outrank the base branches
    here; the waitroom override is runtime-gated and keeps its own mode
    (the engine re-checks the gate under that mode).
    """
    if node.get("per_unit_source") == "previous_moved_cards":
        return "discard_batch_this"
    if raw == "discard":
        return "discard_batch_tracked"
    if raw in ("waitroom", "waitroom_card"):
        return "waitroom_discard_batch"
    if raw == "energy_deck":
        return "energy_deck_moved"
    if effective in ("member_with_energy_under", "energy_under_member"):
        return "member_with_energy_under"
    if node.get("activated_this_turn") is True:
        return "activated_this_turn"
    if node.get("per_unit_aggregate") == "score":
        return "score_sum"
    if effective == "revealed_cards":
        return "revealed_filtered"
    if effective == "paid_energy":
        return "paid_energy"
    return "tally"


def _draw_mode(node: dict, raw: str | None) -> str:
    """Mirror `resolve_draw_per_unit` precedence (static parts)."""
    if raw == "discard":
        return "discard_batch_tracked"
    if node.get("per_unit_source") == "this_cost_waited":
        return "this_cost_waited"
    if raw in ("member", "members"):
        return "draw_member"
    return "raw_multiplier"


def _constant_mode(node: dict, raw: str | None) -> str:
    """Mirror `resolve_constant_per_unit` precedence."""
    if raw == "cost":
        return "host_cost"
    aggregate = node.get("per_unit_aggregate")
    if aggregate == "distinct_cost":
        return "distinct_cost"
    if aggregate == "score":
        return "score_sum"
    return "tally"


def mode_for_effect(node: dict, constant: bool) -> str:
    """Return the wire per-unit mode for one effect node."""
    raw = node.get("per_unit_type")
    raw = raw if isinstance(raw, str) else None
    location = node.get("location")
    effective = location if isinstance(location, str) else raw
    if constant:
        return _constant_mode(node, raw)
    action = node.get("action")
    if action == "sequential":
        # A discard wrapper is discard_batch_tracked under both chains.
        if raw == "discard":
            return "discard_batch_tracked"
        descendants = _descendant_actions(node)
        if "gain_resource" in descendants:
            return _gain_mode(node, effective, raw)
        if "draw_card" in descendants:
            return _draw_mode(node, raw)
        return "tally"
    if action == "gain_resource":
        return _gain_mode(node, effective, raw)
    if action == "draw_card":
        return _draw_mode(node, raw)
    return "tally"


def stamp_per_unit_modes(ability: dict) -> None:
    """Stamp `per_unit_mode` onto every per-unit effect in one ability tree."""
    constant = is_constant_trigger(ability.get("triggers"))

    def visit(node) -> None:
        if isinstance(node, dict):
            if node.get("per_unit") is True:
                node["per_unit_mode"] = mode_for_effect(node, constant)
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for item in node:
                visit(item)

    visit(ability)


def missing_or_invalid_modes(node) -> list[str]:
    """Diagnostic walk: per-unit effects without a valid stamped mode."""
    issues: list[str] = []

    def visit(current) -> None:
        if isinstance(current, dict):
            if current.get("per_unit") is True:
                mode = current.get("per_unit_mode")
                if mode not in MODES:
                    issues.append(
                        f"action={current.get('action')!r} "
                        f"per_unit_type={current.get('per_unit_type')!r} "
                        f"per_unit_mode={mode!r}"
                    )
            for value in current.values():
                visit(value)
        elif isinstance(current, list):
            for item in current:
                visit(item)

    visit(node)
    return issues
