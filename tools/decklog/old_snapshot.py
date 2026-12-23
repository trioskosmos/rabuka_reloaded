"""Locate the pre-PR `cards.json` snapshot the decklog audits compare against.

The snapshot was a local one-off backup, so it is NOT tracked and a fresh
clone does not have it. Resolution order:

  1. `$OLD_CARDS_JSON`
  2. the first non-flag argument (`python tool.py <old.json>`)
  3. the historical default `cards/cards.json.bak-before-pr`

A missing snapshot exits with the paths it tried instead of a bare
`FileNotFoundError` before the tool prints anything.
"""

import json
import os
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


def load_old_cards():
    candidates = []
    if os.environ.get("OLD_CARDS_JSON"):
        candidates.append(Path(os.environ["OLD_CARDS_JSON"]))
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        candidates.append(Path(sys.argv[1]))
    candidates.append(REPO / "cards" / "cards.json.bak-before-pr")
    for path in candidates:
        if path.is_file():
            return json.loads(path.read_text(encoding="utf-8"))
    raise SystemExit(
        "pre-PR cards snapshot not found. These audits compare against a "
        "one-off backup that is not tracked; pass the old cards.json as "
        "argv[1] or set OLD_CARDS_JSON.\nTried: "
        + ", ".join(str(p) for p in candidates)
    )
