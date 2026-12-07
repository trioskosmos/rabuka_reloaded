"""Japanese-clause to IR field linter.

The extractor's existing checks answer "is every emitted JSON key known to the
Rust decoder?". They cannot see a clause that was DROPPED before a key was
emitted. Stay (`控え室からライブカード置き場に置かれたとき`) and Distortion
(`このカードの必要ハート…`) both shipped because the text constrained the
engine and the IR did not.

This module is the other direction: a small set of high-signal printed phrases
that MUST leave a specific field in the IR. It is deliberately not a general
Japanese parser. Every rule here exists because a real defect slipped through
the old gate, and each new parser drop should add exactly one rule.

Run from `extract_card_abilities.py`; `lint_clauses` returns a list of issues
and any non-empty result is a hard failure.
"""

from __future__ import annotations

import re
from typing import Any, Iterable


def _walk(node: Any) -> Iterable[dict]:
    if isinstance(node, dict):
        yield node
        for value in node.values():
            yield from _walk(value)
    elif isinstance(node, list):
        for item in node:
            yield from _walk(item)


def _ability_nodes(ability: dict) -> list[dict]:
    """Every dict in the cost and effect trees."""
    nodes: list[dict] = []
    for key in ("cost", "effect"):
        value = ability.get(key)
        if isinstance(value, dict):
            nodes.extend(_walk(value))
    return nodes


def _conditions(nodes: list[dict]) -> list[dict]:
    return [
        node
        for node in nodes
        if isinstance(node.get("type"), str)
        and node["type"].endswith("_condition")
    ]


def _actions(nodes: list[dict]) -> list[dict]:
    return [node for node in nodes if isinstance(node.get("action"), str)]


def _label(ability: dict) -> str:
    cards = ability.get("cards") or ["<unknown>"]
    return str(cards[0])


def _issue(rule: str, ability: dict, detail: str) -> dict:
    return {
        "rule": rule,
        "card": _label(ability),
        "detail": detail,
        "text": (ability.get("full_text") or "")[:240],
    }


ZONE_CHANGE_RE = re.compile(r"から.+?に(?:置かれ|加えられ|加わる|移され|送られ)")
SELF_HEART_TOTAL_RE = re.compile(r"このカードの必要ハート")
ADDITIONAL_YELL_RE = re.compile(r"追加で.{0,24}エール|エール.{0,24}追加で")
REPEAT_YELL_RE = re.compile(r"もう一度エール")
TURN_ONCE_RE = re.compile(r"ターン\s*1\s*回")
UP_TO_RE = re.compile(r"(\d+)枚まで")
OTHER_THAN_SELF_RE = re.compile(r"このメンバー以外")
LIVE_END_RE = re.compile(r"ライブ終了時まで")


def _lint_zone_change(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not ZONE_CHANGE_RE.search(text):
        return []
    issues = []
    for condition in _conditions(nodes):
        trigger = condition.get("trigger_event") or {}
        if trigger.get("type") != "zone_change":
            continue
        missing = [
            field
            for field in ("source", "destination")
            if not condition.get(field)
        ]
        if missing:
            issues.append(
                _issue(
                    "zone_change_needs_source_and_destination",
                    ability,
                    f"zone_change condition is missing {', '.join(missing)}",
                )
            )
    return issues


def _lint_self_heart_total(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not SELF_HEART_TOTAL_RE.search(text):
        return []
    issues = []
    for condition in _conditions(nodes):
        if condition.get("aggregate") != "total":
            continue
        if not condition.get("heart_colors"):
            continue
        if condition.get("self_target") is not True:
            issues.append(
                _issue(
                    "self_heart_total_needs_self_target",
                    ability,
                    "「このカードの必要ハート」 total condition has no self_target",
                )
            )
    return issues


def _lint_additional_yell(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not ADDITIONAL_YELL_RE.search(text):
        return []
    actions = _actions(nodes)
    if any(
        action.get("action") == "perform_yell"
        and action.get("operation") == "add"
        for action in actions
    ):
        return []
    return [
        _issue(
            "additional_yell_needs_perform_yell_add",
            ability,
            "「追加で…エール」 did not compile to perform_yell/operation=add",
        )
    ]


def _lint_repeat_yell(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not REPEAT_YELL_RE.search(text):
        return []
    actions = _actions(nodes)
    if any(
        action.get("action") == "perform_yell"
        and action.get("operation") == "replace"
        for action in actions
    ):
        return []
    return [
        _issue(
            "repeat_yell_needs_perform_yell_replace",
            ability,
            "「もう一度エール」 did not compile to perform_yell/operation=replace",
        )
    ]


def _lint_turn_once(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not TURN_ONCE_RE.search(text):
        return []
    if ability.get("use_limit") == 1:
        return []
    return [
        _issue(
            "turn_once_needs_use_limit",
            ability,
            f"「ターン1回」 parsed with use_limit={ability.get('use_limit')!r}",
        )
    ]


def _lint_up_to(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not UP_TO_RE.search(text):
        return []
    actions = _actions(nodes)
    # `max` is the cap; optionality is a separate printed qualifier and is not
    # implied by 「まで」 (e.g. a mandatory "choose up to one of each" pair).
    if any(action.get("max") is True for action in actions):
        return []
    return [
        _issue(
            "up_to_needs_max",
            ability,
            "「N枚まで」 has no action carrying max=true",
        )
    ]


def _lint_other_than_self(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not OTHER_THAN_SELF_RE.search(text):
        return []
    # The flag can live on the action (a target) or on the condition (a stage
    # count), so scan both trees.
    if any(node.get("exclude_self") is True for node in nodes):
        return []
    return [
        _issue(
            "other_than_self_needs_exclude_self",
            ability,
            "「このメンバー以外」 has no node carrying exclude_self=true",
        )
    ]


_DURATION_BEARING_ACTIONS = {
    "gain_resource",
    "gain_ability",
    "modify_score",
    "modify_required_hearts",
    "set_blade_count",
    "set_blade_type",
}


def _lint_live_end(ability: dict, nodes: list[dict]) -> list[dict]:
    text = ability.get("full_text") or ""
    if not LIVE_END_RE.search(text):
        return []
    actions = _actions(nodes)
    # Only the actions that actually model a live-scoped modifier carry a
    # duration. A restriction or a look_and_select can mention the phrase in
    # its own text without being duration-scoped, so those are not evidence of
    # a dropped duration.
    if not any(action.get("action") in _DURATION_BEARING_ACTIONS for action in actions):
        return []
    if any(action.get("duration") == "live_end" for action in actions):
        return []
    return [
        _issue(
            "live_end_needs_duration",
            ability,
            "「ライブ終了時まで」 has no action carrying duration=live_end",
        )
    ]


RULES = (
    _lint_zone_change,
    _lint_self_heart_total,
    _lint_additional_yell,
    _lint_repeat_yell,
    _lint_turn_once,
    _lint_up_to,
    _lint_other_than_self,
    _lint_live_end,
)


def lint_clauses(unique_abilities: list[dict]) -> list[dict]:
    """Return every clause-to-IR mismatch, sorted for stable CI output."""
    issues: list[dict] = []
    for ability in unique_abilities:
        if ability.get("is_null"):
            continue
        nodes = _ability_nodes(ability)
        if not nodes:
            continue
        for rule in RULES:
            issues.extend(rule(ability, nodes))
    return sorted(issues, key=lambda issue: (issue["rule"], issue["card"]))
