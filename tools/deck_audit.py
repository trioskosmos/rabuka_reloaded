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
  --cards / --brick-test:
    - Per-card synergy audit / zero-synergy brick injection
  --optimize DECK:
    - Tier-1 proposals for the worst-fit slots (same group/color/curve), then
      a paired v15 screen, a fresh-seed confirm, and a combined-deck gate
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
# A16: honour $TEMP (the AGENTS.md working CARGO_TARGET_DIR form lives
# under it on any machine), overridable wholesale via BOT_ARENA_EXE.
import tempfile

_RELEASE_ARENA = os.path.join(
    tempfile.gettempdir(), "rabuka_target", "release", "bot_arena.exe"
)
_DEV_ARENA = os.path.join(
    tempfile.gettempdir(), "rabuka_target", "arena", "bot_arena.exe"
)
ARENA_EXE = os.environ.get("BOT_ARENA_EXE") or (
    _RELEASE_ARENA if os.path.exists(_RELEASE_ARENA) else _DEV_ARENA
)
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

    # Composite static deck score (0-100):
    # Incorporates early-turn live availability (req <= 6) and mid-curve density
    # so decks like `fade deck` (zero early lives + hollow 5-10 curve) are caught.
    early_lives_6 = sum(
        1 for c in lives if sum(int(v or 0) for v in (c.get("need_heart") or {}).values()) <= 6
    )
    struct_ok = 1.0 if (N == 60 and 10 <= len(lives) <= 14) else 0.7
    s_t1 = min(1.0, p_t1 / 0.97) * 20.0
    s_t2 = min(1.0, p_t2_curve / 0.92) * 12.0
    s_mid = min(1.0, c_5_10 / 7.0) * 6.0
    s_live = min(1.0, p_t2_live / 0.88) * 8.0
    s_early_l = min(1.0, early_lives_6 / 2.0) * 8.0
    s_blade = max(0.0, min(1.0, (blade_pct - 50.0) / 35.0)) * 18.0
    s_color = (color_match_pct / 100.0) * 12.0
    s_ceil = min(1.0, (avg_live_score / 4.2)) * 8.0
    s_util = min(1.0, (n_recover + n_dig + n_ramp) / 14.0) * 8.0
    static_score = struct_ok * (s_t1 + s_t2 + s_mid + s_live + s_early_l + s_blade + s_color + s_ceil + s_util)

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


def audit_cards(entries, db):
    """Per-card synergy & dead-weight scorer for a decklist."""
    # Aggregate by CARD identity, not printing: `P` and `P＋` are one card
    # (same number, different art). norm_no keeps the trailing '+', so it is
    # for database lookups only; base_no is the identity key for quantities.
    qty_by_no = {}
    for cno, qty in entries:
        k = base_no(cno)
        qty_by_no.setdefault(k, [cno, 0])[1] += qty

    cards = [(k, q, db.get(norm_no(disp)))
             for k, (disp, q) in qty_by_no.items() if db.get(norm_no(disp))]
    main_cards = [(k, q, c) for k, q, c in cards if c.get("type") in ("メンバー", "ライブ")]
    lives = [(k, q, c) for k, q, c in main_cards if c.get("type") == "ライブ"]

    # Dominant tribal group & whether the deck actually cares about tribal tags
    group_counts = {}
    tribal_refs = 0
    needed_colors = set()
    member_colors = {}
    for _, q, c in main_cards:
        s = str(c.get("series") or "")
        if s:
            group_counts[s] = group_counts.get(s, 0) + q
        ab = c.get("ability") or ""
        if any(tag in ab for tag in ("『Aqours』", "『Liella!』", "『虹ヶ咲』", "『μ's』", "『蓮ノ空』")):
            tribal_refs += q
        if c.get("type") == "メンバー":
            for hk, v in (c.get("base_heart") or {}).items():
                if hk.startswith("heart0") and hk != "heart00":
                    member_colors[hk] = member_colors.get(hk, 0) + int(v or 0) * q
    tot_mem_col = sum(member_colors.values())
    dom_group = max(group_counts, key=group_counts.get) if group_counts else ""
    dom_share = group_counts.get(dom_group, 0) / max(1, sum(group_counts.values()))
    tribal_deck = (tribal_refs >= 8 and dom_share >= 0.65)

    for _, _, c in lives:
        for hk, v in (c.get("need_heart") or {}).items():
            if hk.startswith("heart0") and hk != "heart00" and int(v or 0) > 0:
                needed_colors.add(hk)

    rows = []
    for k, q, c in main_cards:
        t = c.get("type")
        ab = (c.get("ability") or "").strip()
        bh = c.get("blade_heart") or {}
        has_bh = any(float(v or 0) > 0 for bk, v in bh.items() if bk.startswith("b_heart") or bk == "b_all")
        has_score_ic = any(float(v or 0) > 0 for bk, v in bh.items() if "score" in bk)
        series = str(c.get("series") or "")
        flags = []

        fit = 55.0
        # 1. Tribal synergy
        if tribal_deck and series and series != dom_group:
            # Allow multi-series cards that include dom_group
            if dom_group not in series:
                fit -= 22.0
                flags.append("OFF-GROUP")
        elif tribal_deck and dom_group in series:
            fit += 10.0

        # 2. Blade heart
        if has_bh:
            fit += 14.0
        else:
            fit -= 16.0
            flags.append("NO-BLADE")
        if has_score_ic:
            fit += 5.0

        if t == "メンバー":
            cost = int(c.get("cost") or 0)
            blade = int(c.get("blade") or 0)
            base_h = c.get("base_heart") or {}
            tot_h = sum(int(v or 0) for v in base_h.values())
            matched_h = sum(int(v or 0) for hk, v in base_h.items() if hk in needed_colors or hk in ("heart07", "all", "b_all"))
            if needed_colors and tot_h > 0 and matched_h == 0:
                fit -= 18.0
                flags.append("OFF-COLOR")
            elif matched_h > 0:
                fit += min(12.0, matched_h * 4.0)
            # Stat efficiency + ability utility
            eff = (tot_h + 0.75 * blade) / max(2.0, float(cost))
            fit += max(-8.0, min(10.0, (eff - 0.55) * 20.0))
            if ab:
                fit += 8.0
                if "手札に加える" in ab or "上から" in ab or "アクティブにする" in ab or "ライブ開始時" in ab:
                    fit += 6.0
            else:
                fit -= 6.0
                flags.append("VANILLA")
        else:
            # Live card: check color alignment + score/req ratio
            sc = int(c.get("score") or 0)
            nh = c.get("need_heart") or {}
            tot_req = sum(int(v or 0) for v in nh.values())
            orphan_req = 0
            for hk, v in nh.items():
                if hk.startswith("heart0") and hk != "heart00" and int(v or 0) > 0:
                    share = member_colors.get(hk, 0) / max(1, tot_mem_col)
                    if share < 0.05:
                        orphan_req += int(v or 0)
            if orphan_req >= 3:
                fit -= 30.0
                flags.append("UNPASSABLE-COLOR")
            elif orphan_req > 0:
                fit -= 15.0
                flags.append("OFF-COLOR")
            if tot_req <= 5:
                fit += 10.0
            elif sc >= 5:
                fit += 8.0
            if ab:
                fit += 8.0

        rows.append({
            "card_no": c.get("card_no", k),
            "name": c.get("name", ""),
            "type": "M" if t == "メンバー" else "L",
            "qty": q,
            "cost_or_sc": int(c.get("cost") or 0) if t == "メンバー" else int(c.get("score") or 0),
            "fit": max(0.0, min(100.0, fit)),
            "flags": flags,
        })

    rows.sort(key=lambda r: (r["fit"], r["card_no"]))
    return rows, dom_group, tribal_deck


def base_no(card_no: str) -> str:
    """Identity key: a printing/rarity suffix is not part of card identity."""
    return norm_no(card_no).rsplit("-", 1)[0]


def replace_copies(entries, out_no, in_no, qty):
    """Replace `qty` copies in place so deck order (and a revert) stays exact."""
    k_out, k_in = norm_no(out_no), norm_no(in_no)
    if k_out == k_in:
        return list(entries)
    have = sum(q for cno, q in entries if norm_no(cno) == k_out)
    if have == 0:
        return list(entries)
    take, result = min(qty, have), []
    for cno, q in entries:
        k = norm_no(cno)
        if k == k_out:
            use = min(q, take)
            if q - use > 0:
                result.append((cno, q - use))
            if use > 0:
                result.append((in_no, use))
                take -= use
        elif k == k_in:
            # Any pre-existing copies are folded into the replaced slot.
            continue
        else:
            result.append((cno, q))
    if take > 0:
        result.append((in_no, take))
    return result


# The colourless wildcard heart: cards.json spells it `heart0`, the Rust side
# calls it Heart00. BOTH spellings must be excluded from colour needs/supply -
# the old guard compared only against "heart00", which the corpus never uses.
WILDCARD_HEART_KEYS = ("heart0", "heart00")


def color_context(entries, db):
    """Colors the deck's lives need and the member supply available to pay them."""
    needed, supply = set(), {}
    for cno, q in entries:
        c = db.get(norm_no(cno))
        if not c:
            continue
        if c.get("type") == "ライブ":
            for hk, v in (c.get("need_heart") or {}).items():
                if (
                    hk.startswith("heart0")
                    and hk not in WILDCARD_HEART_KEYS
                    and int(v or 0) > 0
                ):
                    needed.add(hk)
        elif c.get("type") == "メンバー":
            for hk, v in (c.get("base_heart") or {}).items():
                if hk.startswith("heart0") and hk not in WILDCARD_HEART_KEYS:
                    supply[hk] = supply.get(hk, 0) + int(v or 0) * q
    return needed, supply


def cost_band(card, is_member):
    """Cheap / mid / finisher bucket; swaps stay in the same curve slot."""
    if is_member:
        c = int(card.get("cost") or 0)
        return 0 if c <= 4 else (1 if c <= 10 else 2)
    sc = int(card.get("score") or 0)
    return 0 if sc <= 2 else (1 if sc <= 4 else 2)


def candidate_pool(entries, db, target, dom_group, tribal, needed, supply, used):
    """Same-group / same-color / same-curve cards eligible to replace `target`."""
    tno = norm_no(target["card_no"])
    tc = db.get(tno)
    if not tc:
        return []
    is_member = tc.get("type") == "メンバー"
    band = cost_band(tc, is_member)
    req = sum(int(v or 0) for v in (tc.get("need_heart") or {}).values())
    in_deck = {norm_no(cno) for cno, _ in entries}
    bases = {base_no(cno) for cno, _ in entries}
    tot_supply = max(1, sum(supply.values()))
    out, seen_bases = [], set()
    for key, card in db.items():
        if card.get("type") != ("メンバー" if is_member else "ライブ"):
            continue
        b = base_no(key)
        if key in in_deck or b in bases or b in seen_bases or key in used:
            continue
        if tribal and dom_group and dom_group not in str(card.get("series") or ""):
            continue
        if cost_band(card, is_member) != band:
            continue
        if is_member:
            base_h = card.get("base_heart") or {}
            matched = sum(int(v or 0) for hk, v in base_h.items()
                          if hk in needed or hk in ("heart07", "all", "b_all"))
            if needed and matched == 0:
                continue
        else:
            nh = card.get("need_heart") or {}
            if abs(sum(int(v or 0) for v in nh.values()) - req) > 4:
                continue
            orphan = sum(int(v or 0) for hk, v in nh.items()
                         if hk.startswith("heart0") and hk != "heart00"
                         and int(v or 0) > 0
                         and supply.get(hk, 0) / tot_supply < 0.05)
            if orphan >= 3:
                continue
        seen_bases.add(b)
        out.append((key, card))
    return out


def proposal_score(swapped, db, name, base_score, in_no, target_fit):
    """Static curve delta + per-card fit gain for one proposed swap."""
    st = analyze_deck(name, swapped, db)
    rows, _, _ = audit_cards(swapped, db)
    fit = next((r["fit"] for r in rows if norm_no(r["card_no"]) == norm_no(in_no)), 0.0)
    return (st["score"] - base_score, fit - target_fit, fit)


def arena_duel(cand_entries, opp_entries, games, seed, jobs):
    """Play two decklists against each other in both seats; clean up temp decks."""
    c_stem, o_stem = "_tmp_opt_cand", "_tmp_opt_opp"
    paths = [os.path.join(DECKS_DIR, s + ".txt") for s in (c_stem, o_stem)]
    try:
        for path, entries in zip(paths, (cand_entries, opp_entries)):
            with open(path, "w", encoding="utf-8") as f:
                for cno, q in entries:
                    f.write(f"{cno} x {q}\n")
        res = run_gauntlet(c_stem, [o_stem], games, seed, jobs)
        return (res[0], res[1]) if res else None
    finally:
        for path in paths:
            if os.path.exists(path):
                os.remove(path)


def win_pct(w, l):
    return 100.0 * w / max(1, w + l)


def optimize_deck(deck_name, args, db):
    path = os.path.join(DECKS_DIR, deck_name + ".txt")
    if not os.path.exists(path):
        print(f"Deck not found: {path}")
        return
    base_entries = parse_deck(path)
    base_stat = analyze_deck(deck_name, base_entries, db)
    if not base_stat:
        print("Deck has no main cards")
        return
    confirm_games = args.confirm_games or 2 * args.games
    print(f"=== Deck Optimizer: {deck_name} (base static={base_stat['score']:.1f}) ===")
    print(f"    up to {args.slots} swaps, {args.candidates} candidates each, "
          f"{args.games}g/seat screen + {confirm_games}g/seat confirm, "
          f"accept > {50.0 + args.min_edge:.1f}% pooled")

    # Hill-climb: each accepted swap becomes the baseline for the next slot, so
    # interactions between swaps are measured rather than assumed independent.
    current = list(base_entries)
    accepted, used, tried = [], set(), set()
    for step in range(args.slots):
        stat = analyze_deck(deck_name, current, db)
        rows, dom, tribal = audit_cards(current, db)
        if not rows:
            break
        needed, supply = color_context(current, db)
        worst = sorted(rows, key=lambda r: (r["fit"], -r["qty"]))
        target = next((r for r in worst if norm_no(r["card_no"]) not in tried), None)
        if target is None:
            break
        tno = norm_no(target["card_no"])
        tried.add(tno)
        pool = candidate_pool(current, db, target, dom, tribal, needed, supply, used)
        scored = []
        for key, card in pool:
            swapped = replace_copies(current, tno, key, target["qty"])
            sd, fg, fit = proposal_score(swapped, db, deck_name, stat["score"], key, target["fit"])
            scored.append((sd, fg, fit, key, card, swapped))
        scored.sort(key=lambda x: (x[0], x[1]), reverse=True)
        shown = scored[:args.candidates]
        flags = ",".join(target["flags"]) or "ok"
        print(f"\n-- Worst-fit slot: {tno} ({target['name']}, x{target['qty']}, "
              f"fit={target['fit']:.1f}, flags={flags}) --")
        if not shown:
            print("   no same-group / same-color / same-curve candidates")
            continue
        print(f"   {'Candidate':18s} {'dStatic':8s} {'dFit':7s} {'Fit':6s} {'Screen':14s} Name")
        best = None
        for sd, fg, fit, key, card, swapped in shown:
            screen = "-"
            if not args.tier1_only:
                res = arena_duel(swapped, current, args.games, args.seed + 10 * step, args.jobs)
                if res:
                    w, l = res
                    screen = f"{w}-{l} ({win_pct(w, l):.1f}%)"
                    if best is None or (w - l) > (best[0] - best[1]):
                        best = (w, l, key, card, swapped)
                else:
                    screen = "ARENA-FAIL"
            print(f"   {key:18s} {sd:+8.2f} {fg:+7.1f} {fit:6.1f} {screen:14s} {card.get('name', '')}")
        if best is None:
            continue
        res = arena_duel(best[4], current, confirm_games, args.seed + 1 + 10 * step, args.jobs)
        if not res:
            print("   confirmation arena failed; no swap accepted")
            continue
        cw, cl = res
        pw, pl = best[0] + cw, best[1] + cl
        ok = win_pct(pw, pl) > 50.0 + args.min_edge
        print(f"   confirm {best[2]}: {cw}-{cl} on seed {args.seed + 1 + 10 * step}; "
              f"pooled {pw}-{pl} ({win_pct(pw, pl):.1f}%) -> {'ACCEPT' if ok else 'REJECT'}")
        if ok:
            current = best[4]
            accepted.append((tno, best[2], target["qty"]))
            used.add(best[2])

    if not accepted:
        if args.tier1_only:
            print("\nTier-1 only: no arena validation performed; re-run without --tier1-only to confirm.")
        else:
            print("\nNo swap cleared the confirmation gate.")
        return
    print("\n=== Validated swaps ===")
    for out_no, in_no, q in accepted:
        print(f"   {q}x {out_no} -> {in_no}")

    if not args.tier1_only:
        res = arena_duel(current, base_entries, confirm_games, args.seed + 100, args.jobs)
        if res:
            w, l = res
            print(f"Combined deck vs base: {w}-{l} ({win_pct(w, l):.1f}%) on seed {args.seed + 100}")
            while accepted and win_pct(w, l) <= 50.0 + args.min_edge:
                out_no, in_no, q = accepted.pop()
                current = replace_copies(current, in_no, out_no, q)
                used.discard(in_no)
                print(f"   combined gate failed; reverting {q}x {in_no} -> {out_no}")
                res = arena_duel(current, base_entries, confirm_games, args.seed + 100, args.jobs)
                if not res:
                    break
                w, l = res
                print(f"   re-checked: {w}-{l} ({win_pct(w, l):.1f}%)")

    if not accepted:
        print("\nNo swap survived the combined-deck gate.")
        return
    if args.apply:
        out_path = os.path.join(DECKS_DIR, deck_name + "_optimized.txt")
        with open(out_path, "w", encoding="utf-8") as f:
            for cno, q in current:
                f.write(f"{cno} x {q}\n")
        print(f"Wrote {out_path}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--arena", action="store_true", help="Run v15 cross-deck gauntlet")
    ap.add_argument("--games", type=int, default=40, help="Games per seat per gauntlet opponent")
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--jobs", type=int, default=(os.cpu_count() or 8), help="Worker threads per arena run")
    ap.add_argument("--only", nargs="*", help="Filter to specific deck stems")
    ap.add_argument("--cards", type=str, help="Show per-card synergy/dead-weight audit for one deck")
    ap.add_argument("--brick-test", nargs=2, metavar=("DECK", "BRICK_CARD"), help="Inject 4x BRICK_CARD into DECK and test static detection + v15 win-rate impact")
    ap.add_argument("--optimize", type=str, metavar="DECK", help="Propose + v15-validate replacements for the worst-fit cards in DECK")
    ap.add_argument("--slots", type=int, default=3, help="Number of worst-fit slots to optimize")
    ap.add_argument("--candidates", type=int, default=4, help="Top statically-ranked candidates to arena-test per slot")
    ap.add_argument("--confirm-games", type=int, default=0, help="Games/seat for fresh-seed confirmation (default: 2x --games)")
    ap.add_argument("--min-edge", type=float, default=0.0, help="Confirmation win%% must exceed 50 + this margin")
    ap.add_argument("--apply", action="store_true", help="Write accepted swaps to <deck>_optimized.txt")
    ap.add_argument("--tier1-only", action="store_true", help="Skip arena; print static proposals only")
    args = ap.parse_args()

    db = load_cards()
    if args.optimize:
        optimize_deck(args.optimize, args, db)
        return
    if args.cards:
        p = os.path.join(DECKS_DIR, args.cards + ".txt")
        entries = parse_deck(p)
        crows, dom, is_tribal = audit_cards(entries, db)
        print(f"=== Per-Card Synergy Audit: {args.cards} (group={dom or 'mixed'}, tribal={is_tribal}) ===")
        print(f"{'Fit':5s} {'T':1s} {'x':2s} {'C/S':3s} {'CardNo':18s} {'Flags':28s} Name")
        print("-" * 82)
        for cr in crows:
            fl = ",".join(cr["flags"]) if cr["flags"] else "ok"
            print(f"{cr['fit']:5.1f} {cr['type']:1s} {cr['qty']:2d} {cr['cost_or_sc']:3d} {cr['card_no']:18s} {fl:28s} {cr['name']}")
        return

    if args.brick_test:
        dk, brick_no = args.brick_test
        p = os.path.join(DECKS_DIR, dk + ".txt")
        entries = parse_deck(p)
        # Replace 4 copies of same-type cards (Live -> Live, Member -> Member)
        # so the deck stays a legal 48M / 12L structure.
        brick_card = db.get(norm_no(brick_no))
        brick_type = brick_card.get("type") if brick_card else "メンバー"
        replaced = 0
        bricked = []
        for cno, q in entries:
            c = db.get(norm_no(cno))
            if replaced < 4 and c and c.get("type") == brick_type:
                take = min(4 - replaced, q)
                replaced += take
                if q - take > 0:
                    bricked.append((cno, q - take))
                print(f"Replaced {take}x {cno} ({c.get('name')}) [{brick_type}] with {take}x {brick_no}")
            else:
                bricked.append((cno, q))
        bricked.append((brick_no, replaced))

        clean_stat = analyze_deck(dk, entries, db)
        brick_stat = analyze_deck(dk + "_bricked", bricked, db)
        crows, dom, is_tribal = audit_cards(bricked, db)
        rank = next((i + 1 for i, cr in enumerate(crows) if norm_no(cr["card_no"]) == norm_no(brick_no)), -1)
        brick_row = next((cr for cr in crows if norm_no(cr["card_no"]) == norm_no(brick_no)), None)
        print(f"\nTier 1 Static Score: {dk}={clean_stat['score']:.1f} -> bricked={brick_stat['score']:.1f} ({brick_stat['score']-clean_stat['score']:+.1f})")
        if brick_row:
            print(f"Per-Card Detector:   {brick_no} ranked #{rank}/{len(crows)} WORST (fit={brick_row['fit']:.1f}, flags={brick_row['flags']})")

        # Write temporary bricked deck in web_ui/decks, run v15 vs v15 (clean vs bricked), then delete
        tmp_stem = f"_tmp_brick_{dk}"
        tmp_path = os.path.join(DECKS_DIR, tmp_stem + ".txt")
        try:
            with open(tmp_path, "w", encoding="utf-8") as f:
                for cno, q in bricked:
                    f.write(f"{cno} x {q}\n")
            res = run_gauntlet(tmp_stem, [dk], args.games, args.seed, args.jobs)
            if res:
                w, l, _ = res
                pct = 100.0 * w / max(1, w + l)
                print(f"Tier 2 v15 Arena:    bricked vs clean = {w}-{l} ({pct:.1f}% over {w+l}g, delta={pct-50.0:+.1f} pp)")
        finally:
            if os.path.exists(tmp_path):
                os.remove(tmp_path)
        return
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
