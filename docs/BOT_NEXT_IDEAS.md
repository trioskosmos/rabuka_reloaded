# Bot & Deckbuilding — Vetted Next Ideas

Captured from the architecture review of `v15` (`main_dag.rs`, `exact_pass.rs`, `live_game.rs`, `pair_residual.rs`, `regret_miner.rs`, `paired_gate.sh`) and the 29,025-deck DeckLog calibration.

Everything below is scoped for **single-laptop CPU** execution and explicitly notes the statistical/engineering traps to avoid.

---

## 1. Faster, Sharper A/B Testing (`bot_arena` / `paired_gate.sh`)

### 1.1 SPRT (Sequential Probability Ratio Test)
* **Why:** Fixed 6,000-game gates burn full budget on obvious regressions and obvious wins. Stockfish-style SPRT kills clear regressions in ~400–800 games and reserves 6,000+ game runs strictly for razor-thin `+0.5–1.0 pp` candidates.
* **How:** Wrap `bot_arena --outcomes ... --vs ...` in `tools/paired_gate.sh` with a paired discordant-pair SPRT (or trinomial/pentanomial SPRT over seat-swapped deal pairs `(p1_win, p2_win)` so first-attacker bias cancels inside every pair).

### 1.2 Divergence-Only Branch-Point Replay
* **Why:** On `pair_residual_v2` (`+0.93 pp`, `p = 0.04` over 6,000 paired games), ~83–88% of paired games canceled out identically. Re-running identical prefixes from Turn 1 wastes most of the CPU budget.
* **How:** Step candidate `A` and baseline `B` together on identical seeded deals until the **first decision point $s_t$ where `action_A != action_B`**. Fork only there and finish the game under identical downstream RNG.
* **Optional small-$K$ continuations:** Reshuffling unseen decks $K \in \{2, 4\}$ times from $s_t$ reduces downstream Yell/draw variance on that snapshot.
* **Traps to avoid:**
  1. **Clustered standard errors:** $K$ continuations from the same $s_t$ are correlated by the fixed hand/stage — compute variance across **deals**, *not* treating $N \cdot K$ as independent games, or p-values will be fake.
  2. **Keep $K$ small:** Large $K$ wastes budget on within-state variance at the expense of seeing more distinct divergent states.
  3. **Skip CUPED unless desperate:** A downstream Yell-surprise control variate is easy to bias whenever `A` and `B` set *different* Lives (making the variate treatment-dependent).

---

## 2. Sparse Residual CPU NNUE (Upgrading `pair_residual.rs`)

`pair_residual_v2` (`48 -> 64 -> 32 -> 1`, 21 KB) proved `+0.93 pp` overall and `+2.54 pp` on strictly unseen decks using 48 dense ID-free scalars. A sparse CPU NNUE is the cleanest laptop-native way to add card/synergy awareness without giving up microsecond CPU inference inside `main_dag.rs`.

### 2.1 Architecture
* **Zero-initialized residual skip:**
  $$\hat{v}(s) = v_{\text{dense48}}(s) + \text{NNUE}_{\text{sparse}}(s)$$
  Initialize the sparse output layer near zero with L2 decay so rare/unseen cards cleanly fall back to `pair_residual_v2`.
* **Unordered zone-bag features (not slot-indexed HalfKP):**
  * Bags per zone: `stage`, `hand`, `live_zone`, `success_live`, `waitroom` (presence / `>=2` bucket), `opp_public_stage`, `opp_public_waitroom`.
  * **Structured attribute/role buckets FIRST:** encode `(zone, group/unit, cost_band, heart_color_profile, ability_role_tag)` where role tags cover `recover`, `dig`, `ramp`, `baton_discount`, `multi_live`, `score_bonus`, etc. This captures card synergies while **preserving zero-shot generalization to unseen decks and future sets**.
  * **Raw `card_id` features (optional, frequency-gated):** only include raw `card_id`s appearing `>= M` times in training (else `UNK`), and gate any `card_id` branch strictly on **held-out unseen decks** so it cannot win by memorizing training matchups.
* **Hidden layer & speed:** Single `64` or `128`-wide `SCReLU` / `ClippedReLU` layer. Start with a plain sparse-gather over the ~20–30 active features per DAG terminal state (sub-microsecond in `f32`/`i16` SIMD); do **not** build complex incremental accumulator rollback unless profiling proves leaf eval is the bottleneck.

### 2.2 Training & Outer Re-Mine
* Train on the existing Fair-CRN pairwise `ΔQ(a_i, a_j)` Bradley-Terry pipeline (`v18` / `regret_miner.rs`) across a broad set of DeckLog matchups (not just 5 decks).
* After NNUE v1 lands, run **one outer re-mine pass** with NNUE v1 playing the continuations so the rollout teacher upgrades past old `v15` blind spots.
* **Subtlety for `LiveSet` bucket:** In `regret_miner.rs`, rollout expectations can diverge from CFR+ equilibrium values on bluffing/sealed-bid `LiveSet` states; keep `LiveSet` evaluation anchored to `live_game.rs` CFR+ rather than naive rollout argmax.

---

## 3. `main_dag.rs` Symmetry & Dominance Pruning (With Caveat)

* **Positional symmetry:** Canonicalizing the 3 stage slots in the transposition hash when no card cares about Center/Left/Right can shrink the Main DAG.
* **CRITICAL CAVEAT:** Checking only *your own* decklist for `uses_slot_position` is **unsafe** — an opponent card can still target or check your Center/Left/Right slot. Only enable slot canonicalization if **both** known decklists (or the active opponent pool) contain no slot-positional effects.
* **Pareto dominance:** States with identical `(hand, energy, waitroom, remaining_ability_uses)` and strictly dominated stage stats (with no compensating triggered/constant ability) can be pruned losslessly.

---

## 4. Deck Generation (`deck_forge.py` / `deck_surrogate.py`)

Measured across **29,025 valid 48/12 DeckLog combos** vs. **5,000 `deck_forge.random_deck()` lists**:
* Coarse feasibility filters (`p_t1`, `color_pct`, `n_orphans`, `deck_audit.score`) do **not** separate real decks from random decks (95–100% of random piles pass by averaging out across all costs/colors).
* What *actually* separates real decks from `deck_forge.random_deck()`:
  * `distinct_bases`: DeckLog median **19** (`p95 = 27`, **10** four-ofs) vs. `ForgeRand` median **59** (**0** four-ofs — singleton soup).
  * `max_grp_pct`: DeckLog median **87.5%** (`copies >= 3` median **100%**) vs. `ForgeRand` median **27.1%**.
  * `blade_pct`: DeckLog median **83.3%** vs. `ForgeRand` median **58.3%**.
  * `n_req_colors`: DeckLog median **4** vs. `ForgeRand` **7**.
  * Curve shape: DeckLog is low-heavy (`c_le4` median **27**, `c_5_10` median **7**) vs. `ForgeRand` (`19` / `17`).
* **Practical upgrade:** Update `deck_forge.random_deck()` to sample **2–4 copy playsets** (~16–25 distinct cards) biased toward **1–2 focal groups/colors** (or mutate using a DeckLog co-occurrence prior with ~15% uniform exploration), and add `blade_pct`, `distinct_bases`, `max_grp_pct`, and `n_req_colors` to `deck_surrogate.py`'s `features()`. Static math still cannot rank two coherent decks — `bot_arena` remains the only true judge.

---

## 5. Ideas Explicitly Parked (Low ROI on Laptop)
* **Formal verification (`Kani`/`Verus`) & Turn-$k$ TAS bounds:** Useful only for proving pure kernels (`exact_pass::canonicalize`, Live resolution rules), 0 Elo for bots or deck ranking.
* **Full ReBeL / GPU-batched Card-AST Transformers / R-NaD from scratch:** Wrong compute shape for a CPU bytecode-VM Rust engine.
* **Large-scale un-paired overnight deck sweeps & small-$N$ GIH-WR:** Drowned by binomial noise ($\pm 5\%$ even at 400 games) and `v15` piloting bias.
