#!/usr/bin/env python3
"""Build a mechanism-family board from a trace parity report.

The parity semantic report ranks (op, class, card, ability) tuples, which at
low divergence counts is a list of singletons -- a bad work queue.  This tool
re-groups the DIVERGED traces by the *shared mechanism* their first diff
points at (prompt/resume boundary, modifier windows, zone-transfer ledger,
reveal provenance, ...), and emits:

  <out>/families.json               full data (families -> buckets -> traces)
  <out>/trace_lists/<family>.txt    trace stems for run_rust_trace_parity.py --trace-list
  <doc>                             docs/DIVERGENCE_FAMILIES.md (ranked board)

Usage:
    py -3 engine_c_wip/tools/trace_family_board.py \
        --report C:/Users/trios/AppData/Local/Temp/rb_trace_parity/report_b5 \
        --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/report_b5/families \
        --doc docs/DIVERGENCE_FAMILIES.md
"""
from __future__ import annotations

import argparse
import collections
import json
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import trace_parity_analysis as tpa  # noqa: E402

FAMILY_ORDER = [
    "prompt_resume_boundary",
    "modifier_windows",
    "zone_transfer_ledger",
    "reveal_provenance",
    "energy_ledger",
    "phase_flow",
    "other",
]

FAMILY_DESC = {
    "prompt_resume_boundary": "PD/PF prompt choice, options or resume route differs (Rust choice/ + resolver)",
    "modifier_windows": "M heart/blade/need/score/cost modifier window lifecycle (Rust modifiers)",
    "zone_transfer_ledger": "zone membership/order/transfer ledger (Rust position_change_events + move)",
    "reveal_provenance": "REV revealed-card pool provenance/selection (Rust choice_reveal)",
    "energy_ledger": "E energy zone / resource ledger",
    "phase_flow": "PH phase transition / settlement",
    "other": "AR/CHECK/other state deltas not covered above",
}


def family_of(cls: str) -> str:
    if cls in ("prompt_mismatch", "prompt_options_mismatch"):
        return "prompt_resume_boundary"
    if cls.startswith("mod_"):
        return "modifier_windows"
    if cls.startswith("zone_transfer") or cls in (
        "zone_order_diff", "stage_mismatch", "under_cards_mismatch", "orientation_mismatch",
    ):
        return "zone_transfer_ledger"
    if cls == "reveal_mismatch":
        return "reveal_provenance"
    if cls == "energy_mismatch":
        return "energy_ledger"
    if cls == "phase_mismatch":
        return "phase_flow"
    return "other"


def normalize_symptom(details: list[str]) -> str:
    """Collapse card ids / choice indices so equal symptoms bucket together."""
    if not details:
        return "(no detail)"
    s = details[0]
    s = re.sub(r"\d+", "N", s)
    return s[:140]


def build(report_dir: Path) -> dict:
    summary = json.loads((report_dir / "summary.json").read_text(encoding="utf-8"))
    rows = summary.get("rows", [])
    diverged = [r for r in rows if r.get("status") == "DIVERGED"]
    families: dict[str, dict] = {}
    for r in diverged:
        blocks = [tpa.classify_block(b) for b in tpa.parse_diff_blocks(r.get("diffs", []))]
        first = blocks[0] if blocks else None
        op = first["op"] if first else "(no-diff-detail)"
        cls = first["primary_class"] if first else "no_diff_detail"
        details = first["details"] if first else []
        fam = family_of(cls)
        symptom = normalize_symptom(details)
        f = families.setdefault(fam, {
            "family": fam, "count": 0, "classes": collections.Counter(),
            "ops": collections.Counter(), "buckets": {}, "traces": [],
        })
        f["count"] += 1
        f["classes"][cls] += 1
        f["ops"][op] += 1
        f["traces"].append(Path(r["file"]).stem)
        bkey = f"{cls} | {symptom}"
        b = f["buckets"].setdefault(bkey, {
            "class": cls, "symptom": symptom, "count": 0, "ops": collections.Counter(),
            "tests": [], "handlers": tpa.suggest_handlers(op, cls, set()),
        })
        b["count"] += 1
        b["ops"][op] += 1
        b["tests"].append(r.get("test", Path(r["file"]).stem))
    out_fams = []
    for fam in FAMILY_ORDER:
        if fam not in families:
            continue
        f = families[fam]
        for b in f["buckets"].values():
            b["ops"] = dict(b["ops"].most_common())
        buckets = sorted(f["buckets"].values(), key=lambda b: (-b["count"], b["class"], b["symptom"]))
        out_fams.append({
            "family": fam,
            "description": FAMILY_DESC[fam],
            "count": f["count"],
            "classes": dict(f["classes"].most_common()),
            "ops": dict(f["ops"].most_common()),
            "handlers": [h for h, _ in collections.Counter(
                h for b in buckets for h in b["handlers"]).most_common(6)],
            "buckets": buckets,
            "traces": sorted(f["traces"]),
        })
    return {
        "generated_at": time.strftime("%Y-%m-%d %H:%M:%S"),
        "report": str(report_dir),
        "total_traces": len(rows),
        "diverged": len(diverged),
        "families": out_fams,
    }


def render_md(board: dict) -> str:
    lines = [
        "# Divergence family board",
        "",
        f"Generated {board['generated_at']} from `{board['report']}` "
        f"({board['total_traces']} traces, **{board['diverged']} DIVERGED**).",
        "",
        "Work queue: families ranked by shared mechanism, not by card. "
        "Only buckets/families touching >= 3 traces are eligible work items "
        "(master plan §1). Replay one family fast with:",
        "",
        "```",
        "py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo "
        "--trace-dir <traces_dir> --trace-list <out>/trace_lists/<family>.txt "
        "--out <report_dir> --threads 4",
        "```",
        "",
        "## Families (ranked)",
        "",
        "| Family | Traces | Share | Top classes | C handler hints |",
        "|---|---:|---:|---|---|",
    ]
    tot = max(1, board["diverged"])
    for f in board["families"]:
        classes = ", ".join(f"{k} ({v})" for k, v in list(f["classes"].items())[:4])
        lines.append(
            f"| `{f['family']}` | {f['count']} | {f['count'] / tot:.0%} | {classes} | "
            f"{', '.join(f['handlers'][:4])} |"
        )
    for f in board["families"]:
        lines += [
            "",
            f"## `{f['family']}` — {f['count']} traces",
            "",
            f"{f['description']}",
            "",
            f"- Ops: {', '.join(f'{k} ({v})' for k, v in f['ops'].items())}",
            f"- Trace list: `trace_lists/{f['family']}.txt`",
            "",
            "| # | Count | Class | Symptom | Ops | Handler hints | Tests |",
            "|---:|---:|---|---|---|---|---|",
        ]
        for i, b in enumerate(f["buckets"], 1):
            tests = "<br>".join(t.split("::")[-1] for t in b["tests"][:4])
            if len(b["tests"]) > 4:
                tests += f"<br>… +{len(b['tests']) - 4}"
            ops = ", ".join(f"{k} ({v})" for k, v in b["ops"].items())
            lines.append(
                f"| {i} | {b['count']} | `{b['class']}` | `{b['symptom']}` | {ops} | "
                f"{', '.join(b['handlers'][:3]) or '-'} | {tests} |"
            )
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--report", required=True, help="Parity report dir containing summary.json")
    ap.add_argument("--out", default="", help="Output dir (default: <report>/families)")
    ap.add_argument("--doc", default="", help="Markdown board path (default: <out>/DIVERGENCE_FAMILIES.md)")
    args = ap.parse_args()
    report_dir = Path(args.report)
    out_dir = Path(args.out) if args.out else report_dir / "families"
    out_dir.mkdir(parents=True, exist_ok=True)
    lists_dir = out_dir / "trace_lists"
    lists_dir.mkdir(exist_ok=True)
    board = build(report_dir)
    (out_dir / "families.json").write_text(
        json.dumps(board, indent=2, ensure_ascii=False), encoding="utf-8")
    for f in board["families"]:
        (lists_dir / f"{f['family']}.txt").write_text(
            "# traces for --trace-list\n" + "\n".join(f["traces"]) + "\n", encoding="utf-8")
    doc = Path(args.doc) if args.doc else out_dir / "DIVERGENCE_FAMILIES.md"
    doc.parent.mkdir(parents=True, exist_ok=True)
    doc.write_text(render_md(board), encoding="utf-8")
    print(f"board: {doc}")
    print(f"data:  {out_dir / 'families.json'}")
    for f in board["families"]:
        print(f"  {f['family']:<24} {f['count']:>3}  buckets={len(f['buckets'])}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
