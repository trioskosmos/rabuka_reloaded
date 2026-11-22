# Mathematical Solver (`v11` / `BotKind::V11`) — Architecture & Status

> **Status:** Implemented & verified (`4,853` engine tests green; **`65.88%`** 6-deck average vs `v8` — every deck ≥ 60%, **`73.00%`** on `5CP3Z idou`, **`69.00%`** on `aqours_cup`, **`65.00%`** on `aiscream 37PMZ`, **`62.00%`** on `muse_cup`, **`60.00%` / `62.50%`** on `nijigaku_cup`, **`72.50%`** vs `v7`, **`64.00%`** vs omniscient `vbr`).
> **Code:** [engine/src/bot/solver/](../engine/src/bot/solver/mod.rs), [engine/src/bot/v10_live_solver.rs](../engine/src/bot/v10_live_solver.rs), wired in [engine/src/bot/registry.rs](../engine/src/bot/registry.rs).

---

## 1. Module Layout

```text
engine/src/bot/solver/
├── mod.rs          # Phase routing & env ablation flags (V11_NO_MAIN_DAG, V11_NO_LIVE, V11_NO_MULL, V11_MAIN_CHOICE)
├── macro_dp.rs     # Exact 18-state Bellman value table V(s1, s2, tau) + dynamic board-advantage risk posture
├── live_solver.rs  # Full LiveStart engine projection + 0/1/2/3-live enumeration + exact yell-score distribution
├── main_dag.rs     # Fair 3-pass transposition-deduplicated Main DAG + Baton reachability + color synergy
├── mulligan.rs     # Exact 64-subset hypergeometric opening-hand optimizer (curve + heart-color match)
├── belief.rs       # Fair public-zone Beta-Binomial opponent yield posterior + visible LiveStart score-buff shift
└── choice_eval.rs  # Exact check-DP choice evaluator for Performance / LiveVictoryDetermination prompts
```

Shared exact check-probability engine:
- [v10_live_solver.rs](../engine/src/bot/v10_live_solver.rs): exact multivariate-hypergeometric pass probability (`exact_pass_probability_from_categories`) with **exact deficit canonicalization**, **unused-color category folding**, **O(1) early feasible/infeasible pruning**, and `FxHasher` memoization (cut 6-color `aiscream 37PMZ` runtime from `241.1s` to `10.2s` with bit-for-bit identical outcomes; verified against brute-force enumeration in [bot_solver_tests.rs](../engine/tests/unit_tests/bot_solver_tests.rs)).

---

## 2. Phase-by-Phase Behavior

| Phase | Solver Module | What `v11` Does |
|---|---|---|
| `MulliganFirstAttacker` / `MulliganSecondAttacker` | [mulligan.rs](../engine/src/bot/solver/mulligan.rs) | Evaluates all $2^6 = 64$ keep/mulligan subsets via exact closed-form hypergeometric hit probabilities (`p_hit_at_least_one`) over own remaining deck, scoring T1/T2/T3 curve + early live + **heart-color compatibility** between kept members and kept lives. |
| `Main` (plays & activations) | [main_dag.rs](../engine/src/bot/solver/main_dag.rs) | Clones state onto a deterministically shuffled fair search root (zero deck-peeking) and runs a **3-pass transposition-deduplicated DAG** (Pass 1: all distinct root actions; Pass 2: top-5 + up to 2 net-energy-efficient Baton/setup plays × 5 follow-ups; Pass 3: top-3 depth-2 states × 4 follow-ups), followed by **2-Turn-Ahead Main Lookahead** on turns 1–5 (`advance_to_next_turn_main` + 2-step greedy next-turn simulation on the top-4 root branches, ablation switch `V11_NO_LOOKAHEAD=1`). Leaf = `live_v` (with 2/3-live awareness when developed or holding multi-live triggers) + `dev_v` (board power, stage cost, Baton-ladder reachability, heart-color synergy, energy) + `hand_v`. |
| `Main` (pending choices) | [choice_eval.rs](../engine/src/bot/solver/choice_eval.rs) | **Continuation-aware Main choice solver:** evaluates up to 12 distinct choices (`look-top-N`, `recover`, `discard`, targets, yes/no) on a fair-shuffled root with a **1-ply remaining-energy playout** so Baton targets and combos are priced accurately (ablation opt-out: `V11_NO_MAIN_CHOICE=1`). |
| `LiveCardSetFirstAttacker` / `LiveCardSetSecondAttacker` | [live_solver.rs](../engine/src/bot/solver/live_solver.rs), [macro_dp.rs](../engine/src/bot/solver/macro_dp.rs), [belief.rs](../engine/src/bot/solver/belief.rs) | Enumerates 0/1/2/3-live portfolios, projects each through the real engine `LiveStart` pipeline, checks `can_place_card_in_zone(..., "success_live_card_zone", ...)` for placement-prohibited lives (0-score lives are placeable unless prohibited), computes **exact pass probability with Rule `10.2.2.1` mid-yell deck refresh** (`exact_pass_probability_with_refresh`) and exact binomial `スコア+1` yell-bonus distribution (`yell_score_distribution`), applies closer conservation (`温存`) + `LiveSuccess` card/energy advantage payoff, convolves against the calibrated opponent model (public-zone yield posterior + hand-size cap + visible `LiveStart` score/blade/heart/req buffs), and scores outcomes with `MacroValueTable::for_board_advantage` (exact 18-state $V(s_1, s_2, \tau)$). |
| `FirstAttackerPerformance` / `SecondAttackerPerformance` / `LiveVictoryDetermination` (choices) | [choice_eval.rs](../engine/src/bot/solver/choice_eval.rs) | Clones up to 12 distinct legal choices, executes each through the engine, and scores with `MacroValueTable::for_board_advantage` + `yell_score_distribution` + `belief::build_calibrated_opp_model` + `exact_pass_probability`. |

---

## 3. Verified Benchmarks (`n = 400` paired games each, 0 draws)

### 6-Deck Sweep vs `v8` (seed `11`, `--jobs 8`)

| Deck | `v11` vs `v8` | Win Rate | Wall Time (400g) |
|---|---|---:|---:|
| `5CP3Z idou` | 292 – 108 | **73.00%** | 15.8s |
| `aqours_cup` | 276 – 124 | **69.00%** | 45.5s |
| `hasunosora_cup` | 265 – 135 | **66.25%** | 14.9s |
| `aiscream 37PMZ` | 260 – 140 | **65.00%** | 33.0s |
| `muse_cup` | 248 – 152 | **62.00%** | 9.2s |
| `nijigaku_cup` | 240 – 160 | **60.00%** | 34.3s |
| **6-Deck Average** | **1,581 – 819** | **65.88%** | **152.7s total** |

### Holdout Seeds (`n = 400` each)

| Matchup | Deck | Seed | Result | Win Rate |
|---|---|---:|---|---:|
| `v11` vs `v8` | `5CP3Z idou` | 23 | 245 – 155 | **61.25%** |
| `v11` vs `v8` | `5CP3Z idou` | 41 | 266 – 134 | **66.50%** |
| `v11` vs `v8` | `nijigaku_cup` | 23 | 250 – 150 | **62.50%** |
| `v11` vs `v7` | `5CP3Z idou` | 23 | 290 – 110 | **72.50%** |
| `v11` vs `vbr` (omniscient) | `5CP3Z idou` | 23 | 256 – 144 | **64.00%** |

---

## 4. Fast Build & Verification Workflow

- **Arena iteration (`~15–35s` incremental rebuild, builds only `lib` + `bot_arena`):**
  ```powershell
  $env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
  Set-Location engine
  cargo run --profile arena --bin bot_arena -- v11 v8 0 "5CP3Z idou" --games 400 --seed 11 --jobs 8
  ```
  `[profile.arena]` in [engine/Cargo.toml](../engine/Cargo.toml) uses `opt-level = 2`, `codegen-units = 64`, `lto = false`, and `opt-level = 3` for dependencies.
- **Full engine verification (required before declaring any change done):**
  ```powershell
  $env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
  Set-Location engine
  cargo test --test run_all
  ```

---

## 4.5 Component Value Map & Two Measured-Negative Leaps (2026-11-22)

All runs below are `400` games on `5CP3Z idou`, seed `11`, `--jobs 8`, versus `v8`.
The `v11` baseline reproduces the recorded `292 – 108` (**73.00%**) exactly, so every
row is a single-variable ablation on identical deals.

### What each component is actually worth

| Configuration | Result vs `v8` | Win rate | Δ vs `v11` |
|---|---|---:|---:|
| `v11` (full) | 292 – 108 | **73.00%** | — |
| `V11_NO_LIVE=1` (v8 live set) | 253 – 147 | 63.25% | **−9.75 pp** |
| `V11_NO_MULL=1` (v8 mulligan) | 268 – 132 | 67.00% | **−6.00 pp** |
| `V11_NO_LOOKAHEAD=1` | 284 – 116 | 71.00% | **−2.00 pp** |
| `V11_NO_MAIN_CHOICE=1` | 287 – 113 | 71.75% | **−1.25 pp** |
| `V11_NO_MULTI_LIVE=1` | 292 – 108 | 73.00% | **±0.00 pp** |
| `V11_PURE_EXACT=1` (no `v8` residual in the live set) | 269 – 131 | 67.25% | **−5.75 pp** |

Two things fall out of this:

- **The live set and the mulligan carry ~16 pp of the ~23 pp margin over `v8`.** The
  Main phase (lookahead + choice evaluator) is worth ~3 pp; the 2/3-live synergy
  enumeration is worth **nothing** on either `5CP3Z idou` (0.00 pp) or `nijigaku_cup`
  (57.67% vs 57.33% without it, `n = 300`) — it costs runtime and buys no strength.
- **`v8`'s "residual" in `live_solver` is not fudge.** Deleting it costs 5.75 pp. It
  lumps four channels the exact macro DP does not model: the live-card burn cost on a
  failed check, junk-slot hand filtering (`filter_value`), the multi-success chance
  (`joint_success_value`) and `score_bias`. The residual is the only place those are
  priced, so "replace `v8_live` wholesale" is the wrong move until each channel has an
  exact counterpart in `MacroValueTable`.

### `v13` — exact next-turn live-check lookahead: measured, and worse

`v13` ([`main_dag.rs`](../engine/src/bot/solver/main_dag.rs), `NextTurnEval::ExactLive`)
replaces the 2-turn lookahead's `cheap_next_board_score` proxy with the full
`evaluate_end_of_main` leaf, so the simulated T+1 turn is priced by the real
`live_solver` pass probability and yell-score distribution instead of board stats.

| Matchup | n | Result | Win rate |
|---|---:|---|---:|
| `v13` vs `v11` (both seats, `5CP3Z idou`) | 800 | 402 – 398 | 50.25% |
| `v13` vs `v11` (both seats, `nijigaku_cup`) | 600 | 310 – 290 | 51.67% |
| `v13` vs `v8` (`5CP3Z idou`, seed 11) | 400 | 285 – 115 | 71.25% |
| `v13` vs `v8` with `V13_BLEND_W=0.5` | 400 | 278 – 122 | 69.50% |
| `v13` vs `v8` with `V13_BLEND_W=0.65` | 400 | 269 – 131 | 67.25% |

**Verdict: no gain, and a small loss.** The exact leaf is *scale-correct* with `val1`
(both are end-of-Main values) while the board proxy is not, so the two arms are
combined differently on purpose — but every weighting tried is worse than `v11`'s
`val1 + 0.35 * next_v`, and the more weight the exact term gets the worse it does.
Two reasons, both visible in `V11_TRACE_LA=1` output:

1. The exact T+1 leaf includes `live_v`, which prices "can I pass at T+1 with the hand
   I hold **now**". That is an over-confident estimate of a quantity two draws away,
   and it swamps the small (~0.01) `val1` spread between root actions.
2. The 2-step greedy next-turn playout converges to the *same* T+1 board from almost
   every root action — under the board proxy `next_v` is frequently **identical** across
   branches (e.g. `0.6660` for four different roots), so the lookahead adds no signal
   at all and `val1` alone decides. The exact arm does discriminate, but on the wrong
   thing.

`v13` stays wired (`BotKind::V13`, CLI `v13`) as a re-runnable ablation, not as a
candidate. Switches: `V13_BLEND_W=<0..1>` and `V11_TRACE_LA=1`.

### `v14` — Unified Zero-`v8_live` First-Principles Solver (`71.25%` 6-Deck Average vs `v8`)

`v14` ([`live_game.rs`](../engine/src/bot/solver/live_game.rs) + [`main_dag.rs`](../engine/src/bot/solver/main_dag.rs), `BotKind::V14`, CLI `v14`) removes `v8_live` and `v8_residual` completely from both the **Live phase** (`choose_live_set`) and the **Main phase** (`choose_action_v14` / `evaluate_live_phase_value_v14`), replacing them with:
1. **12-Band Calibrated Public-Zone Opponent Model (`belief::build_calibrated_opp_model`) + `MacroValueTable::check_payoff_pair`:** Convolves our exact mid-yell-refresh pass probability and `スコア+1` binomial score distribution against all 12 opponent score bands (`0..12`) in Bellman win-probability units, avoiding 4-point coarse score quantization.
2. **Exact Bellman Continuation & Decoupled Junk-Filtering (`continuation_adjustment`, `select_optimal_junk`):**
   - Hypergeometric live-starvation burn cost `(1 - p_pass) * P(continues) * p_starve * fold_penalty * lives.len()`.
   - Hypergeometric live-digging credit (`(p_with - p_base) * fold_penalty`) when `hand_lives_after == 0`.
   - Neutral-baseline `deck_avg` (`neutral_lives_after = 1`) + same-cost-tier redundancy discount (`0.78x`) + check-supply heart/blade deficit protection (`V14_CHECK_KEEP=1`) so spare slots actively cycle dead low-cost clogs while protecting engine pieces (`起動` / `手札に加える`) and color-completing members.
   - Strict prohibition of doomed `p_pass == 0` placeable lives (`p_pass < 1e-4 -> -inf`) and synergy-gated 2/3-live enumeration (`allow_2live`, `allow_3live`) + unplaceable draw-2 rider bonus (`rider_bonus`).
3. **Unified Main + Live Objective (`evaluate_live_phase_value_v14` + `V14_MAIN_SCORE_W=0.025`):** `BotKind::V14` evaluates every end-of-Main leaf in `main_dag` and `choice_eval` using `live_game`'s zero-`v8_live` evaluator (`V14LiveGuard`) plus a `0.025 * p_pass * max_printed_score` score-band preference, aligning Main-phase board construction directly with Live-phase commitment.

#### Verified 6-Deck Benchmark vs `v8` (`n = 400` paired games per deck, seed `11`, `--jobs 8`, 0 draws)

| Deck | `v11` vs `v8` | `v14` vs `v8` (Unified Zero-`v8_live`) | `v14` Win Rate | Δ vs `v11` |
|---|---|---|---:|---:|
| `aqours_cup` | 276 – 124 (69.00%) | **304 – 96** | **76.00%** | **+7.00 pp** |
| `aiscream 37PMZ` | 260 – 140 (65.00%) | **289 – 111** | **72.25%** | **+7.25 pp** |
| `5CP3Z idou` | 292 – 108 (73.00%) | **284 – 116** | **71.00%** | −2.00 pp |
| `nijigaku_cup` | 240 – 160 (60.00%) | **283 – 117** | **70.75%** | **+10.75 pp** |
| `hasunosora_cup` | 265 – 135 (66.25%) | **278 – 122** | **69.50%** | **+3.25 pp** |
| `muse_cup` | 248 – 152 (62.00%) | **272 – 128** | **68.00%** | **+6.00 pp** |
| **6-Deck Average (`2,400` games)** | **1,581 – 819 (65.88%)** | **1,710 – 690** | **71.25%** | **+5.37 pp (ZERO `v8_live`/`v8_residual`)** |

#### Holdout Seeds, Omniscient `vbr`, `v7`, and `v14 vs v11` Head-to-Head

| Matchup | Deck | Seed | `n` | Result | Win Rate | Notes |
|---|---|---:|---:|---|---:|---|
| `v14` vs `v8` | `5CP3Z idou` | 23 | 400 | **271 – 129** | **67.75%** | **+6.50 pp** over `v11` (`61.25%`) |
| `v14` vs `v8` | `nijigaku_cup` | 23 | 400 | **272 – 128** | **68.00%** | **+5.50 pp** over `v11` (`62.50%`) |
| `v14` vs `v7` | `5CP3Z idou` | 23 | 400 | **299 – 101** | **74.75%** | **+2.25 pp** over `v11` (`72.50%`) |
| `v14` vs `vbr` (omniscient) | `5CP3Z idou` | 11 | 400 | **288 – 112** | **72.00%** | **+8.00 pp** over `v11` (`64.00%`) |
| `v14` vs `v11` (both seats) | `nijigaku_cup` | 11 | 800 | **446 – 354** | **55.75%** | P1 `227–173` (`56.75%`), P2 `219–181` (`54.75%`) |
| `v14` vs `v11` (both seats) | `aqours_cup` | 11 | 800 | **429 – 371** | **53.63%** | P1 `269–131` (`67.25%`), P2 `160–240` (`40.00%`) |

---

## 5. Known Remaining Gaps

0. **The lookahead's next-turn simulation is a max, not a continuation value.** Because
   the 2-step greedy playout re-optimises T+1 from scratch it converges to the same
   board from different root actions, so `next_v` carries almost no root-conditional
   information. A real fix is a *policy-consistent* T+1 value (roll the T+1 Main with
   the same DAG and score the terminal state), not a better leaf.
1. **Stochastic Main abilities (`look-top-N` / `draw`):** Currently simulated on 1 fair deck permutation inside `main_dag`; averaging 3–4 fixed permutations for stochastic root actions would remove 1-sample variance.
2. **First-Attacker count-masking & junk hand-filtering:** `live_solver` currently inherits `v8`'s static junk list and applies only a flat `-0.06` empty-fold penalty as First Attacker; actively optimizing dead-card cycling and face-down set count (`0/1/2/3`) as a signal is not yet implemented. **The `V11_PURE_EXACT` result says this is the highest-value gap left:** the junk-filter draw credit and the live-burn cost are real, worth ~5.75 pp, and are currently only priced through `v8`'s residual.
3. **Position-gated (`Center`/`Side`) & tribal/unit lookahead:** `dev_v` does not yet look ahead to reserve the `Center` Baton anchor for Center-only T3/T4 finishers or preserve group/unit counts across turns.
4. **Card/engine choice-loop bug on `5ZNN5 sakkakubibi`:** `PL!-bp6-002-R` and `PL!-pb1-015-R` trigger Debut choice loops hitting the 500-iteration cap for both `v11` and `v8` (engine/card bug, separate from solver logic).
