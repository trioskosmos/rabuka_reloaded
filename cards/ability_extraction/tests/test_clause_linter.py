"""Regression tests for the Japanese-clause to IR linter.

Each test is a minimal synthetic ability shaped like the real corpus. The
point is that the linter must fire on the DROPPED field, not merely on the
presence of the Japanese phrase.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from clause_linter import lint_clauses
from _runner import run_module


def _ability(text: str, effect: dict, **top) -> dict:
    ability = {
        "full_text": text,
        "cards": ["TEST-001 | Test (ab#0)"],
        "is_null": False,
        "effect": effect,
    }
    ability.update(top)
    return ability


def _rules(ability: dict) -> set[str]:
    return {issue["rule"] for issue in lint_clauses([ability])}


def test_zone_change_requires_destination():
    ability = _ability(
        "このカードが控え室からライブカード置き場に置かれたとき",
        {
            "action": "modify_required_hearts",
            "condition": {
                "type": "card_count_condition",
                "trigger_event": {"type": "zone_change"},
                "source": "discard",
            },
        },
    )
    assert "zone_change_needs_source_and_destination" in _rules(ability)


def test_zone_change_with_both_fields_is_clean():
    ability = _ability(
        "このカードが控え室からライブカード置き場に置かれたとき",
        {
            "action": "modify_required_hearts",
            "condition": {
                "type": "card_count_condition",
                "trigger_event": {"type": "zone_change"},
                "source": "discard",
                "destination": "live_card_zone",
            },
        },
    )
    assert _rules(ability) == set()


def test_self_heart_total_requires_self_target():
    ability = _ability(
        "このカードの必要ハートに含まれるheart02が9以上の場合",
        {
            "action": "modify_score",
            "condition": {
                "type": "score_threshold_condition",
                "aggregate": "total",
                "heart_colors": ["heart02"],
                "count": 9,
            },
        },
    )
    assert "self_heart_total_needs_self_target" in _rules(ability)


def test_additional_yell_requires_perform_yell_add():
    ability = _ability(
        "追加で2枚エールを行う",
        {
            "action": "modify_yell_count",
            "operation": "add",
            "count": 2,
        },
    )
    assert "additional_yell_needs_perform_yell_add" in _rules(ability)


def test_repeat_yell_requires_perform_yell_replace():
    ability = _ability(
        "もう一度エールを行う",
        {"action": "perform_yell", "operation": "add", "count": 1},
    )
    assert "repeat_yell_needs_perform_yell_replace" in _rules(ability)


def test_turn_once_requires_use_limit():
    ability = _ability(
        "［ターン1回］カードを1枚引く",
        {"action": "draw_card", "count": 1},
    )
    assert "turn_once_needs_use_limit" in _rules(ability)


def test_up_to_requires_max():
    ability = _ability(
        "自分の控え室からカードを1枚まで手札に加える",
        {"action": "move_cards", "count": 1, "destination": "hand"},
    )
    assert "up_to_needs_max" in _rules(ability)


def test_other_than_self_requires_exclude_self():
    ability = _ability(
        "このメンバー以外のメンバー1人をウェイトにする",
        {"action": "change_state", "state_change": "wait", "count": 1},
    )
    assert "other_than_self_needs_exclude_self" in _rules(ability)


def test_live_end_requires_duration_on_modifier():
    ability = _ability(
        "ライブ終了時まで、ブレードを得る",
        {"action": "gain_resource", "resource": "blade", "count": 1},
    )
    assert "live_end_needs_duration" in _rules(ability)


def test_current_corpus_is_clean():
    corpus = Path(__file__).resolve().parents[2] / "abilities.json"
    data = json.loads(corpus.read_text(encoding="utf-8"))
    issues = lint_clauses(data["unique_abilities"])
    assert issues == [], "\n".join(
        f"[{issue['rule']}] {issue['card']}: {issue['detail']}"
        for issue in issues
    )


if __name__ == "__main__":
    raise SystemExit(run_module(globals()))
