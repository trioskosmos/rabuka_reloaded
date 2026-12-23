# -*- coding: utf-8 -*-
"""Find Main-phase Pass decisions where affordable nonzero-cost deploys existed.

Usage: python pass_probe.py <audit.jsonl>
"""
import json
import sys

if len(sys.argv) < 2:
    sys.exit("usage: python pass_probe.py <audit.jsonl>")

passes_with_deploys = 0
junk_only_sets = 0
total_sets = 0
total_passes = 0
en_hist = {}
records = []
for line in open(sys.argv[1], encoding="utf-8"):
    try:
        records.append(json.loads(line))
    except Exception:
        continue

for rec in records:
    if rec.get("event") != "decision" or rec.get("phase") != "Main":
        continue
    ch = rec.get("chosen", {})
    if ch.get("action_type") != "Pass":
        continue
    total_passes += 1
    avail = [(a.get("parameters") or {}).get("final_cost", 0)
             for a in rec.get("available_actions", [])
             if a.get("action_type") == "PlayMemberToStage"]
    real = [c for c in avail if c and c > 0]
    en = (rec.get("view", {}).get("own", {}).get("energy", {}) or {}).get("active", 0)
    if real:
        passes_with_deploys += 1
        en_hist[en] = en_hist.get(en, 0) + 1
        if passes_with_deploys <= 12:
            print("g%s t%s en=%s realDeploys=%s" % (
                rec["game"], rec["turn"], en, sorted(set(real))))

# Live-set confirms are a DIFFERENT phase. This check used to be an `elif`
# behind the `phase == "Main"` filter above, so it could never run and both
# counters always printed 0.
for rec in records:
    if rec.get("event") != "decision":
        continue
    if not str(rec.get("phase", "")).startswith("LiveCardSet"):
        continue
    if rec.get("selection_operation") != "confirm":
        continue
    total_sets += 1
    sel = rec.get("live_selected_hand_indices_before") or []
    hand = rec.get("view", {}).get("own", {}).get("hand", [])
    n_live = sum(1 for i in sel if i < len(hand)
                 and hand[i] and hand[i].get("card_type") == "live_card")
    if sel and n_live == 0:
        junk_only_sets += 1
print("total Main Passes:", total_passes)
print("Passes with affordable nonzero-cost deploys:", passes_with_deploys)
print("energy distribution at those passes:", dict(sorted(en_hist.items())))
print("live-set confirms:", total_sets, "| junk-only sets:", junk_only_sets)
