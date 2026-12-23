#!/usr/bin/env python3
"""Per-card usage and dead-card diagnosis from bot_arena action traces.

For every card in a deck, measure:
  * how often it is PLAYED, and in how many games
  * how often the bot was OFFERED it but chose something else (BOT-DECLINED)
  * win lift when played (win condition vs filler)
  * whether a never-played card is mechanically unplayable in this deck
    (cost beyond the energy curve, or live colours the deck cannot supply)

A card that is never offered is a DECK/draw problem; a card offered many times
but never played is a v15 policy problem. `--compare v8` runs a second policy
so a card v8 plays and v15 does not is flagged as BOT-SPECIFIC.

Usage:
  py -3 tools/card_usage.py --deck aqours_cup --games 200
  py -3 tools/card_usage.py --deck aqours_cup --games 200 --compare v8
"""
import argparse
import csv
import json
import os
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import deck_audit as da

sys.stdout.reconfigure(encoding="utf-8")
TRACE = os.path.join(da.REPO_ROOT, "test_output", "bot_arena_trace.csv")


def run_trace(deck, games, seed, jobs, bot, exe=None):
    """Return (chosen, offered, outcomes) for one policy."""
    out_path = os.path.join(tempfile.gettempdir(), "rabuka_card_usage_outcomes.csv")
    cmd = [exe or da.ARENA_EXE, bot, bot, "0", deck, "--games", str(games),
           "--seed", str(seed), "--jobs", str(jobs), "--trace",
           "--outcomes", out_path]
    r = subprocess.run(cmd, cwd=da.ENGINE_DIR, capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    if r.returncode != 0:
        raise RuntimeError(f"arena failed: {r.stderr[-1500:]}")
    chosen, offered = {}, {}
    with open(TRACE, encoding="utf-8", errors="replace") as f:
        rows = csv.reader(f)
        next(rows, None)  # header
        for row in rows:
            if len(row) < 6:
                continue
            act = row[4]
            is_option = act.startswith("OPT")
            # Option rows carry an extra action-name column:
            #   OPT1,play_member_to_stage,PL!S-...,...
            # so the card number is field 6 there, field 5 on chosen rows.
            idx = 6 if is_option else 5
            cno = (row[idx] if len(row) > idx else "").strip()
            if not cno or cno == "pass":
                continue
            target = offered if is_option else chosen
            key = da.base_no(cno)  # P and P+ are the same card identity
            entry = target.setdefault(key, {"n": 0, "games": set(), "turns": []})
            entry["n"] += 1
            entry["games"].add(row[0])
            try:
                entry["turns"].append(int(row[1] or 0))
            except ValueError:
                pass
    outcomes = {}
    with open(out_path, encoding="utf-8", errors="replace") as f:
        for row in csv.DictReader(f):
            g = row.get("game", "")
            try:
                outcomes[g] = (int(row["success_p1"]) > int(row["success_p2"]),
                               int(row["success_p2"]) > int(row["success_p1"]))
            except (ValueError, KeyError):
                pass
    return chosen, offered, outcomes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--deck", required=True)
    ap.add_argument("--games", type=int, default=200)
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--jobs", type=int, default=12)
    ap.add_argument("--bot", default="v15")
    ap.add_argument("--exe", default=None, help="arena executable (default: release bot_arena)")
    ap.add_argument("--compare", default=None, help="second bot for per-card play counts")
    ap.add_argument("--out", default=None, help="write full JSON report here")
    args = ap.parse_args()

    db = da.load_cards()
    entries = da.parse_deck(os.path.join(da.DECKS_DIR, args.deck + ".txt"))
    deck_cards = {}
    for cno, q in entries:
        # Keyed by BASE identity (a deck may list two printings of one card,
        # or a `P` and a `P＋`), so the quantities must SUM - last-wins
        # under-counted 39% of decks. Keep a printing that resolves for the
        # name lookup, preferring the first one that does.
        base = da.base_no(cno)
        card = db.get(da.norm_no(cno))
        if base in deck_cards:
            kept_no, kept_q, kept_card = deck_cards[base]
            deck_cards[base] = (
                kept_no if kept_card is not None else cno,
                kept_q + q,
                kept_card if kept_card is not None else card,
            )
        else:
            deck_cards[base] = (cno, q, card)

    exe = args.exe or da.ARENA_EXE
    print(f"Card usage: {args.deck}, {args.games}g/seat, bot={args.bot}"
          + (f", compare={args.compare}" if args.compare else ""), flush=True)
    chosen, offered, outcomes = run_trace(args.deck, args.games, args.seed, args.jobs, args.bot, exe)
    other = None
    if args.compare:
        other, _, _ = run_trace(args.deck, args.games, args.seed, args.jobs, args.compare, exe)

    # Baseline win rate for the deck (both seats pooled).
    base_w = sum(1 for a, b in outcomes.values() if a)
    base_l = sum(1 for a, b in outcomes.values() if b)
    base_rate = base_w / max(1, base_w + base_l)
    print(f"baseline wins={base_w}-{base_l} ({100*base_rate:.1f}%) over "
          f"{len(outcomes)} games", flush=True)
    print(f"{'card_no':18s} {'qty':3s} {'play':5s} {'games':5s} {'offer':5s} {'rate':5s} "
          f"{'lastT':5s} {'cmp':4s} verdict  name", flush=True)
    print("-" * 110, flush=True)

    report = []
    for key, (cno, q, card) in deck_cards.items():
        c = chosen.get(key, {"n": 0, "games": set(), "turns": []})
        o = offered.get(key, {"n": 0, "games": set(), "turns": []})
        cmp_n = other.get(key, {}).get("n", 0) if other else 0
        last_turn = max(c["turns"], default=0)
        # Win lift: compare game outcomes where this card was played to baseline.
        wins = losses = 0
        for g in c["games"]:
            if g in outcomes:
                a, b = outcomes[g]
                wins += int(a)
                losses += int(b)
        rate = wins / max(1, wins + losses) if wins + losses else 0.0
        lift = 100.0 * (rate - base_rate)
        verdict = []
        if card and card.get("type") == "エネルギー":
            # The engine auto-fills the energy deck; energy cards are never
            # actions, so zero plays/offers is correct, not a dead card.
            verdict.append("ENERGY-AUTO")
        elif c["n"] == 0:
            if card and card.get("type") == "ライブ":
                # The live-set solver does not emit OPT rows; offer counts are
                # only meaningful for Main-phase member actions.
                verdict.append("LIVE-NEVER-PLAYED")
            elif o["n"] >= 3:
                verdict.append("BOT-DECLINED")
            else:
                verdict.append("DECK-NEVER-OFFERED")
            if card:
                cost = int(card.get("cost") or 0)
                if card.get("type") == "メンバー" and cost >= 16:
                    # ~8 energy by T7 + one baton anchor; beyond that a card is
                    # effectively unplayable in any realistic game.
                    verdict.append("UNPLAYABLE-COST")
                elif card.get("type") == "メンバー" and cost >= 11:
                    verdict.append("HIGH-COST")
            if args.compare and cmp_n >= 3:
                verdict.append("BOT-SPECIFIC")
        elif lift >= 8.0:
            verdict.append("WIN-CONDITION")
        elif c["n"] <= 1:
            verdict.append("RARELY-PLAYED")
        print(f"{str(cno)[:18]:18s} {q:3d} {c['n']:5d} {len(c['games']):5d} {o['n']:5d} "
              f"{100*rate:5.1f} {last_turn:5d} {cmp_n:4d} {'/'.join(verdict) or '-':28s} "
              f"{(card or {}).get('name','')}", flush=True)
        report.append({
            "card_no": cno, "qty": q, "name": (card or {}).get("name", ""),
            "plays": c["n"], "offers": o["n"], "games": len(c["games"]),
            "win_rate_when_played": rate, "lift_pp": lift,
            "last_turn": last_turn, "other_plays": cmp_n,
            "verdict": verdict,
        })
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump({"deck": args.deck, "games": args.games,
                       "baseline": base_rate, "cards": report}, f,
                      ensure_ascii=False, indent=2)
        print(f"Wrote {args.out}", flush=True)


if __name__ == "__main__":
    main()
