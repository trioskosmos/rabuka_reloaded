"""Compile-time `自動` (jidou) subscription compilation.

The parser owns which event families an auto ability subscribes to. It stamps
`subscriptions` and `multiplicity` onto each ability once in `abilities.json`,
so neither the Rust nor the C runtime re-derives event families from condition
field shape.

Wire shape (every `自動` ability):

    "subscriptions": [
      { "kind": "card_moved", "from": "discard", "to": "deck",
        "self_only": false },
      { "kind": "appeared", "role": "appeared" }
    ],
    "multiplicity": "once" | "per_match"

Non-`自動` abilities get neither field. `kind` names are the canonical
`EventKindTag` wire names, plus `state_invariant` for always-armed conditions
that have no discrete event. The bit layout and rule order below mirror
`engine/src/core/card/watch.rs` so the golden regeneration diff is auditable.
"""

from __future__ import annotations

# WatchMask / EventKindTag bit positions (engine/src/core/card/watch.rs,
# engine/src/core/game_state/events.rs).
PLACED_IN_SUCCESS_ZONE = 1 << 0
DECK_REFRESHED = 1 << 1
ZONE_CHANGE = 1 << 2
AREA_MOVED = 1 << 3
YELL_REVEALED = 1 << 4
BATON_TOUCH = 1 << 5
APPEARANCE = 1 << 6
ENERGY_PLACED = 1 << 7
STATE_CHANGED = 1 << 8
ABILITY_RESOLVED = 1 << 9
LIVE_SUCCESS = 1 << 10
STATE_INVARIANT = 1 << 11

# Canonical ZoneId::from_str -> ZoneId::to_str (engine/src/core/types.rs).
ZONE_ALIASES = {
    "stage": "stage", "ステージ": "stage", "center": "stage", "left": "stage",
    "left_side": "stage", "right": "stage", "right_side": "stage",
    "hand": "hand", "deck": "deck", "deck_top": "deck_top",
    "deck_bottom": "deck_bottom", "deck_top_or_bottom": "deck_top_or_bottom",
    "discard": "discard", "waitroom": "waitroom", "energy": "energy",
    "energy_zone": "energy_zone", "energy_deck": "energy_deck",
    "success_zone": "success_zone", "live_card_zone": "live_card_zone",
    "success_live_zone": "success_live_zone",
    "success_live_card_zone": "success_live_zone",
    "empty_area": "empty_area", "same_area": "same_area",
    "under_member": "under_member", "under": "under_member",
    "looked_at": "looked_at", "looked_at_remaining": "looked_at_remaining",
    "revealed_cards": "revealed_cards", "selected_cards": "selected_cards",
    "those_cards": "those_cards", "preceding_moved": "preceding_moved",
    "recently_moved": "recently_moved", "front": "front",
    "live_total": "live_total", "resolution": "resolution",
    "resolution_zone": "resolution", "exclusion_zone": "exclusion_zone",
}

# JSON condition `type` -> Condition::variant index (compile_abilities.py tags),
# -> the ConditionType that `Condition::condition_type()` reports.
VARIANT_FROM_TYPE = {
    "compound": 0, "or_condition": 0,
    "card_count_condition": 1, "location_condition": 1,
    "comparison_condition": 2, "both_condition": 2,
    "all_cost_comparison_condition": 2, "highest_cost_on_stage_condition": 2,
    "movement_condition": 3, "not_moved": 3, "has_moved": 3,
    "group_condition": 4, "appearance_condition": 5, "appearance": 5,
    "temporal_condition": 6, "state_condition": 7, "energy_state_condition": 7,
    "state_change_condition": 7, "resource_condition": 8,
    "card_blade_condition": 8, "ability_filter_condition": 9,
    "score_threshold_condition": 10, "choice_condition": 11,
    "position_change_condition": 11, "complex_condition": 12,
    "position_condition": 13, "opponent_choice_condition": 14,
    "opponent_live_success": 15, "no_excess_heart": 16,
    "otherwise_condition": 17, "action_success_condition": 17,
    "any_of_condition": 18, "all_revealed_match_heart_color": 19,
    "stage_members_share_heart_colour": 20, "custom": 21,
}

VARIANT_CONDITION_TYPE = {
    0: "compound", 1: "location_condition", 2: "comparison_condition",
    4: "group_condition", 5: "appearance_condition", 6: "temporal_condition",
    7: "state_condition", 8: "resource_condition",
    9: "ability_filter_condition", 10: "score_threshold_condition",
    11: "choice_condition", 12: "complex_condition",
    13: "position_condition", 14: "opponent_choice_condition",
    15: "opponent_live_success", 16: "no_excess_heart",
    17: "otherwise_condition", 18: "any_of_condition",
    19: "all_revealed_match_heart_color", 20: "stage_members_share_heart_colour",
    21: "custom",
}

# (bit, wire kind, optional subject role) in canonical EventKindTag order.
SUBSCRIPTION_KINDS = [
    (PLACED_IN_SUCCESS_ZONE, "placed_in_success_zone", None),
    (DECK_REFRESHED, "deck_refreshed", None),
    (ZONE_CHANGE, "card_moved", None),
    (AREA_MOVED, "area_moved", None),
    (YELL_REVEALED, "yell_revealed", "revealed"),
    (BATON_TOUCH, "baton_touch", None),
    (APPEARANCE, "appeared", "appeared"),
    (ENERGY_PLACED, "energy_placed", None),
    (STATE_CHANGED, "oriented", "oriented"),
    (ABILITY_RESOLVED, "ability_resolved", None),
    (LIVE_SUCCESS, "live_success", None),
    (STATE_INVARIANT, "state_invariant", None),
]


def _str_field(cond: dict, key: str) -> str | None:
    v = cond.get(key)
    return v if isinstance(v, str) else None


def _bool_field(cond: dict, key: str) -> bool | None:
    v = cond.get(key)
    return v if isinstance(v, bool) else None


def _te(cond: dict) -> dict:
    te = cond.get("trigger_event")
    if not isinstance(te, dict):
        return {}
    # Rust's TriggerEvent.event_type is spelled "type" in the wire JSON.
    if "event_type" not in te and isinstance(te.get("type"), str):
        return {**te, "event_type": te["type"]}
    return te


def _condition_type(cond: dict) -> str:
    variant = VARIANT_FROM_TYPE.get(_str_field(cond, "type"), 21)
    if variant == 3:
        movement = _str_field(cond, "movement")
        if movement is None or movement == "not_moved":
            return "not_moved"
        if movement == "has_moved":
            return "has_moved"
        return "movement_condition"
    return VARIANT_CONDITION_TYPE.get(variant, "custom")


def collect_condition_watch_mask(cond: dict) -> int:
    """Collect all watch bits in a `Condition` tree (Rust rules 1-11)."""
    mask = 0
    if _str_field(cond, "type") in ("compound", "or_condition"):
        children = cond.get("conditions")
        if isinstance(children, list):
            for child in children:
                if isinstance(child, dict):
                    mask |= collect_condition_watch_mask(child)

    ctype = _condition_type(cond)
    te = _te(cond)
    te_type = _str_field(te, "event_type")
    loc = _str_field(cond, "location")
    mov = _str_field(cond, "movement")

    # 1. Placed in success live card zone.
    if loc is not None and ZONE_ALIASES.get(loc) == "success_live_zone":
        return mask | PLACED_IN_SUCCESS_ZONE

    # 2. Owner's deck refreshed.
    if te_type == "deck_refresh":
        return mask | DECK_REFRESHED

    # 3. True state-based invariant.
    if (ctype == "group_condition" and _bool_field(cond, "negation")
            and _bool_field(cond, "exclude_self") and loc == "stage"):
        return mask | STATE_INVARIANT

    # 4. Yell revealed (or revealed cards moving by effect).
    locations = cond.get("locations")
    if mov == "moves" and loc == "revealed_cards":
        mask |= ZONE_CHANGE
    elif loc == "revealed_cards" or _bool_field(cond, "yell_trigger"):
        mask |= YELL_REVEALED

    # 5. Baton touch.
    if te_type == "baton_touch" or mov == "baton_touch":
        mask |= BATON_TOUCH

    # 6. Energy placed.
    if te_type == "energy_placed":
        mask |= ENERGY_PLACED

    # 7. Area move.
    if ((te_type == "area_move" and loc != "revealed_cards")
            or mov == "position_change"):
        mask |= AREA_MOVED

    # 8. State change (active <-> wait).
    if (ctype == "state_change_condition" or te_type == "state_change"
            or VARIANT_FROM_TYPE.get(_str_field(cond, "type")) == 7):
        mask |= STATE_CHANGED

    # 9. Appearance / debut count.
    if (ctype == "appearance_condition" or te_type == "appearance"
            or te_type == "temporal_count"
            or VARIANT_FROM_TYPE.get(_str_field(cond, "type")) == 5):
        mask |= APPEARANCE

    # 10. Live success.
    if mov == "live_success" or te_type == "live_success":
        mask |= LIVE_SUCCESS

    # 11. Zone change.
    if (te_type == "zone_change"
            or (isinstance(locations, list) and len(locations) >= 2)
            or _str_field(cond, "source") == "preceding_moved"
            or (loc == "live_card_zone" and mov == "moved")
            or (loc == "energy_zone" and mov == "moves"
                and te_type != "energy_placed")):
        mask |= ZONE_CHANGE

    return mask


def _zone_change_fields(cond: dict) -> dict:
    te = _te(cond)
    source = _str_field(cond, "source") or _str_field(te, "source")
    dest = _str_field(cond, "destination") or _str_field(te, "destination")
    locations = cond.get("locations")
    from_zone = source or (locations[0] if isinstance(locations, list) and locations else None)
    to_zone = dest or (locations[1] if isinstance(locations, list) and len(locations) > 1 else None)
    return {
        "from": ZONE_ALIASES.get(from_zone) if isinstance(from_zone, str) else None,
        "to": ZONE_ALIASES.get(to_zone) if isinstance(to_zone, str) else None,
        "self_only": bool(_bool_field(cond, "self_target")),
    }


def _multiplicity(ability: dict, cond: dict | None) -> str:
    """Classify how many queue instances one firing of this ability creates.

    `per_match` covers the shapes `trigger_instance_count` measures at runtime
    (state-change from/to transitions, batch counts, each_time per-card source).
    Everything else is `once`.
    """
    if not isinstance(cond, dict):
        return "once"
    variant = VARIANT_FROM_TYPE.get(_str_field(cond, "type"), 21)
    te = _te(cond)
    effect = ability.get("effect") if isinstance(ability.get("effect"), dict) else {}
    source = _str_field(cond, "source")
    each_time = effect.get("trigger_type") == "each_time"
    has_state_transition = any(
        _str_field(d, "from_state") or _str_field(d, "to_state")
        for d in (cond, te)
    )
    if variant == 7 and has_state_transition and not _bool_field(cond, "temporal"):
        return "per_match"
    if variant == 1 and (source == "preceding_moved"
                         or (each_time and source is not None and source != "preceding_moved")):
        return "per_match"
    return "once"


def classify_watch_tags(ability: dict) -> dict:
    """Return the parser-owned subscription fields for one ability dict.

    Non-auto abilities get no subscription fields. Every auto ability gets an
    explicit, non-empty `subscriptions` list and a `multiplicity` tag.
    """
    triggers = ability.get("triggers")
    if not isinstance(triggers, str) or triggers != "自動":
        return {}

    effect = ability.get("effect")
    cond = effect.get("condition") if isinstance(effect, dict) else None
    if not isinstance(cond, dict):
        mask = STATE_INVARIANT
    elif isinstance(effect, dict) and effect.get("watches_ability_resolution"):
        mask = ABILITY_RESOLVED
    else:
        mask = collect_condition_watch_mask(cond)

    subscriptions: list[dict] = []
    for bit, kind, role in SUBSCRIPTION_KINDS:
        if not (mask & bit):
            continue
        entry = {"kind": kind}
        if kind == "card_moved" and isinstance(cond, dict):
            entry.update(_zone_change_fields(cond))
        elif role is not None:
            entry["role"] = role
        subscriptions.append(entry)
    if not subscriptions:
        subscriptions.append({"kind": "state_invariant"})
    return {
        "subscriptions": subscriptions,
        "multiplicity": _multiplicity(ability, cond),
    }
