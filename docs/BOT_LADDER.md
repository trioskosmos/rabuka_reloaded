# BOT LADDER — the measured improvement ladder

**The doctrine.** Every rung is ONE component change over the rung below it,
and a rung ships only if it beats the rung below it head-to-head, measured by
actually playing games. No rung exists because it "should" be better. The bar
the project aims at is a wide, significant win (~66% is the aspiration; a
convincing, replicated win is the requirement). Deleted arms and their
measurements live in `docs/EXPERIMENT_ARCHIVE.md` — dead ends are recorded,
never re-run.

**The measurement discipline** (every row below was taken this way):

- **Paired.** Same seed = same deals (splitmix64). A/B on one seed, both seat
  orders, because a first/second asymmetry would otherwise read as skill.
- **Untraced.** Logging perturbs allocation layout and changes outcomes
  (BOT_STRATEGY.md §8.4). Traces find defects; they never report numbers.
- **Env-gated single variable.** An ablation switch must reach the candidate
  seat and not its opponent (that is why entry-point switches exist at all).
- **n ≥ 400 per pairing, both seats, holdout seeds for anything that ships.**
- A null result is a result: it goes to the archive with its numbers.

## The ladder

```text
v7 ──56%──> v8 ──?%──> v9 ──?%──> v10 ── ...
```

| rung | what it is | measured vs the rung below |
|---|---|---|
| `v7` | heuristic dynasty's best: v6 tempo + vision Main, rollout-priced live set, v4 mulligan | the base |
| **`v8`** (rung 1) | v7's Main + the outcome-model live set (`v8_live`) + v7's mulligan | **~56%** — 234+214 of 800, both seats, seed 11, `5CP3Z idou` |
| **`v9`** (rung 2) | v8 with the Main phase replaced by a PIMC root search (`search_bot`): determinized worlds, common-random-number paired rollouts, v6 heuristic as the rollout policy, promote-only + paired-evidence gates | **pending** — the trial this rung exists for |

The v8 crossover that produced rung 1 (old numbers, same pairing): v7 Main +
v8 live = 53.9% vs v8's own Main+v8 live 43.7%; the old rewrite measured
57.3%/57.6% mirror (selection seed 11 / holdout seed 23) against v7 at 42.8%.
Full record: `docs/EXPERIMENT_ARCHIVE.md` §1.

## How a rung is measured

```powershell
# the rung under test as P1, then reversed (both seats)
C:\rust_targets\release\bot_arena.exe v9 v8 400 "5CP3Z idou" --games 400 --seed 11
C:\rust_targets\release\bot_arena.exe v8 v9 400 "5CP3Z idou" --games 400 --seed 11
```

`tools\arena_ab.ps1` runs the paired A/B and the McNemar test;
`tools\round_robin.ps1` plays the top rung against the whole registry, both
seats. Budget knobs for the search rung are the `V9_*` env family
(`V9_WORLDS`, `V9_SIMS`, `V9_VISITS`, `V9_HORIZON`, `V9_TICKS`, `V9_TOPK`,
`V9_MINZ`, `V9_JOBS`, `V9_OWN_POOL`, `V9_TRACE`) — sweep ONE at a time, and
ship a default only on a wide win.

## Registry map (post-cleanup)

| CLI name | kind | role |
|---|---|---|
| `v1`–`v7` | `V1`–`V7` | the dynasty; `v7` is the ladder base |
| `v7plain` | `V7Plain` | v7 with the ISMCTS refinement forced off (ablation seat) |
| `v7rollout` | `V7Rollout` | the rollout policy played as a real bot (grades the leaf's policy) |
| `v8` | `V8` | **rung 1** |
| `v9` | `V9` | **rung 2** (search, under test) |
| `azalea` | `Azalea` | deck specialist |
| `vbr` | `Vbr` | best-response EVALUATION TOOL — cheats by design, never ships |
| `neural`, `conductor`, `random` | — | harness seats |

## Status

- **Rung 1 (`v8`)** — shipped. ~56% vs v7, both seats, n=800.
- **Rung 2 (`v9`)** — built, unmeasured. The honest expectation from the
  `v7_ismcts` record is "no difference" at small budgets; the sweep's job is to
  find out what the v6 rollout policy is worth. A null is recorded, a win ships.
