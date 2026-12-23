"""Compare cards/cards_redownload.json (fresh API pull) against cards/cards.json.

Reports, in order of how much they matter to the parser/engine pipeline:
  1. cards that exist on one side only
  2. the blade-heart vocabulary the API actually uses (raw `attack` / `blade_heart`)
  3. per-field differences on shared cards
  4. ability-text differences (these change abilities.json)

Usage: python cards/diff_redownload.py [cards_redownload.json] [raw_details.json]
"""

import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).parent
CUR = HERE / "cards.json"
NEW = HERE / "cards_redownload.json"
RAW = HERE / "_redownload" / "raw_details.json"


def load(p):
    if not p.is_file():
        # Both audit inputs are git-ignored and a fresh tree has neither:
        # fail with what to produce instead of a bare FileNotFoundError.
        raise SystemExit(
            f"missing input: {p}\n"
            "This audits a re-download, so its inputs are local-only:\n"
            "  cards_redownload.json   a fresh API pull of every card\n"
            "  _redownload/raw_details.json   the raw /detail/ responses\n"
            "Produce them first, or pass their paths as arguments:\n"
            "  python cards/diff_redownload.py <cards_redownload.json> <raw_details.json>"
        )
    return json.loads(p.read_text(encoding="utf-8"))


def main():
    new_path = Path(sys.argv[1]) if len(sys.argv) > 1 else NEW
    raw_path = Path(sys.argv[2]) if len(sys.argv) > 2 else RAW
    cur, new, raw = load(CUR), load(new_path), load(raw_path)
    print(f"cards.json            : {len(cur)}")
    print(f"cards_redownload.json : {len(new)}")

    only_cur = sorted(set(cur) - set(new))
    only_new = sorted(set(new) - set(cur))
    print(f"\nonly in cards.json ({len(only_cur)}): {only_cur[:40]}")
    print(f"only in redownload ({len(only_new)}): {only_new[:40]}")

    # ---------------------------------------------------------------- blade hearts
    print("\n=== blade-heart vocabulary (raw API strings) ===")
    raw_counts = Counter()
    for card_no, blob in raw.items():
        c = blob["card"]
        kind = c.get("card_kind")
        # For live cards the blade hearts live in `attack`; for members in `blade_heart`.
        val = c.get("attack") if kind == "ライブ" else c.get("blade_heart")
        if val and val not in ("-", ""):
            raw_counts[val] += 1
    for val, n in sorted(raw_counts.items()):
        print(f"  {val!r:12} x{n}")

    colorless = {v: n for v, n in raw_counts.items() if "無" in v}
    print(f"\n  colourless blade-heart strings: {colorless}")

    print("\n=== cards carrying a colourless blade heart ===")
    for card_no, blob in sorted(raw.items()):
        c = blob["card"]
        val = c.get("attack") if c.get("card_kind") == "ライブ" else c.get("blade_heart")
        if val and "無" in str(val):
            print(
                f"  {card_no:22} {c.get('card_kind'):5} raw={val!r:6} "
                f"parsed={new.get(card_no, {}).get('blade_heart')}"
            )

    # ------------------------------------------------------------- field differences
    print("\n=== per-field differences on shared cards ===")
    field_diff = Counter()
    examples = defaultdict(list)
    for card_no in sorted(set(cur) & set(new)):
        a, b = cur[card_no], new[card_no]
        for key in sorted(set(a) | set(b)):
            if key in ("rare_list", "faq", "_img", "img"):
                continue
            if a.get(key) != b.get(key):
                field_diff[key] += 1
                if len(examples[key]) < 6:
                    examples[key].append((card_no, a.get(key), b.get(key)))
    if not field_diff:
        print("  (none)")
    for key, n in field_diff.most_common():
        print(f"\n  {key}: {n} card(s)")
        for card_no, old, nw in examples[key]:
            o = json.dumps(old, ensure_ascii=False)
            w = json.dumps(nw, ensure_ascii=False)
            if len(o) > 160:
                o = o[:160] + "…"
            if len(w) > 160:
                w = w[:160] + "…"
            print(f"    {card_no}\n      old: {o}\n      new: {w}")

    # ------------------------------------------------------------- ability changes
    changed_ability = [
        c for c in sorted(set(cur) & set(new))
        if (cur[c].get("ability") or "") != (new[c].get("ability") or "")
    ]
    print(f"\n=== ability text changed: {len(changed_ability)} ===")
    for card_no in changed_ability[:20]:
        print(f"  {card_no}")
        print(f"    old: {cur[card_no].get('ability')}")
        print(f"    new: {new[card_no].get('ability')}")

    # ------------------------------------------------------- icon / token anomalies
    print("\n=== leftover bracket tokens in the NEW ability text ===")
    tok = Counter()
    for card_no, e in new.items():
        for m in re.finditer(r"\[[^\]]{1,12}\]", e.get("ability") or ""):
            tok[m.group(0)] += 1
    for t, n in tok.most_common(40):
        print(f"  {t!r} x{n}")


if __name__ == "__main__":
    main()
