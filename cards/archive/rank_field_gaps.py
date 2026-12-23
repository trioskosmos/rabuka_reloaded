"""Rank PBLL02 abilities by how many JSON fields no test reads.

`audit_field_coverage.py` reports the set; this ranks it, so the worklist has an order.
Also reports how many test files mention each card, so an ability with a single thin
file is distinguishable from one whose files simply use different vocabulary.
"""
import io
import json
import re
import sys
from pathlib import Path

# Derived from this file, not hardcoded: an absolute path made the script walk
# a directory that does not exist on any other checkout (CI included) and
# report nothing.
ROOT = Path(__file__).resolve().parents[2]
TESTS = ROOT / "engine" / "tests"

# The accessor map is shared with cards/audit_field_coverage.py: the two copies
# had already diverged, so a field one script called asserted the other could
# not see.
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from _field_accessors import ACCESSOR  # noqa: E402

d = json.load(io.open(ROOT / "cards" / "abilities.json", encoding="utf-8"))
texts = {f: io.open(f, encoding="utf-8", errors="replace").read() for f in TESTS.rglob("*.rs")}


def collect(node, out):
    if isinstance(node, dict):
        for k, v in node.items():
            if v is None or v == [] or v == {} or v is False:
                continue
            out.add(k)
            collect(v, out)
    elif isinstance(node, list):
        for v in node:
            collect(v, out)


rows = []
for idx, a in enumerate(d["unique_abilities"]):
    cards = a.get("cards") or []
    if not any("pb2-" in c for c in cards):
        continue
    keys = set()
    collect(a.get("cost"), keys)
    collect(a.get("effect"), keys)
    keys -= {"text", "type", "action"}
    if not keys:
        continue
    blob = "\n".join(
        t for t in texts.values()
        if any(c.split("|")[0].strip() in t for c in cards)
    )
    unread = [k for k in sorted(keys)
              if not re.search(r"\b" + re.escape(ACCESSOR.get(k, k)) + r"\b", blob)]
    nfiles = sum(1 for t in texts.values()
                 if any(c.split("|")[0].strip() in t for c in cards))
    if unread:
        rows.append((len(unread), idx, cards[0].split("|")[0].strip(), unread, nfiles))

rows.sort(reverse=True)
print(f"abilities with at least one unasserted field: {len(rows)}")
print(f"total unasserted field/ability pairs: {sum(r[0] for r in rows)}")
print()
print("top 20 by unasserted field count:")
for n, idx, card, unread, nfiles in rows[:20]:
    print(f"  [{n:2d}] {card}  ({nfiles} file(s))  trigger={d['unique_abilities'][idx].get('triggers')}")
    print(f"        {unread}")
