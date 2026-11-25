# Mathematical Solver (`v11` / `BotKind::V11`) — Architecture & Status

> **Status:** `v15` is the current rung: `v14` with the 2-turn Main-phase
> lookahead rerank removed — same strength, **30% faster** (§4.6). Three further
> arms (policy T+1, identity-rich dedup, wider DAG) were measured in §4.7;
> none was promoted. `v14` is the
> zero-`v8_live` first-principles solver at a **`71.25%`** 6-deck average vs `v8`
> (every deck ≥ 68%). `v11` remains the frozen historical rung at **`65.88%`**.
> Engine suite green at `4,860` tests.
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

## 4.6 `v15` — Lookahead Removal, and Three Measured-Negative Arms (2026-11-22/23)

`v15` (`BotKind::V15`, `solver::choose_action_v15`) is `v14` with **one** change:
the 2-turn Main-phase lookahead rerank in `main_dag` is off by default
(`V15_LA_MODE=2`). Every arm added in this pass is individually ablatable, and
`V15_LA_MODE=0` reproduces `v14` exactly.

### The finding that produced `v15`

The rerank priced branches as `val1 + w * next_v`, where `val1` is a
win-probability-scale end-of-Main value (branch spread ≈ 0.1) and `next_v` is a
raw board score (level ≈ 1.5). Rewriting it in difference form —
`val1 + w * (next_v - next_v_root)`, i.e. the branch's marginal T+1 contribution
against the same rollout started from the root — is **bit-for-bit identical**:

| `V15_LA_MODE=1` weight | `aqours_cup` vs `v8` | actions |
|---|---|---:|
| `w = 0.35` | 304 – 96 | 16,920 |
| `w = 0.70` | 304 – 96 | 16,920 |
| `w = 1.50` | 304 – 96 | 16,920 |

Identical results at three weights is not a coincidence to tune around: it is
proof that **the level never reordered a single branch**. Subtracting a constant
cannot reorder. So the term's only contribution to the decision is the
*difference*, and §5.0 already explains why that difference carries no
root-conditional information — the greedy 2-step rollout re-optimises T+1 from
scratch and converges to the same board from different roots. What is left is
noise overriding the exact evaluator.

### Measured effect of turning it off (`n = 400`/deck, seed `11`, 0 draws)

| Deck | `v14` vs `v8` | `v15` vs `v8` | Δ |
|---|---:|---:|---:|
| `aqours_cup` | 304 – 96 (76.00%) | **308 – 92 (77.00%)** | **+1.00 pp** |
| `nijigaku_cup` | 283 – 117 (70.75%) | **286 – 114 (71.50%)** | **+0.75 pp** |
| `5CP3Z idou` | 284 – 116 (71.00%) | 282 – 118 (70.50%) | −0.50 pp |
| **Total (`1,200g`)** | 871 – 329 (72.58%) | **876 – 324 (73.00%)** | **+0.42 pp** |

Head-to-head, both seats, `aqours_cup` seed `11` (`800g`): `v15` **405 – 395**
(`50.63%`); the seat split is `66.75%` as P1 and `34.50%` as P2, and `v14`'s
mirror-image run is `65.50%` / `33.25%` — i.e. `v15` is **+1.25 pp in each
seat**, so the aggregate is not a seat artefact.

**Wall clock: 11.25 s → 7.85 s for 400 games on `5CP3Z idou` (−30%).** The
rerank ran 6 extra full T+1 greedy playouts per Main decision and bought nothing.

Honest read: **+0.42 pp over 1,200 games is inside one standard error** (±1.3 pp).
The strength claim is "no worse"; the speed claim (−30%) is solid and is the
reason to ship it. The freed budget is the natural place to spend the next
experiment (see §5).

### Three arms measured NEGATIVE this pass (all default OFF, all re-runnable)

1. **Count-conditioned opponent score distribution** (`V15_COUNT_SCORE_W`,
   `belief::opp_score_dist_by_count`). Rule 8.2.2 makes the committed card
   COUNT public, and `OppModel::score_dist` ignored it — derived from board
   supply alone. Conditioning the shape on the count by convolving the mirror
   decklist's printed Live scores is legitimate but **loses**: `w = 0.55` cost
   0.75 pp on `aqours_cup` (301 – 99 vs 304 – 96). Why: the unconditional
   convolution models a RANDOM set, but a rational opponent CHOOSES
   high-scoring lives, so the count-conditioned shape under-predicts their
   score. Raising the centre instead also loses (`V8_OPP_SCORE_BIAS=1` → 298,
   `=2` → 297), which kills the "just uplift it" follow-up too.
2. **First-Attacker Stackelberg response** (`V15_FA`). The CFR+ equilibrium
   `opp_q` was computed on every live-set decision and then never used — the
   final selection priced candidates against the fixed prior `cal_opp`. Wiring
   the equilibrium in (`V15_FA=1`) cost 0.75 pp, worst-case archetype
   (`V15_FA=2`) cost 1.00 pp. The prior already prices the node correctly,
   because the opponent responds to our COUNT, not to our score.
3. **Removing the board-power term from `dev_v`** (`V14_W_POWER=0`). Sweep:
   `aqours_cup` +0.75 pp, `nijigaku_cup` −0.75 pp, `5CP3Z idou` **−2.50 pp**,
   `muse_cup` +0.75 pp. The board term is not pure double-counting — it is
   load-bearing on the Baton-ladder deck.

---

## 4.7 Three further arms: policy T+1, hand-identity dedup, wider DAG (2026-11-23/24)

All rows are `n = 400`/deck, seed `11`, `--jobs 8`, versus `v8`. The `v15`
baseline reproduced exactly on all three decks (`282-118`, `308-92`,
`286-114`), and `V15_LA_MODE=2` on `v16` reproduced `v15` **bit-for-bit**
(`282-118`, 14,158 actions), so each arm below is a single-variable change.

### `v16` — policy-consistent T+1 continuation value (MEASURED NEGATIVE)

`v16` ([`main_dag.rs`](../engine/src/bot/solver/main_dag.rs), `BotKind::V16`,
`V15_LA_MODE=3`) replaces the greedy 2-step T+1 actor with the same DAG value
function that decides the current turn: `simulate_next_turn_policy_value`
advances to T+1, calls `top_root_candidates` to price every T+1 root action
with `evaluate_end_of_main`, plays the winner, and scores the terminal board.
The combination stays in v15's difference form, so only root-conditional T+1
information can reorder. `log::debug!("v16 policy_la …")` records each
decision's T+1 action and values.

| Deck | `v15` | `v16` | Δ |
|---|---:|---:|---:|
| `5CP3Z idou` | 282 – 118 (70.50%) | **266 – 134 (66.50%)** | −4.00 pp |
| `aqours_cup` | 308 – 92 (77.00%) | **296 – 104 (74.00%)** | −3.00 pp |
| `nijigaku_cup` | 286 – 114 (71.50%) | **281 – 119 (70.25%)** | −1.25 pp |
| **1,200 games** | **876 – 324 (73.00%)** | **843 – 357 (70.25%)** | **−2.75 pp** |

≈46 s per 400 games on `idou` versus ≈7.85 s for `v15` (~6× slower).

**Verdict: the remaining problem is not the T+1 actor.** v13's greedy actor was
the obvious suspect, but giving T+1 the exact same evaluator does not help:
the leaf still prices "can I pass with the hand I hold *now*" two draws early,
and its scale swamps the `~0.1` `val1` spread. The difference form removes the
level; it cannot remove that premature confidence. `v16` is kept as a
re-runnable ablation seat, **not** a promoted rung.

### `V16_HAND_KEY=1` — identity-rich transposition key (NEUTRAL)

`MainStateKey` tracks hand *length* and live count, not card identities, so two
branches with different hands can collapse into one node. An order-independent
hand-card hash changed decisions (`idou` actions 14,113 vs 14,158) but not the
outcome: `idou` **282 – 118** (identical), `aqours_cup` **309 – 91** (+1 win).
`+0.125 pp` over 800 games is noise; default OFF. The length/live-count key is
not collapsing enough *valuable* branches for identity to pay.

### `V16_DAG_WIDE=1` — wider in-turn DAG (MEASURED NEGATIVE)

Pass 2 top-5 → 7, follow-ups 5 → 7, depth-3 top-3 → 4, follow-ups 4 → 5:
`idou` **280 – 120** (−0.50 pp), `aqours_cup` **303 – 97** (−1.25 pp). More
search with the same leaf does not help, which points at the leaf's bias
rather than search width. Default OFF.

**No promotion from this pass.** `v15` remains the current rung; all three arms
are default OFF and re-runnable via the env knobs above.

## 4.8 Phase 0/1 evidence: where v15 gets its strength, and why the opponent model resisted fixing (2026-11-24)

Before building anything, the current rung was ablated component-by-component
against `v8` (`400`/deck, seed `11`, both seats). Baseline `v15`: `idou`
**282–118**, `aqours_cup` **308–92**.

| Ablation | `idou` | `aqours_cup` | Δ |
|---|---:|---:|---:|
| `V15_NO_LIVE` (fall back to `v8` live set) | 240 – 160 | 269 – 131 | **−10.5 / −9.75 pp** |
| `V11_NO_MAIN_DAG` (no Main search) | 242 – 158 | 285 – 115 | **−10.0 / −5.75 pp** |
| `V11_NO_MULL` (v8 mulligan) | 280 – 120 | 275 – 125 | **−0.5 / −8.25 pp** |

The live solver and the Main DAG carry almost all of the margin; mulligan is
deck-dependent. This is why the next intervention targeted the *leaf the Main
DAG prices*, not search width or mulligan tuning (§4.7 already showed wider DAG
is negative).

The documented opponent-score underprediction was then attacked twice, with
two different mechanisms:

1. **`V8_OPP_SAMPLED_SCORE=1`** (per-blade sampled yield correction; an existing
   arm that had never actually been run): `idou` 280–120, `aqours_cup` 306–94,
   `nijigaku_cup` 288–112 = **874–326** vs `876–324` baseline → **−0.17 pp**.
   NEUTRAL. The raw yield distribution is not the problem; the opponent's
   *selection* of high-score lives is.
2. **`V15_HIDDEN_HAND_W=1`** (new hypergeometric hand posterior + rational
   top-`k` printed-score selection; `k=1.0`): `idou` 279–121, `aqours_cup`
   301–99, `nijigaku_cup` 282–118 = **862–338** → **−1.17 pp**. MEASURED
   NEGATIVE. The benchmark opponent `v8` uses a heuristic live set, not a
   score-maximising one, so a rational-selection model misprices it. Default
   OFF; the pure distribution helpers are retained and unit-tested.

**Interpretation:** opponent-model gains must come from a value fitted to the
behaviour that actually occurs, not from more priors about an ideal opponent.
That is the input to the Phase 2 fitted continuation value (§4.9).

## 4.9 Speedups, `vbr15` Live-Set Ceiling, and Measured-Neutral/Negative Arms (2026-11-24)

### Shipped speedups (zero strength change on all 6 decks)
Five hot-path optimizations were added to `v15`:
1. Gated off the unused `cfr_plus_opp_strategy` + archetype matrix in `live_game.rs` when `use_cal_opp && fa_mode == 0 && adv_min_w == 0.0`.
2. Hoisted `JunkCtx` (`deck_avg` + sorted `non_lives`) once per leaf in `live_game.rs` instead of re-scanning the deck 5–8× per leaf.
3. Added `needs_live_start_sim` fast-path + lazy `FlipSampler` in `live_solver::project_live_start_full`.
4. Added a 32-entry thread-local cache for `MacroValueTable::for_board_advantage` in `macro_dp.rs`.
5. Cached hot env reads (`variant::env_once!`) and switched `main_dag.rs` root-deck restore from `sim.clone()` to `sim.sim_clone()`.

Measured `v15 vs v8` (`n = 200`/deck, seed `11`, `--jobs 8`): **`aqours_cup` 26.5s → 20.0s (−24.5%, 154–46)**, **`nijigaku_cup` 23.7s → 20.1s (−15.2%, 145–55)**, **`5CP3Z idou` 7.7s → 7.3s (−5.2%, 153–47)**.

### `vbr15` diagnostic seat — Live-Set hidden-info ceiling is ~0 pp
Added `BotKind::Vbr15` (`vbr15`, `v15` Main + Mulligan + exact omniscient read of opponent's face-down Live cards as Second Attacker). Paired both-seats `vbr15 vs v15` (`5CP3Z idou`, seed `11`, `n = 800`): **398 – 402 (49.75%)**. Even literally cheating in the Live-Set phase buys ~0 pp against `v15`, confirming that Loveca's public board supply already reveals almost everything actionable.

### Nine arms measured neutral or negative vs `v15` (all removed; not promoted)
Every arm below was tested head-to-head against `v15` (paired, both seats):
- **4-world CRN Main DAG** (`5CP3Z idou`, `800g`): **407 – 393 (50.88%)**, ~1.8× slower. Noise.
- **Burn-no-place live cost** (`しゃがむ`, `800g`): **396 – 404 (49.50%)**. Neutral.
- **Baton-ladder junk dig** (`3枚セット`, `800g`): **400 – 400 (50.00%)**. Neutral.
- **Mulligan T2 energy `4 → 5` fix** (`800g`): **403 – 397 (50.38%)**. Noise.
- **Center anchor + waitroom recovery bonus** (`800g`): **379 – 421 (47.38%)**. Negative.
- **Uncentered `p_cont * (dev_v + hand_v)` gate** (`800g`): **226 – 574 (28.25%)**. Sign bug: multiplying positive uncentered `dev_v` (~+2.0) by `p_cont` rewarded *not* winning at match point.
- **Offline 26-feature regression on 10,372 `v15` self-play states** (seed `101`, tested out-of-sample on seed `11`, `800g`): joint **45.88%**, residual **44.25%**. Observational confounding (`total_energy` and `hearts` correlate with turn number / trailing games) assigned negative weights that `main_dag` max-search immediately exploited.
- **3-deck interventional leaf weight sweep** (`alpha`, `blades/hearts`, `has_hand_live`, `baton_up`, `hand_len`, `800g` each across `idou`/`aqours`/`nijigaku`): **47.75% – 50.75%**. `v15` sits on a flat local optimum of its 1-turn linear leaf.
- **Replay-found `choice_eval` dedup fix & match-point `rider_bonus` fix** (`aqours_cup`, `400g` each): **199 – 201 (49.75%)** and **197 – 203 (49.25%)**; the affected edge cases occur in <2% of turns.

## 4.10 Wave 2 Speedups, SPSA / Cross-Deck / PIMC Measurements, and Deck Audit (2026-11-24)

### Additional engine & solver speedups (verified zero strength loss)
- **`v10_live_solver.rs`**: precomputed `C(n, k)` table (`n <= 64, k <= 32`), stack-allocated `SmallVec` category folding, and thread-local reusable `DP_MEMO` (`.clear()` instead of per-call heap `HashMap` alloc/free).
- **`v8_model.rs` / `live_solver.rs` / `live_game.rs`**: zero-`HeartMap` `card_yell_icons_fast`, per-leaf hoisted `DeckYellCache` (single `main_deck` scan shared across all 1/2/3-live portfolios), tightened `needs_live_start_sim` (skips irrelevant stage `常時`/`自動` cards), and `env_once!` caching for `V14_NO_MULTI`/`V14_NO_JUNK`/`V11_NO_*`.
- **`main_dag.rs`**: `track_root_states: bool` skips unused `root_best` `GameState::clone()`s across Pass 1–3 when lookahead is off (`v15`).
- **`modifiers.rs` & `runtime_flags.rs`**: clear 5 transient `recalculate_constants` scratch buffers before storing back onto `GameState` (zero-alloc `GameState::clone()` for empty scratch maps); added thread-local `SearchQuietGuard` to suppress action-display formatting and logging during Web UI `v15` / `/api/bot/eval` search.
- **Measured (`v15 vs v15`, `--seed 11`)**: single-thread 8g `aqours_cup` **4.84s → 3.10s (1.56× faster, −36%)** with `--release` (ThinLTO, `CARGO_INCREMENTAL=0`); 40g `aqours_cup` in `deck_audit.py` **10.27s → 5.70s (1.80× faster)** with 12 threads.

### Three additional negative/flat axes tested vs `v15` (scaffolding removed)
- **16-parameter SPSA joint weight tuning** (`θ+ vs θ-` CRN-paired, 2,400 SPSA games + 1,200 held-out val on seed 99): **301–299 (50.17%)** at iter 8, **296–304 (49.33%)** at iter 16. Per-deck SPSA on `5CP3Z idou` reached 213–187 (53.25%) on seed 99 but reverted to **188–212 (47.0%)** on fresh seed 2026 (3-deck total **587–613, 48.9%**).
- **Cross-deck omniscient Live-Set ceiling (`vbr15 vs v15`, 300g across `aqours vs nijigaku`, `nijigaku vs idou`, `hasunosora vs liella`)**: **155 vs 159 (−1.3 pp)** — confirms ~0 pp Live-Set hidden-info ceiling even in asymmetric cross-deck play.
- **Multi-turn CRN PIMC (`v15` + 8-world 2-turn CRN rollouts on close Main moves `gap <= 0.10`, 600g across 3 decks)**: **296–304 (49.3%)**, ~6× slower.

### Deck Auditor (`tools/deck_audit.py`)
- Added 2-tier Deck Auditor (Tier 1 exact hypergeometric curve + blade-heart% + color match + live ceiling; Tier 2 `v15 vs v15` cross-deck gauntlet).
- Across all 10 playable 60-card default decks, `nijigaku_cup` (50.8%), `5CP3Z idou` (50.8%), and `aqours_cup` (48.3%) form a top-3 RPS triangle; `fade deck` (95.3 static → 26.7% arena) exposed the key structural blind spot of naive static scoring: zero early-turn lives (`req <= 5`) + hollow mid-curve (`30/5/13`).

### `--optimize DECK` — static proposals with a three-gate v15 validation (2026-11-24)
- Added an automated hill-climber: each step re-audits the *current* deck, takes the lowest-fit slot (ties → larger playset), and generates candidates restricted to the same type, cost/score band, dominant tribal group, and payable heart colors. Candidates are deduplicated by base card number so rarity printings of one card are not re-proposed. Swaps are applied **in place** in the decklist so a revert restores the exact original order (deck order measurably changes seeded games).
- Every candidate is screened `v15 vs v15` in both seats on one seed; the screen winner is re-run on a fresh seed and accepted only on the **pooled** two-seed win rate (`--min-edge`, default >50%). Every accepted swap is then validated as part of the combined deck against the original; if the combined gate fails, swaps are reverted one at a time until it passes. `--apply` writes only a deck that survived all three gates.
- Measured finding: per-card fit is a *proposal* heuristic, not an outcome predictor. On `fade deck`, replacing off-group/no-blade members with 77-fit in-group cards (e.g. 澁谷かのん / 米女メイ) screened at **32–45%** — plainly worse despite the static gains — while a single-seed confirmation once accepted a swap that then lost the combined gate (42.5%). The pooled + combined gates reject these; `--slots 3 --candidates 4 --games 20 --confirm-games 40` rejected all three `fade deck` proposals in the final run.
- Usage: `py -3 tools/deck_audit.py --optimize aqours_cup --games 40 --candidates 5 --apply`; `--tier1-only` prints static proposals without any arena runs.

### Deck construction "by fire" — batch arena + from-scratch evolution (2026-11-25)
- `bot_arena --batch PATH` accepts matchups whose decks are supplied **as data** (flat card-number arrays or `{card_no: qty}` objects), not as files under `web_ui/decks`. One process loads the card database once and plays every job, printing one flushed JSON result line per job (win/loss/draws/stalls + per-game `(engine_seed, result, z1, z2, turns)`). This removes the ~1s process startup and DB load from every candidate evaluation and makes paired CRN outcomes directly available to a search driver. Per-job `p1/p2/games/seed/jobs` override `defaults`; all jobs share one process env, so `V15_FAST` is set once with `--env`.
- Surrogate measurement (6 candidate swaps on `aqours_cup`, 40g/seat, seed 11): **v8 ranks candidates at Spearman −0.60 (inverted)**; `V11_NO_MAIN_DAG` (30× faster) is +0.37 and flips the top pick; `V11_NO_MAIN_CHOICE` is +0.657 but only ~1.6× faster. Conclusion: a cheap surrogate must stay inside the v15 policy family. Added `V15_FAST=1`, which keeps all three Main-DAG passes but narrows them (Pass 2 5→3, follow-ups 5→3, depth-3 roots 3→2, depth-3 follow-ups 4→2); default OFF, so shipped v15 is bit-identical.
- `tools/deck_forge.py` implements the first zero-prior constructor: it samples only **legal** decks from `cards.json` (48 members + 12 lives, ≤4 copies per base number, engine auto-fills 12 energy, every live's colored requirement supplied by a member), then scores a population by round-robin `v15` self-play in both seats and evolves it by mutation/uniform crossover. No seed decklist, archetype, or static score enters the search; fitness is arena outcomes only. Finalists are re-tested with full v15.
- First from-scratch run exposed a real engine bug: `execute_gain_surplus_heart` subtracted required hearts from snapshot hearts in `u8` and panicked on a legal deck whose live requirement exceeded the snapshot. Fixed with u32 saturating arithmetic in `ability/effects/resource.rs`, pinned by a new test in `ver109_bp08_test.rs`.
- First measured run (6 random legal decks, 2 generations, 12g/seat/pairing, 90s cap per generation): generation-0 winner 61 points, generation-1 winner **69**. The fast/truncated screen then chose a finalist that **lost 16–24 to the runner-up under full v15** — direct evidence that a cheap screen must not select the final answer. Final selection is therefore uncapped and always runs the full policy (`--final-games`); `--time-budget` applies only to generation screens. Arena progress is streamed one line every 4 jobs so long runs are observable.
- Verification: full `cargo test --test run_all` **5006 passed, 0 failed** with the resource fix, `V15_FAST`, batch arena, and the new underflow regression test.
- Second run with corrected final selection (4 decks, 1 generation, 8g/seat screen, 20g/seat full-v15 finalist screen, 40g duels): full-v15 screen **68 vs 60**, final duel **24–16 (60%)** — the winner now really is the stronger finalist. Benchmark against `aqours_cup`: **8–32 (20%)**.
- Baseline check — the SAME 4 starting random decks, each 40g/seat vs `aqours_cup`, both seats: **18.8%, 11.2%, 18.8%, 13.8%** (mean 15.6%, best 18.8%). So the one-generation evolved deck at 20.0% is a small but real step above its own starting population (+4.4 pp over the mean, +1.2 pp over the best member), while remaining far below a tuned deck. Honest conclusion: the zero-prior pipeline works end-to-end, but search budget and release-mode throughput are the binding constraints, not deck generation or arena plumbing.
- Cheap-policy fidelity is REGIME-DEPENDENT. On 6 fine-grained swaps of a tuned deck, v8 was Spearman −0.60 and `V11_NO_MAIN_DAG` +0.37 (flipped the top pick). On 10 *random* legal decks (the zero-prior regime), round robin 90 jobs × 10 games/seat: full v15 55.7s, `V15_FAST` 44.3s **+0.806**, `V11_NO_MAIN_DAG` 6.5s **+0.794**, v8 7.2s +0.406. So for bulk from-scratch search `V11_NO_MAIN_DAG` is an 8.6× faster scout with almost no ranking loss; fine-deck work still needs full v15 or `V15_FAST`. `deck_forge --screen-mode nodag` (default) uses it for generation screens only; finals are always full v15.
- Added `tools/deck_surrogate.py`: interventional surrogate-assisted search — label random decks with arena games, fit quadratic ridge on deck-composition features, score thousands of mutants with the model in microseconds, validate only the top handful with real games. This is the route to "millions of candidates" without millions of games. Both tools are now **wall-clock driven**: `--time-budget` / `--final-seconds` / `--verify-seconds` in `deck_forge.py`, `--label-seconds` / `--validate-seconds` in `deck_surrogate.py`; sample/game counts are only upper bounds.
- Fixed a viability hole in the generator: presence-only colour coverage produced decks that could not pay their lives, causing up to 50% no-contests and poisoning labels. `coverable` now requires enough hearts of each required colour and at least two cheap lives (`req <= 6`).
- `run_batch` now reads arena output on a reader thread with a 20s no-output watchdog; a single deck that hangs the engine can no longer block a whole search forever.
- Surrogate results (time-boxed: 90s labelling, 60s validation, 6,000 screened candidates): in-sample corr **+0.984** (quadratic ridge on ~220 measured decks), validation best **0.938** vs the random validation anchor. Benchmarks: **17–43 (28.3%) vs `aqours_cup`**, **21–39 (35.0%) vs `nijigaku_cup`** — essentially tied with the 36.5%/26.5% evolved deck on average, but produced by screening 6,000 candidates for the price of ~220 labellings. The validation anchor is much weaker than real decks, so a 0.938 there does not transfer.
- `tools/card_usage.py` measures per-card usage from `bot_arena --trace` (which records both chosen actions and all offered `OPT` options) and separates DECK failures from BOT failures: `DECK-NEVER-OFFERED` (never even an option), `BOT-DECLINED` (offered ≥3× but never chosen), `BOT-SPECIFIC` (v8 plays it, v15 does not), `WIN-CONDITION` (win rate lift when played). Energy cards are labelled `ENERGY-AUTO` (auto-filled, never actions); live-set choices do not emit `OPT` rows.
- Measured `aqours_cup` (200g/seat, v15 vs v8): **no dead cards**. The 12× `PL!S-bp3-029-PE＋` is an energy card the engine auto-fills (never an action), labelled `ENERGY-AUTO`, not a dead card. Highest win lift was `PL!S-pb1-004-P＋` at 61.2% vs 56.0% baseline (+5.2 pp).
- ~~Measured `fade deck` (100g/seat): one truly dead card — `PL!SP-bp4-004-P＋` (cost 22, 2 copies): 0 plays, 0 offers.~~ **RETRACTED — measurement bug, not a dead card.** Two bugs stacked: (1) the action trace elides `parameters.card_no` in display-off builds, and (2) `card_usage.py` keyed the deck by `norm_no` (`P＋`→`P+`) but the trace by `base_no` (`P`), so the print never matched. Keying both sides by `base_no` fixes it: corrected 100-game measurement shows the cost-22 Sumire **169 plays in 88 games (70 offers)** — v15 plays it constantly. Its win rate when played is 51.1% vs 55.0% baseline (−3.9 pp): in `fade deck` the slow setup is actually correlated with losing, which is a deck-fit problem, not an unplayable card. The static per-card fit's failure to flag it was therefore also a non-issue.
- Why that card is dead despite being strong (card text + Q193/Q194, and a 20-game `--audit`): 常時 lets you baton-touch **two** members when playing it (cost = 22 − cost(A) − cost(B), saturating); 登場 at Center, *if* it entered off two `Liella!` members, draws 2 and deploys a cost-≤4 `Liella!` member from the waiting room. Q194 adds the killer constraint: **both baton targets must have been on stage since the previous turn** (`is_baton_touchable` enforces this via `deployed_this_turn`). `fade deck` has max other costs 13/11/7, so it needs two 11+ `Liella!` anchors surviving from a prior turn to make 22 affordable; games end T5–7 (median T6), and the audit shows the card was **in hand in 318 decisions but never offered as an action** — the setup condition was never met. It is a DECK/tempo problem, not v15 declining a legal play.
- Does v15 see double baton? The engine exposes it as an action (`double_baton_options` / `has_double_baton` in `game_setup.rs`), so v15 can select it when legal. But no solver code mentions `控え室`/`登場`/`バトンタッチ`, so the leaf has no dedicated term for the draw-2 + free-deploy; it only sees the resulting board's printed hearts/blades/cost. Search horizon: **3 actions inside the current Main phase only** (Pass 1 depth 1, Pass 2 depth 2, Pass 3 depth 3). v15 removed next-turn lookahead; the leaf carried only a static `next_energy + max_stage_cost` baton-reachability proxy. Multi-turn anchoring ("reserve the Center baton anchor for a T3/T4 finisher") is listed as an unimplemented gap (§5.3).
- Public guides (non-official wiki `wikiwiki.jp/llocardgame`, note.com "22すみれ軸ドローliella" by みりんちょ, official Q&A) confirm the intended line: T1 `2,2` → T2 `2,7,2` (7-cost placed Center) → T3 `2,13,2` → T4 `2,22,4` via **double baton off the 13 + 2 + 7 anchors**, triggering draw-2 + free deployment of cost-4 `Liella!` (かのん) with energy acceleration; T5 reaches 12–14 points with `ノンフィクション!!`, whose +1 score requires a cost-22+ member. The wiki explicitly warns the effect's immediate value equals 13-vanilla + 9-vanilla on hearts/blades — the real gain is **+4 total stage cost** and cost-referencing synergies, and missing the T4 window pushes the card to T5. Q194 forces both baton targets to be prior-turn members.
- B1/B2 paired A/B (200 games/seat, both seats, same seeds, pre-fix vs fixed): `aqours_cup` 25/24 (p=1.00), `fade deck` 24/33 (p=0.29), `_tmp_sumire22` 27/19 (p=0.30), `5CP3Z idou` 7/11 (p=0.48). Neutral in strength; kept as correctness fixes. Full worklist and per-arm status in `docs/V15_GAP_WORKLIST.md`.
- Whole-system review against competitive ラブカ guides identified concrete solver bugs, being fixed and A/B-measured: (a) `project_live_start_full_cached` did not draw the k cards that Rule 8.2.2 grants when setting k lives, leaving the simulated hand k too small and deck k too large (fixed to mirror `phases.rs`); (b) `choose_choice_action` used a flat `hand.len()*0.025` (now card-quality based), deduplicated modal `ChoiceOption`s by `(type, card_id, area)` which collapsed distinct choices with `card_id=None` (now includes card indices/ability/baton fields), and cloned the real deck order for look/draw choices (now `main_dag::make_fair_search_root`). Paired A/B pending.
- Added `V15_DOUBLE_BATON=1` arm for the two-anchor reachability idea: `main_dag::evaluate_end_of_main_parts` keeps the top **two** stage costs and, for a card with 「2人のメンバーとバトンタッチ」, prices next-turn unlocks against `next_energy + c1 + c2` plus a `double_baton_unlock_bonus`. **Default OFF** after measurement: paired A/B of pre-fix vs armed binary (200 games/seat, both seats, same seeds) was neutral on three decks — `_tmp_sumire22` 15 vs 16 discordant (p = 1.00), `fade deck` 13 vs 15 (p = 0.85), `aqours_cup` 3 vs 0 (p = 0.25). The correct conclusion is that v15 already executes the double baton when the setup exists; the reachability bonus does not change outcomes.
- Empirical check with the fixed binary on the guide-based `_tmp_sumire22` deck (40g/seat): the cost-22 Sumire was played **78 times across 38 games** (offered 72), so the double-baton line is reachable in a deck built for it; win rate when played 65.8% vs 65.0% baseline — the card is an enabler, not a standalone win lift, matching the guide's "hearts/blades equal 13+9 vanilla; value is +4 stage cost". A matched run with the pre-fix binary is being compared to isolate the fix's effect.
- Measured the best zero-prior deck `forged_nodag` (100g/seat): **zero dead cards**, and the strongest win-condition signal is `PL!HS-PR-038-PR` at 63.9% when played vs 52.4% baseline (**+11.5 pp**, 43 games). `PL!S-pb1-006-P＋` shows 2,899 actions but only 89 games — it is a repeatable T1 `use_ability` enabler (returns a live to hand, gains blades), so raw play counts must be paired with distinct-game counts.
- Self-play elite anchor (strongest sampled deck as a third label source, stronger regularisation): 218 labelled decks, corr +0.917, validation 0.812, but benchmarks **13–47 (21.7%) vs `aqours_cup`** and **22–38 (36.7%) vs `nijigaku_cup`** — average worse than the plain two-random-anchor surrogate. Conclusion: the model is good at *screening* within one distribution but its fitness target (beating weak random decks) does not generalise to real decks. The evolutionary forge with full-v15 final selection remains the best zero-prior producer; the surrogate is a candidate generator to feed it, not a replacement.
- What `V15_FAST` actually narrows: it keeps all three Main-DAG passes and the full leaf, but reduces Pass‑2 roots 5→3, per-root follow-ups 5→3, Pass‑3 roots 3→2 and its follow-ups 4→2. **Pass 1 still evaluates every distinct root action** with a full `execute_and_settle` + `evaluate_end_of_main`, which dominates. Added `V15_FASTER=1` (default OFF) to also prune Pass 1 to the 8 highest static-priority roots plus the 2 cheapest deploys, 2 abilities and Pass.
- Whole-system speed work (no new hardware):
  - **Release batch arena**: 4 v8 games per job **0.85s (debug) → 0.06s (release)**, ~14×; the release binary is required for a meaningful search budget.
  - **O(P) fitness instead of O(P²)**: generation 0 still uses a full round robin to rank the initial population, but later generations compare each challenger only to the current elite (`gauntlet`), so 8 decks cost 14 jobs rather than 56. The elite keeps its prior measured rate (`carry`), so it is not inflated by playing more pairings.
  - **Common random numbers**: the same screen seed is reused every generation, so a rate change across generations is a deck effect, not a different deal set.
  - **Coverage-ordered jobs**: if `--time-budget` truncates a round robin, pairs are greedily ordered so the first few jobs touch every deck; no deck is silently scored zero just because it was last in the list.
  - **Stall-aware fitness**: score is wins / *all* games (including no-contests), not wins / decisive games, so a deck that stalls into 0-0 is penalised rather than flattered. Progress lines now show `stalls=N/games`.
  - Uncapped full-policy finalist screen over only the top `--final-pool` decks keeps final selection honest without paying O(P²) full-v15 games.
  - Release-mode gen-0 round robin (8 decks, 56 jobs × 10 games/seat) completed in **31–38s** with **zero stalls**, and each later gauntlet generation in **5–7s** — versus 48s for a 4-deck debug generation screen. Release throughput, not the algorithm, was the earlier bottleneck.
  - `V11_NO_MAIN_DAG` bulk-screen run (20 decks, 6 generations, 20g/seat, 5 immigrants, gen-0 round robin 380 jobs × 20 games in **35s**, each later gauntlet **4–5s**): generation best rate 0.41 → 0.57 → 0.60; full-v15 finalist screen 38% vs 37%, final duel **26–18 (59.1%)**. Benchmarks: **19–33 (36.5%) vs `aqours_cup`** and **13–36 (26.5%) vs `nijigaku_cup`** — a clear step above the 26.7% single-elite run. Full-v15 games against these decks show a 13–29% no-contest rate, which the stall-aware fitness correctly penalises.
- Can more cheap games replace full v15 on the FINAL fine-grained choice? No. Same 6 swaps of `aqours_cup`: full v15 40g/seat = **44s**, `V11_NO_MAIN_DAG` 40g = 3s (Spearman **0.000**), `V11_NO_MAIN_DAG` 400g = 24s (Spearman **0.143**). Ten times more games at the cheap policy still do not recover the full-v15 ranking: on close decisions the cheap policy has different preferences, not just more variance. Full v15 stays authoritative for final selection; the cheap scout is only for bulk proposal ranking.
  - Full release run (8 decks, 3 generations): gen-0 best rate 0.59; later gauntlet generations **0.59** (the champion's carry, unchanged — no challenger beat it), full-v15 finalist screen 55.6% vs 52.8%, final duel **37–23 (61.7%)**. Against `aqours_cup`: **7–53 (11.7%)** — worse than the small debug run's 20%. More generations did not help: mutation/crossover from a single elite collapsed diversity (non-elite rates fell 0.50 → 0.40 → 0.35).
  - Diversity fix: 3 fresh random immigrants per generation plus a rotating 2-elite gauntlet changed the trajectory — generation best rates **0.59 → 0.65 → 0.65 → 0.75**, full-v15 finalist screen 58.9% vs 52.8%, final duel **36–24 (60%)**, and benchmark vs `aqours_cup` **16–44 (26.7%)** over 60g. That is +15 pp over the frozen-champion run and +6.7 pp over the earlier 1-generation result, confirming that **diversity, not speed, was the second bottleneck**.

## 4.11 Where v15's time actually goes, and the zero-strength-change speedups (2026-11-25/26)

### First real attribution (not a guess)

`bot_arena` now dumps the engine's self-time table at the end of a run in a
`--features profiling` build (`rabuka_engine::timer::print_results()`), and the
solver's hot path carries `Timer` labels (`main::dag`, `main::choice`,
`dag::leaf`, `leaf::live`, `v14::proj1`, `proj::sim`, `proj::dp`,
`v14::belief`, `v14::junk`, `dag::p1_exec`, `dag::state_key`,
`dag::gen_actions`). The timers compile out completely when the feature is off,
so a normal release run pays nothing.

Measured `v15 vs v15`, `aqours_cup`, 4 games, `--jobs 1`, debug+profiling build
(46.3 s of instrumented top level; **ratios** are what transfer, absolute µs are
not):

| Depth-1 | share |
|---|---:|
| `main::dag` | **59.5%** |
| `main::choice` | **37.6%** |
| everything else (live-set phase, mulligan, engine) | ~3% |

Inside `main::dag`:

| Region | share of `main::dag` |
|---|---:|
| `dag::leaf` (1,241 calls, ≈12 per decision) | 36% |
| — of which `leaf::live` (`evaluate_live_phase_value_v14_ext`) | **99% of the leaf** |
| — — `proj::sim` (LiveStart projection: clone + shuffle + abilities) | 54% of `leaf::live` |
| — — — engine `execute_and_settle` inside it | 21% of `leaf::live` |
| — — `v14::proj1` (per-live portfolio loop) | 41% of `leaf::live` |
| — — `proj::dp` (exact hypergeometric pass DP) | **0.8%** |
| — — `v14::belief` | **0.4%** |
| — — `v14::junk` | **0.7%** |
| `dag::p1_exec` (engine execute + settle per root) | 12% |

Three conclusions that killed the obvious optimisations:

1. **The maths is free; the simulation is the cost.** The exact hypergeometric
   DP (`proj::dp`, 0.8%) and the calibrated opponent model (`v14::belief`, 0.4%)
   are rounding errors. Anyone optimising "the solver's probability code" would
   have spent a week for 1%. `v15` is expensive because it *plays the Live
   phase* once per portfolio per leaf — 2,129 projections per 1,241 leaves.
2. **`main::choice` is a second solver, not a detail.** It is 37.6% of the run
   and it is the same leaf called up to 12× (candidates) × 7 (candidate +
   follow-ups) times. Any leaf-level saving is doubled there.
3. **`V15_FAST` (13%) and `V15_FASTER` were the wrong lever.** Narrowing the
   DAG touches Pass 2/3, which together are a minority of the DAG; Pass 1's
   full root sweep and the leaf it calls dominate.

### Shipped speedups (all bit-identical play)

Every change below removes duplicated *computation*, not search: the same
decisions on the same seeds produce the same games (`2–2 / 189 actions` before
and after on the 4-game debug cell).

- **One root leaf instead of two.** `run_dag_world` called
  `evaluate_end_of_main_parts` (for `root_dev`) and then `evaluate_end_of_main`
  (for the root's own score) on the *same* state — a whole extra Live-Phase
  solve per Main decision. The parts are now computed once and summed. The
  `V15_MATCHPOINT=1` arm keeps its original double-evaluation order, because
  under that arm the second call is deliberately re-centred on the new root dev.
- **One `stage_hearts` fold per leaf, not two.**
  `v8_model::hearts_and_pool` returns the scalar heart total and the 8-slot pool
  from a single fold; `supply_hearts` and `board_pool` were each rebuilding the
  same `BaseHeart` (`get_available_hearts` is a one-line delegation to
  `stats_pipeline::stage_hearts`).
- **One board scan per Live-phase leaf, not ten.**
  `evaluate_live_phase_value_v14_ext` computed `supply_hearts`/`active_blades`
  for both seats for `my_power`, again inside `board_advantage`, and again for
  the `include_multi` gate — 10 folds where 4 are needed. Now `board_stats`
  computes them once and `board_advantage_from` takes the result.
- **Recycled speculative `GameState`s.** `main_dag` keeps a thread-local pool of
  4 states; `make_fair_search_root`/`project_live_start_full_cached` take one and
  hand it back, so the clone reuses each field's `Vec`/`HashMap` capacity
  (`GameState` is `#[derive(Clone)]`, so `clone_from` is field-wise). The
  Live-Phase projection is the solver's largest allocation site.

### Measured effect (release, 12 lanes, `--seed 11`)

Identical play, faster clock — the same 100-game `v15 vs v15` `aqours_cup` cell
returns **50–48–2 / 4,287 actions / avg 5.1 turns** before and after:

| Cell | before | after | speedup |
|---|---:|---:|---:|
| `aqours_cup` 100g | 13.2 s (7.6 gps) | **9.2 s (10.9 gps)** | **1.43×** |
| `aqours_cup` 200g | ≈26 s | **16.5 s (12.1 gps)** | ~1.6× |
| `5CP3Z idou` 200g | ≈7.9 s | **6.3 s (31.6 gps)** | ~1.25× |
| `nijigaku_cup` 200g | — | **18.0 s (11.1 gps)** | — |

**Caveat, stated because it matters:** these runs overlap a concurrent
regeneration of `cards/cards.json` (00:04) and `cards/abilities.json` (00:21) in
this working tree, so the `v15 vs v8` strength check taken in the same window
(`842–354 = 70.2%` over 3 decks × 400g, and `aqours_cup` seeds 23/37 at
`285–113` / `295–105`) is **not** comparable to the §4.10 baseline of
`874–323 = 73.02%`: that baseline predates both the B1/B2 correctness fixes and
this card-data regeneration. The mirror cell above is the clean control — same
actions, same result, 1.43× the clock — and every shipped change is a duplicate
computation removed, not a search narrowing.

### What this rules out for the next round

- Optimising the probability code (`proj::dp` 0.8%, `v14::belief` 0.4%,
  `v14::junk` 0.7%) is worthless.
- `V15_FAST`-style narrowing (13%) touches Pass 2/3, the minority of the DAG.
- The remaining 2× is in **how many** leaf evaluations happen
  (`main::choice` alone is 37.6%), which is a breadth question, not a code
  question — it needs a measured arm (e.g. cap the continuation playout at 3
  instead of 6) and an A/B, not a micro-optimisation.


---

## 5. Known Remaining Gaps

0. **The lookahead's next-turn simulation is a max, not a continuation value.**
   Because the 2-step greedy playout re-optimises T+1 from scratch it converges
   to the same board from different root actions, so `next_v` carries almost no
   root-conditional information. **CLOSED as a removal in `v15`** (§4.6): the
   term was provably contributing nothing but noise, and dropping it is −30%
   wall clock. The policy-consistent fix was then built and **measured negative**
   in §4.7 (`v16`, −2.75 pp over 1,200 games, ~6× slower): giving T+1 the same
   DAG evaluator does not cure the leaf's premature "can I pass with this hand"
   confidence. Do not retry lookahead tuning until that leaf is fixed.
1. **Stochastic Main abilities (`look-top-N` / `draw`):** Currently simulated on 1 fair deck permutation inside `main_dag`; averaging 3–4 fixed permutations for stochastic root actions would remove 1-sample variance.
2. **First-Attacker count-masking & junk hand-filtering:** `live_solver` currently inherits `v8`'s static junk list and applies only a flat `-0.06` empty-fold penalty as First Attacker; actively optimizing dead-card cycling and face-down set count (`0/1/2/3`) as a signal is not yet implemented. **The `V11_PURE_EXACT` result says this is the highest-value gap left:** the junk-filter draw credit and the live-burn cost are real, worth ~5.75 pp, and are currently only priced through `v8`'s residual.
3. **Position-gated (`Center`/`Side`) & tribal/unit lookahead:** `dev_v` does not yet look ahead to reserve the `Center` Baton anchor for Center-only T3/T4 finishers or preserve group/unit counts across turns.
4. **Card/engine choice-loop bug on `5ZNN5 sakkakubibi`:** `PL!-bp6-002-R` and `PL!-pb1-015-R` trigger Debut choice loops hitting the 500-iteration cap for both `v11` and `v8` (engine/card bug, separate from solver logic).
