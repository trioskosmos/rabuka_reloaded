# EXPERIMENT ARCHIVE — deleted bot arms and their measured records

**Rule of this file: a dead end is recorded, never silently deleted.** Every arm
that used to be a registry kind and is now gone has a row below with what it
was, what it measured, and where the full record lives. If a future session is
tempted to re-run one of these cells, the answer is in the number, not in a
re-run.

The 2026-10-14 cleanup deleted eleven arms (`v8`–`v17` of the rewrite era) and
kept one: the split that measured best, which is new rung 1 `v8` (old `v9`).
The surviving ladder is in `docs/BOT_LADDER.md`.

All numbers are paired, same-seed head-to-heads on `5CP3Z idou` unless stated.
"A mirror" is a self-play pairing; "asymmetric" is the bot as one seat against
a fixed opponent seat. Untraced runs only — logging perturbs allocation layout
and changes outcomes (BOT_STRATEGY.md §8.4).

---

## 1. old `v8` — the architectural rewrite (DELETED; its live set survived)

**What it was:** its own two-ply Main phase (`v8_main`), a forward-walk
mulligan, and the outcome-model live set. The full record is
`docs/V8_IMPROVEMENT_LOG.md` §2–§11; the module bodies (`v8_main.rs`,
`v8_model.rs`) are archived in git history, and `v8_main` is still compiled
because the `PROBE` diagnostic compares the ladder's Main against it.

**What it measured:**

| cell | result |
|---|---|
| v8 as originally written, mirror | **38.8%** (930/2400, 3 seeds × both seats) vs v7 |
| v8 current, mirror | **43.0%**; asymmetric 41.9–43.8% |
| v7 baseline | **55.8%** |
| crossover: v8 Main + v8 live | **43.7%** |
| crossover: v7 Main + v8 live | **53.9%** — recovers ~10 points |
| crossover: v8 Main + v7 live | **40.7%** — v7's live set is *worse* |

**Verdict:** the rewrite lost to v7 and the deficit was entirely the Main
phase, while its live set was a ~10-point asset. That crossover is the whole
reason new rung 1 `v8` exists: **v7's Main + v8's live set + v7's mulligan**,
which measured 57.3% mirror (seed 11) and 57.6% mirror (seed 23, holdout)
against the old rewrite, and ~56% against v7 itself. The late-game band-crossing
gate from the 2026-10-12 session is part of the surviving `v8_live`
(measured +0.77 net per game over 39,000 paired games, McNemar p=0.0000305).

## 2. `v10` — v8's Main + v7's delta term vector + v8 live (DELETED)

The term vector ported into v8's Main, on top of the rewrite, with the live set
attached. Record: V8_IMPROVEMENT_LOG.md §11.1–§11.4.

| cell | result |
|---|---|
| v8 + terms (components) | 47.9% / 47.5% holdout vs v9 |
| v10 (full arm) vs v9 | **46.5%** |

**Verdict:** null at best, negative head-to-head. Also made the bot slow enough
that the arena could not finish 4000 games in reasonable time (§11.5). The
chain search inside v8's Main is null too (§11.6).

## 3. `v11` — set width 2 (DELETED)

Raise the live-set width cap from one life to two. Record: the module doc that
used to sit above `choose_live_set_v8_wide` (now trimmed), BOT_GAP_ANALYSIS.md
§"the metric problem", BOT_STRATEGY.md §"zero-sum race".

| cell | result |
|---|---|
| `V8_CONTESTED_WIDE=1` mirror seed 7 | +1.03 pp, p=0.048 (selection) |
| `V8_MAX_LIVES=2` mirror seed 7 | +1.10 pp, p=0.036 (selection) |
| v11 vs v9, n=4000, seed 7 | **50.1%** |
| v9 vs v11, n=4000, seed 7 | **47.6%** |
| v11 vs v9 base, fresh mirrors (seeds 101, 31337) | −0.67 pp p=0.20 / +0.10 pp p=0.90 |

**Verdict:** a coin flip head-to-head and null on both fresh mirrors. Seed 7
was noise. **The reason it cannot work is structural and worth more than the
switch:** placements are a zero-sum race to three (1.2.1.1), and pace already
sits at ~0.43 of a 1.0 ceiling per side. v11 raised pace on BOTH seats and moved
win rate by exactly zero — a metric both seats can raise by the same amount is
not measuring the thing the project is trying to move.

## 4. `v12` — rule 8.4.13 turn-order term + live-start self-rewrite (DELETED)

Price surrendering the 先攻 slot on a sole placement, and price the live-start
self-rewrite. Record: BOT_GAP_ANALYSIS.md ("v12" rows).

| cell | result |
|---|---|
| v12 vs v9, w=0.25 | **50.3%** — null |
| v12 vs v9, w=1.0 | **40.3%** — strongly negative |

**Verdict:** null at the weight that looked plausible, a large loss at the
weight that made it matter. Deleted.

## 5. `v13` — count-as-signal (DELETED)

Price our own set size as the public signal it is (the opponent sees a count,
8.2.2 → 8.2.4, and answers it). Record: BOT_GAP_ANALYSIS.md §"the count-as-
signal paradigm".

| cell | result |
|---|---|
| v13 vs v9, n=6000, control | **50.4%** — null alone |
| v13 vs v9, + `V8_PRESSURE=1` | 50.5% / 49.4% — null |
| v13 vs v9, stacked on `V8_MAX_LIVES=2` | 50.5% — null |
| stacked on `V11` width | negative |

**Verdict:** null alone, negative stacked. The signal cannot bite because the
opponent model's reply to a count is itself a one-ply argmax that never reads
the count the way a human would.

## 6. `v15` — v8's forward-walk mulligan (DELETED)

Replace v7's (v4's) static curve mulligan with a forward-walk that simulates the
opening. Record: V8_IMPROVEMENT_LOG.md §11.7, §10 ("The twenty").

| cell | result |
|---|---|
| forward walk vs v7's curve rule | 57.3% → 53.9% (−3.4), p=0.07382 |
| from v8 | 53.5% (−3.8) |
| from v9 with `V8_MULL_BH=2` | **51.5% (−5.8)** — replicated on a second base |

**Verdict:** the forward walk is worse from both base bots; the replication
across bases is the strongest evidence in the file. v7's curve rule ships.

## 7. `v16` — one-seat evaluator flags (DELETED)

v9 with `V7_CHECK_PRESSURE` / `V7_BLADE_ARITH` enabled on ONE seat via a
`LookaheadGuard` (the first correctly asymmetric ablation of those knobs).
Record: BOT_GAP_ANALYSIS.md ("v16" rows).

| cell | result |
|---|---|
| v16 vs v9, `V7_CHECK_PRESSURE=0.3` | **50.6%** |
| v16 vs v9, `V7_CHECK_PRESSURE=1.0` | 50.6% / 49.4% |
| v16 vs v9, `V7_BLADE_ARITH=1.0` | 50.6% |

**Verdict:** null at every weight, measured asymmetrically for the first time.
Deleted.

## 8. `v17` — draw-probability bot (DELETED)

A v17 leaf that modelled draw/refresh probability (`v17_model`). Measured
head-to-head for the first time on 2026-10-14, because "no measurement existed"
is not a reason to keep code.

| matchup | result |
|---|---|
| v17 vs v9, n=200, both seats, seed 11 | **15–185 — v17 = 7.5%** |

Supporting telemetry from the same paired run: 0.138 vs 0.577 placements per
phase, 9.5 vs 22.3 final stage cost. The arm is not a near miss; it is a
different (and worse) game. Deleted.

## 9. `v7_ismcts` — the in-v7 determinized root search (NOT deleted; NOT shipped)

Kept as infrastructure because it is the thing the search rung is built on, but
it is opt-in (`V7_ISMCTS=1`) and measured as a regression at every budget
tried. Its verdict table lives in the module doc. Short version: pace −3 to
−6pp under all nine + five configurations, because the rollout policy (a
v7-weights-derived greedy) disagreed with v7's real live-set chooser about
which board is better. The dimension it never got a fair trial under — the
rollout policy — is what new rung 2 `v9` (`search_bot`) exists to test.

---

## What survived the cleanup, and why

| survivor | why |
|---|---|
| `v1`–`v7` dynasty | the ladder's history; `v7` is rung 0 |
| `v7plain` (`V7Plain`) | ablation seat: v7 with the search forced off |
| `v7rollout` (`V7Rollout`) | the rollout policy played as a real bot, so a leaf's policy is graded instead of assumed |
| `v8` (rung 1) | the one split that measured best (~56% vs v7) |
| `v9` (rung 2, under test) | `search_bot`: the search trial, Main phase only |
| `azalea` | deck specialist, out of ladder scope |
| `vbr` | best-response EVALUATION TOOL. Cheats by design (reads the opponent's real hand/board/set). Never a shipped policy. |
| `neural`, `conductor`, `random` | harness seats |
