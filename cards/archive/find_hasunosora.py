import io, json
from collections import Counter
from pathlib import Path

# Derived from this file, not hardcoded: an absolute path made the script walk
# a directory that does not exist on any other checkout (CI included) and
# report nothing.
ROOT = Path(__file__).resolve().parents[2]
cards = json.load(io.open(ROOT / "cards" / "cards.json", encoding="utf-8"))

ser = Counter(c.get("series") for c in cards.values() if c.get("type") == "メンバー")
print("series among members:")
for s, n in ser.most_common():
    print(f"  {n:5d}  {s}")

print()
target = "\u30e9\u30d6\u30e9\u30a4\u30d6\uff01\u30b5\u30f3\u30b7\u30e3\u30a4\u30f3"
seen, out = set(), []
for no, c in cards.items():
    # startswith, not ==: the corpus stores the series with its `!!` suffix
    # ("ラブライブ！サンシャイン!!"), so the bare string matched no card and this
    # probe always printed 0.
    if c.get("type") == "\u30e1\u30f3\u30d0\u30fc" and str(c.get("series") or "").startswith(target):
        if c.get("name") in seen:
            continue
        seen.add(c.get("name"))
        out.append((c.get("cost"), no, c.get("name"), c.get("unit")))
out.sort()
print(f"distinct members of {target}: {len(out)}")
for cost, no, name, unit in out[:10]:
    print(f"  cost {cost}  {no:<22} {name}  unit={unit}")
