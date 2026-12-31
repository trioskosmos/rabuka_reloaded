#!/usr/bin/env python3
"""Audit which Rust tests produced C-parity traces and classify the rest.

The trace corpus is emitted by TestGame, so parser, bot, projection and pure
unit tests legitimately have no trace. This tool compares a cargo --list log
with the # test headers in a trace directory, then inspects each missing test
body to separate engine-relevant gaps from legitimate non-engine tests.

Usage:
  py -3 engine_c_wip/tools/trace_corpus_audit.py \
    --test-list C:/.../rust_test_list.log \
    --trace-dir C:/.../traces_cr1 \
    --json C:/.../trace_audit.json \
    --out C:/.../trace_audit.md
"""
from __future__ import annotations

import argparse
import collections
import importlib.util
import json
import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ENGINE = REPO / "engine"
INVENTORY = REPO / "cards" / "test_inventory.py"

SOURCE_RE = re.compile(r"^\s+Running\s+(.+?)\s+\(")
TEST_RE = re.compile(r"^(\S+): test$")
DIRECT_ENGINE_ACTION_RE = re.compile(
    r"\b(?:recalculate_constants|evaluate_success_zone_constant_abilities|"
    r"process_pending_auto_abilities|trigger_auto_abilities_for_player|trigger_auto_ability|"
    r"check_timing|advance_phase|record_action_boundary|resume_with_choice|"
    r"provide_choice_result|TurnEngine::|execute_main_phase_action)\b"
)
TRACED_ACTION_RE = re.compile(
    r"\b(?:play_to_stage|try_play_to_stage|activate_ability|try_activate_ability|"
    r"set_live_card|\.pass\s*\(|fire_trigger|fire_live_start|scan_autos_both|"
    r"drain_auto_ability_choices|advance_to_phase|select_option|select_indices|"
    r"select_generated|resume_with_choice|check_timing|advance_phase|"
    r"record_action_boundary|process_pending|trigger_auto_idx|recalculate_constants|"
    r"evaluate_success_zone_constant_abilities)\b"
)


def load_inventory():
    spec = importlib.util.spec_from_file_location("rb_test_inventory", INVENTORY)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load {INVENTORY}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def calls_any(body: str, names: set[str]) -> bool:
    return any(re.search(r"\b" + re.escape(name) + r"\s*\(", body) for name in names)


def closure(seeds: set[str], bodies: dict[str, str]) -> set[str]:
    result = set(seeds)
    changed = True
    while changed:
        changed = False
        for name, body in bodies.items():
            if name not in result and calls_any(body, result):
                result.add(name)
                changed = True
    return result


def parse_test_list(path: Path) -> tuple[dict[str, str], int]:
    tests: dict[str, str] = {}
    source = ""
    unresolved = 0
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        match = SOURCE_RE.match(line)
        if match:
            source = match.group(1).replace("\\", "/")
            if source.startswith("unittests "):
                source = source[len("unittests "):]
            continue
        match = TEST_RE.match(line)
        if match:
            if source:
                tests[match.group(1)] = source
            else:
                unresolved += 1
    return tests, unresolved


def scan_traces(trace_dir: Path) -> tuple[set[str], dict[str, int]]:
    traced: set[str] = set()
    stats = collections.Counter()
    for path in sorted(trace_dir.glob("*.trace")):
        stats["trace_files"] += 1
        if path.stem == "unknown":
            stats["unknown_trace_files"] += 1
        with path.open("r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                if line.startswith("# test "):
                    traced.add(line[7:].strip())
                    stats["test_headers"] += 1
                elif line.startswith("V 2"):
                    stats["testgame_blocks"] += 1
    return traced, dict(stats)


def support_profiles(inventory) -> tuple[set[str], set[str]]:
    scan_names: set[str] = set()
    creator_names: set[str] = set()
    for path in sorted((ENGINE / "tests" / "test_modules" / "support").rglob("*.rs")):
        text = path.read_text(encoding="utf-8", errors="replace")
        bodies = {
            name: body
            for name, body, _line, is_test in inventory.split_rust_fns(text, False)
            if not is_test
        }
        scan_names.update(closure(
            {name for name, body in bodies.items() if TRACED_ACTION_RE.search(body)},
            bodies,
        ))
        creator_names.update(closure(
            {name for name, body in bodies.items() if "TestGame::new" in body},
            bodies,
        ))
    return scan_names, creator_names


def build_body_index(
    tests: dict[str, str], inventory, support_scan: set[str], support_creators: set[str]
) -> dict[str, tuple[str, str, int, str]]:
    index: dict[str, tuple[str, str, int, str]] = {}

    def add_file(path: Path, source: str, aliases: list[str]) -> None:
        text = path.read_text(encoding="utf-8", errors="replace")
        bodies = {
            name: body
            for name, body, _line, is_test in inventory.split_rust_fns(text, False)
            if not is_test
        }
        local_scan = closure(
            {name for name, body in bodies.items() if TRACED_ACTION_RE.search(body)},
            bodies,
        )
        local_creators = closure(
            {name for name, body in bodies.items() if "TestGame::new" in body},
            bodies,
        )
        for name, body, line in inventory.split_test_fns(text):
            creates = ("TestGame::new" in body or calls_any(body, local_creators)
                       or calls_any(body, support_creators))
            driven = (TRACED_ACTION_RE.search(body) or calls_any(body, local_scan)
                      or calls_any(body, support_scan))
            kind = "testgame" if creates and driven else "direct" if driven else "none"
            for alias in aliases:
                key = f"{alias}::{name}" if alias else name
                index.setdefault(key, (source, body, line, kind))

    for source in sorted(set(tests.values())):
        path = ENGINE / source
        if path.is_file():
            add_file(path, source, [""])
    for tree in ("test_modules", "unit_tests"):
        for path in sorted((ENGINE / "tests" / tree).rglob("*.rs")):
            source = path.relative_to(ENGINE).as_posix()
            parts = path.relative_to(ENGINE / "tests").with_suffix("").parts
            if parts[-1] == "mod":
                parts = parts[:-1]
            prefix = "::".join(parts)
            aliases = [prefix]
            extracted = {"integration", "effects", "rules", "jidou", "characterization", "abilities", "perf"}
            if len(parts) > 2 and parts[0] == "test_modules" and parts[1] in extracted:
                category = parts[1]
                tail = "::".join(parts[2:])
                aliases.append(f"test_modules::{tail}")
                if category == "integration":
                    aliases.append(f"integration::{tail}")
            add_file(path, source, aliases)
    return index


def classify(test_name: str, source: str, body: str, drive_kind: str) -> tuple[str, str]:
    lowered = source.lower()
    name = test_name.lower()
    if name == "scenario_oracle" or name.endswith("::scenario_oracle"):
        return "out_of_scope_opt_in_harness", "scenario harness is a no-op unless RABUKA_SCENARIO is set"
    if drive_kind == "testgame" and re.search(r"\bthread::(?:spawn|scope)\b", body):
        return "unknown_worker_trace", "TestGame runs on an unnamed worker; trace is aggregated in unknown.trace"
    if "/unit_tests/bot_" in lowered or lowered.endswith("/llcg_bridge.rs"):
        return "out_of_scope_bot", "bot policy/bridge test; no game-engine trace expected"
    if "deck_index_table" in name or "baked_deck" in name or "parser" in lowered:
        return "out_of_scope_parser", "parser/deck-table test; no live engine transition"
    if "generate_possible_actions" in body and not re.search(
        r"\b(?:play_to_stage|try_play_to_stage|activate_ability|try_activate_ability|"
        r"set_live_card|\.pass\s*\(|fire_trigger|fire_live_start|scan_autos_both|"
        r"select_indices|resume_with_choice|check_timing|process_pending)\b",
        body,
    ):
        return "out_of_scope_direct_api", "legal-action projection test; phase advance is setup, not the assertion target"
    if drive_kind == "testgame":
        return "engine_gap_no_trace", "test body drives an engine transition but emitted no trace"
    if drive_kind == "direct" or DIRECT_ENGINE_ACTION_RE.search(body):
        return "out_of_scope_direct_api", "direct engine API unit test; no TestGame action trace by design"
    if "TestGame::new" in body:
        return "out_of_scope_projection", "TestGame is only a fixture/state inspector; no traced engine transition"
    if "/unit_tests/" in lowered:
        return "out_of_scope_unit", "pure unit test; no TestGame/engine transition"
    if "/characterization/" in lowered:
        return "out_of_scope_characterization", "characterization test; no traced engine transition"
    return "out_of_scope_non_engine", "no TestGame or recognized engine transition in test body"


def build_report(test_list: Path, trace_dir: Path) -> dict:
    inventory = load_inventory()
    tests, unresolved = parse_test_list(test_list)
    traced, trace_stats = scan_traces(trace_dir)
    support_scan, support_creators = support_profiles(inventory)
    bodies = build_body_index(tests, inventory, support_scan, support_creators)
    missing = []
    counts: collections.Counter[str] = collections.Counter()
    for test_name, source in sorted(tests.items()):
        if test_name in traced:
            continue
        resolved_source, body, line, drive_kind = bodies.get(
            test_name, (source, "", 0, "none")
        )
        category, reason = classify(test_name, resolved_source, body, drive_kind)
        counts[category] += 1
        missing.append({
            "test": test_name,
            "source": resolved_source,
            "line": line,
            "category": category,
            "reason": reason,
        })
    extras = sorted(traced - set(tests) - {"unknown"})
    return {
        "summary": {
            "listed_tests": len(tests),
            "traced_tests": len(traced & set(tests)),
            "missing_tests": len(missing),
            "extra_trace_tests": len(extras),
            "unresolved_list_lines": unresolved,
            "categories": dict(sorted(counts.items())),
            **trace_stats,
        },
        "missing": missing,
        "extra_trace_tests": extras,
    }


def write_markdown(report: dict, out: Path) -> None:
    summary = report["summary"]
    lines = [
        "# Rust trace corpus audit",
        "",
        f"- Listed Rust tests: **{summary['listed_tests']}**",
        f"- Tests with emitted traces: **{summary['traced_tests']}**",
        f"- Missing tests: **{summary['missing_tests']}**",
        f"- Trace files / TestGame blocks: **{summary.get('trace_files', 0)} / {summary.get('testgame_blocks', 0)}**",
        "",
        "## Missing-test classification",
        "",
        "| Category | Tests |",
        "|---|---:|",
    ]
    for category, count in summary["categories"].items():
        lines.append(f"| `{category}` | {count} |")
    lines += ["", "## Engine-relevant review queue", ""]
    review = [row for row in report["missing"]
              if row["category"] == "engine_gap_no_trace"]
    if not review:
        lines.append("None.")
    else:
        for row in review:
            lines.append(
                f"- `{row['test']}` — `{row['source']}:{row['line']}` "
                f"({row['category']}; {row['reason']})"
            )
    lines += ["", "## Out-of-scope tests", ""]
    for category in sorted(summary["categories"]):
        if category.startswith("out_of_scope_"):
            lines.append(f"### `{category}`")
            lines.append("")
            for row in report["missing"]:
                if row["category"] == category:
                    lines.append(f"- `{row['test']}` — `{row['source']}:{row['line']}`")
            lines.append("")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test-list", required=True, type=Path)
    parser.add_argument("--trace-dir", required=True, type=Path)
    parser.add_argument("--json", default="", type=Path)
    parser.add_argument("--out", default="", type=Path)
    parser.add_argument("--fail-on-engine-gaps", action="store_true")
    args = parser.parse_args()
    if not args.test_list.is_file():
        raise SystemExit(f"test list not found: {args.test_list}")
    if not args.trace_dir.is_dir():
        raise SystemExit(f"trace dir not found: {args.trace_dir}")
    report = build_report(args.test_list, args.trace_dir)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.out:
        write_markdown(report, args.out)
    print(json.dumps(report["summary"], ensure_ascii=False, indent=2))
    if args.out:
        print(f"wrote {args.out}")
    if args.json:
        print(f"wrote {args.json}")
    gaps = report["summary"]["categories"].get("engine_gap_no_trace", 0)
    return 1 if args.fail_on_engine_gaps and gaps else 0


if __name__ == "__main__":
    raise SystemExit(main())
