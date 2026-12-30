#!/usr/bin/env python3
"""Group every DIVERGED trace by its *missing block*, not by card or symptom.

Per-ability lists are a symptom map: at ~100 divergences the same ability
rarely fails twice.  This tool attributes each diverged trace's first diff to
an ability, reads that ability's AST shape (trigger / effect actions /
condition types) and groups traces by

    (diff class, normalized symptom, trigger, effect actions, condition types)

so each row is one shared C mechanism to fix, ranked by trace count.

Usage:
    py -3 engine_c_wip/tools/trace_missing_blocks.py \
        --report C:/.../report_b8 --doc docs/MISSING_BLOCKS.md
"""
from __future__ import annotations

import argparse
import collections
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import trace_parity_analysis as tpa  # noqa: E402


def _walk_actions(node, out: list[str]) -> None:
    if isinstance(node, dict):
        a = node.get("action")
        if isinstance(a, str) and a and a not in out:
            out.append(a)
        for k in ("actions", "followup_action", "select_action", "look_action", "cost_action"):
            v = node.get(k)
            if isinstance(v, list):
                for x in v:
                    _walk_actions(x, out)
            elif isinstance(v, dict):
                _walk_actions(v, out)
        for v in node.values():
            if isinstance(v, (dict, list)):
                _walk_actions(v, out)
    elif isinstance(node, list):
        for x in node:
            _walk_actions(x, out)


def _walk_cond_types(node, out: list[str]) -> None:
    if isinstance(node, dict):
        t = node.get("type")
        if isinstance(t, str) and t and t not in out:
            out.append(t)
        for v in node.values():
            if isinstance(v, (dict, list)):
                _walk_cond_types(v, out)
    elif isinstance(node, list):
        for x in node:
            _walk_cond_types(x, out)


def ability_shape(corpus: tpa.AbilityCorpus, cn: str | None, ab: int | None) -> dict:
    u = corpus.ast_for(cn, ab) if cn else None
    if not u:
        return {"trigger": "-", "actions": (), "conds": ()}
    trig = u.get("triggers") or u.get("trigger") or "-"
    if isinstance(trig, list):
        trig = "/".join(str(x) for x in trig)
    trig = str(trig).replace("自動", "auto").replace("起動", "activate")
    actions: list[str] = []
    for key in ("effect", "actions"):
        _walk_actions(u.get(key), actions)
    conds: list[str] = []
    for key in ("effect", "conditions", "condition"):
        _walk_cond_types(u.get(key), conds)
    # Only the leading action / condition describe the failing step best;
    # keep the whole tuple but cap it so signatures stay comparable.
    return {"trigger": trig, "actions": tuple(actions[:3]), "conds": tuple(conds[:2])}


def norm(s: str) -> str:
    return re.sub(r"\d+", "N", s)[:120]


def build(report_dir: Path) -> dict:
    summary = json.loads((report_dir / "summary.json").read_text(encoding="utf-8"))
    rows = [r for r in summary.get("rows", []) if r.get("status") == "DIVERGED"]
    corpus = tpa.AbilityCorpus()
    blocks: dict[tuple, dict] = {}
    for r in rows:
        diffs = r.get("diffs", [])
        lines, id_to_card, crumbs = tpa.read_trace(Path(r["file"])) if r.get("file") else ([], {}, {})
        parsed = [tpa.classify_block(b) for b in tpa.parse_diff_blocks(diffs)]
        first = parsed[0] if parsed else None
        op = first["op"] if first else "(no-diff-detail)"
        cls = first["primary_class"] if first else "no_diff_detail"
        symptom = norm(first["details"][0]) if first and first["details"] else "(no detail)"
        cn = ab = None
        if first:
            cn, ab, _src = tpa.attribute_op(op, diffs, lines, id_to_card, crumbs,
                                            r.get("test", ""), first.get("op_full"))
        shape = ability_shape(corpus, cn, ab)
        key = (cls, symptom, shape["trigger"], shape["actions"], shape["conds"])
        b = blocks.setdefault(key, {
            "class": cls, "symptom": symptom, "trigger": shape["trigger"],
            "actions": shape["actions"], "conds": shape["conds"],
            "count": 0, "ops": collections.Counter(), "cards": collections.Counter(),
            "tests": [], "handlers": tpa.suggest_handlers(op, cls, set()),
        })
        b["count"] += 1
        b["ops"][op] += 1
        if cn:
            b["cards"][f"{cn}#{ab if ab is not None else '-'}"] += 1
        b["tests"].append(r.get("test", Path(r["file"]).stem))
    out = []
    for k, b in blocks.items():
        out.append({
            "class": b["class"], "symptom": b["symptom"], "trigger": b["trigger"],
            "actions": list(b["actions"]), "conds": list(b["conds"]),
            "count": b["count"], "ops": dict(b["ops"].most_common()),
            "cards": [c for c, _ in b["cards"].most_common(6)],
            "tests": sorted(b["tests"]), "handlers": b["handlers"],
        })
    out.sort(key=lambda x: (-x["count"], x["class"], x["symptom"]))
    return {
        "report": str(report_dir), "total_traces": len(summary.get("rows", [])),
        "diverged": len(rows), "blocks": out,
    }


def render_md(d: dict) -> str:
    tot = max(1, d["diverged"])
    lines = [
        "# Missing-block board (all DIVERGED traces at once)",
        "",
        f"Generated from `{d['report']}`: "
        f"{d['diverged']} DIVERGED of {d['total_traces']} traces, "
        f"grouped into **{len(d['blocks'])} blocks** by "
        "(diff class, symptom, trigger, effect actions, condition types).",
        "",
        "Read this as the shared-mechanism map: rows with the same trigger/action/"
        "condition shape are one C block to implement, not one card to patch.",
        "",
        "| # | Traces | Class | Symptom | Trigger | Actions | Conditions | C hints | Cards |",
        "|---:|---:|---|---|---|---|---|---|---|",
    ]
    for i, b in enumerate(d["blocks"], 1):
        lines.append(
            f"| {i} | {b['count']} | `{b['class']}` | `{b['symptom']}` | "
            f"`{b['trigger']}` | `{', '.join(b['actions']) or '-'}` | "
            f"`{', '.join(b['conds']) or '-'}` | "
            f"{', '.join(b['handlers'][:2]) or '-'} | {', '.join(b['cards'][:3]) or '-'} |"
        )
    lines += ["", f"## Blocks touching >= 3 traces ({sum(1 for b in d['blocks'] if b['count'] >= 3)} of {len(d['blocks'])})", ""]
    for i, b in enumerate([b for b in d["blocks"] if b["count"] >= 3], 1):
        lines += [
            f"### B{i}. {b['count']} traces — `{b['class']}` / `{b['symptom']}`",
            "",
            f"- trigger `{b['trigger']}`, actions `{', '.join(b['actions']) or '-'}`, "
            f"conditions `{', '.join(b['conds']) or '-'}`",
            f"- ops: {', '.join(f'{k} ({v})' for k, v in b['ops'].items())}",
            f"- cards: {', '.join(b['cards']) or '-'}",
            f"- C hints: {', '.join(b['handlers']) or '-'}",
            "- tests:",
        ]
        for t in b["tests"]:
            lines.append(f"  - `{t.split('::')[-1]}`")
        lines.append("")
    return "\n".join(lines)


def render_sheet(report_dir: Path) -> str:
    """One row per DIVERGED trace with everything a worker needs to root-cause
    it without opening the trace: ability, text, first keyed diff block, hints."""
    summary = json.loads((report_dir / "summary.json").read_text(encoding="utf-8"))
    rows = [r for r in summary.get("rows", []) if r.get("status") == "DIVERGED"]
    corpus = tpa.AbilityCorpus()
    full = json.loads((report_dir / "summary.json").read_text(encoding="utf-8"))["summary"]
    lines = [
        "# Failing ability sheet — every DIVERGED trace",
        "",
        f"Generated from `{report_dir}`: {len(rows)} traces. Each entry is "
        "self-contained: failing op, attributed ability + printed text, the full "
        "first diff block, and C handler hints. Verify a fix with the family "
        "trace list (`run_rust_trace_parity.py --trace-list ...`, seconds) before "
        f"the full {full['replayed']:,} replay.",
        "",
    ]
    for i, r in enumerate(sorted(rows, key=lambda x: x.get("test", "")), 1):
        diffs = r.get("diffs", [])
        tl, id_to_card, crumbs = tpa.read_trace(Path(r["file"])) if r.get("file") else ([], {}, {})
        parsed = tpa.parse_diff_blocks(diffs)
        first = tpa.classify_block(parsed[0]) if parsed else None
        op = first["op"] if first else "(no-diff-detail)"
        cls = first["primary_class"] if first else "no_diff_detail"
        cn = ab = None
        if first:
            cn, ab, _src = tpa.attribute_op(op, diffs, tl, id_to_card, crumbs,
                                            r.get("test", ""), first.get("op_full"))
        text = corpus.text_for(cn, ab) if cn else ""
        text = re.sub(r"\{\{[^}]*\}\}", "", text).replace("\n", " ").strip()[:160]
        block = []
        if parsed:
            hdr = parsed[0]["header"]
            block.append(hdr)
            for d in diffs:
                s = d.strip()
                if s == hdr:
                    continue
                if s.startswith(("state MISMATCH", "SYNC round-trip FAIL", "AR mismatch", "CHECK ")):
                    break
                if s.startswith(("got only:", "expected only:")):
                    block.append(s[:160])
        hints = tpa.suggest_handlers(op, cls, set())
        lines += [
            f"## {i}. `{r.get('test', '').split('::')[-1]}`",
            "",
            f"- op: `{op}` · class: `{cls}` · ability: `{cn or '-'}#{ab if ab is not None else '-'}`",
            f"- C hints: {', '.join(hints) or '-'}",
            f"- text: {text or '-'}",
            "- first diff:",
            "```",
            *block,
            "```",
            "",
        ]
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--report", required=True)
    ap.add_argument("--out", default="", help="JSON output (default: <report>/missing_blocks.json)")
    ap.add_argument("--doc", default="", help="Markdown output (default: <report>/MISSING_BLOCKS.md)")
    ap.add_argument("--sheet", default="", help="Per-trace failing ability sheet markdown path")
    args = ap.parse_args()
    report_dir = Path(args.report)
    d = build(report_dir)
    out = Path(args.out) if args.out else report_dir / "missing_blocks.json"
    doc = Path(args.doc) if args.doc else report_dir / "MISSING_BLOCKS.md"
    out.write_text(json.dumps(d, indent=2, ensure_ascii=False), encoding="utf-8")
    doc.write_text(render_md(d), encoding="utf-8")
    if args.sheet:
        Path(args.sheet).write_text(render_sheet(report_dir), encoding="utf-8")
        print(f"sheet: {args.sheet}")
    print(f"blocks: {len(d['blocks'])} across {d['diverged']} diverged traces")
    for b in d["blocks"][:15]:
        print(f"  {b['count']:>2}  {b['class']:<28} {b['symptom']:<34} "
              f"trig={b['trigger']} act={','.join(b['actions']) or '-'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
