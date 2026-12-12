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

import json
import re
from pathlib import Path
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


def _lint_score_comparison_location(ability: dict, nodes: list[dict]) -> list[dict]:
    # PL!HS-bp1-023-L ド！ド！ド！: 「ライブの合計スコアが相手より高く、かつ
    # 自分のステージに『蓮ノ空』のメンバーがいる場合」. The compound's group
    # leg donated `location: stage` to the score leg via sibling-context
    # propagation, so the engine summed STAGE scores (0 > 0 false) and the
    # printed ライブ成功時 never fired. A score total is a success-zone
    # aggregate, never a stage read: the one corpus-wide `location: stage`
    # score node was this card.
    issues = []
    for condition in _conditions(nodes):
        if (
            condition.get("comparison_type") == "score"
            and condition.get("location") == "stage"
        ):
            issues.append(
                _issue(
                    "score_comparison_must_not_carry_stage_location",
                    ability,
                    "comparison_type=score carries location=stage (score totals are success-zone aggregates); compound sibling propagation leaked the zone",
                )
            )
    return issues


RULES = (
    _lint_zone_change,
    _lint_self_heart_total,
    _lint_additional_yell,
    _lint_repeat_yell,
    _lint_turn_once,
    _lint_up_to,
    _lint_other_than_self,
    _lint_live_end,
    _lint_score_comparison_location,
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


# ---------------------------------------------------------------------------
# Reverse / residual keyword scan
# ---------------------------------------------------------------------------
# The forward rules above only catch phrases somebody already thought to
# write a rule for. Stay and Distortion were both discovered that way — but
# the NEXT parser drop will contain a qualifier nobody has written a rule for
# yet. This scan is the other direction: it flags a high-risk printed
# qualifier whose parsed IR has NO plausible field at all. "Plausible" is
# deliberately broad, so a benign phrasing that happens to be expressed by a
# differently named field does not flood the report. Anything still unmatched
# is either a real drop or a reviewed benign case, and the latter live in the
# baseline file. A NEW unmatched pair fails the parser gate.

RESIDUAL_EVIDENCE: dict[str, tuple[str, ...]] = {
    "以外": ('"exclude_self"', '"exclude_group_names"', '"negation"', '"except"', '"other_than"', '"different"'),
    "のみ": ('"only"', '"card_type"', '"location"', '"group_names"', '"restriction_type"', '"limit"'),
    "それぞれ": ('"per_unit"', '"multiple_targets"', '"each"', '"per_card"', '"unit"'),
    "異なる": ('"distinct"', '"different"', '"unit"', '"group_names"'),
    "代わり": ('"instead"', '"replace"', '"yell_source"', '"followup"', '"alternate"'),
    "一番上": ('"deck_top"', '"top"', '"position"', '"placement_order"'),
    "一番下": ('"deck_bottom"', '"bottom"', '"position"', '"placement_order"'),
    "倍": ('"multiplier"', '"double"', '"multiply"'),
    "同じ": ('"same"', '"group_names"', '"card_type"', '"matching"'),
    "このカードの": ('"self_target"', '"this_card"', '"source_card"'),
    "相手の": ('"opponent"', '"target_player"', '"opponent_id"', '"both"'),
}

BASELINE_PATH = Path(__file__).with_name("residual_keyword_baseline.json")


def residual_key(ability: dict, keyword: str) -> str:
    """Stable identity for a reviewed (ability, qualifier) pair."""
    return f"{_label(ability)}:{keyword}"


def residual_unmatched(unique_abilities: list[dict]) -> list[tuple[str, dict]]:
    """Every (key, ability) whose qualifier has no evidence field in the IR."""
    out: list[tuple[str, dict]] = []
    for ability in unique_abilities:
        if ability.get("is_null"):
            continue
        text = ability.get("full_text") or ""
        ir = json.dumps(
            {k: ability[k] for k in ("cost", "effect") if k in ability},
            ensure_ascii=False,
        )
        for keyword, evidence in RESIDUAL_EVIDENCE.items():
            if keyword in text and not any(token in ir for token in evidence):
                out.append((residual_key(ability, keyword), ability))
    return out


def lint_residual_keywords(
    unique_abilities: list[dict], baseline: set[str]
) -> list[dict]:
    """Flag NEW qualifier/IR mismatches; reviewed ones are in `baseline`."""
    issues = [
        _issue(
            "residual_keyword_unmatched",
            ability,
            f"「{key.rsplit(':', 1)[-1]}」 appears in full_text but no evidence field "
            "was emitted (review it, then add the key to the baseline if benign)",
        )
        for key, ability in residual_unmatched(unique_abilities)
        if key not in baseline
    ]
    return sorted(issues, key=lambda issue: (issue["rule"], issue["card"], issue["detail"]))


def load_baseline(path: Path = BASELINE_PATH) -> set[str]:
    doc = json.loads(Path(path).read_text(encoding="utf-8"))
    return set(doc["reviewed"])


def _residual_main() -> None:
    """Standalone inspector: `python clause_linter.py [--update-baseline]`."""
    import argparse
    import sys

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--abilities",
        type=Path,
        default=Path(__file__).parent.parent / "abilities.json",
    )
    parser.add_argument("--baseline", type=Path, default=BASELINE_PATH)
    parser.add_argument(
        "--update-baseline",
        action="store_true",
        help="rewrite the reviewed-exemption baseline from the current corpus",
    )
    args = parser.parse_args()
    abilities = json.loads(args.abilities.read_text(encoding="utf-8"))["unique_abilities"]
    if args.update_baseline:
        keys = sorted({key for key, _ in residual_unmatched(abilities)})
        args.baseline.write_text(
            json.dumps(
                {
                    "note": (
                        "Reviewed benign residual-qualifier matches. Each key is "
                        "<first print label>:<keyword>. Regenerate with "
                        "python cards/ability_extraction/clause_linter.py "
                        "--update-baseline after reviewing new entries."
                    ),
                    "reviewed": keys,
                },
                ensure_ascii=False,
                indent=2,
            )
            + "\n",
            encoding="utf-8",
            newline="\n",
        )
        print(f"Residual baseline written: {len(keys)} reviewed pairs")
        return
    issues = lint_residual_keywords(abilities, load_baseline(args.baseline))
    print(f"Residual keyword scan: {len(issues)} new unmatched pair(s)")
    for issue in issues:
        print(f"  [{issue['rule']}] {issue['card']}: {issue['detail']}")
        print(f"      {issue['text']}")
    raise SystemExit(1 if issues else 0)


if __name__ == "__main__":
    _residual_main()
