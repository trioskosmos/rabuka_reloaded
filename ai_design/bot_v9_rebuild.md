# Bot v9 — Rebuild on the Pokémon-Bot Recipe

**Status:** design, supersedes the neural/training half of `rabuka_bot_design.md`.
**Date:** 2026-10-29.
**Premise:** the current learned components are unproven and should be deleted, not extended. The engine and simulator are proven and must not be touched.

---

## 0. Verdict up front

The write-up describes four pillars. Measured against this repo:

| Pillar | Status here |
|---|---|
| Fast headless simulator | **Already done, and faster than the published one.** Not a bottleneck. |
| PPO self-play, no search in training | Attempted (`ppo_learn.rs`), **failed** — but for a fixable reason, not a fundamental one. |
| League / opponent pool | **Missing.** This is the most likely cause of the regression. |
| Determinization + matrix-game solve at test time | Determinization exists; **matrix solve missing** — and this game needs it at exactly one decision. |

Three of the article's headline claims are already confirmed independently by this project's own history (§15 of the design doc). One claim — "simulator speed is 90% of the battle" — is **false for this repo**, and acting on it would waste the next month.

### 0.1 Corrections — two claims in the first draft were wrong

Both were caught by reading the resolution and observation code rather than by reasoning from the Pokémon analogy. They change the priority order, not just the wording.

**C1 — the opponent's deck is genuinely unknown, so determinization is a belief problem after all.**
`observation.rs:580-581` sorts and exposes `my_main_deck_composition` — your own remaining deck, exact. But `observation.rs:645` sets the opponent's to `Vec::new()`, exposing only `main_deck_size` (`:644`). So your deck is a known multiset with unknown order; **theirs is not a multiset at all.** You know its size and whatever has been revealed. The first draft claimed "hidden info is a permutation of a known multiset, so K=1 beats K=32" — that is true only for your own seat. For the opponent the article's K-world sampling applies *more* strongly than the draft said, because the unknown is a decklist, not a shuffle.

The prior already exists in-tree: `tools/decklog/decks.jsonl`, **33,989 real decklists** with `regulation` and `fav_count`. Weight by meta share, condition on revealed cards, then sample. That is a proper opponent model and it is a data problem this repo is already equipped to solve.

**C2 — the win condition is lexicographic, not "higher score wins".**
`resolution.rs:119-131`:

```
both fail          → nobody scores
exactly one passes → that one scores, regardless of score magnitude
both pass          → higher score; on a TIE, BOTH players score
```

and `p1_all` (`:88-94`) requires **every** live card in the zone to pass, not just one. So the objective is a two-level comparison — pass first, outscore second — and a tie is not neutral: it advances both players toward 3.

This is the "more mathematical" the game actually is, and it has a consequence the first draft missed: `passed` is `hearts_satisfy(filled, required)`, a per-colour integer threshold (`:240`), and `filled` comes from cheer draws that are deterministic given deck order. So **P(pass) and P(outscore) are computable** by a DP over the colour counts of the remaining cheer deck — they do not need to be learned, and the Live Card Set phase is a matrix game whose entries can be calculated rather than estimated. That moves the analytic solver to first priority (§8).

---

## 1. What to delete

| Path | Why |
|---|---|
| `engine/src/bot/neural.rs` | `PolicyNet` is an additive MLP: `logit_i = w·relu(h + W_a·a_i)`. The action can only enter through a sum with a pooled state vector, so "play card X *because* card Y is on my stage" is not representable except through `h`. That is the structural reason BC capped at 53%. |
| `engine/src/bot/encoding.rs` (state half) | Fixed-size flatten of `state_dim() = 2248` floats, built by summing card embeddings into 16 fixed buckets. Two cards of the same type in different zones collapse into the same pooled slot. Replace with a token sequence. |
| `engine/src/bin/ppo_train.rs` | Behaviour cloning. Its own header documents the outcome: 53% holdout, **35.5% win rate**. Keep the file as a reference implementation of the loss; do not keep the approach. |
| `engine/src/bin/ppo_learn.rs` | PPO as wired: single fixed opponent (`PPO_OPP_BOT`, default `v7`) or mirror self-play. **47.3% → 37.5% regression.** Algorithm is fine; the opponent distribution is not. |
| `engine/src/bin/value_train.rs` | Supervised value on terminal outcome. MSE improved, strength did not. Confirmed twice. |
| `bot/strategy_v7.rs` as an *imitation target* | 3,400 lines of hand-tuned delta-leaf arithmetic that fifteen documented interventions failed to improve. It is a fine **opponent** and a bad **teacher**. |

## 2. What to keep (do not throw these out)

| Path | Why it is proven |
|---|---|
| `engine/` core + bytecode VM | 4,354 tests, 2,526 cards, deterministic given a seed. This is the asset. |
| `bot/observation.rs` | The information-set masking is **already correct**, including the hard case: `opp_live` is empty until the opponent has performed (`observation.rs:605`). This is the single most important correctness property for RL and it is done. |
| `bot/determinization.rs` | Correct, and nearly exact here (see §3.2). |
| `bin/sim_bench.rs` | The throughput measurement contract. Every claim in §4 must be produced by this harness. |
| `bot/registry.rs` + `bin/bot_arena.rs` | Elo ladder and match harness for gating. |
| `bin/ppo_collect.rs` | Trajectory format v3, both seats, seat-signed reward. The plumbing is right; only the policy it records is wrong. |
| `bot/strategy_v7.rs`, `strategy_v8.rs` | **Working baselines.** v7 is a delta-leaf searcher that beats every earlier strategy and the untrained net. It is the floor a learner must clear and 10% of the league. Nothing was ever wrong with these files — the mistake was trying to *imitate* them with a model that cannot represent a delta comparison. |

**Explicit warning:** the article's Step 1 ("port your rules to a fast headless simulator") is the one instruction that would destroy this project's advantage. The simulator already exists, is correct, and is fast. Rewriting it in JAX would trade 4,354 passing tests for throughput you already have.

---

## 3. Where the article does not transfer

### 3.1 The simulator is not the bottleneck — the policy is

Measured (`docs/PERF_ENGINE_COMBINED.md` §6, Ryzen 5 5600H, 6c/12t):

```
jobs=1    759 gps   124,386 actions/s
jobs=256  5,149 gps 844,883 actions/s
```

Published reference point (mikumiku37): ~7,000 battles/s single core, ~100,000 steps/s while training on 8,192 parallel battles.

Rabuka is **~9x fewer games/s single-core but 8x more steps/s at full machine** — because a Rabuka game is ~164 decisions and a Pokémon battle is ~30. Per decision the two simulators are within ~2x. The article's Step 1 target ("10,000–50,000 game steps/second") is **already exceeded by 17x** on a laptop.

So the failure is not in the engine. Cost model for the *current* net, per decision:

```
state trunk     256 × 2,248                     =   575,488 MAC
per action      256 × 173                       =    44,288 MAC
  × ~100 legal actions                          = 4,428,800 MAC
per decision                                    ≈ 5,004,288 MAC
per game (×164)                                 ≈   820 MMAC
```

Against 124k actions/s for a random policy, the net is roughly **two orders of magnitude more expensive than the rules**. That is the whole throughput story. Any plan that starts by making the engine faster is optimising the 1%.

### 3.2 Determinization splits in two: yours is exact, theirs is a belief problem

The article samples K=16–32 "consistent worlds" because Pokémon hides movesets, items, EVs, and abilities — the space of consistent worlds is huge and the prior is a guess.

**Your own seat is the easy half.** The remaining deck is a permutation of a known multiset — you know the 62-card decklist, and every card drawn, revealed, discarded or played is accounted for. Sampling a world is a shuffle of a known bag: hypergeometric, no belief model, no prior to get wrong. For your own draws, one exact determinization is closer to correct than 32 sampled from a guessed prior.

**The opponent's seat is the Pokémon problem, not a shortcut.** `observation.rs:645` gives you `main_deck_composition: Vec::new()` — only `main_deck_size` (`:644`). You do not know their decklist. So a "consistent world" is not a shuffle of a known bag; it is a *decklist* consistent with the cards they have revealed, their deck size, and the regulation. Sampling it requires a prior over archetypes, exactly as in Pokémon.

That prior is available: `tools/decklog/decks.jsonl` holds 33,989 decklists with `regulation` and `fav_count`. Build a weighted archetype distribution, then condition on revealed cards (each revealed card sharply narrows the archetype — a revealed live card with an unusual need-heart profile is close to a fingerprint). This is a Bayesian filter over archetypes, and it is the single most valuable use of the decklog corpus the project has not made.

The asymmetry matters for search: because your own half is exact, the only real uncertainty to search over is the opponent's decklist and their hand. That is a much smaller search space than Pokémon's, but it is **not** the degenerate case the first draft claimed.

### 3.3 The Live Card Set is a simultaneous game with *computable* payoffs

Rules 8.2.1 / 8.2.2: both players choose a live card and place it **face down** (裏向き); 8.3.4 flips the turn player's cards. So the Live Card Set phase is a genuine simultaneous-commitment subgame: neither player sees the other's choice, and the payoff depends on both choices jointly.

The engine models this correctly — `observation.rs:605` hides `opp_live` until the opponent has performed. **The bot does not exploit it**: every strategy from v2 to v8 picks the live card by argmax over a heuristic. A deterministic live-set choice is exploitable.

This is where the article's matrix-game section applies, and the matrix is small:

```
i ∈ live cards in hand (typically 0–5)      j ∈ opponent's candidates (0–5)
payoff[i][j] = ΔP(match win | I set i, they set j)
```

Three things make this stronger than the Pokémon version:

- **The payoff is lexicographic and has four levels, not two.** From C2: `I score alone` > `both score` > `neither scores` > `they score alone`. A ±1 proxy gets this wrong — a tie is a *gain* for both players, so it must rank above losing the point and below winning it alone.
- **The entries are computable, not estimated.** `passed` is `hearts_satisfy(filled, required)` (`resolution.rs:240`), a per-colour integer threshold, and `filled` comes from cheer draws that are deterministic given deck order. So P(pass | i) is a DP over the colour-count distribution of the remaining cheer deck — a small multivariate hypergeometric convolution, not a Monte Carlo estimate. Same for P(outscore).
- **The match payoff is a tiny Markov chain.** Race to 3, with ties advancing both, so ΔP(match win) is a closed-form table over `(my_successes, their_successes, turns_left)`. No value network required.

The only genuinely unknown term is `j` — which is C1's decklist belief, not a hidden shuffle. So the whole subgame is: enumerate my candidates × their *believed* candidates, compute each entry by DP, solve by fictitious play, **sample** the mixed strategy. Never argmax.

Everything else in the game is strictly alternating, so no Nash machinery is needed in the Main phase.

### 3.4 An 8.5M-parameter transformer is the wrong target

The article's nets were trained on hundreds of millions of steps with a GPU-batched JAX simulator, and evaluated with search. Here the policy is evaluated on CPU, ~100 actions per decision, 164 decisions per game. Capacity is not the constraint; **MACs per decision** is. A 52-token, 4-layer, d=128 transformer is ~0.9M parameters and ~1.4 MMAC per decision — *cheaper than the current MLP* while strictly more expressive. That is the design point.

---

## 4. The v9 architecture

### 4.1 State: entity tokens, not a flat vector

```
token = [ card_embed(64) | zone(8) | position(4) | orientation(2) | counters(4) | owner(1) ] → d_model 128
```

Sequence (~52 tokens): 3 my stage, 3 opp stage, ≤12 my hand, ≤12 my energy, 12 opp energy (pooled), 8 waitroom summary, 8 success zone, 4 live zones, 2 global tokens.

Information-set masking is applied at token construction, reusing `observation.rs` — the network physically never receives a hidden card, rather than being trained to ignore one.

```
trunk: 4 × [ MHA(4 heads, d=128) → FFN(512) ]  → CLS token → h
```

~0.9M params, ~1.4 MMAC per decision. `card_embed` is 64 rather than 128 because attention now does the work that the extra dimensions were compensating for.

### 4.2 Action head: pointer, not projection

Replace `w·relu(h + W_a·a_i)` with a factored score:

```
score(a) = q(h) · k(card_id)          # 128-d dot, card key from a [2400 × 128] table
         + u(action_type)             # [25 × 128] lookup
         + v(zone, position)          # [15 × 3 × 128] lookup
         + w_extra · extra(9)         # 9 scalars
```

`k(card_id)` is computed once at weight-load for all 2,400 cards (39 MMAC, ~30 ms), then it is a gather.

```
per action   ≈ 128 dot + 3 lookups            ≈    300 MAC
× 100 actions                                 ≈ 30,000 MAC
+ trunk                                       ≈ 1,400,000 MAC
per decision                                  ≈ 1,430,000 MAC   (vs 5,004,288 today)
```

**3.5x cheaper and strictly more expressive.** The pointer form also fixes the documented "Pass can't be represented" failure: `score(Pass)` competes in the same softmax as every other action, so a comparative decision ("everything else is worse than doing nothing") is representable, where the old delta-leaf required an absolute threshold.

Batching: all action scores are one `[A × 128] @ [128]` matvec, so a decision costs one small GEMM — trivially batchable across games later if GPU is ever wanted.

### 4.3 Training: PPO-clip + GAE, terminal reward, with zero-avoiding KL

```
delta_t  = r_t + γ·V(s_{t+1}) − V(s_t)          γ = 1.0 (terminal reward only)
A_t      = delta_t + γλ·A_{t+1}                 λ = 0.95
L        = −min(ρ·A, clip(ρ,1±ε)·A) + c_v·(V−V̂)² − c_e·H(π) + β·KL(π ‖ U_legal)
```

- Reward is terminal only, ±1. This is already the project's conclusion (`value_train.rs` correction #1) and matches the article.
- **`β·KL(π ‖ U_legal)` is the addition.** Entropy bonus alone rewards being uncertain; KL-to-uniform *penalises collapsing a legal action to 0%*. The design doc's §20.4 already recorded a "never pass" collapse, and the article's Encore/defensive-utility example is the same failure class. Set `β` 0.01→0.03, anneal down as win rate rises.
- Per-seat GAE segmentation stays as `ppo_learn.rs` already implements it (bootstrapping suppressed across seat boundaries). That part was right.

### 4.4 League — the missing piece

`ppo_collect.rs` currently trains against **one** opponent: a fixed ladder rung or a mirror. That is precisely the setup the article warns produces rock-paper-scissors meta loops and catastrophic forgetting, and it is the best explanation for a PPO run that regressed from 47.3% to 37.5%.

```
60%  latest checkpoint
25%  uniform over archive (every 10th checkpoint, capped at 32 entries)
10%  v7 heuristic            (floor + punishes degenerate play)
 5%  random
```

Promotion rule: a checkpoint enters the archive only if it beats the current archive median **>52% over 2,000 games**. Without a promotion gate the archive fills with noise and the 25% bucket stops being a curriculum.

### 4.5 Reward shaping: none

The design doc's §15.2 already established that intermediate shaping does not differentiate early-game states, and the article uses terminal-only. The one exception is structural, not shaped: the live-set subgame resolves in one step, so its success/fail signal is naturally dense there without any hand-tuned weights.

---

## 5. Inference: where search actually pays

| Decision | Method | Budget |
|---|---|---|
| Main phase | one forward pass, argmax over legal | 20 ms |
| Main phase, top-2 logits within 0.3 | 1-ply over K=8 exact determinizations | 200 ms |
| Live Card Set | **≤5×5 matrix game, computed payoffs (cheer DP + race-to-3 table), fictitious play, sample** | 5 ms |
| Choice prompts / sub-choices | forward pass | 5 ms |

No MCTS at inference. The article adds 100–150 Elo from search; here the searchable part of the tree is thin (the live subgame is one step) and the value head has never been shown to beat a rollout, so search should be gated on §6's value-head criterion before it is built.

---

## 6. Throughput budget and the gate that comes before any training

```
per game  = 1,430,000 MAC × 164 decisions ≈ 235 MMAC
at ~1.5 GMAC/s scalar, single core        ≈ 6.4 gps
6 cores, batched inference                ≈ 38 gps ≈ 6,200 steps/s
100M steps                                ≈ 4.5 h
```

(The 1.5 GMAC/s figure is an **estimate** for scalar f32 with `-C target-cpu=native`; it must be replaced by measurement.)

**Gate G0 — before writing a trainer:** run `sim_bench` with the v9 net in the loop and report gps. Target ≥8 gps single core, ≥30 gps at `--jobs 256`. If it misses, the head is wrong — fix the head, do not start a training run. The current architecture's failure to hit this is the reason two runs burned out at low step counts.

---

## 7. Kill criteria (falsification, decided in advance)

Two attempts have already failed. Define the exits before spending compute:

| Gate | Criterion | If it fails |
|---|---|---|
| G0 | ≥8 gps single core with net in loop | head/trunk is too expensive — redesign, do not train |
| G1 | BC on v7 ≥ **65%** holdout accuracy (was 53%) | representation is wrong; PPO will not save it |
| G2 | PPO beats v7 ≥ **55%** over 2,000 games within 20M steps | stop; the league or reward is wrong, not the net size |
| G3 | Value head predicts held-out outcome ≥ **62%** | drop value-guided search entirely, keep rollouts |
| G4 | PPO ≥ BC after 3 seeds | the league is broken (single-opponent overfit) |

G1 is the important one: 53% on a 25-way-class problem means the model cannot even fit its teacher. That is a capacity/representation diagnosis, and no amount of RL fixes it.

---

## 8. Build order (reordered after C1/C2)

The game being mathematical reorders the work. The top item needs no training at all.

1. **Analytic live solver** — lexicographic payoff, DP over the cheer deck's colour counts, ΔP(match win) from the race-to-3 table, fictitious play, sample. A few hundred lines, no weights, and it fixes an exploitable determinism that every strategy version currently has. Shippable to the web UI bot on its own.
2. **Opponent decklist belief** — archetype weights from `tools/decklog/decks.jsonl`, conditioned on revealed cards. Needed by both the solver and determinization; without it `j` is a guess.
3. **Token encoder + masking** — reuses `observation.rs`; assert on the existing hidden-info tests that `opp_live` is absent pre-performance.
4. **Pointer action head** — must satisfy G0.
5. **League collector** — extend `ppo_collect.rs` with the 60/25/10/5 sampler and checkpoint archive; reuse trajectory v3 format.
6. **PPO trainer** — `ppo_learn.rs` with the KL floor and the league; the only algorithm change.
7. **Search** — only after G3 passes.

Steps 1–2 are worth more than 3–6 for this game, because they exploit structure the learner would otherwise have to discover from data. If 1 and 2 land and beat v7 on the ladder, that is already the strongest bot the project has ever had, with no GPU and no training run.

**Open question worth settling before step 3:** with a computed live solver and a working delta-leaf searcher, is a learned policy actually needed at all? ByteRL and Zhang & Buro both found the policy weak standalone and useful only inside search (18.8% vs 57.2%). If steps 1–2 clear G2, the honest answer may be "no" — and the right investment becomes a better evaluation function, not a bigger network.

---

## 9. Summary of the disagreement with the article

| Article says | This repo's evidence |
|---|---|
| Step 1: build a fast simulator, it's 90% of the battle | Already 17x past the stated target; the policy is 99% of the cost |
| Sample 16–32 determinizations | Splits: your deck is a known multiset (exact, K=1); the opponent's decklist is genuinely unknown (`observation.rs:645`) — sample archetype from the 33,989-decklog prior, then condition on reveals |
| Solve 8×8 Nash at simultaneous nodes | Only one simultaneous node exists (rules 8.2.x), it is ≤5×5, and the payoffs are **computed** (cheer DP + race-to-3 table), not estimated |
| Use a ~8.5M transformer | Capacity is not the constraint; 0.9M is both cheaper and more expressive than the current MLP |
| League training | **Agree, and this is the actual bug.** Missing here, and it explains the documented regression |
| Zero-avoiding KL | **Agree.** The "never pass" collapse is already recorded in this repo |
| Policy carries the strength, search adds 100–150 Elo | **Agree**, and already independently concluded in `ppo_train.rs` / `value_train.rs` headers |

---

## 11. Measurement log — live_calibrate, 2026-10-29

Runs: 200-game smoke test, 2000-game confirm (seed 23), a 4-config switch grid, and two
harness revisions. Artifacts in `test_output/`: `cal200.*`, `cal2000.*`, `cal_{SAMPLING,
DENSITY,ENSEMBLE,ALL3}.out`, `cal2000_fixed.*`, `cal2000_v3.*` (v3 = corrected join, the
numbers below are v3 and supersede everything earlier).

### 11.1 The harness itself had two ground-truth bugs (fixed in `live_calibrate.rs`)

Both were found by row-level CSV forensics against the same-seed reruns, and both mattered
more than the model error they were hiding:

1. **Stale snapshots on non-performing seats.** `resolve` read each seat's LATEST
   `performance_snapshots` entry. A seat that folds writes no snapshot, so it inherited a
   verdict from an earlier check — 15% of fold rows carried `passed = true` against a
   predicted 0.000, which manufactured the entire `p_pass` bucket-0 anomaly (26% of rows
   "predicted 0.000, observed 0.153"). Fix: record each seat's snapshot count at prediction
   and join the seat's FIRST snapshot after that boundary; no snapshot after it means the
   seat did not perform, and 8.4.3.2 says what that means (no live, no pass, no score).
2. **Same-phase resolve drained rows whose check had not run.** The live-set phases span
   several harness-loop iterations (the player picks cards across action rounds), so
   `phase == LiveCardSetFirstAttacker && !pending.is_empty()` also fired mid-phase and
   zeroed every prediction but the last one pushed — 62% of committed first-attacker rows.
   Fix: resolve a row only once at least one seat's snapshot count grew past its boundary
   (`force` at game end).

Lesson recorded for the next person: the self-check `placed && !passed = 0` passed while the
join was still wrong — a one-directional invariant cannot certify a join. The row-level diff
between two same-seed runs (predictions identical, outcomes different) is what exposed both.

### 11.2 Corrected calibration (v3, 2000 games, 26,504 checks)

| Forecast | predicted | observed | Brier |
|---|---|---|---|
| own `p_pass` | 0.674 | 0.678 | **0.0500** — excellent |
| own `p_place` | 0.575 | 0.491 | 0.1578 — mildly overconfident, high buckets −0.19 |
| opponent pass (YIELD_PRIOR) | 0.471 | **0.656** | 0.2274 — badly pessimistic |
| opponent place | 0.237 | **0.434** | 0.2484 — ~2× underestimate |

Pace, corrected: committed 0.738 → pass 0.919 → **place 0.723**, overall 0.491 against the
guide's ~1.0. The old "0.325 placements, 0.933 pass" numbers were the broken join's.

**The seat-asymmetry diagnosis was mostly artifact.** Under the broken join the first
attacker placed 0.164 vs the model's 0.597 (a "3.6× lie"); corrected, it is 0.478 vs 0.597 —
a real but modest overconfidence of 0.12, with the second attacker nearly calibrated
(0.549 vs 0.505). The dramatic version of the finding did not survive the harness fix. What
survived, and grew: **the opponent model is the defect.**

### 11.3 What is actually wrong, ranked

1. **Opponent commitment: assumed 0.55 (`assume_commit_rate`), measured 0.752** of
   first-attacker phases, mean set size 0.78 (assumed 1 ✓), mean score 1.97.
2. **Opponent yield: YIELD_PRIOR mean 0.505, measured median 0.667–0.75 hearts/flip** —
   the note.com figure (0.733) the code comments already quote was right and the prior is
   low by ~30–45%. `V8_OPP_DENSITY=measured` exists and measurably helps (§ grid: Brier
   0.2679 → 0.2511 on the broken join); it should be measured-true by default.
3. **Opponent placements underestimated ~2×** (0.237 vs 0.434) — the composite of 1+2.
4. Residual own-`p_place` optimism at high confidence (0.854 → 0.660) — mostly a
   consequence of 1–3, since the contested term is priced with the pessimistic opponent.

### 11.4 Next increment (small, measurable)

Set the commitment default to the measured 0.75, turn `V8_OPP_DENSITY=measured` on by
default, re-run `live_calibrate` — the gate is opp_place Brier < 0.25 and first-attacker
`p_place` bias shrinking toward 0. Then re-run the full suite; `the_forecast_rises_with_the_
opponents_public_board` pins the current step behaviour and may need its fixture updated to
the measured rate, which is exactly the re-runnable measurement the code comments asked for.

The deep item (best-response conditioning of the unobserved `OppModel`'s score forecast,
§3.3) remains on the books but is smaller than it looked under the broken join — the
measured opponent table in `cal2000_v3.out` ("WHAT A FIRST ATTACKER SHOULD ASSUME": commit
0.47→0.94, mean score 0.48→4.11 by public supply) is the v1 response model either way.

### 11.5 The increment executed (same day): grid on the fixed join, defaults changed

Re-ran the nine-switch grid against the **corrected** ground truth (the §11.2 numbers made
every pre-fix grid result obsolete). 2000 games, seed 23, Brier for
(p_pass | p_place | opp_pass | opp_place):

| config | p_pass | p_place | opp_pass | opp_place |
|---|---|---|---|---|
| BASE (pre-change defaults) | 0.0500 | 0.1578 | 0.2274 | 0.2484 |
| COMMIT 0.752 only | 0.0507 | 0.1502 | 0.2005 | 0.2332 |
| DENSITY measured only | 0.0542 | 0.1517 | 0.2150 | 0.2342 |
| **COMMIT + DENSITY** | 0.0555 | **0.1436** | **0.1895** | **0.2193** |
| COMMIT + DENSITY + SAMPLED | 0.0560 | 0.1437 | 0.2049 | 0.2266 |
| + ENSEMBLE | 0.0560 | 0.1437 | 0.2049 | 0.2266 |
| ALL3 (old best) | 0.0547 | 0.1519 | 0.2233 | 0.2389 |

Decision: **COMMIT + DENSITY is the winner** — the only config under the 0.25 gate on every
axis, and strictly better than BASE everywhere. Sampled-yield and ensemble add nothing on
top (SAMPLED/ENSEMBLE rows) and are left off. Defaults changed in `v8_model.rs`:

- `assume_commit_rate()`: 0.55 → **0.752** (measured), ablation via `V8_ASSUME_COMMIT`.
- `measured_opp_density`: **on by default**, opt-out `V8_OPP_DENSITY=off`.

Verification: rebuilt, ran `live_calibrate` with **no env vars** — reproduced the CD row
exactly (0.0555 / 0.1436 / 0.1895 / 0.2193). `the_forecast_rises_with_the_opponents_public_
board` needed no edit: it asserts monotonicity, which survives the recentring. Full suite
re-run after the change (log: `test_output/suite_defaults.log`).

Note on tooling: `engine/cargo` is a trap script that redirects `cargo build` to `cargo
test`; use `C:/Users/trios/.cargo/bin/cargo.exe` explicitly, and the target dir is
`C:/rust_targets` (deck paths are relative to `engine/`, so run binaries from there).

Remaining on this front (deeper, §3.3): best-response conditioning of the unobserved
`OppModel`'s *score* forecast — the commit-rate scalar fixes P(commit) but not *what score*
the committed second attacker reaches, which is why opp_place still sits at 0.219 rather
than near the 0.05 the own-models achieve. The measured response table
("WHAT A FIRST ATTACKER SHOULD ASSUME", commit 0.47→0.94 by public supply) is the v1 model.

### 11.6 The commitment subgame: built, measured twice, and NEUTRAL

The live set is the game's only simultaneous node (rules 8.2.1/8.2.2 put both sets down
face down). `v8_live.rs` already had a solver (`commitment_game`, fictitious play over our
candidates × their response counts) that nothing selected and that could not be measured,
because `V8_COMMIT_GAME` is process-global and would have changed both seats of a
head-to-head.

**Plumbing.** `LiveCfg::commit_game` + `BotKind::V8Commit` (CLI `v8cg`) — v8 exactly, except
the live set is solved as the subgame equilibrium at weight 1.0. Single variable, both
seats, paired.

**Measurement 1 — the response axis was inverted, and it cost 2pp.**

| run | n | result |
|---|---|---|
| v8cg vs v8, seed 11/23/37 | 4000 each | 47.8 / 48.0 / 47.9 % |

`live_score_pool` built the opponent's possible scores from **our hand plus every public
zone** — precisely the cards they cannot hold (our hand is ours; a waiting-room or
success-zone card has left their deck). The equilibrium therefore priced a finisher they
could never have.

**Fix.** Their score now comes from their own forecast (`OppModel::score_dist`), at the 50th
/ 75th / 90th percentile with a pass scale of 1.0 / 0.85 / 0.70 — a coherent "modest /
typical / finisher" axis instead of a bound built from the wrong cards. The archived pool
version is kept as `response_scenarios_by_pool` so the −2pp is reproducible.

**Measurement 2 — neutral.**

| run | n | result |
|---|---|---|
| v8cg vs v8, seed 11 | 4000 | 49.4 % |
| v8cg vs v8, seed 23 | 4000 | 49.5 % |

−0.55pp at n=8000 (SE 0.56pp) — not significant. **The idea is not harmful any more, and it
is not paying either.** It does not become the default; `v8cg` stays as a ladder seat so it
can be re-measured when a real belief over their hand exists (the decklog archetype model,
§3.3). A deterministic equilibrium argmax cannot be rewarded in self-play anyway: the
exploitability it removes is only visible against an opponent that models us, which is
exactly what a league would supply.

**A real bug found on the way.** Making the commit rate supply-dependent
(`measured_commit_rate`) silently collapsed the horizon projection: `with_board_calibrated`
froze the observed board's rate, so a model built at supply 0 had `commit_rate = 0.0` and
every projected board got `pass_prob = 0`. The suite caught it —
`the_opponent_pass_model_has_only_a_handful_of_states` went from 6 distinct values to **1**.
Fixed by re-pricing the rate for the projected board; the ratchet is now pinned at **38**
(the model gained a gradient, which is what that test's docstring says to raise it for).

Tooling notes: `C:/rust_targets` is the target dir; `engine/cargo` is a trap script that
redirects `cargo build` → `cargo test`, so call `C:/Users/trios/.cargo/bin/cargo.exe`
explicitly. A stale cargo/rustc from an aborted turn holds `C:/rust_targets/debug/
.cargo-build-lock` and every later `cargo test` dies with `os error 5` — kill the PIDs first.

### 11.7 The league, and a serialization bug that made training impossible

**The league (`ppo_collect.rs`).** `PPO_OPP_BOT` trained against ONE fixed opponent — the
documented cause of the 47.3% → 37.5% regression. `PPO_LEAGUE=<dir>` now draws an opponent
per game from the article's mixture:

| slot | weight | opponent |
|---|---|---|
| self | 60% | the learner's own current weights (mirror) |
| checkpoint | 25% | a frozen `*.bin` from the archive directory |
| heuristic | 10% | the ladder bot (`PPO_OPP_BOT`, default v7) |
| random | 5% | uniform explorer |

The draw is per GAME and fixed for the whole game — an opponent that changed mid-game would
be a policy that exists nowhere, and the trajectory would describe a match against it. With a
league engaged the learner is forced onto one seat (recording the opponent's seat would train
it to imitate a different policy), and the run reports the win rate **per slot**, because an
aggregate cannot distinguish "the learner improved" from "this batch drew easy opponents".

Verified end to end at 120 games: self 57.5%, checkpoint 20%, heuristic 15.8%, random 6.7%
against a 60/25/10/5 target — unbiased within binomial noise.

**Two reporting bugs found while wiring it**, both of the class this project keeps hitting:
- With the learner forced to seat 1, `net_seat_had_opponent()` still returned false under
  default `PPO_SEATS`, so the win counter read **P1 — the league's seat** — and reported the
  opponent's results as the learner's. Fixed by making it league-aware.
- A 3–3 finish was counted as a WIN. Rules 1.2.1.1 make it a draw; on this deck draws are
  ~80% of mirror games, so the old number was inflated by exactly the draw share.

**The bug that matters: no checkpoint this project wrote could be loaded.**
`PolicyNet::new()` allocated an EMPTY residual block (`w2_state: vec![0.0; 0]`) while schema
v6 writes and reads that block unconditionally. `save_weights` therefore wrote a file 65,792
f32 short, and `load_weights` walked on into the following arrays at the wrong offsets,
panicking only at the very last field — which reads like a one-value truncation rather than a
missing layer. `ppo_learn`'s warm start (`load_weights(init)`) could never have worked on a
file this repo produced.

Fixed by allocating the block at full size in `new()`; all-zero weights make it the identity,
so a fresh net is unchanged, and `init_random` now fills it (it already had a
`len() == HIDDEN*HIDDEN` guard that silently skipped while the vec was empty).

Two tests added (`tests/unit_tests/bot_neural_weights_tests.rs`): a full save→load round trip
asserting every weight array, and a check that a fresh net carries the residual the schema
requires. Nothing had ever loaded a file it had just written — which is why this survived.

`ppo_train` is stale (rejects trajectory v3 with "version mismatch"); `ppo_learn` is the v3
reader. The working chain is: `ppo_collect N traj.bin` (with `PPO_SAVE_POLICY=…`) →
`ppo_learn traj.bin init.bin out.bin`.

### 11.8 The pointer head (schema v7): built, alive, verified end to end

`PolicyNet` gained a bilinear pointer term:

```text
logit_i += q(h) · k(card_i) + u(type_i) + v(zone_i) + v(position_i)
q(h) = q_proj · h_state        (HIDDEN × CARD_KEY_DIM = 256×64, once per decision)
k(card_i) = card_key[card_i]   (64 MAC per action)
```

The shipped head scores an action as `w_policy · relu(h + W·enc_i)` — the card enters only
additively into hidden units that are then read out with a vector shared by every action, so
"play X because Y is on my stage" has to be learned as a shift of shared units. The bilinear
term makes that product direct. Cost: 44,288 MAC/action (`W·enc`) vs 64 for the pointer term,
with the 16,384-MAC query amortised over the whole legal set. The base path stays — dropping
it is a later decision once the head has trained, at which point the per-decision cost goes
5.0M → ~0.6M MAC.

**Two init designs, one rejected by measurement.** `q_proj = 0` (inert at init, preserving
every existing checkpoint bit-for-bit) turned out to leave the head DEAD: the first update
moved `q_proj` only to ~8e-7, which makes `card_key`'s update (`d·q`) ~1e-13 — below f32
precision at a key scale of 0.05. Measured: **0 of 153,600 keys changed over two iterations**.
The query is now seeded at the same Xavier scale as the other matrices (0.0625), making the
term small but alive. Verification of the fixed version over two `ppo_learn` iterations:
`card_key` 64/153,600 params moved — exactly the cards that appeared as action targets in the
corpus — `q_proj` 8,185/16,384, `u_type`/`v_zone`/`v_pos` moved. The gradient dead-zone is
gone.

**Schema.** `SCHEMA_VERSION` 6 → 7; the five new arrays are appended after `b_value`. A v6
file still loads (pointer stays zero → the term is exactly inert for old checkpoints — the
property the dead init was meant to provide, kept where it actually matters). Tested by
`a_six_era_checkpoint_loads_with_an_inert_pointer_head`, which hand-writes a v6 file and
asserts the zero query.

**Gradients.** `ppo_learn` now updates `card_key` (`d_i·q`), `u_type`/`v_zone`/`v_pos`
(`d_i`), and `q_proj` (`dq ⊗ h`), with `dh_state += q_projᵀ·dq` propagated into the existing
trunk gradient before the ReLU mask. The `card_key` update uses the OLD `q` (read before the
`q_proj` write), matching the forward.

**Four tests** in `tests/unit_tests/bot_neural_weights_tests.rs`: full save→load round trip
now covering all five pointer arrays; the fresh head is small-but-alive (not zero — see the
rejected init); a hand-written v6 file loads with an inert query; the residual-block checks
from §11.7.

End-to-end: `ppo_collect` (league) → `ppo_learn` → `ppo_learn` again, all on the same
trajectory file, no NaN, `|dlogratio|` stable at 1.04. The head is a candidate, not a win:
whether the bilinear term beats the MLP at equal training is the next measured question, and
the `v8cg`/league scaffolding is what makes that measurable.

## 12. The trainer ported to torch (2026-11-01)

**Why.** The overnight run diverged (|dlogratio| 142 -> 294,100 over 37 cycles;
entropy 1.19 -> 0.45) on a corpus of only ~1,150 steps vs batch 1024 x 4 epochs
x 4 iters = ~16 passes over the data. Post-mortem on `ppo_learn.rs`: the PPO-clip
objective was implemented, but the entropy bonus was parsed and never used
(`_ent_coef`), the optimizer was plain accumulated SGD with no Adam, no gradient
norm clipping and no KL early-stop, and the collector pre-discounted the terminal
reward (`PPO_DISCOUNT` walk) so a trainer-side GAE would double-discount. The
hand-written backprop is where these bugs live; the decision was made to port
properly rather than patch the sixth one.

**Division of labour.** Rust stays the simulator/collector/arena (byte-exact
determinism, ~fast rollout). `tools/train_ppo.py` (torch, CUDA) owns learning:
autograd, Adam, clipped surrogate, a REAL entropy bonus, value clipping,
gradient-norm clipping 0.5, minibatches, GAE-lambda, approx-KL early-stop
(1.5x target), fully seeded. Exports schema-v7 weights the Rust binaries load
unchanged.

**Trajectory v4.** Collector no longer pre-discounts. Raw rewards: 0 everywhere;
each seat's LAST recorded step carries the signed outcome (+/-1, 0 on draws)
with done=1. GAE runs per seat-run inside game boundaries - the two seats'
steps are interleaved, so the naive i+1 walk would bootstrap across the
opponent's states. `ppo_learn` refuses v4 loudly (it assumes v3 semantics);
`ppo_train` (v2-only) rejects loudly too.

**Collector determinism.** All `thread_rng` sites -> one `StdRng` seeded from
`PPO_SEED` (default fixed). The engine's deck deal was already deterministic
(global LCG). Verified byte-identical corpora across two runs. Caveat: a
`PPO_SAVE_POLICY` path inside the league dir changes the archive between runs
and masquerades as nondeterminism. `PPO_EPS` default 0.10 -> 0.0: eps-greedy
makes collection off-policy; exploration belongs to the entropy bonus.

**The parity gate.** The trainer recomputes behaviour log-probs and values from
the loaded weights and compares them to the `old_log_prob`/`old_value` the Rust
collector recorded with the same weights - BEFORE the first update. Measured:
|dvalue| ~1e-8 (exact to f32), |dlogp| mean 1.0e-4, max 3.9e-3 (low-probability
actions amplify f32 softmax noise). A max above 0.05 aborts: that is the
signature of a broken encode/forward port (flags order, the unguarded
choice/16.0, sentinel guards, pointer masking), caught in seconds instead of
after an overnight. This gate runs every cycle for free.

**encode() port subtleties.** choice_option/16.0 is UNGUARDED (65535 ->
4095.9375 in the feature); card_index and final_cost sentinels ARE guarded to
0.0; cid<0 -> zero card embedding; cid>=2400 -> row 0 in the state-side embed
but ZERO contribution in the pointer head (the Rust code paths differ - the
encode `else` reads `card_embed[..128]`, `pointer_logit`'s bounds check
contributes 0); `.get()`-masked lookups for u_type/v_zone/v_pos.

**First torch runs.** Cold Xavier collector -> 60 games -> parity pass -> 3
epochs (0.5 s, CUDA) -> export; then collect with the EXPORTED weights ->
retrain: parity holds on the round trip, proving Python-export -> Rust-load ->
Rust-collect -> Python-recompute is lossless.

**Open.** Recorded density is ~5-7 steps/game (single-action steps are forced,
not recorded; mirror argmax plays deterministically). The corpus is thin; the
next lever is multi-lane collection (the arena's lane architecture, ~10x) and
recording forced steps where the choice set is degenerate-but-real.

### 12.1 The stuck-game masquerade (2026-11-01, post-port)

First full run on the torch trainer: gates flat at 7-34/200 and the corpus
looked draw-poisoned - vs self 0/254 wins, vs checkpoint 0/94, 358 of 400
games "drawn". Two hypotheses tested:

1. *Argmax league opponents* (the "FIXED policy" design) - replaced with
   sampling (AlphaStar's league plays stochastic opponents). Result: STILL
   0/54 vs self. Hypothesis wrong; the argmax function deleted.
2. *The real cause*: when the league opponent (a network) holds the
   **LiveCardSet phase**, `live_set && should_record` was false for that
   seat, so the net played the multi-step live set one sampled step at a
   time, re-picked a non-advancing selection forever, hit the step cap, and
   every mirror game ended "drawn" at whatever partial score. Proof:
   `bot_arena v7 v7 --games 30` produces ZERO real draws - same engine, same
   deck, bots that can actually complete the phase. Fix: route `live_set`
   through the ladder bot's logic for whichever seat holds it.

Measured after the fix, same 100-game check: 46W/54L, zero stuck games,
2616 recorded steps vs 560 (**4.7x corpus density** as a side effect - games
actually finish). Overnight corpus went ~2,600 -> ~10,100 steps per 400 games,
and league win rates read as balanced decisive self-play (0.46-0.53).

Lesson recorded: the collector's `net_win_rate` cannot distinguish the rules'
3-3 draw from a step-cap stall; the arena's DRAW TYPES breakdown exists for
exactly this and the collector should grow one. Any future "the policy draws
everything" observation must be checked against the stall counter before
being believed.
