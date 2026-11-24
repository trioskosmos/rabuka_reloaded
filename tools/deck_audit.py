#!/usr/bin/env python3
"""Static + v15-gauntlet Deck Auditor for Loveca (Rabuka).

Evaluates every deck purely on mathematical & gameplay merit (never discarding
high-point / restricted lists):
  Tier 1 (instant, <1ms/deck):
    - Structure (Members / Lives / Energy)
    - Exact hypergeometric T1 starter hit%, T2 Baton-bridge%, T2 live hit%
    - Blade-heart density (1 - non-blade rate), score-icon%, draw-icon%
    - Color supply vs live requirement coverage (flags orphan colors)
    - Engine utility counts (waitroom recover, look/dig, energy ramp, multi-live)
    - Automatic archetype classification (Aggro / Midrange / Ramp / Unbalanced)
  Tier 2 (--arena):
    - Cross-deck v15 vs v15 gauntlet (both seats) via bot_arena --deck2
"""
import argparse
import glob
import json
import math
import os
import re
import subprocess
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CARDS_JSON = os.path.join(REPO_ROOT, "cards", "cards.json")
DECKS_DIR = os.path.join(REPO_ROOT, "web_ui", "decks")
_RELEASE_ARENA = r"C:\Users\trios\AppData\Local\Temp\rabuka_target\release\bot_arena.exe"
_DEV_ARENA = r"C:\Users\trios\AppData\Local\Temp\rabuka_target\arena\bot_arena.exe"
ARENA_EXE = _RELEASE_ARENA if os.path.exists(_RELEASE_ARENA) else _DEV_ARENA
ENGINE_DIR = os.path.join(REPO_ROOT, "engine")


def norm_no(s: str) -> str:
    return s.strip().replace("＋", "+").upper()


def load_cards():
    with open(CARDS_JSON, encoding="utf-8") as f:
        raw = json.load(f)
    by_norm = {}
    for k, v in raw.items():
        by_norm[norm_no(k)] = v
        if "card_no" in v:
            by_norm[norm_no(v["card_no"])] = v
    return by_norm


def parse_deck(path: str):
    entries = []
    with open(path, encoding="utf-8", errors="ignore") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or line.startswith("//"):
                continue
            m1 = re.match(r"^(\d+)\s*[xX×]\s*(.+)$", line)
            m2 = re.match(r"^(.+?)\s*[xX×]\s*(\d+)$", line)
            if m1:
                cno, cnt = m1.group(2).strip(), int(m1.group(1))
            elif m2:
                cno, cnt = m2.group(1).strip(), int(m2.group(2))
            else:
                cno, cnt = line, 1
            entries.append((cno, cnt))
    return entries


def p_hit_at_least_one(N: int, K: int, draws: int) -> float:
    if K <= 0 or draws <= 0 or N <= 0:
        return 0.0
    if K >= N or draws > N - K:
        return 1.0
    p_miss = math.comb(N - K, draws) / math.comb(N, draws)
    return 1.0 - p_miss


def p_t1_with_mulligan(N: int, K_t1: int) -> float:
    """Exact P(>=1 T1 starter by Turn 1 Main) assuming you mulligan all 6 cards if you miss."""
    if K_t1 <= 0 or N < 7:
        return 0.0
    # Miss initial 6, return 6 and redraw 6 + T1 draw 1 = 7 draws from N
    p_miss_init = (math.comb(N - K_t1, 6) / math.comb(N, 6)) if K_t1 <= N - 6 else 0.0
    p_miss_after = (math.comb(N - K_t1, 7) / math.comb(N, 7)) if K_t1 <= N - 7 else 0.0
    return 1.0 - p_miss_init * p_miss_after


def analyze_deck(name: str, entries, db):
    members, lives, energies, unknown = [], [], [], []
    for cno, cnt in entries:
        card = db.get(norm_no(cno))
        if card is None:
            unknown.append((cno, cnt))
            continue
        t = card.get("type", "")
        for _ in range(cnt):
            if t == "メンバー":
                members.append(card)
            elif t == "ライブ":
                lives.append(card)
            elif t == "エネルギー":
                energies.append(card)

    main = members + lives
    N = len(main)
    if N == 0:
        return None

    # Cost buckets
    c_le4 = sum(1 for c in members if int(c.get("cost") or 0) <= 4)
    c_4 = sum(1 for c in members if int(c.get("cost") or 0) == 4)
    c_5_10 = sum(1 for c in members if 5 <= int(c.get("cost") or 0) <= 10)
    c_11p = sum(1 for c in members if int(c.get("cost") or 0) >= 11)
    max_cost = max((int(c.get("cost") or 0) for c in members), default=0)
    avg_cost = sum(int(c.get("cost") or 0) for c in members) / max(1, len(members))

    # Exact opening probabilities
    p_t1 = p_t1_with_mulligan(N, c_le4)
    # T2 baton target: 5..=9 (reachable from 4c + 5e) or 2nd starter if no 5..10
    k_t2 = c_5_10 if c_5_10 > 0 else c_le4
    # By T2 you've seen ~10 cards (6 init + ~3 mull + T1 draw + T2 draw)
    p_t2_curve = p_hit_at_least_one(N, k_t2, min(N, 10))
    p_t2_live = p_hit_at_least_one(N, len(lives), min(N, 10))

    # Yell blade-heart density (1 - non-blade rate), score icons, draw icons
    blade_cards = 0
    score_icons = 0
    draw_icons = 0
    supply_colors = {f"heart0{i}": 0.0 for i in range(1, 7)}
    supply_wild = 0.0
    for c in main:
        bh = c.get("blade_heart") or {}
        has_heart_bh = False
        for k, v in bh.items():
            val = float(v or 0)
            if val <= 0:
                continue
            if k.startswith("b_heart0") and len(k) >= 9:
                hk = "heart0" + k[-1]
                if hk in supply_colors:
                    supply_colors[hk] += val * 0.5
                has_heart_bh = True
            elif k == "b_all":
                supply_wild += val * 0.5
                has_heart_bh = True
            elif "score" in k:
                score_icons += 1
            elif "draw" in k:
                draw_icons += 1
        if has_heart_bh:
            blade_cards += 1

    for c in members:
        base = c.get("base_heart") or {}
        for k, v in base.items():
            if k in supply_colors:
                supply_colors[k] += float(v or 0)
            elif k in ("heart07", "b_all", "all"):
                supply_wild += float(v or 0)

    blade_pct = 100.0 * blade_cards / N
    score_icon_pct = 100.0 * score_icons / N
    draw_icon_pct = 100.0 * draw_icons / N

    # Live profile & color coverage
    live_scores = [int(c.get("score") or 0) for c in lives]
    avg_live_score = sum(live_scores) / max(1, len(live_scores))
    max_live_score = max(live_scores, default=0)
    cheap_lives = 0
    color_cov_sum = 0.0
    orphan_colors = set()
    tot_supply = sum(supply_colors.values()) + supply_wild
    for c in lives:
        nh = c.get("need_heart") or {}
        tot_req = sum(int(v or 0) for v in nh.values())
        if tot_req <= 5:
            cheap_lives += 1
        col_req = 0
        col_ok = 0.0
        for k, v in nh.items():
            req = int(v or 0)
            if req <= 0 or k not in supply_colors:
                continue
            col_req += req
            # Relative share of this color in deck supply
            share = (supply_colors[k] + 0.5 * supply_wild) / max(1.0, tot_supply)
            if share >= 0.08:
                col_ok += req
            elif share > 0.02:
                col_ok += req * (share / 0.08)
            else:
                orphan_colors.add(k)
        color_cov_sum += (col_ok / col_req) if col_req > 0 else 1.0
    color_match_pct = 100.0 * color_cov_sum / max(1, len(lives))

    # Engine utility counts
    n_recover = sum(1 for c in members if "控え室から" in (c.get("ability") or "") and "手札に加える" in (c.get("ability") or ""))
    n_dig = sum(1 for c in members if "上から" in (c.get("ability") or "") and "見る" in (c.get("ability") or ""))
    n_ramp = sum(1 for c in main if "エネルギーデッキから" in (c.get("ability") or "") or "アクティブにする" in (c.get("ability") or ""))
    n_multi = sum(1 for c in main if "ライブ中のカードが" in (c.get("ability") or ""))

    # Archetype classification (pure math)
    if N != 60 or len(lives) < 6 or len(lives) > 16 or p_t1 < 0.85:
        arch = "Unbalanced"
    elif cheap_lives >= len(lives) * 0.55 and avg_cost <= 6.5 and max_live_score <= 4:
        arch = "Aggro(T3-4)"
    elif c_11p >= 12 or n_ramp >= 4 or max_live_score >= 6:
        arch = "Ramp/Big(T5)"
    else:
        arch = "Midrange(T4-5)"

    # Composite static deck score (0-100)
    struct_ok = 1.0 if (N == 60 and 10 <= len(lives) <= 14) else 0.7
    s_t1 = min(1.0, p_t1 / 0.97) * 22.0
    s_t2 = min(1.0, p_t2_curve / 0.92) * 14.0
    s_live = min(1.0, p_t2_live / 0.88) * 10.0
    s_blade = max(0.0, min(1.0, (blade_pct - 50.0) / 35.0)) * 22.0
    s_color = (color_match_pct / 100.0) * 14.0
    s_ceil = min(1.0, (avg_live_score / 4.2)) * 10.0
    s_util = min(1.0, (n_recover + n_dig + n_ramp) / 14.0) * 8.0
    static_score = struct_ok * (s_t1 + s_t2 + s_live + s_blade + s_color + s_ceil + s_util)

    return {
        "name": name,
        "M": len(members),
        "L": len(lives),
        "E": len(energies),
        "unk": len(unknown),
        "c_le4": c_le4,
        "c_5_10": c_5_10,
        "c_11p": c_11p,
        "max_c": max_cost,
        "p_t1": p_t1 * 100.0,
        "p_t2": p_t2_curve * 100.0,
        "blade_pct": blade_pct,
        "score_ic": score_icon_pct,
        "color_pct": color_match_pct,
        "avg_lsc": avg_live_score,
        "max_lsc": max_live_score,
        "util": n_recover + n_dig + n_ramp,
        "multi": n_multi,
        "arch": arch,
        "orphans": sorted(orphan_colors),
        "score": static_score,
    }


WIN_RE = re.compile(r"P1\([^)]+\)\s+(\d+)\s+-\s+P2\([^)]+\)\s+(\d+)")


def run_gauntlet(deck_name: str, opponents, games_per_seat: int, seed: int, jobs: int):
    tot_w, tot_l = 0, 0
    per_opp = []
    for opp in opponents:
        if opp == deck_name:
            # Exact mirror baseline: 50% over 2*games_per_seat games.
            tot_w += games_per_seat
            tot_l += games_per_seat
            per_opp.append(f"{opp}=50%")
            continue
        # Seat 1: deck_name vs opp
        cmd1 = [
            ARENA_EXE, "v15", "v15", "0", deck_name,
            "--deck2", opp, "--games", str(games_per_seat),
            "--seed", str(seed), "--jobs", str(jobs),
        ]
        r1 = subprocess.run(cmd1, cwd=ENGINE_DIR, capture_output=True, text=True)
        m1 = WIN_RE.search(r1.stdout)
        if not m1:
            return None
        w1, l1 = int(m1.group(1)), int(m1.group(2))
        # Seat 2: opp vs deck_name
        cmd2 = [
            ARENA_EXE, "v15", "v15", "0", opp,
            "--deck2", deck_name, "--games", str(games_per_seat),
            "--seed", str(seed), "--jobs", str(jobs),
        ]
        r2 = subprocess.run(cmd2, cwd=ENGINE_DIR, capture_output=True, text=True)
        m2 = WIN_RE.search(r2.stdout)
        if not m2:
            return None
        l2, w2 = int(m2.group(1)), int(m2.group(2))
        ow, ol = w1 + w2, l1 + l2
        tot_w += ow
        tot_l += ol
        per_opp.append(f"{opp}={100.0 * ow / max(1, ow + ol):.0f}%")
    return tot_w, tot_l, per_opp


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--arena", action="store_true", help="Run v15 cross-deck gauntlet")
    ap.add_argument("--games", type=int, default=40, help="Games per seat per gauntlet opponent")
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--jobs", type=int, default=(os.cpu_count() or 8), help="Worker threads per arena run")
    ap.add_argument("--only", nargs="*", help="Filter to specific deck stems")
    args = ap.parse_args()

    db = load_cards()
    paths = sorted(glob.glob(os.path.join(DECKS_DIR, "*.txt")))
    rows = []
    for p in paths:
        stem = os.path.splitext(os.path.basename(p))[0]
        if args.only and stem not in args.only:
            continue
        r = analyze_deck(stem, parse_deck(p), db)
        if r:
            rows.append(r)

    rows.sort(key=lambda r: r["score"], reverse=True)
    hdr = (
        f"{'Deck':24s} {'M/L':5s} {'<=4/5-10/11+':12s} {'T1%':5s} {'Bld%':5s} "
        f"{'Col%':5s} {'LSc':7s} {'Utl':3s} {'Arch':14s} {'Stat':5s}"
    )
    print(hdr)
    print("-" * len(hdr))
    for r in rows:
        curve = f"{r['c_le4']:2d}/{r['c_5_10']:2d}/{r['c_11p']:2d}"
        lsc = f"{r['avg_lsc']:.1f}/{r['max_lsc']:d}"
        print(
            f"{r['name']:24s} {r['M']:2d}/{r['L']:2d} {curve:12s} "
            f"{r['p_t1']:5.1f} {r['blade_pct']:5.1f} {r['color_pct']:5.1f} "
            f"{lsc:7s} {r['util']:3d} {r['arch']:14s} {r['score']:5.1f}"
        )

    if args.arena:
        gauntlet = ["5CP3Z idou", "aqours_cup", "nijigaku_cup"]
        print(f"\n=== Tier 2: v15 Cross-Deck Gauntlet vs {gauntlet} ({args.games}g/seat/opp) ===")
        results = []
        for r in rows:
            if r["M"] + r["L"] != 60 or r["L"] == 0 or r["name"].startswith("bp7_") or r["name"] == "5ZNN5 sakkakubibi":
                continue
            res = run_gauntlet(r["name"], gauntlet, args.games, args.seed, args.jobs)
            if res:
                w, l, per_opp = res
                pct = 100.0 * w / max(1, w + l)
                results.append((pct, w, l, r["score"], r["name"], r["arch"], " ".join(per_opp)))
                print(f"  {r['name']:24s} | v15 gauntlet: {w:3d}-{l:3d} ({pct:5.1f}%) | static={r['score']:5.1f} | {' '.join(per_opp)}", flush=True)
        results.sort(reverse=True)
        print("\n=== Ranked by Actual v15 Gauntlet Win% ===")
        for i, (pct, w, l, sc, nm, arch, detail) in enumerate(results, 1):
            print(f"  {i:2d}. {nm:24s} {pct:5.1f}% ({w:3d}-{l:3d}) | static={sc:5.1f} | {detail}")


if __name__ == "__main__":
    main()
