#!/usr/bin/env python3
"""Rank the trigger-path gaps by shared-pool mutation risk.

Consumes `test_inventory.build_inventory()` and ranks every covered-but-undriven
ability (the trigger-path ratchet list) by how likely its unverified trigger path
touches a SHARED POOL — the state that the 恋 (PL!SP-bp1-005-R) bug class lives
in, where one ability's untested write corrupts another ability's read:

  * `revealed_cards` — 「公開」 (reveal; includes yells, which pull cards off
    the deck and leave them in limbo until the waitroom drain),
  * need_heart modifiers — 「必要ハート…減らす/増やす/は−N」 (the Distortion /
    Stay bug class),
  * waitroom writes — 「控え室」,
  * deck writes — 「デッキに置き/戻す/加える」,
  * energy — 「エネルギー」,
  * score modification — 「スコア…＋/−」.

A live-phase trigger (ライブ開始時 / ライブ終了時 / 成功) adds weight on its own:
those run inside the performance settle loop, right next to the reconcile step
that rebuilds the resolution zone and drains it.

Usage:
  python cards/rank_trigger_gaps.py            # ranked table -> stdout + docs/TRIGGER_GAP_WORKLIST.md
  python cards/rank_trigger_gaps.py --top 40   # console shows only the head

The doc is informational and NOT part of test_inventory's staleness gates.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))

import test_inventory  # noqa: E402  (same directory)

OUT_DOC = ROOT / "docs" / "TRIGGER_GAP_WORKLIST.md"

# (label, detector over the printed text, weight)
MUTATION_CLASSES = [
    ("reveal", lambda t: "公開" in t, 3),
    (
        "heart_mod",
        lambda t: "必要ハート" in t
        and bool(
            re.search(
                r"(必要ハート[^。]{0,40}?(減ら|増や|変わ|短縮|軽減)|必要ハートは)",
                t,
            )
        ),
        3,
    ),
    ("waitroom_write", lambda t: "控え室" in t, 2),
    (
        "deck_write",
        lambda t: "デッキ" in t
        and bool(re.search(r"デッキ[^。]{0,20}(置き|戻|加え|返)", t)),
        2,
    ),
    ("energy", lambda t: "エネルギー" in t, 1),
    (
        "score_mod",
        lambda t: "スコア" in t
        and bool(re.search(r"スコア[^。]{0,30}(＋|−|減|増)", t)),
        1,
    ),
]

LIVE_PHASE_RE = re.compile(r"ライブ|成功")


def trigger_text(row):
    return "".join(row["trigger_list"]) if row["trigger_list"] else "(none)"


def classify(row):
    text = row["full_text"]
    classes = [label for label, det, _ in MUTATION_CLASSES if det(text)]
    score = sum(w for label, det, w in MUTATION_CLASSES if det(text))
    trig = trigger_text(row)
    live_phase = bool(LIVE_PHASE_RE.search(trig))
    if live_phase:
        score += 2
    # Wider blast radius: the same printed text on many prints multiplies the
    # number of decks an unverified write can corrupt. Mild multiplier, so a
    # single-print 5-point risk still outranks a 20-print 1-pointer.
    score = score * (1 + 0.1 * max(0, row["card_count"] - 1))
    return classes, live_phase, round(score, 1)


def build_worklist():
    inv = test_inventory.build_inventory()
    gaps = [r for r in inv["abilities"] if r["covered"] and not r["trigger_path_verified"]]
    ranked = []
    for r in gaps:
        classes, live_phase, score = classify(r)
        ranked.append({**r, "gap_classes": classes, "live_phase": live_phase, "risk": score})
    ranked.sort(key=lambda r: (-r["risk"], -r["card_count"], r["idx"]))
    return ranked


def render_doc(ranked):
    lines = [
        "# Trigger-gap worklist (generated)",
        "",
        "Covered-but-undriven abilities (the trigger-path ratchet) ranked by",
        "shared-pool mutation risk — see `cards/rank_trigger_gaps.py` for the",
        "method. Regenerate with `python cards/rank_trigger_gaps.py`; this file",
        "is informational and not a staleness gate.",
        "",
        f"{len(ranked)} gaps. Class weights: reveal 3, heart_mod 3, waitroom 2,",
        "deck_write 2, energy 1, score_mod 1; live-phase trigger +2; risk scaled",
        "by (1 + 0.1 * (prints - 1)).",
        "",
        "| rank | idx | risk | classes | trigger | action | prints | sample card |",
        "|---|---|---|---|---|---|---|---|",
    ]
    for i, r in enumerate(ranked, 1):
        classes = "+".join(r["gap_classes"]) or "-"
        if r["live_phase"]:
            classes += "+live"
        lines.append(
            f"| {i} | {r['idx']} | {r['risk']} | {classes} | {trigger_text(r)} | "
            f"{r['action_label']} | {r['card_count']} | {r['card_sample']} |"
        )
    lines.append("")
    return "\n".join(lines) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--top", type=int, default=25, help="rows to print on stdout")
    args = ap.parse_args()

    ranked = build_worklist()
    OUT_DOC.write_text(render_doc(ranked), encoding="utf-8")

    summary = {}
    for r in ranked:
        for c in r["gap_classes"]:
            summary[c] = summary.get(c, 0) + 1
        if r["live_phase"]:
            summary["live_phase"] = summary.get("live_phase", 0) + 1

    print(f"{len(ranked)} trigger-path gaps ranked; wrote {OUT_DOC.name}")
    print("class incidence:", ", ".join(f"{k}={v}" for k, v in sorted(summary.items(), key=lambda x: -x[1])))
    print()
    header = f"{'rank':>4} {'risk':>5}  {'classes':<28} {'trigger':<12} {'action':<22} sample"
    print(header)
    for i, r in enumerate(ranked[: args.top], 1):
        classes = "+".join(r["gap_classes"]) or "-"
        if r["live_phase"]:
            classes += "+live"
        print(
            f"{i:>4} {r['risk']:>5}  {classes:<28} {trigger_text(r):<12} "
            f"{r['action_label']:<22} {r['card_sample']}"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
