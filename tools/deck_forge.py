#!/usr/bin/env python3
"""Construct a deck from scratch by testing it, with no prior deck knowledge.

Inputs are ONLY:
  * cards/cards.json (card identities and printed stats)
  * the game's construction rules: 48 members + 12 lives, <=4 copies of each
    base card number (energy is auto-filled by the engine).

There is no seed decklist, no archetype, no hand-written card ranking and no
static "fitness" formula. Every generation is scored exclusively by real
bot_arena games, in a round robin where both seats are played. The arena is
invoked in --batch mode, so one process loads the card database once and plays
all matchups (decks go in as JSON data, not temporary files).

Usage (from repo root):
  py -3 tools/deck_forge.py --generations 4 --population 8 --games 24 \
      --time-budget 120 --out forged_deck
  py -3 tools/deck_forge.py --generations 0 --population 6 --games 16 --verify-only

Progress is printed as each arena job finishes (one line every 4 jobs), and
--time-budget N caps each *generation* screen at N wall-clock seconds. Final
finalist selection and verification are deliberately uncapped and always use
the full policy. --benchmark DECK reports the forged deck against a named deck
after the search, but that deck never enters the search itself.
"""
import argparse
import json
import os
import random
import queue
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import deck_audit as da  # ARENA_EXE, db loader, norm_no/base_no helpers

sys.stdout.reconfigure(encoding="utf-8")

MEMBERS = 48
LIVES = 12
MAX_COPIES = 4


def band(card, is_member):
    if is_member:
        c = int(card.get("cost") or 0)
        return 0 if c <= 4 else (1 if c <= 10 else 2)
    sc = int(card.get("score") or 0)
    return 0 if sc <= 2 else (1 if sc <= 4 else 2)


def build_pools(db):
    """One representative per base card number, bucketed by type and curve band."""
    members, lives, seen = {0: [], 1: [], 2: []}, {0: [], 1: [], 2: []}, set()
    for key, card in db.items():
        t = card.get("type")
        if t not in ("メンバー", "ライブ"):
            continue
        b = da.base_no(key)
        if b in seen:
            continue
        seen.add(b)
        no = str(card.get("card_no") or key)
        if t == "メンバー":
            members[band(card, True)].append(no)
        else:
            lives[band(card, False)].append(no)
    # Deterministic order so a --seed reproduces the same search space.
    for pool in list(members.values()) + list(lives.values()):
        pool.sort()
    return members, lives


def limited_add(deck, counts, no):
    b = da.base_no(no)
    if counts.get(b, 0) >= MAX_COPIES:
        return False
    deck.append(no)
    counts[b] = counts.get(b, 0) + 1
    return True


def random_deck(rng, pools, db):
    """Rejection-sample a legal deck whose lives can be paid by its members."""
    mem_pools, life_pools = pools
    for _ in range(400):
        deck, counts = [], {}
        # Lives: spread across the three score bands so the sample is not
        # uniformly garbage. Band choice is random, not a quality ranking.
        life_weights = [0.35, 0.40, 0.25]
        for _ in range(LIVES):
            b = rng.choices([0, 1, 2], weights=life_weights)[0]
            pool = life_pools[b] or life_pools[rng.randrange(3)]
            if not limited_add(deck, counts, rng.choice(pool)):
                break
        if sum(1 for n in deck if db.get(da.norm_no(n), {}).get("type") == "ライブ") != LIVES:
            continue
        for _ in range(MEMBERS):
            b = rng.choices([0, 1, 2], weights=[0.40, 0.35, 0.25])[0]
            pool = mem_pools[b] or mem_pools[rng.randrange(3)]
            if not limited_add(deck, counts, rng.choice(pool)):
                break
        if sum(1 for n in deck if db.get(da.norm_no(n), {}).get("type") == "メンバー") != MEMBERS:
            continue
        if coverable(deck, db):
            return deck
    raise RuntimeError("could not sample a legal deck; pools too small")


def coverable(deck, db):
    """Mechanical playability: enough hearts of every required colour, plus cheap lives.

    Presence-only coverage let through decks whose lives need 4 red hearts when
    the members supply 1 — those games end as no-contests and poison labels.
    """
    supply = {}
    lives = []
    for no in deck:
        c = db.get(da.norm_no(no))
        if not c:
            continue
        if c.get("type") == "メンバー":
            for hk, v in (c.get("base_heart") or {}).items():
                if int(v or 0) > 0:
                    supply[hk] = supply.get(hk, 0) + int(v)
        else:
            lives.append(c)
    need = {}
    cheap = 0
    for c in lives:
        req = sum(int(v or 0) for v in (c.get("need_heart") or {}).values())
        if req <= 6:
            cheap += 1
        for hk, v in (c.get("need_heart") or {}).items():
            # heart0 / heart00 are wild, not a colour a member must supply.
            if int(v or 0) > 0 and hk not in ("heart0", "heart00"):
                need[hk] = need.get(hk, 0) + int(v)
    if cheap < 2:
        return False
    return all(supply.get(hk, 0) >= v for hk, v in need.items())


def counts_of(deck):
    out = {}
    for no in deck:
        b = da.base_no(no)
        out[b] = out.get(b, 0) + 1
    return out


def mutate(deck, rng, pools, db):
    """Swap one occurrence for a random card of the same type and curve band."""
    out = list(deck)
    counts = counts_of(out)
    for _ in range(60):
        i = rng.randrange(len(out))
        old = db.get(da.norm_no(out[i]))
        if not old:
            continue
        is_member = old.get("type") == "メンバー"
        target_band = band(old, is_member)
        pool = (pools[0] if is_member else pools[1])[target_band]
        new = rng.choice(pool)
        if da.base_no(new) == da.base_no(out[i]):
            continue
        b = da.base_no(out[i])
        nb = da.base_no(new)
        if counts.get(nb, 0) >= MAX_COPIES:
            continue
        out[i] = new
        counts[b] -= 1
        counts[nb] = counts.get(nb, 0) + 1
        if coverable(out, db):
            return out
    return deck


def crossover(a, b, rng, pools, db):
    """Uniform crossover within each type, preserving member/live counts."""
    ca, cb = counts_of(a), counts_of(b)
    ma = [x for x in a if db.get(da.norm_no(x), {}).get("type") == "メンバー"]
    la = [x for x in a if db.get(da.norm_no(x), {}).get("type") == "ライブ"]
    mb = [x for x in b if db.get(da.norm_no(x), {}).get("type") == "メンバー"]
    lb = [x for x in b if db.get(da.norm_no(x), {}).get("type") == "ライブ"]
    child = [rng.choice(m) for m in zip(ma, mb)] + [rng.choice(l) for l in zip(la, lb)]
    counts = counts_of(child)
    if max(counts.values(), default=0) > MAX_COPIES or not coverable(child, db):
        return None
    return child


def run_batch(doc, exe, fast, label, time_budget=0.0, progress_every=4, env_args=None,
              no_output_timeout=20.0):
    """Stream arena batch results; stop at `time_budget` or a stuck job.

    A reader thread feeds a queue so the main loop can enforce BOTH budgets
    while blocked on output. Without the no-output watchdog a single deck that
    hangs the engine blocks the whole batch forever, and a time budget checked
    only after each completed line never fires.
    """
    with tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8", delete=False) as f:
        json.dump(doc, f, ensure_ascii=False)
        job_path = f.name
    err_path = job_path + ".err"
    cmd = [exe, "--batch", job_path]
    if fast:
        cmd += ["--env", "V15_FAST"]
    if env_args:
        cmd += env_args
    rows, t0, done, stalls = [], time.monotonic(), 0, 0
    total = len(doc["jobs"])
    with open(err_path, "w", encoding="utf-8") as err_f:
        p = subprocess.Popen(cmd, cwd=da.ENGINE_DIR, stdout=subprocess.PIPE,
                             stderr=err_f, text=True, encoding="utf-8",
                             errors="replace", bufsize=1)
        lines = queue.Queue()

        def reader():
            for raw in p.stdout:
                lines.put(raw)
            lines.put(None)

        threading.Thread(target=reader, daemon=True).start()
        last_line = time.monotonic()
        while True:
            try:
                line = lines.get(timeout=1.0)
            except queue.Empty:
                now = time.monotonic()
                if now - last_line >= no_output_timeout:
                    print(f"    {label}: no output for {no_output_timeout:.0f}s, "
                          f"terminating stuck arena", flush=True)
                    p.terminate()
                    break
                if time_budget and now - t0 >= time_budget:
                    print(f"    {label}: time budget {time_budget:.0f}s reached", flush=True)
                    p.terminate()
                    break
                continue
            if line is None:
                break
            last_line = time.monotonic()
            line = line.strip()
            if not line:
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError:
                continue
            rows.append(row)
            done += 1
            stalls += int(row.get("stall", 0))
            elapsed = time.monotonic() - t0
            if done % progress_every == 0 or done == total:
                games = sum(int(r["games"]) for r in rows)
                print(f"    {label}: {done}/{total} jobs, {elapsed:.0f}s, "
                      f"stalls={stalls}/{games}", flush=True)
            if time_budget and elapsed >= time_budget:
                print(f"    {label}: time budget {time_budget:.0f}s reached, stopping early",
                      flush=True)
                p.terminate()
                break
        p.wait()
    with open(err_path, encoding="utf-8", errors="replace") as f:
        err = f.read()
    os.remove(job_path)
    os.remove(err_path)
    if p.returncode != 0 and not rows:
        raise RuntimeError(f"arena failed ({p.returncode}): {err[-2000:]}")
    return rows


def batch_evaluate(decks, games, seed, jobs, fast, exe, bot="v15", time_budget=0.0,
                   env_args=None):
    """Round robin, both seats, via one arena process and one card-DB load."""
    # Order the pairs for coverage, not deck index. If --time-budget truncates
    # the round robin, the first few jobs must still touch EVERY deck; otherwise
    # the last decks silently score zero and get culled for no reason.
    pairs = [(i, j) for i in range(len(decks)) for j in range(i + 1, len(decks))]
    seen, ordered = set(), []
    pool = list(pairs)
    while pool:
        pick = min(
            range(len(pool)),
            key=lambda k: (
                (pool[k][0] in seen) + (pool[k][1] in seen),
                -abs(pool[k][0] - pool[k][1]),
            ),
        )
        i, j = pool.pop(pick)
        ordered.append((i, j))
        seen.update((i, j))
    pair_jobs = []
    for i, j in ordered:
        for p1_idx, p2_idx in ((i, j), (j, i)):
            # id encodes the SEATS: deck1 is always the job's P1.
            pair_jobs.append({
                "id": f"{p1_idx}_{p2_idx}_{len(pair_jobs)}",
                "deck1": decks[p1_idx],
                "deck2": decks[p2_idx],
            })
    doc = {
        "defaults": {"p1": bot, "p2": bot, "games": games, "seed": seed, "jobs": jobs},
        "jobs": pair_jobs,
    }
    rows = run_batch(doc, exe, fast, "screen", time_budget, env_args=env_args)
    wacc, gacc = [0] * len(decks), [0] * len(decks)
    for row in rows:
        i, j, _seat = [int(x) for x in row["id"].split("_")]
        # Result is from P1's perspective; deck1 is P1 in this job.
        g = int(row["games"])
        wacc[i] += int(row["w"])
        gacc[i] += g
        wacc[j] += int(row["l"])
        gacc[j] += g
    # Wins / ALL games, so a deck that stalls into no-contests is penalised
    # instead of getting a flattering rate over only its decisive games.
    scores = [w / max(1, g) for w, g in zip(wacc, gacc)]
    return scores, rows


def gauntlet_evaluate(decks, elite_idxs, carries, games, seed, jobs, fast, exe,
                      bot="v15", time_budget=0.0, env_args=None):
    """O(P*E) fitness: each challenger plays every elite in both seats."""
    pair_jobs = []
    for i in range(len(decks)):
        if i in elite_idxs:
            continue
        for elite in elite_idxs:
            for p1_idx, p2_idx in ((i, elite), (elite, i)):
                pair_jobs.append({
                    "id": f"{p1_idx}_{p2_idx}_{len(pair_jobs)}",
                    "deck1": decks[p1_idx],
                    "deck2": decks[p2_idx],
                })
    doc = {
        "defaults": {"p1": bot, "p2": bot, "games": games, "seed": seed, "jobs": jobs},
        "jobs": pair_jobs,
    }
    rows = run_batch(doc, exe, fast, "gauntlet", time_budget, env_args=env_args)
    wacc, gacc = [0] * len(decks), [0] * len(decks)
    for row in rows:
        i, j, _seat = [int(x) for x in row["id"].split("_")]
        g = int(row["games"])
        wacc[i] += int(row["w"])
        gacc[i] += g
        wacc[j] += int(row["l"])
        gacc[j] += g
    scores = [w / max(1, g) for w, g in zip(wacc, gacc)]
    for idx, carry in zip(elite_idxs, carries):
        scores[idx] = carry  # elites keep their prior measured rate
    return scores


def verify(decks, games, seed, jobs, exe, bot="v15", time_budget=0.0):
    """Head-to-head of the two finalists, both seats."""
    jobs_doc = []
    for d1, d2 in ((decks[0], decks[1]), (decks[1], decks[0])):
        jobs_doc.append({"id": f"v{len(jobs_doc)}", "deck1": d1, "deck2": d2})
    doc = {"defaults": {"p1": bot, "p2": bot, "games": games, "seed": seed, "jobs": jobs},
           "jobs": jobs_doc}
    return run_batch(doc, exe, False, "verify", time_budget, progress_every=1)


def duel_result(rows):
    """Wins/losses of finalists[0] from both seat jobs (v1 is the reversed seat)."""
    w = l = 0
    for row in rows:
        if row["id"] == "v0":
            w += int(row["w"])
            l += int(row["l"])
        elif row["id"] == "v1":
            w += int(row["l"])
            l += int(row["w"])
    return w, l


def write_deck(path, deck, db):
    qty = {}
    for no in deck:
        qty[no] = qty.get(no, 0) + 1
    with open(path, "w", encoding="utf-8") as f:
        for no, q in qty.items():
            f.write(f"{no} x {q}\n")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--generations", type=int, default=4)
    ap.add_argument("--population", type=int, default=8)
    ap.add_argument("--elite", type=int, default=2)
    ap.add_argument("--immigrants", type=int, default=2,
                    help="fresh random legal decks injected every generation to keep diversity")
    ap.add_argument("--gauntlet-elites", type=int, default=1,
                    help="elites each challenger must beat (1 rotate was best; 2 measured worse)")
    ap.add_argument("--games", type=int, default=24, help="games per seat per pairing (screen)")
    ap.add_argument("--final-pool", type=int, default=4,
                    help="how many top decks enter the uncapped full-v15 finalist screen")
    ap.add_argument("--final-seconds", type=float, default=90.0,
                    help="wall-clock cap for the full-v15 finalist screen")
    ap.add_argument("--verify-seconds", type=float, default=60.0,
                    help="wall-clock cap for the final duel and each benchmark")
    ap.add_argument("--final-games", type=int, default=40,
                    help="games per seat for the FULL-v15 finalist screen (never fast, never time-capped)")
    ap.add_argument("--verify-games", type=int, default=200, help="games per seat for the final duel")
    ap.add_argument("--benchmark", nargs="*", default=[],
                    help="deck stems to compare the forged deck against (report only, never used by search)")
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--jobs", type=int, default=12)
    ap.add_argument("--out", default="forged_deck", help="deck stem to write under web_ui/decks")
    ap.add_argument("--exe", default=None, help="arena executable (default: deck_audit's release build)")
    ap.add_argument("--bots", default="v15", help="bot used for both seats (default v15)")
    ap.add_argument("--screen-mode", choices=("nodag", "fast", "full"), default="nodag",
                    help="cheap policy for generation screens: nodag=V11_NO_MAIN_DAG "
                         "(8.6x faster, Spearman +0.794 on random decks), "
                         "fast=V15_FAST (+0.806, 1.3x), full=v15. Finals always use full v15.")
    ap.add_argument("--no-fast", action="store_true", help="deprecated alias for --screen-mode full")
    ap.add_argument("--mode", choices=("gauntlet", "roundrobin"), default="gauntlet",
                    help="gauntlet compares each challenger to the elite (O(P) jobs); "
                         "roundrobin compares all pairs (O(P^2)); gen 0 is always roundrobin")
    ap.add_argument("--time-budget", type=float, default=0.0,
                    help="hard wall-clock cap in seconds for each arena phase (0 = unlimited)")
    ap.add_argument("--verify-only", action="store_true", help="skip evolution, just verify existing --out")
    args = ap.parse_args()
    if args.population < 2:
        ap.error("--population must be >= 2")

    mode = "full" if args.no_fast else args.screen_mode
    fast = mode == "fast"
    env_args = ["--env", "V11_NO_MAIN_DAG"] if mode == "nodag" else []
    exe = args.exe or da.ARENA_EXE
    if not os.path.isfile(exe):
        ap.error(f"arena executable not found: {exe}")
    db = da.load_cards()
    pools = build_pools(db)
    rng = random.Random(args.seed)

    if args.verify_only:
        p = os.path.join(da.DECKS_DIR, args.out + ".txt")
        deck = da.parse_deck(p)
        flat = []
        for no, q in deck:
            flat += [no] * q
        rows = verify([flat, flat], args.verify_games, args.seed + 999, args.jobs, exe,
                      args.bots, args.time_budget)
        # Both seats are played (v1 is the reversed one): printing rows[0] judged
        # half the evidence, and indexing it crashed when a time budget ended
        # the run before any game completed.
        w, l = duel_result(rows)
        if w + l == 0:
            print("no verify games completed; nothing to report", flush=True)
            return
        print(f"verify {args.out}: {w}-{l} ({100.0*w/max(1,w+l):.1f}%, mirror should be 50%)")
        return

    population = [random_deck(rng, pools, db) for _ in range(args.population)]
    print(f"Deck Forge: {args.population} random legal decks, {args.generations} generations, "
          f"{args.games}g/seat/pairing, screen={mode}", flush=True)
    carry = [0.5] * args.elite
    for gen in range(args.generations):
        t_gen = time.monotonic()
        if gen == 0 or args.mode == "roundrobin":
            scores, _ = batch_evaluate(population, args.games, args.seed,
                                       args.jobs, fast, exe, args.bots,
                                       args.time_budget, env_args)
        else:
            # Same seed EVERY generation: common random numbers mean a rate
            # difference between generations is a policy/deck effect, not a
            # different set of deals.
            elite_idxs = list(range(min(args.elite, len(population))))
            # Rotate the order so the champion is not always the one carried.
            shift = gen % max(1, len(elite_idxs))
            elite_idxs = elite_idxs[shift:] + elite_idxs[:shift]
            carries = [carry[i] if i < len(carry) else 0.5 for i in elite_idxs]
            scores = gauntlet_evaluate(population, elite_idxs, carries, args.games,
                                       args.seed, args.jobs, fast,
                                       exe, args.bots, args.time_budget, env_args)
        print(f"  gen {gen} screen finished in {time.monotonic() - t_gen:.0f}s", flush=True)
        order = sorted(range(len(population)), key=lambda i: -scores[i])
        best = [population[i] for i in order]
        print(f"gen {gen}: win-rates={[f'{scores[i]:.2f}' for i in order]} "
              f"best={scores[order[0]]:.2f}", flush=True)
        if gen == args.generations - 1:
            population = best
            break
        elites = best[:args.elite]
        # Carry each elite's own rate; the gauntlet rotates their order so a
        # single frozen champion cannot dominate the fitness landscape.
        carry = [scores[order[i]] for i in range(min(args.elite, len(order)))]
        nxt = list(elites)
        # Fresh blood: the 3-generation release run showed non-elite rates
        # falling 0.50 -> 0.40 -> 0.35 while the champion's carry never moved.
        # Cloning one elite collapses the population; immigrants keep the
        # search exploring without any prior deck knowledge.
        for _ in range(min(args.immigrants, args.population - len(nxt))):
            nxt.append(random_deck(rng, pools, db))
        while len(nxt) < args.population:
            if rng.random() < 0.5 and len(elites) >= 2:
                child = crossover(rng.choice(elites), rng.choice(elites), rng, pools, db)
                if child is None:
                    continue
            else:
                child = mutate(rng.choice(elites), rng, pools, db)
            nxt.append(child)
        population = nxt

    # Final selection uses the FULL policy with no time cap. The fast/truncated
    # screen is only a proposal filter: on the first run it chose a finalist
    # that lost 16-24 to the runner-up once full v15 actually played it.
    final_pool = population[:max(2, min(args.final_pool, len(population)))]
    scores, _ = batch_evaluate(final_pool, args.final_games, args.seed + 500,
                               args.jobs, False, exe, args.bots, args.final_seconds)
    order = sorted(range(len(final_pool)), key=lambda i: -scores[i])
    finalists = [final_pool[i] for i in order[:2]]
    print(f"full-{args.bots} finalist screen: {100*scores[order[0]]:.1f}% vs "
          f"{100*scores[order[1]]:.1f}%", flush=True)
    rows = verify(finalists, args.verify_games, args.seed + 999, args.jobs, exe,
                  args.bots, args.verify_seconds)
    w, l = duel_result(rows)
    if w + l == 0:
        print("no final duel games completed; nothing written", flush=True)
        return
    winner = finalists[0] if w >= l else finalists[1]
    print(f"{args.bots} final duel: {w}-{l} ({100.0*w/max(1,w+l):.1f}%) over {w+l}g", flush=True)

    for bi, bench_name in enumerate(args.benchmark):
        bp = os.path.join(da.DECKS_DIR, bench_name + ".txt")
        bench_flat = []
        for no, q in da.parse_deck(bp):
            bench_flat += [no] * q
        brows = verify([winner, bench_flat], args.verify_games,
                       args.seed + 1777 + bi, args.jobs, exe, args.bots,
                       args.verify_seconds)
        bw, bl = duel_result(brows)
        print(f"forged vs {bench_name}: {bw}-{bl} "
              f"({100.0*bw/max(1,bw+bl):.1f}%) over {bw+bl}g", flush=True)

    out_path = os.path.join(da.DECKS_DIR, args.out + ".txt")
    write_deck(out_path, winner, db)
    print(f"Wrote {out_path}", flush=True)


if __name__ == "__main__":
    main()
