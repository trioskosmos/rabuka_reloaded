#!/usr/bin/env python3
"""Ability coverage manifest for the C port.

Joins the canonical ability corpus (cards/abilities.json + cards/cards.json)
against the trace corpus emitted by the Rust test tracer (``# ABIL card=...``
breadcrumbs before each traced engine action).

This is a coverage map, not a correctness oracle:
  * an ability is *referenced* when any of its (card_no, ability_index) pairs
    appears in an executed traced action breadcrumb;
  * an ability is *missing* when no trace breadcrumb maps to it.
``SETUP_ONLY`` traces carry no action breadcrumbs and therefore cannot produce
coverage.  Run the full trace sweep first, then point this tool at its
``traces_*`` directory.

Usage (from repo root):
  py -3 engine_c_wip/tools/ability_coverage.py --trace-dir C:/.../traces_...
  py -3 engine_c_wip/tools/ability_coverage.py --out <dir> --json <file> --md <file> --check
"""
from __future__ import annotations

import argparse
import collections
import json
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ABILITIES_JSON = REPO / "cards" / "abilities.json"
CARDS_JSON = REPO / "cards" / "cards.json"
DEFAULT_TRACE_ROOT = Path.home() / "AppData" / "Local" / "Temp" / "rb_trace_parity"

_RESOLVE_RE = re.compile(
    r"^#\s*RESOLVE\s+card=(?P<card>\S+)\s+id=(?P<rid>\S+)\s+ab=(?P<ab>\S+)\s+trigger=(?P<trigger>.*)$"
)

_CARD_ENTRY_RE = re.compile(r"^(?P<card>[^|]+?)\s*\|\s*.*\(ab#(?P<ab>\d+)\)\s*$")
_ABIL_RE = re.compile(
    r"^#\s*ABIL\s+card=(?P<card>\S+)\s+id=(?P<rid>\S+)\s+ab=(?P<ab>\S+)\s+action=(?P<action>.*)$"
)


def latest_trace_dir() -> Path:
    cands = sorted(DEFAULT_TRACE_ROOT.glob("traces_*"), key=lambda p: p.stat().st_mtime)
    if not cands:
        raise SystemExit(
            "no default trace dir found; pass --trace-dir (generate one with "
            "engine_c_wip/tools/run_rust_trace_parity.py)"
        )
    return cands[-1]


def load_ability_manifest() -> tuple[list[dict], dict[tuple[str, int], int]]:
    data = json.loads(ABILITIES_JSON.read_text(encoding="utf-8"))
    uniques = data.get("unique_abilities", [])
    pair_to_unique: dict[tuple[str, int], int] = {}
    rows: list[dict] = []
    for uidx, ab in enumerate(uniques):
        pairs: list[tuple[str, int]] = []
        for raw in ab.get("cards", []):
            m = _CARD_ENTRY_RE.match(str(raw))
            if not m:
                continue
            card = m.group("card").strip()
            abidx = int(m.group("ab"))
            pairs.append((card, abidx))
            pair_to_unique[(card, abidx)] = uidx
        rows.append(
            {
                "unique_index": uidx,
                "full_text": ab.get("full_text", ""),
                "triggerless_text": ab.get("triggerless_text", ""),
                "triggers": ab.get("triggers", ""),
                "is_null": bool(ab.get("is_null", False)),
                "cards": pairs,
                "n_cards": len(pairs),
            }
        )
    return rows, pair_to_unique


def build_card_manifest(unique_rows: list[dict]) -> dict[str, dict]:
    """Derive ability-bearing cards from abilities.json.

    cards.json is keyed by card_no and carries no abilities array; the
    canonical ability->card mapping lives in unique_abilities[].cards entries
    of the form ``"<card_no> | <name> (ab#<idx>)"``.
    """
    by_card: dict[str, set[int]] = collections.defaultdict(set)
    for row in unique_rows:
        for card, ab in row["cards"]:
            by_card[card].add((row["unique_index"], ab))
    return {card: {"n_abilities": len(pairs)} for card, pairs in by_card.items()}


def scan_traces(trace_dir: Path) -> tuple[dict[tuple[str, int], dict], collections.Counter]:
    coverage: dict[tuple[str, int], dict] = collections.defaultdict(
        lambda: {"traces": set(), "actions": collections.Counter()}
    )
    stats = collections.Counter()
    for path in sorted(trace_dir.glob("*.trace")):
        stats["trace_files"] += 1
        pending: tuple[str, int] | None = None
        pending_action = ""
        with path.open("r", encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.rstrip("\r\n")
                if line.startswith("# RESOLVE "):
                    m = _RESOLVE_RE.match(line)
                    if m:
                        card, ab = m.group("card"), m.group("ab")
                        if card != "-" and ab.isdigit():
                            rec = coverage[(card, int(ab))]
                            rec["traces"].add(path.name)
                            rec["actions"]["resolve"] += 1
                            stats["resolve_events"] += 1
                        else:
                            stats["unattributed_resolves"] += 1
                    pending = None
                    continue
                if line.startswith("# ABIL "):
                    m = _ABIL_RE.match(line)
                    if m:
                        card = m.group("card")
                        ab = m.group("ab")
                        pending = None
                        if card != "-" and ab.isdigit():
                            pending = (card, int(ab))
                            pending_action = m.group("action")
                    else:
                        pending = None
                    continue
                if line.startswith("A ") or line == "A":
                    stats["action_ops"] += 1
                    if pending is not None:
                        rec = coverage[pending]
                        rec["traces"].add(path.name)
                        rec["actions"][pending_action] += 1
                        stats["attributed_actions"] += 1
                    else:
                        stats["unattributed_actions"] += 1
                    pending = None
                    continue
                if line and not line.startswith("#"):
                    # Any other protocol line breaks the breadcrumb/action pairing.
                    if line not in ("S", "SYNC", "V 2") and not line.startswith(("AR ", "X ", "CHECK ")):
                        pending = None
    return coverage, stats


def build_report(
    unique_rows: list[dict], pair_to_unique: dict[tuple[str, int], int],
    cards: dict[str, dict], coverage: dict[tuple[str, int], dict],
) -> dict:
    per_unique = []
    covered_unique = 0
    real_total = 0
    non_ability_total = 0
    for row in unique_rows:
        if row.get("is_null"):
            non_ability_total += 1
            per_unique.append(
                {
                    "unique_index": row["unique_index"],
                    "is_null": True,
                    "covered": True,
                    "triggerless_text": row["triggerless_text"],
                    "triggers": row["triggers"],
                    "n_cards": row["n_cards"],
                    "hit_pairs": [],
                    "n_traces": 0,
                    "sample_traces": [],
                    "actions": {},
                }
            )
            continue
        real_total += 1
        hit_traces: set[str] = set()
        hit_actions: collections.Counter = collections.Counter()
        hit_pairs = []
        for pair in row["cards"]:
            rec = coverage.get(pair)
            if rec:
                hit_pairs.append([pair[0], pair[1]])
                hit_traces.update(rec["traces"])
                hit_actions.update(rec["actions"])
        covered = bool(hit_traces)
        covered_unique += 1 if covered else 0
        per_unique.append(
            {
                "unique_index": row["unique_index"],
                "is_null": False,
                "covered": covered,
                "triggerless_text": row["triggerless_text"],
                "triggers": row["triggers"],
                "n_cards": row["n_cards"],
                "hit_pairs": hit_pairs,
                "n_traces": len(hit_traces),
                "sample_traces": sorted(hit_traces)[:3],
                "actions": dict(hit_actions),
            }
        )

    # Card coverage: any ability breadcrumb for that card number.
    card_hits: dict[str, set[str]] = collections.defaultdict(set)
    for (card, _ab), rec in coverage.items():
        card_hits[card].update(rec["traces"])

    cards_with_abilities = {k: v for k, v in cards.items() if v.get("n_abilities", 0) > 0}
    covered_card_nos = {c for c in cards_with_abilities if c in card_hits}
    uncovered_cards = sorted(set(cards_with_abilities) - covered_card_nos)

    return {
        "summary": {
            "unique_abilities_total": real_total,
            "unique_abilities_covered": covered_unique,
            "unique_abilities_missing": real_total - covered_unique,
            "unique_abilities_non_ability_reminder_text": non_ability_total,
            "ability_cards_total": len(cards_with_abilities),
            "ability_cards_covered": len(covered_card_nos),
            "ability_cards_missing": len(uncovered_cards),
        },
        "missing_unique_abilities": [r for r in per_unique if not r["covered"]],
        "missing_cards": uncovered_cards,
        "abilities": per_unique,
    }


def write_markdown(report: dict, out: Path, stats: collections.Counter, trace_dir: Path) -> None:
    s = report["summary"]
    lines = [
        "# C-port ability coverage manifest",
        "",
        f"Trace directory: `{trace_dir}`",
        "",
        f"- Unique abilities covered: **{s['unique_abilities_covered']} / {s['unique_abilities_total']}** "
        f"({s['unique_abilities_missing']} missing); "
        f"{s['unique_abilities_non_ability_reminder_text']} `is_null` reminder entries excluded",
        f"- Ability-bearing cards (printings) covered: **{s['ability_cards_covered']} / {s['ability_cards_total']}** "
        f"({s['ability_cards_missing']} missing); printings sharing an ability are not separate requirements",
        f"- Trace files scanned: {stats['trace_files']}; action ops: {stats['action_ops']} "
        f"(attributed {stats['attributed_actions']}, unattributed {stats['unattributed_actions']}); "
        f"resolve events: {stats['resolve_events']} (unattributed {stats['unattributed_resolves']})",
        "",
        "Coverage means an action breadcrumb mapped to a (card_no, ability_index) pair of the",
        "ability. `SETUP_ONLY` traces have no breadcrumbs and do not count.",
        "",
        "## Missing unique abilities",
        "",
    ]
    if not report["missing_unique_abilities"]:
        lines.append("_None._")
    else:
        lines += ["| unique_idx | cards | triggers | triggerless_text |", "|---:|---:|---|---|"]
        for r in report["missing_unique_abilities"]:
            text = str(r["triggerless_text"]).replace("|", "\\|").replace("\n", " ")[:120]
            lines.append(
                f"| {r['unique_index']} | {r['n_cards']} | {r['triggers']} | {text} |"
            )
    lines += ["", "## Missing ability-bearing cards", ""]
    if not report["missing_cards"]:
        lines.append("_None._")
    else:
        lines.append(", ".join(f"`{c}`" for c in report["missing_cards"]))
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--trace-dir", default="", help="trace directory (default: newest under TEMP/rb_trace_parity/traces_*)")
    ap.add_argument("--out", default="", help="output directory for coverage.json / coverage.md")
    ap.add_argument("--json", default="", help="write JSON report to this path")
    ap.add_argument("--md", default="", help="write markdown report to this path")
    ap.add_argument("--check", action="store_true", help="exit 1 if any unique ability or ability-bearing card is missing")
    ap.add_argument("--quiet", action="store_true", help="only print summary")
    args = ap.parse_args()

    trace_dir = Path(args.trace_dir) if args.trace_dir else latest_trace_dir()
    if not trace_dir.is_dir():
        raise SystemExit(f"trace dir not found: {trace_dir}")

    unique_rows, pair_to_unique = load_ability_manifest()
    cards = build_card_manifest(unique_rows)
    coverage, stats = scan_traces(trace_dir)
    report = build_report(unique_rows, pair_to_unique, cards, coverage)
    report["trace_dir"] = str(trace_dir)
    report["scan_stats"] = dict(stats)

    out_dir = Path(args.out) if args.out else None
    json_path = Path(args.json) if args.json else (out_dir / "coverage.json" if out_dir else None)
    md_path = Path(args.md) if args.md else (out_dir / "coverage.md" if out_dir else None)
    if json_path:
        json_path.parent.mkdir(parents=True, exist_ok=True)
        json_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    if md_path:
        md_path.parent.mkdir(parents=True, exist_ok=True)
        write_markdown(report, md_path, stats, trace_dir)

    s = report["summary"]
    print(
        "ability_exec_coverage: unique %d/%d covered (%d missing); cards %d/%d covered (%d missing); "
        "traces=%d actions=%d attributed=%d unattributed=%d resolves=%d unattributed_resolves=%d"
        % (
            s["unique_abilities_covered"],
            s["unique_abilities_total"],
            s["unique_abilities_missing"],
            s["ability_cards_covered"],
            s["ability_cards_total"],
            s["ability_cards_missing"],
            stats["trace_files"],
            stats["action_ops"],
            stats["attributed_actions"],
            stats["unattributed_actions"],
            stats["resolve_events"],
            stats["unattributed_resolves"],
        )
    )
    if not args.quiet and report["missing_unique_abilities"]:
        print("first missing unique abilities:")
        for r in report["missing_unique_abilities"][:12]:
            text = str(r["triggerless_text"]).replace("\n", " ")[:100]
            print(f"  ab#{r['unique_index']} cards={r['n_cards']} triggers={r['triggers']} :: {text}")
    if args.check and (s["unique_abilities_missing"] or s["ability_cards_missing"]):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
