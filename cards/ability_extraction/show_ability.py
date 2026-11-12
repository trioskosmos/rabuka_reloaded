"""Print the parsed encoding for one or more cards.

Usage:
    py -3 cards/ability_extraction/show_ability.py PL!N-bp8-010-P
    py -3 cards/ability_extraction/show_ability.py PL!-bp8-022-L --raw

Prints the printed text from ``cards/cards.json`` next to the parsed effect tree
from ``cards/abilities.json`` so a printed clause can be compared with what the
engine will actually execute. ``--raw`` prints the compact JSON instead of the
indented form.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CARDS = ROOT / "cards" / "cards.json"
ABILITIES = ROOT / "cards" / "abilities.json"


def _load(path: Path):
    with path.open(encoding="utf-8") as fh:
        return json.load(fh)


def _ability_index(abilities: dict) -> dict[tuple[str, int], dict]:
    """Map (card_no, ability_index) -> unique_ability record."""
    index: dict[tuple[str, int], dict] = {}
    for record in abilities["unique_abilities"]:
        for entry in record.get("cards") or []:
            no, _, rest = entry.partition(" | ")
            # rest looks like "南 ことり (ab#0)"
            if "(ab#" not in rest:
                continue
            idx = int(rest.rsplit("(ab#", 1)[1].rstrip(")"))
            index[(no.strip(), idx)] = record
    return index


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("cards", nargs="+")
    ap.add_argument("--raw", action="store_true")
    args = ap.parse_args(argv)

    cards = _load(CARDS)
    abilities = _load(ABILITIES)
    index = _ability_index(abilities)

    missing = 0
    for no in args.cards:
        card = cards.get(no)
        if card is None:
            print(f"!! {no}: not in cards.json")
            missing += 1
            continue
        print("=" * 78)
        print(f"{no}  {card.get('name')}")
        print(
            f"  type={card.get('type')} cost={card.get('cost')} "
            f"blade={card.get('blade')} series={card.get('series')} unit={card.get('unit')}"
        )
        print(f"  printed: {card.get('ability')}")
        print("-" * 78)
        idx = 0
        while (no, idx) in index:
            record = index[(no, idx)]
            body = {
                k: v
                for k, v in record.items()
                if k not in ("cards", "full_text", "triggerless_text", "card_count")
            }
            print(f"  ab#{idx}  triggerless: {record.get('triggerless_text')}")
            text = json.dumps(body, ensure_ascii=False, indent=2)
            if args.raw:
                text = json.dumps(body, ensure_ascii=False, separators=(",", ":"))
            for line in text.splitlines():
                print("    " + line)
            idx += 1
        if idx == 0:
            print("  <no parsed ability for this print>")
            missing += 1
        print()

    return 1 if missing else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
