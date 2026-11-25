#!/usr/bin/env python3
"""Filter the harvested decklog corpus into a clean, engine-loadable train set.

Drops:
  * duplicate codes
  * non-standard regulation / non-60-card mains / energy != 12
  * decks using card numbers absent from cards/cards.json
  * decks with >4 copies of one base card number (rarity ignored)
  * mains that are not exactly 48 members + 12 lives

Writes tools/decklog/train_decks.jsonl (full records) and train_codes.txt.
"""
import json, sys
from collections import Counter
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import deck_audit as da

base = Path(__file__).resolve().parent
repo = base.parent.parent
db = json.loads((repo / "cards/cards.json").read_text(encoding="utf-8"))
known = {da.norm_no(k) for k in db}

seen, out, reasons = set(), [], Counter()
with (base / "decks.jsonl").open(encoding="utf-8") as f:
    for line in f:
        if not line.strip():
            continue
        r = json.loads(line)
        code = r.get("code")
        if not code or code in seen:
            reasons["duplicate"] += 1
            continue
        seen.add(code)
        if r.get("regulation") != "S":
            reasons["not_standard"] += 1
            continue
        if r.get("total") != 60 or r.get("energy_total") != 12:
            reasons["bad_totals"] += 1
            continue
        members, lives = r.get("members") or {}, r.get("lives") or {}
        if sum(members.values()) != 48 or sum(lives.values()) != 12:
            reasons["bad_composition"] += 1
            continue
        counts = Counter()
        bad_card = False
        for bucket in (members, lives, r.get("energy") or {}):
            for cid, n in bucket.items():
                nk = da.norm_no(cid)
                if nk not in known:
                    bad_card = True
                    break
                # Energy is exempt from the 4-copy limit (rules 6.1.1.2/3).
                if bucket is not members and bucket is not lives:
                    continue
                counts[da.base_no(cid)] += n
        if bad_card:
            reasons["unknown_card"] += 1
            continue
        if counts and max(counts.values()) > 4:
            reasons["too_many_copies"] += 1
            continue
        out.append(r)

(base / "train_decks.jsonl").write_text(
    "\n".join(json.dumps(r, ensure_ascii=False) for r in out) + "\n", encoding="utf-8")
(base / "train_codes.txt").write_text(
    "\n".join(r["code"] for r in out) + "\n", encoding="utf-8")
print(f"harvested {len(seen)} unique decks -> {len(out)} clean train decks")
for k, v in reasons.most_common():
    print(f"  dropped {k}: {v}")
