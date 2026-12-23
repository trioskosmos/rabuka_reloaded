#!/usr/bin/env python3
"""Surrogate-assisted deck search: spend games on labels, not on every candidate.

Playing a million games is unnecessary if a few thousand labelled decks can
teach a cheap model which of a million generated decks is worth playing. The
model is trained ONLY on arena outcomes of randomly generated legal decks
(interventional data), never on hand-picked decks or static quality scores.

Workflow:
  1. Generate N random legal decks + one random anchor (no prior knowledge).
  2. Play every sample vs the anchor in both seats with V15_FAST; label = win rate.
  3. Fit ridge regression from deck-composition features to those labels.
  4. Generate M mutants of the best samples; rank ALL of them with the model
     (microseconds each), then validate the top K with real games.
  5. Report the best validated deck and write it out.

Usage:
  py -3 tools/deck_surrogate.py --samples 120 --games 12 --candidates 4000 \
      --final 16 --out surrogate_deck
"""
import argparse
import json
import os
import random
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import deck_audit as da
import deck_forge as df

sys.stdout.reconfigure(encoding="utf-8")


def features(deck, db):
    """Compositional features from card metadata only, normalised to deck size."""
    f = []
    members, lives = [], []
    for no in deck:
        c = db.get(da.norm_no(no))
        if not c:
            continue
        # Types are メンバー / ライブ / エネルギー. Energy is neither a member
        # nor a live; the old else-branch put it in `lives`, so half of that
        # bucket was energy and every live-derived feature was computed on it.
        if c.get("type") == "メンバー":
            members.append(c)
        elif c.get("type") == "ライブ":
            lives.append(c)
    fc = [0, 0, 0]
    for c in members:
        cost = int(c.get("cost") or 0)
        fc[0 if cost <= 4 else (1 if cost <= 10 else 2)] += 1
    f += [x / max(1, len(members)) for x in fc]
    ls = [0, 0, 0]
    req_total = 0
    for c in lives:
        sc = int(c.get("score") or 0)
        ls[0 if sc <= 2 else (1 if sc <= 4 else 2)] += 1
        req_total += sum(int(v or 0) for v in (c.get("need_heart") or {}).values())
    f += [x / max(1, len(lives)) for x in ls]
    f += [req_total / max(1, len(lives)) / 10.0]
    supply = np.zeros(7, dtype=float)
    blade = np.zeros(7, dtype=float)

    def heart_bucket(idx):
        # Index into the 7-wide supply/blade arrays (heart00..heart06).
        # 07 is the colourless-pairs bucket and 08 the orange marker: neither
        # is a colour, and orange can never cover a requirement (8.3.16.1.1),
        # so both fold into the colourless bucket - the same fold the bot's
        # acc_slot does for Orange. Without this, the first member printing
        # either heart crashed the labelling run with IndexError, after the
        # games were already played.
        return idx if idx <= 6 else 0

    for c in members:
        for k, v in (c.get("base_heart") or {}).items():
            if k.startswith("heart0") and len(k) == 7 and k[6].isdigit():
                supply[heart_bucket(int(k[6]))] += int(v or 0)
        bh = c.get("blade_heart") or {}
        for k, v in bh.items():
            val = float(v or 0)
            if k.startswith("b_heart0") and len(k) >= 9 and k[-1].isdigit():
                blade[heart_bucket(int(k[-1]))] += val * 0.5
            elif k == "b_all":
                blade[0] += val * 0.5
    f += list(supply / max(1, len(members)))
    f += list(blade / max(1, len(members)))
    abilities = sum(1 for c in members + lives if (c.get("ability") or "").strip())
    unique_m = len({da.base_no(c.get("card_no", "")) for c in members})
    unique_l = len({da.base_no(c.get("card_no", "")) for c in lives})
    f += [abilities / max(1, len(members) + len(lives)), unique_m / 48.0, unique_l / 12.0]
    costs = [int(c.get("cost") or 0) for c in members]
    f += [sum(costs) / max(1, len(costs)) / 20.0,
          min(costs, default=0) / 20.0, max(costs, default=0) / 20.0]
    cheap = sum(1 for c in lives if sum(int(v or 0) for v in (c.get("need_heart") or {}).values()) <= 6)
    f += [cheap / max(1, len(lives))]
    # Ability-text keyword counts: the cheap scout cannot see these directly,
    # but they drive recovery / ramp / card advantage in real games.
    blob = " ".join((c.get("ability") or "") for c in members + lives)
    for kw in ("手札に加える", "上から", "アクティブにする", "ライブ開始時", "控え室から", "引く", "ウェイト"):
        f.append(blob.count(kw) / 60.0)
    # Colour-balance spread: a deck supplying one colour only is fragile.
    f.append(float(np.std(supply / max(1, len(members)))))
    return f


def evaluate(decks, anchor, games, seed, jobs, exe, label, env_args=None, time_budget=0.0):
    jobs_doc = []
    for i, d in enumerate(decks):
        jobs_doc.append({"id": f"s{i}_0_0", "deck1": d, "deck2": anchor})
        jobs_doc.append({"id": f"s{i}_1_1", "deck1": anchor, "deck2": d})
    doc = {"defaults": {"p1": "v15", "p2": "v15", "games": games, "seed": seed, "jobs": jobs},
           "jobs": jobs_doc}
    rows = []
    for row in df.run_batch(doc, exe, False, label, time_budget, progress_every=20,
                            env_args=env_args):
        rows.append(row)
    out = {}
    for row in rows:
        parts = row["id"].split("_")
        i = int(parts[0][1:])  # "s12_0_0" -> 12
        w = out.setdefault(i, [0, 0])
        if parts[1] == "0":
            w[0] += int(row["w"]); w[1] += int(row["games"])
        else:
            w[0] += int(row["l"]); w[1] += int(row["games"])
    # A time cap can stop before every job finishes; return None for unplayed
    # samples so the caller can drop them instead of crashing on a missing key.
    return [out[i][0] / max(1, out[i][1]) if i in out else None for i in range(len(decks))]


def poly2(X):
    """Linear + squares + pairwise interactions of the standardised features."""
    X = np.asarray(X, dtype=float)
    n, d = X.shape
    cols = [X, X * X]
    for i in range(d):
        for j in range(i + 1, d):
            cols.append(X[:, i] * X[:, j])
    return np.column_stack(cols)


def ridge_fit(X, y, lam=200.0):
    X = np.asarray(X, dtype=float)
    y = np.asarray(y, dtype=float)
    mu, sd = X.mean(axis=0), X.std(axis=0) + 1e-8
    Z = (X - mu) / sd
    A = np.column_stack([np.ones(len(Z)), poly2(Z)])
    w = np.linalg.solve(A.T @ A + lam * np.eye(A.shape[1]), A.T @ y)
    return (mu, sd, w)


def ridge_predict(model, X):
    mu, sd, w = model
    Z = (np.asarray(X, dtype=float) - mu) / sd
    A = np.column_stack([np.ones(len(Z)), poly2(Z)])
    return A @ w


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--samples", type=int, default=2000,
                    help="upper bound on generated decks; actual count is set by --label-seconds")
    ap.add_argument("--anchors", type=int, default=2,
                    help="number of random anchors each labelled deck is measured against")
    ap.add_argument("--label-seconds", type=float, default=120.0,
                    help="TOTAL wall-clock seconds for all labelling (split across anchors)")
    ap.add_argument("--games", type=int, default=12, help="games per seat per labelled sample")
    ap.add_argument("--candidates", type=int, default=8000)
    ap.add_argument("--final", type=int, default=16)
    ap.add_argument("--validate-seconds", type=float, default=60.0,
                    help="wall-clock seconds for the full-v15 validation phase")
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--jobs", type=int, default=12)
    ap.add_argument("--out", default="surrogate_deck")
    args = ap.parse_args()

    db = da.load_cards()
    pools = df.build_pools(db)
    rng = random.Random(args.seed)
    anchors = [df.random_deck(rng, pools, db) for _ in range(args.anchors)]
    val_anchor = df.random_deck(rng, pools, db)
    samples = [df.random_deck(rng, pools, db) for _ in range(args.samples)]
    print(f"Surrogate: up to {args.samples} decks, {args.label_seconds:.0f}s labelling "
          f"across {args.anchors} anchors ({args.games}g/seat/job); then "
          f"{args.candidates} model-screened candidates and "
          f"{args.validate_seconds:.0f}s validation", flush=True)
    t0 = time.monotonic()
    # Labels use the cheap V11_NO_MAIN_DAG scout (Spearman +0.794 on random
    # decks, 8.6x faster); final validation below uses full v15. Averaging over
    # several random anchors stops the model fitting one opponent's quirks.
    parts = []
    for ai, anchor in enumerate(anchors):
        parts.append(evaluate(samples, anchor, args.games, args.seed + ai, args.jobs,
                              da.ARENA_EXE, f"labels/anchor{ai}",
                              ["--env", "V11_NO_MAIN_DAG"],
                              args.label_seconds / max(1, len(anchors))))
    # Only use samples measured against every anchor (a time cap can truncate).
    keep = [i for i in range(len(samples))
            if all(part[i] is not None for part in parts)]
    samples = [samples[i] for i in keep]
    y = np.asarray([sum(part[i] for part in parts) / len(parts) for i in keep], dtype=float)

    # Self-play league: the strongest SAMPLED deck becomes a third anchor, so
    # the model is pressured by the best deck the search itself has found —
    # still no external decklist enters the search.
    if len(samples) >= 8:
        elite = samples[int(np.argmax(y))]
        elite_part = evaluate(samples, elite, args.games, args.seed + 500, args.jobs,
                              da.ARENA_EXE, "labels/selfplay-elite",
                              ["--env", "V11_NO_MAIN_DAG"],
                              args.label_seconds / (len(anchors) + 1))
        usable = [i for i, v in enumerate(elite_part) if v is not None]
        if len(usable) >= 8:
            keep2 = usable
            samples = [samples[i] for i in keep2]
            y = 0.6 * y[keep2] + 0.4 * np.asarray([elite_part[i] for i in keep2])
            print(f"self-play elite anchor added; {len(samples)} labelled decks", flush=True)
    print(f"labels finished in {time.monotonic()-t0:.0f}s: "
          f"mean={np.mean(y):.3f} best={np.max(y):.3f}", flush=True)

    X = [features(d, db) for d in samples]
    model = ridge_fit(X, y)
    pred = ridge_predict(model, X)
    corr = float(np.corrcoef(pred, y)[0, 1]) if np.std(y) > 0 else 0.0
    print(f"in-sample corr={corr:+.3f} (intercept={model[2][0]:.3f})", flush=True)

    # Generate a large candidate pool by mutating the best labelled samples.
    order = sorted(range(len(samples)), key=lambda i: -y[i])
    elites = [samples[i] for i in order[:max(2, len(order)//8)]]
    seen = set()
    candidates = []
    while len(candidates) < args.candidates:
        parent = rng.choice(elites)
        child = df.mutate(parent, rng, pools, db)
        key = tuple(sorted(child))
        if key in seen:
            continue
        seen.add(key)
        candidates.append(child)
    scores = ridge_predict(model, [features(d, db) for d in candidates])
    best_idx = np.argsort(-scores)[:args.final]
    finalists = [candidates[i] for i in best_idx]
    print(f"model screened {len(candidates)} candidates in {time.monotonic()-t0:.0f}s total; "
          f"top predicted={scores[best_idx[0]]:.3f}", flush=True)

    measured = evaluate(finalists, val_anchor, args.games, args.seed + 777,
                        args.jobs, da.ARENA_EXE, "validate", None, args.validate_seconds)
    done = [(i, v) for i, v in enumerate(measured) if v is not None]
    if not done:
        print("no validation games completed; nothing written", flush=True)
        return
    best = max(done, key=lambda x: x[1])[0]
    print(f"validated {len(done)}/{len(finalists)} finalists; best={measured[best]:.3f} "
          f"vs validation anchor; "
          f"top-5={[round(float(x),3) for _, x in sorted(done, key=lambda x: -x[1])[:5]]}",
          flush=True)
    out_path = os.path.join(da.DECKS_DIR, args.out + ".txt")
    with open(out_path, "w", encoding="utf-8") as f:
        qty = {}
        for no in finalists[best]:
            qty[no] = qty.get(no, 0) + 1
        for no, q in qty.items():
            f.write(f"{no} x {q}\n")
    print(f"Wrote {out_path}", flush=True)


if __name__ == "__main__":
    main()
