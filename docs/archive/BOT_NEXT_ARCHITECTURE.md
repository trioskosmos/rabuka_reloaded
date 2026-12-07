# Bot Next Architecture — Zero-ML vs. Neural Roadmap (2026-11-26)

Evidence-backed handoff summarizing what we have measured on `v15`/`v17` and BP08
(`bp8_1YCV04`), what 2024–2026 TCG/Pokémon AI research actually proves (without
hype), and the concrete next steps for both the **Zero-ML** and **Neural** tracks.

---

## 1. Measured Ground Truth (What We Actually Know)

* **Live-Set is saturated (~0 pp left):** Omniscient cheating `vbr15` scored
  **49.75%** (800g mirror) and **−1.3 pp** (300g cross-deck) vs `v15`
  ([`MATH_SOLVER_DESIGN.md`](MATH_SOLVER_DESIGN.md) §4.9–4.10).
* **1-turn linear `dev_v` nudges are saturated:** SPSA, interventional sweeps,
  `V15_BP8_COND` (**0/0 discordant** on all 3 BP08 decks), and `V15_WAITROOM`
  (+1.27 pp on cup decks, **−6.5 pp** on `bp8_2K6640`) all confirm that small
  linear bonuses on the 1-turn leaf cannot express multi-turn prerequisite plans.
* **Main-phase multi-turn planning has real headroom (+4.7 to +9.0 pp):**
  * `v15probe` (full-game CRN terminal rollouts, omniscient): **233–162 (59.0%, +9.0 pp)**
    across `aqours_cup` + `5CP3Z idou` (400g, both seats).
  * `v15probe` (100% fair, 8 dets): **52–43 (54.7%, +4.7 pp)** on `aqours_cup`.
  * `v17` (100% fair, selective `V17_GAP=0.15`, `V17_PRIOR_W=0.15`, `D12`,
    `choose_live_set_fast` + O(1) choice rollouts): **426–368 (53.65%, +3.65 pp, p=0.043)**
    across 800g (3 decks, 2 seeds, both seats, ~1.0–1.6 gps).
* **Why `v15` loses on BP08 (`bp8_1YCV04` — 23–24% vs meta):**
  1. **Choice collapse in Main DAG:** `settle_main_clone` resolves every in-DAG
     pending choice with `strategy_v8` (1 pick, no branching). For `bp8-004`
     (17-cost 百生吟子 ability theft `起動`), `v15` never compares *"discard `bp8-001`
     to steal mill-3 + untap 2E"* vs *"discard `bp8-007` to steal look-5"*. Same
     for `bp8-006` (modal `登場`) and `bp8-008` (`Edel Note` re-debut).
  2. **Depth-3 cap & static follow-up pruning:** `bp8-001` (+2E) → `bp8-004`
     (draw 2 + steal `bp8-001` +2E) → deploy/activate is a 4–5 action turn;
     Pass 3 stops at 3 and static `cost + 2*blade` drops cheap utility cards.
  3. **`MainStateKey` collisions:** drops hand identities, `main_deck.len()`
     (critical for `bp8-019` `deck >= 35`), effective stage-cost modifiers
     (`bp8-002` ≥20 / `bp8-020` ≥30), and all opponent fields (`bp8-007` lock).
  4. **Opponent blindness in Main:** the *entire* opponent term in `dev_v` is
     `-0.020 * opp_blades`. Locking opponent cost≤4 `起動` (`bp8-007` + `桂城泉`)
     and next-turn self-freeze (`bp8-020` waiting 2 members who stay waited next
     turn) have **0.0** representation in the 1-turn leaf.

---

## 2. Zero-ML Track (General, Zero-Shot on Any Deck / BP08 / BP09)

The Rust engine *is* the world model — it executes every new card's exact rules
zero-shot. The highest-leverage zero-ML fixes, in order:

1. **Z1 — Pass-1 Choice Branching in `main_dag.rs` (highest priority for BP08):**
   * When a Pass-1 root action opens a pending choice (`child.has_pending_choice()`),
     do **not** collapse it via `settle_main_clone` (`strategy_v8`). Instead,
     expand up to 4–6 distinct legal choice options directly as Pass-1 branches
     so Pass 2/3 can chain off the best theft/modal/bounce target (`bp8-004`,
     `bp8-006`, `bp8-008`).
2. **Z2 — Fix `MainStateKey` (`main_dag.rs:384`):**
   * Include `main_deck.len()`, effective stage-cost total (for `bp8-002`/`bp8-020`),
     and opponent stage/wait hash so distinct BP08 lines stop collapsing into one
     transposition node.
3. **Z3 — Synergy-Gated `v17` Rollouts + BP08 Benchmark:**
   * Benchmark `v17` vs `v15` on `bp8_1YCV04`, `bp8_2K6640`, `bp8_8BQ0C` (and
     cross-deck vs cup decks) under the fixed 50/50 `bot_arena`.
   * Inside `choose_live_set_fast`, enable 2-live **only** when
     `has_multi_live_synergy` is true (`ライブ中のカードが`, e.g. Lanzhu) — NOT
     blanket `turn >= 5`, which boosted `nijigaku_cup` (55.8%) but regressed
     `aqours_cup` (47.5%) and `5CP3Z idou` (44.2%).
4. **Z4 — AST-Extracted Deck Prerequisites (zero per-card hardcoding):**
   * Unlike Hearthstone/Yu-Gi-Oh! (opaque C++/Lua scripts), this engine already
     parses every card's `Condition` and `Effect` into typed Rust structs.
   * At game start, scan the deck's parsed ASTs to extract active deck-level
     prerequisites (`DeckCount >= N`, `HasMember(X)` pairs, `BatonFrom(Name)`,
     `StageCostSum >= N`) and score them cleanly alongside Z1.
5. **Z5 — Cross-Deck Opponent Belief (`belief.rs`):**
   * Replace the mirror-deck assumption in `live_score_histogram` with a
     posterior updated from the opponent's revealed `waitroom` + `success` lives,
     and recognize indirect `LiveStart` threats (`bp8-002` cost→blades, `bp8-020`
     need reduction).

---

## 3. Neural Track — Honest Literature Reality Check & 1× 3050 Ti Blueprint

### What 2024–2026 research actually shows (no wishful thinking)

* **Why Pokémon Showdown neural bots hit #1 / Top 10%:**
  * **Jaxcalibur (Aug 2026, #1 Gen 9 RandBats, 2557 Elo):** 8.5M Transformer +
    pUCT search + 24 damage-calc tokens + 16 history tokens, running **100M
    games/week on H100s** via a battle engine rewritten in JAX. Pokémon has a
    **fixed ≤9 action space** (4 moves + 5 switches).
  * **Metamon (UT Austin, RLC 2025, Top 10% ladder, search-free):** Transformer
    trained with Offline RL on **millions of real human Showdown replays**.
* **True TCGs (MTG, Yu-Gi-Oh!, Pokémon TCG, Shadowverse, Hearthstone):**
  * **Zero general zero-shot superhuman RL bots exist in the entire field.**
  * **ByteDance/NetEase Hearthstone** (beat Top-10 Legend) and
    **`sbl1996/ygo-agent`** (PPO on `BlueEyes.ydk` via C++ `ygopro-core` +
    `envpool`) succeed **only on fixed deck pools**. Unseen `card_id`s have
    untrained embeddings and collapse out-of-distribution; even text-grounded
    models (*Cardsformer*) cannot deduce novel multi-turn causal rules zero-shot
    without playing thousands of games with those cards.
* **Do NOT migrate to JAX:**
  * You cannot `jax.vmap` a 2,500-card TCG ability VM with dynamic choice queues
    on GPU (note `ygo-agent` kept `ygopro-core` in C++ on CPU).
  * Per [`top_bots_gap_analysis.md`](top_bots_gap_analysis.md), the 3050 Ti 4 GB
    is **not** GPU-bound (133 MiB peak VRAM); native Windows CUDA JAX is painful,
    while Rust `ppo_collect` + Rust `sgemm` inference + PyTorch already runs
    cleanly on Windows.

### Two realistic neural roles on 1× 3050 Ti (choose explicitly)

| Role | Card Representation | Generalizes to unseen BP09 cards? | Learns BP08 combos (`bp8-004`/`007`/`019`)? | Realistic Speed |
|---|---|---|---|---|
| **Role A — General Rollout / Pairwise Residual Helper (for `v15`/`v17`)** | **No `card_id`** — card stats + parser AST tags + exact `v15` math scalars (`p_pass`, `live_v`, `deck_len`, `s1/s2`, `energy`) | **Yes** (zero OOD `card_id` crash) | Only via `v17` root search + AST tags (loses fine card-specific nuance) | **~2–4× faster `v17`** (rollout policy) or **`v15` speed** (pairwise-distilled `CompactNet` on `v17` `ΔQ` pairs, avoiding §4.9 observational confounding) |
| **Role B — Fixed-Meta Specialist Card-Set Transformer (~2–4M params)** | **With `card_id`** + set attention across `hand`/`stage`/`opp_stage`/`waitroom` + exact `v15` math tokens | **No** — requires fine-tuning when new sets/decks enter the pool | **Yes** — learns `deck >= 35`, `bp8-007` lock, `bp8-004` theft targets directly from self-play wins | **~100+ gps** (10–30× faster than `v15`) |

### Requirements if pursuing Role B (avoiding why the old neural bot stalled)
1. **Card-Set Transformer (~2–4M params)** instead of the flat 2,248-dim MLP
   (must attend across cards in hand × stage × opponent stage).
2. **Feed exact `v15` math tokens** (`p_pass` per hand live, `s1/s2`, `deck_len`,
   `energy`, `is_first_attacker`) — never waste capacity re-learning exact
   hypergeometric combinatorics.
3. **Own ALL phases** (Main + Choice/Theft + Mulligan + Live-Set), not Main only.
4. **Warm-start by imitating `v15`/`v17`** (50k–100k games overnight) before RL —
   never cold-start PPO from random.
5. **Suphx-style Oracle Guiding during RL:** expose opponent's hidden hand/deck
   to the **value head** during training with annealed dropout → 0 at play time,
   cutting variance ~5–10× on a single GPU.
