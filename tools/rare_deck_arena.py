#!/usr/bin/env python3
"""Select REAL logged decks that cover rare/gap cards, for bot_arena.

The arena's `--batch` mode takes decklists AS DATA (card number -> quantity),
so there is no reason to invent coverage decks: `tools/decklog/decks.jsonl`
already holds 36.5k published lists. This tool ranks those real lists by how
many worklist sample cards they already contain, greedily picks a covering
set, and writes a bot_arena batch whose jobs are mirror matches of each
selected list. Every deck in the output is copied verbatim from a logged
record; the deck's `code`/`url` travels with the job id for provenance.

Run:
    python tools/rare_deck_arena.py --out engine/test_output/rare_deck_batch.json
    cd engine && cargo run -p rabuka_bins --bin bot_arena -- --batch test_output/rare_deck_batch.json
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DECKS = ROOT / "tools" / "decklog" / "decks.jsonl"
DEFAULT_WORKLIST = ROOT / "docs" / "TRIGGER_GAP_WORKLIST.md"

ROW_RE = re.compile(r"^\|\s*\d+\s*\|\s*\d+\s*\|[^|]*\|[^|]*\|[^|]*\|[^|]*\|[^|]*\|\s*([^|]+?)\s*\|")


def worklist_cards(path: Path) -> list[str]:
    """Sample card numbers from the generated trigger-gap worklist."""
    cards = []
    for line in path.read_text(encoding="utf-8").splitlines():
        m = ROW_RE.match(line)
        if m:
            cards.append(m.group(1).strip().upper())
    return cards


def load_decks(path: Path) -> list[dict]:
    decks = []
    with path.open(encoding="utf-8") as f:
        for line in f:
            if line.strip():
                decks.append(json.loads(line))
    return decks


def deck_cards(deck: dict) -> set[str]:
    # `cards` is the parsed full list (main + lives + energy), keyed by
    # card number with a `num` quantity. Never invent or top up entries.
    return {no.upper() for no, info in deck.get("cards", {}).items() if info.get("num", 0) > 0}


def choose_decks(decks: list[dict], targets: set[str], limit: int) -> list[dict]:
    """Greedy maximum-coverage selection over EXISTING decks only."""
    covered: set[str] = set()
    chosen: list[dict] = []
    candidates = [d for d in decks if deck_cards(d) & targets]
    while candidates and len(chosen) < limit:
        best = max(candidates, key=lambda d: (len((deck_cards(d) & targets) - covered), d.get("fav_count", 0)))
        gain = (deck_cards(best) & targets) - covered
        if not gain:
            break
        covered |= gain
        chosen.append(best)
        candidates.remove(best)
    return chosen, covered


def batch_doc(chosen: list[dict], games: int, seed: int, jobs: int) -> dict:
    out = {"defaults": {"games": games, "seed": seed, "jobs": jobs}, "jobs": []}
    for deck in chosen:
        numbers = {}
        for no, info in deck["cards"].items():
            qty = info.get("num", 0)
            if qty > 0:
                numbers[no.upper()] = qty
        out["jobs"].append(
            {
                # decklog code is part of the permanent public URL, so the
                # exact source list is recoverable from an arena result.
                "id": f"decklog-{deck['code']}",
                "deck1": numbers,
                "deck2": numbers,
            }
        )
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--decks", type=Path, default=DEFAULT_DECKS)
    parser.add_argument("--worklist", type=Path, default=DEFAULT_WORKLIST)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--max-decks", type=int, default=12)
    parser.add_argument("--games", type=int, default=4)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()

    if not args.decks.is_file():
        raise SystemExit(
            f"deck corpus not found: {args.decks}\n"
            "It is scraped Decklog data and git-ignored, so a fresh clone has none.\n"
            "Run tools/decklog/scrape_decklog.py first, or pass --decks PATH."
        )

    targets = set(worklist_cards(args.worklist))
    decks = load_decks(args.decks)
    chosen, covered = choose_decks(decks, targets, args.max_decks)
    doc = batch_doc(chosen, args.games, args.seed, args.jobs)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    print(f"worklist cards: {len(targets)}; decks scanned: {len(decks)}")
    print(f"selected real decks: {len(chosen)}; worklist cards covered: {len(covered)}/{len(targets)}")
    for deck in chosen:
        hits = sorted(deck_cards(deck) & targets)
        print(f"  {deck['code']:>8}  {deck['url']}  hits={len(hits)}  {', '.join(hits[:4])}")
    print(f"batch written: {args.out}")


if __name__ == "__main__":
    main()
