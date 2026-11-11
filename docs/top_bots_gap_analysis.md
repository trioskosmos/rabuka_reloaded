# Top-of-leaderboard battle bots vs our stack — gap analysis

*2026-11-01. Research basis: only bots with verified top results (ladder
percentages, tournament championships, or human-parity studies).*

## The reference set

| Agent | Game | Verified result | Core techniques |
|---|---|---|---|
| **Foul Play** (+ poke-engine) | Pokémon Showdown singles | De-facto strongest open bot (community invitational wins, actively maintained through 2026) | Expectiminimax + MCTS over probability-weighted "instructions"; opponent **set sampling (BSS)** from Smogon usage priors; full damage calc + reverse damage calc |
| **PokéLLMon** | Showdown ladder (Gen 9) | 49% win vs ladder humans (parity); 56% vs a 15-yr veteran | Legal-action masking; knowledge-augmented grounding; in-context RL per battle; self-consistency vote over k=3 candidate actions |
| **UT Austin transformer** (2025) | Showdown ladder | **Top 10% globally**, zero heuristics | Transformer + offline RL over 475k human replays; sequence modeling over battle events |
| **LOCM COG2022 champion** (arXiv 2303.04096) | Legends of Code and Magic (strategy card game **with draft stage**) | Double world champion (COG2022) | **End-to-end policy owns both draft and battle stages**; optimistic smooth fictitious play (Nash-finding); alternating training; MCTS ablated out (wastes sample budget) |
| **Suphx** | Tenhou Mahjong | Above 99.99% of all ranked players (10-dan) | **Oracle guiding** (train with hidden info visible, anneal dropout → obs-only at play); global reward prediction; run-time policy adaptation |
| **DouZero** | DouDizhu | Beat every prior DouDizhu AI within days | Deep Monte-Carlo (full-episode returns, no bootstrapping); rich vector **action encoding**; massive parallel actors |

## What our stack already has

- Card-embedding + 256-hidden trunk with pointer-style action logits
  (`engine/src/bot/neural.rs`, sgemm-optimized)
- PPO + GAE, **terminal-only reward** — matches Jaxcalibur and DouZero's MC lesson
- Self-play league with mix 0.90/0.05/0.05; ~5k steps/s, 1600 games/cycle
- v5 trajectory **opponent-next-action aux head** (87.3% acc vs 4% chance after 1 cycle)
- ISMCTS exists in `bot_arena` (unmeasured Elo; unused in training)
- Gate: 200 games vs v7 heuristics every 5 cycles

## Gaps, ranked by (proven Elo impact × fit to our game)

### 1. Oracle / privileged training — MISSING (Suphx's biggest lever)
We never exploit hidden information during training. Suphx trains the value
path with opponents' hands **visible**, then anneals a dropout on the oracle
features until play-time uses observations only. For us: feed opponent hand /
deck composition as train-time-only features with annealed masking; the
exported schema stays obs-only. This is the single highest-yield change we
haven't made.

### 2. Structural phase ownership — MISSING (LOCM champion's core)
The COG2022 winner's defining choice: the neural policy owns **every**
decision phase including draft. Our mulligan / live-set / RPS phases are still
played by v3/v7 heuristics **for both seats**, so the net never sees the
card-economy decisions that set up the rest of the game. Extend v5 trajectory
recording to structural decisions, then let the net own the phases. Without
this, "destroying the strategy files" is definitionally impossible.

### 3. Opponent belief features in the observation — PARTIAL
The aux head is a good start (it *is* Jaxcalibur's "substantially stronger"
loss), but the observation itself carries no belief state: no revealed-card
counts, no deck-remaining composition, no hand-size/entropy features. Foul
Play goes further — it samples concrete consistent opponent states (BSS) from
usage priors and searches each. Minimum viable version for us: revealed-info
counters in obs v2.

### 4. History / event tokens — MISSING (obs v2, planned)
Jaxcalibur: 16 event-history tokens. PokéLLMon's documented failure mode is
exactly what a stateless net gets: baitable by switching tricks, because it
reacts only to the current state. The UT Austin top-10% result was built on
*sequence* modeling over battle events. Our obs is effectively memoryless
across turns.

### 5. Damage-calculation features — MISSING (obs v2, planned)
Foul Play's engine is fundamentally a damage calculator wrapped in search;
Jaxcalibur spends 24 tokens on it. Our net must re-derive damage math from
raw card ids. Precomputed damage ranges / kill thresholds per matchup are
cheap features with outsized value.

### 6. Search at play time — UNMEASURED (Foul Play, Jaxcalibur +100-150 Elo)
LOCM's ablation is the caution: search *during* training wastes sample budget
and its advantage fades. But search as a **test-time layer** over a trained
net (net as prior + leaf evaluator, ISMCTS over sampled hidden states) is the
Foul Play/Jaxcalibur pattern and is worth exactly one experiment once gates
pass ~50%.

### 7. League shaping — PARTIAL (LOCM OSFP)
Our league mix is fixed. Optimistic smooth fictitious play tracks
best-response weights as play progresses; cheap upgrade, lower priority than
1-5.

## Recommended order

1. Structural-phase ownership (v6 recording) — unblocks card-economy learning
2. obs v2: history tokens + damage features + revealed-info belief features
3. Oracle guiding in the trainer (train-time only, annealed)
4. Measure ISMCTS Elo on the promoted net
5. OSFP-style league weighting (optional)

*Config note: learn runs 15 epochs/cycle (~19 s GPU per ~50 s cycle) to keep
the 4 GB card cool while other apps run.*

## Architecture & batch-size reality check (2026-11-02, measured + researched)

### What the top bots actually run

| Agent | Model | Width/size | Batch | Hardware |
|---|---|---|---|---|
| LOCM COG2022 champion | end-to-end policy, **LSTM** over stages | hidden **256** (same as ours) | **40,000/GPU** | 24 V100 + **14,400 CPU cores**, ~500k fps |
| Suphx | 5 CNNs, no pooling | obs **34×838 / 34×958** (engineered channels) | n/a in extract | 44 GPUs per agent |
| DouZero | LSTM + deep MC, action encoding | hidden 512 (reported) | thousands | 4 GPUs |
| Jaxcalibur | transformer | **8.5M params**, 16 history + 24 damage tokens | — | H100, 100M games/week |
| **Ours** | MLP + residual + pointer | **1.16M params**, obs 2248 flat, minibatch **2048** | 2048 | 1× 3050 Ti 4 GB |

### Measured: VRAM at different minibatch sizes (real trainer, cycle_part0)

| minibatch | peak torch alloc | reserved | steps/s |
|---|---|---|---|
| 2048 (current) | **133 MiB** | 170 MiB | ~14k (probe) / 31k (run) |
| 8192 | 296 MiB | 354 MiB | ~12k |
| 32768 | **1,081 MiB** | 1,214 MiB | ~14k |

Verdict: **batch size is a dead lever.** Throughput is flat from 2048→32768
(the GPU is not compute-bound at learn), so bigger batches buy nothing and
only eat VRAM. The learn phase was never VRAM- or compute-limited.

### Where the headroom actually goes

The 4 GB card is idle because the model is tiny, not because batching is
small. The three real GPU-side levers, in order of evidence:

1. **Recurrence / history over the game** — the COG2022 champion's LSTM is
   the same 256 width as ours; its edge over a feed-forward net is memory
   across the match. Matches our obs-v2 history-token plan (Jaxcalibur's 16
   event tokens are the transformer version of the same fix).
2. **Feature surface, not width** — Suphx feeds 838-958 engineered channels;
   we feed 2,248 flat dims. obs v2 (damage calc, belief, history) is this fix.
3. **Scale** — 1.16M → 8.5M params (Jaxcalibur) fits trivially in 4 GB; a
   HIDDEN 256→512 bump is ~4× w1_state and still under 20 MB. Only worth it
   with (1)+(2) so the extra capacity has something to encode.

Cost note: any width/arch change invalidates the weight layout + lineage and
requires an engine+trainer rebuild and a fresh seed. Batch-size changes
require nothing and buy nothing.
