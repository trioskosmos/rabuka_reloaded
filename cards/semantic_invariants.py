#!/usr/bin/env python3
"""Structural invariants on the parsed corpus — the gate the wire-contract
checks cannot provide.

The wire-contract tests prove that every emitted NAME is executable; they cannot
see a shape that is perfectly well-named but semantically impossible (a
`sequential` with no legs, `values` narrowed by a scalar, a `conditional_on_result`
with no primary effect, a reveal with no count). Those are exactly the shapes
behind several defects fixed in this repo. This checker walks every effect, cost
and condition node and fails on any violation of the invariants below.

`SEMANTIC_BASELINE.json` may hold known violations (keyed by rule name and card),
but it must stay empty: a violation is a parser bug, not a documented gap.
"""
from __future__ import annotations

import argparse
import collections
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ABILITIES = ROOT / "abilities.json"
BASELINE = ROOT / "SEMANTIC_BASELINE.json"


def _has(node, key, value=None):
    if key not in node:
        return False
    return value is None or node[key] == value


def RULES():
    # (name, predicate on a dict node) -> True means VIOLATION.
    return {
        # A `values` ladder must not carry a scalar `count` that narrows it (D10).
        "values_with_count": lambda n: isinstance(n.get("values"), list) and n.get("count") is not None,
        # `set` on live_total is deliberately unimplemented in the engine (score.rs).
        "live_total_set": lambda n: n.get("action") == "modify_score"
        and n.get("target") == "live_total" and n.get("operation") == "set",
        "conditional_on_result_no_primary": lambda n: n.get("action") == "conditional_on_result"
        and not n.get("primary_effect"),
        "conditional_on_optional_no_action": lambda n: n.get("action") == "conditional_on_optional"
        and not n.get("optional_action"),
        "sequential_empty": lambda n: n.get("action") == "sequential" and not n.get("actions"),
        "compound_empty": lambda n: n.get("type") == "compound" and not n.get("conditions"),
        "reveal_zero_count": lambda n: n.get("action") == "reveal" and n.get("count") == 0
        and not n.get("all") and not n.get("any_number"),
        "move_zero_count": lambda n: n.get("action") == "move_cards" and n.get("count") == 0
        and not n.get("all") and not n.get("any_number"),
        # `cost_limit` needs an explicit operator everywhere EXCEPT a bare
        # appearance condition (「コストNのメンバーが登場したとき」), where the
        # engine's default `=` is the printed meaning.
        "cost_limit_without_operator": lambda n: n.get("cost_limit") is not None
        and n.get("cost_limit_operator") is None
        and n.get("type") != "appearance_condition",
        # Shapes that name an executable action but omit the operand the
        # decoder needs. Each was observed as a silent-regression mutation:
        # the default action still decoded, so the card simply did nothing.
        "reveal_without_count": lambda n: n.get("action") == "reveal"
        and n.get("count") is None
        and not n.get("all")
        and not n.get("any_number")
        and not n.get("self_cost")
        and not any(
            s in n.get("text", "") for s in ("すべて", "好きな枚数", "任意の枚数")
        ),
        "move_without_source_or_destination": lambda n: n.get("action") == "move_cards"
        and n.get("source") is None
        and n.get("destination") is None,
        "gain_resource_without_resource": lambda n: n.get("action") == "gain_resource"
        and n.get("resource") is None,
        "draw_zero_count": lambda n: n.get("action") == "draw_card" and n.get("count") == 0,
        "sequential_cost_empty": lambda n: n.get("action") == "sequential_cost"
        and not n.get("actions"),
        "compound_condition_empty": lambda n: n.get("type") == "compound"
        and not n.get("conditions"),
        # No separate "condition_values_with_count" here: the condition walk
        # below applies the same rules to `condition` nodes, so
        # `values_with_count` already covers them. A second identical
        # predicate double-counted every violation under two names.
    }


def violations(abilities):
    rules = RULES()
    found = []
    def walk(node, card):
        if isinstance(node, dict):
            for name, bad in rules.items():
                if bad(node):
                    found.append((name, card, node.get("text", "")))
            for v in node.values():
                walk(v, card)
        elif isinstance(node, list):
            for v in node:
                walk(v, card)
    for a in abilities:
        card = (a.get("cards") or ["?"])[0]
        # Conditions are executable nodes too: an empty compound or a values
        # ladder narrowed by a scalar silently evaluates to "no match" rather
        # than failing, so they belong under the same gate.
        for field in ("effect", "cost", "condition"):
            walk(a.get(field), card)
    return found


def self_test():
    """Each rule must actually fire on a node that violates it."""
    samples = {
        "values_with_count": {"values": [10, 20], "count": 10},
        "live_total_set": {"action": "modify_score", "target": "live_total", "operation": "set"},
        "conditional_on_result_no_primary": {"action": "conditional_on_result"},
        "conditional_on_optional_no_action": {"action": "conditional_on_optional"},
        "sequential_empty": {"action": "sequential", "actions": []},
        "compound_empty": {"type": "compound", "conditions": []},
        "reveal_zero_count": {"action": "reveal", "count": 0},
        "move_zero_count": {"action": "move_cards", "count": 0},
        "cost_limit_without_operator": {"cost_limit": 10, "type": "comparison_condition"},
        "reveal_without_count": {"action": "reveal", "source": "hand"},
        "move_without_source_or_destination": {"action": "move_cards"},
        "gain_resource_without_resource": {"action": "gain_resource"},
        "draw_zero_count": {"action": "draw_card", "count": 0},
        "sequential_cost_empty": {"action": "sequential_cost", "actions": []},
        "compound_condition_empty": {"type": "compound", "conditions": []},
    }
    rules = RULES()
    for name, sample in samples.items():
        if not rules[name](sample):
            raise AssertionError(f"rule {name} failed to detect its own violation")
    # The documented appearance-condition exception must NOT fire.
    if rules["cost_limit_without_operator"]({"cost_limit": 10, "type": "appearance_condition"}):
        raise AssertionError("bare コストN on an appearance condition is legitimate")
    print(f"self-test: {len(samples)} rules fire on their violations; exception holds")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--update-baseline", action="store_true")
    args = ap.parse_args()
    self_test()

    data = json.loads(ABILITIES.read_text(encoding="utf-8"))
    found = violations(data["unique_abilities"])
    baseline = json.loads(BASELINE.read_text(encoding="utf-8")) if BASELINE.exists() else {}
    fresh = [v for v in found if v[0] not in baseline or v[1] not in baseline[v[0]]]

    if args.update_baseline:
        grouped = collections.defaultdict(list)
        for name, card, _text in found:
            grouped[name].append(card)
        BASELINE.write_text(json.dumps(dict(grouped), ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(f"baseline updated: {len(found)} violations in {len(grouped)} rules")
        return 0

    counts = collections.Counter(v[0] for v in found)
    print(f"structural invariants: {len(RULES())} rules; violations={len(found)}; fresh={len(fresh)}")
    for name, n in sorted(counts.items()):
        print(f"  {name}: {n}")
    for name, card, text in fresh[:20]:
        print(f"  FRESH [{name}] {card}: {text[:120]}", file=sys.stderr)
    # The contract is "baseline must stay empty" — a violation is a parser bug,
    # not a documented gap. `--update-baseline` exists for local triage only;
    # leaving a non-empty file behind must fail every gate that runs this
    # checker, so a suppression cannot be merged silently.
    if baseline:
        print(
            f"  BASELINE IS NON-EMPTY ({sum(len(v) for v in baseline.values())} known "
            f"violations) — clear it; a violation is a parser bug, not a gap",
            file=sys.stderr,
        )
        return 1
    return 0 if not fresh else 1


if __name__ == "__main__":
    raise SystemExit(main())
