import io, json
from pathlib import Path

# Derived from this file, not hardcoded: an absolute path made the script walk
# a directory that does not exist on any other checkout (CI included) and
# report nothing.
ROOT = Path(__file__).resolve().parents[2]
cards = json.load(io.open(ROOT / "cards" / "cards.json", encoding="utf-8"))

seen, out = set(), []
# Liella! is a SERIES-level group: no unit is named after a group (see
# docs/GROUP_TREE.md), members carry subunit units or none. The sibling probe
# find_hasunosora.py filters on `series` for the same reason.
for no, c in cards.items():
    if c.get("type") == "メンバー" and c.get("series") == "ラブライブ！スーパースター!!":
        if c.get("name") in seen:
            continue
        seen.add(c.get("name"))
        out.append((c.get("cost"), no, c.get("name")))
out.sort()
print(f"distinct Liella! members: {len(out)}")
for cost, no, name in out[:10]:
    print(f"  cost {cost}  {no:<22} {name}")

# Sanity: what group do the cards the DUO test currently uses report?
print()
for n in ["PL!-PR-001-PR", "PL!-PR-002-PR"]:
    c = cards.get(n, {})
    print(n, "->", c.get("unit"), "| series", c.get("series"))
