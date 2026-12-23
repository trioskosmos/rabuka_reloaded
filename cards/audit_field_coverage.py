"""Which JSON fields of the PBLL02 abilities do the tests actually read?

Coverage counts ABILITIES, not FIELDS: a test that pins `action` and `count` is counted
the same as one that pins every field. So a field can be silently wrong with full
coverage showing green.

This lists every non-null key on each PBLL02 ability's cost/effect JSON and reports the
keys that no test for that card mentions at all — the JSON entries that are parsed,
stored and shipped, but never asserted. Those are the places a parse regression could
land without turning a single test red.
"""
import io
import json
import re
from pathlib import Path

# Derived from this file, not hardcoded: an absolute path made the script walk
# a directory that does not exist on any other checkout (CI included) and
# report nothing.
ROOT = Path(__file__).resolve().parent.parent
TESTS = ROOT / "engine" / "tests"

d = json.load(io.open(ROOT / "cards" / "abilities.json", encoding="utf-8"))
abilities = d["unique_abilities"]

# Index test files by the card numbers they mention.
files = list(TESTS.rglob("*.rs"))
texts = {f: io.open(f, encoding="utf-8", errors="replace").read() for f in files}

# Keys the tests can only reach through an accessor, mapped to the accessor fragment.
# A key counts as read if the raw key name OR its accessor appears.
# The map lives in _field_accessors.py, shared with archive/rank_field_gaps.py:
# two copies had already diverged.
from _field_accessors import ACCESSOR


def collect_keys(node, out):
    if isinstance(node, dict):
        for k, v in node.items():
            if v is None or v == [] or v == {} or v is False:
                continue
            out.add(k)
            collect_keys(v, out)
    elif isinstance(node, list):
        for v in node:
            collect_keys(v, out)


rows = []
for idx, a in enumerate(abilities):
    cards = a.get("cards") or []
    if not any("pb2-" in c for c in cards):
        continue
    keys = set()
    collect_keys(a.get("cost"), keys)
    collect_keys(a.get("effect"), keys)
    keys -= {"text", "type", "action"}
    if not keys:
        continue
    # Test files mentioning any of this ability's card numbers.
    hay = []
    for f, t in texts.items():
        if any(c.split("|")[0].strip() in t for c in cards):
            hay.append(t)
    blob = "\n".join(hay)
    unread = []
    for k in sorted(keys):
        acc = ACCESSOR.get(k, k)
        if not re.search(r"\b" + re.escape(acc) + r"\b", blob):
            unread.append(k)
    rows.append((idx, cards[0].split("|")[0].strip(), sorted(keys), unread, len(hay)))

print(f"PBLL02 abilities examined: {len(rows)}")
total_unread = 0
for idx, card, keys, unread, nfiles in rows:
    if unread:
        total_unread += len(unread)
        print(f"  [{idx}] {card}  ({nfiles} test file(s))")
        print(f"      never asserted: {unread}")
print()
print(f"field/ability pairs with no test assertion: {total_unread}")
