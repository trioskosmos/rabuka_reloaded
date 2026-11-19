# Bot v10 — structured self-play under real constraints

**Status:** design + work order  
**Date:** 2026-11-18  
**Supersedes:** the neural/training half of `ai_design/bot_v9_rebuild.md` where it conflicts with the constraints below. Engine, observation masking, `bot_arena`, trajectory plumbing and the v7/v8 baselines remain as-is.

## 1. Constraints that decide the design

- No H100. The available Rust collector runs at roughly 5k net-in-loop steps/s; a 20M-step budget is about an hour of collection. Compute is not the primary blocker.
- Stay in Rust for the engine. There is no JAX rewrite and no plan to reimplement the rules.
- This game is not Pokémon: far less attack/damage calculation and less in-battle RNG. The important hidden state is deck composition/order and card abilities, not move sets and damage rolls.
- There are no public action/replay trajectories for this game. There are public **deck recipes** in `tools/decklog/decks.jsonl`, and the simulator knows all hidden state during self-play.
- `training/run/` currently has no `policy.bin` or `gates.log`. A state-schema change is still free; after a lineage starts it will not be.

## 2. What the research actually supports

### Jaxcalibur (`https://jaxcalibur.github.io/`)

- 8.5M non-causal transformer, position-based MoE, PPO + GAE, reward 1/0.
- **Pure self-play**, ~100M games in a week on one H100, no search during training.
- Policy input is public/opponent-masked. Hidden opponent items/abilities/moves/Tera are **auxiliary prediction targets** from the simulator, persisted across turns. Opponent-next-action aux head reportedly gave a large gain.
- Test time: pUCT with regret-matching-style edge sampling, 32 sampled “worlds” from the network’s hidden-state predictions, depth 4, 20,480 rollouts, +100–150 Elo over base policy.
- Author’s own finding: smaller nets trained longer beat larger nets trained fewer steps.

Transferable part: **self-play + auxiliary hidden-state prediction + world sampling**. Not transferable: the H100 budget, JAX engine, 8.5M transformer, 32-world pUCT, 24 damage tokens.

### Suphx (arXiv 2003.13590 §3.3)

Oracle guiding trains with hidden state, Bernoulli-drops it (`γ: 1 → 0`), then continues at `γ=0` with LR ÷ 10 and rejects high importance-weight pairs. Plain distillation is explicitly reported as failing. Our current implementation feeds the oracle into the **policy trunk**, while the collector computes `old_logp` from the exported obs-only net; `ratio = π_oracle / π_obs` is therefore not a PPO ratio. Do not build on that form.

### Card representations (arXiv 2407.05879)

Generalised card representations barely matter on known cards and dominate on unseen cards. Our deck is fixed, so card-ID embeddings are fine for in-deck strength. The missing semantics are ability/effect tokens, not more IDs.

### Other supporting evidence

- 2026 Balatro RL: legal-action masking, phase decomposition, per-agent credit and an entropy schedule solved the tactical subproblem but not long-horizon strategy.
- Luo & Tan 2024: opponent hidden-state modelling and action filtering cut training time to ~25.5% on DouDiZhu/Big2.
- ByteRL/LOCM: 17 dims per card including 6 ability keyword bits, card ID deliberately excluded — the shape transfers, the vocabulary does not.

## 3. Core thesis

**Use exact game structure where Pokémon uses damage search, and use simulator-generated hidden-state labels where Jaxcalibur uses public data.**

The live-card-set subgame has computable payoffs. The win condition is lexicographic (pass first, outscore second, tie scores both), and pass/outscore probabilities are computable by a DP over the remaining cheer deck’s colour counts. That is a cheaper and more accurate signal than a learned damage model.

Hidden information is handled by a posterior over deck archetypes and by auxiliary prediction heads, not by putting opponent hands into the policy input. At inference, the policy sees only what a player may see.

## 4. Work order

### Step 0 — Freeze the baseline and use the schema window

- Record paired `bot_arena` results for `v7` vs `v8`, both seats, seeds 11/23/31 for selection, seed 41 as holdout, 800+ games. Track wins, losses, draws and step-cap stalls separately.
- Since no lineage exists, change the state/action schema now if needed. Do not widen the net “because Jaxcalibur is 8.5M”; the evidence points the other way.

### Step 1 — Analytic live-set solver (no training)

- Compute P(pass) and P(outscore) from remaining cheer-colour counts with a DP.
- Treat the live-card-set choice as a ≤5×5 matrix game with lexicographic payoffs; solve by fictitious play or an exact small matrix solve, then sample.
- Reuse `v8cg` / `v8_model` code only after an audit. It was measured neutral/not default; treat that as a fact to explain, not a result to assume.
- **Gate:** >55% vs v7 and >50% vs v8, paired, both seats, 800+ games, holdout seed. If it clears, ship it on its own and reassess how much RL is needed.

### Step 2 — Opponent archetype posterior

- Prior from `tools/decklog/decks.jsonl` deck recipes, weighted by usage/fav count. Fallback: a synthetic pool generated from the repo’s decklists and the decks used by the league.
- Update with revealed cards and copy limits: `P(archetype | revealed)`.
- Feed top-k archetype probabilities and posterior entropy into determinization, the analytic solver and policy belief features.
- Replace `determinization.rs`’s flat `MAX_COPIES = 4` prior with archetype-conditioned sampling.
- **Gate:** on self-play games where the true deck is known, top-1 archetype accuracy ≥60% by turn 3 or top-3 ≥80%. Before this passes, do not spend compute on world sampling.

### Step 3 — Ability tokens on every card

- Precompute a static Rust table mapping each card to ability token IDs from the **structured** fields in `cards/abilities.json`: trigger × action family × source/destination × count bucket × target × group/character × condition operator.
- Pool the tokens into a 32–64 dim embedding and add it to every card block (hand, deck, waitroom, energy, live, success) and to the action encodings used by the pointer head.
- `AbilityFeatures` (13 fields) currently exists only on the three stage positions; `locm_card_features` exists but has no call sites. Both are inputs to the design, not the solution.
- No runtime Japanese-text parsing. No test asserts on `abilities.json`; tests drive engine behaviour.
- **Gate:** BC holdout action accuracy ≥65%, against the old 53% ceiling. If it fails, stop before PPO.

### Step 4 — Corrected self-play PPO

- Small CPU-friendly net: hidden 256, roughly 1.2–2M params. Keep the pointer head.
- Policy input is **public-only**. Hidden state enters only through auxiliary heads: opponent next action (already present), hand/deck archetype, ability-trigger targets. Targets come from the simulator and are persisted across turns through the 32-event history.
- Remove the oracle columns from the policy trunk, or make them auxiliary-only. This fixes the `old_logp`/`new_logp` mismatch by construction.
- Keep terminal reward, league/FSP opponent sampling, zero-avoiding KL and entropy. Do not use a 90% mirror mix.
- **Smoke gate:** mini deck (`deck_1`) vs random/v1, >70% win, <20% draws, no entropy collapse. Then full deck, kill gate ≥55% vs v7 and >50% vs v8 within 20M steps.

### Step 5 — Narrow test-time search only

- The live-set matrix game from step 1 is already search enough for that phase.
- Optional: 1-ply over the top-2 Main decisions using K=4–8 belief-conditioned worlds. No full pUCT, no 24 matchup tokens.
- Replace learned damage tokens with exact DP probabilities where the rules permit it.

## 5. Explicit anti-goals

- No JAX engine rewrite.
- No 8.5M transformer or width bump before steps 1–3 pass.
- No 100M-game target.
- No 32-world pUCT.
- No public replay dependence.
- No oracle features in the policy trunk.
- No 90% self-play run.
- No hand-tuned dense reward shaping before the above gates.
- No component blamed without a paired measurement.

## 6. Measurement protocol

- Paired A/B with the same seeds, both seats, untraced for headline numbers.
- Selection seeds 11/23/31; seed 41+ locked as holdout until shipping.
- n ≥ 400 per pairing for screening, 800–2000 for rungs.
- Record draws and step-cap stalls separately; a stall is not a draw.
- Engine changes verify with the full `cargo test --test run_all` target only.
- Archive every null result with its numbers.

## 7. Current state / next action

**Step 1 implemented (2026-11-18).** `engine/src/bot/v10_live_solver.rs` adds a
named `v10` arena seat: v8's Main/mulligan/candidate enumeration/opponent model,
with the own-pass estimate replaced by an exact multivariate-hypergeometric DP
over the deck's yell vectors. The DP has a memo cap with an explicit logged MC
fallback. `v10` is registered in `BotKind`, `bot_arena` parsing and
`PPO_OPP_BOT` parsing; `v8_live::life_resale_value` was widened to `pub(crate)`
so the reprice changes pass probability without changing the burn convention.

Tests: `engine/tests/unit_tests/bot_v10_live_solver_tests.rs` pins the DP against
a hand-enumerated 2/3 hypergeometric case, the zero-draw board-only case, and the
named-seat registration. Full `cargo test --test run_all`: **4826 passed / 0
failed**, no new warnings. `git diff --check` clean.

**Behaviour probe (not a strength gate):** a paired replay diagnostic in
`seed_reproduces_game_test.rs` played 12 seeded games with v8 and v10 on the
same deals; **1/12 action sequences diverged**. So the exact DP is not inert,
but 12 games says nothing about win rate. Full suite after adding the probe:
**4827 passed / 0 failed**.

**Gate run 2026-11-19 — did not clear.** Paired, both seats, seeds 11/23/31,
n = 2400 per pairing: v10 **54.2%** vs v7 and **49.7%** vs v8 (see §11.2). Step
1's bar is >55% / >50%, so v10 is a wash and does not ship as a rung. The
original requirement stands for any retry: both seats, seeds 11/23/31, holdout
41, 800+ games. Note the build constraint: `CARGO_TARGET_DIR`
must point somewhere directory deletion is permitted
(`C:/Users/trios/AppData/Local/Temp/rabuka_target`); rustc removes a temp
archive directory on every link and a target dir under `C:\` or OneDrive is
denied that, so builds there fail with `failed to remove temporary directory`.
Do not treat the implementation as a shipped rung until the gate clears the
thresholds in Step 1.

Existing `v8cg` and `v9` search code remain references to audit, not
assumed-good foundations. Documentation of measurements and decisions belongs
in this file or `docs/V8_IMPROVEMENT_LOG.md`; generated markdown stays untouched.

## 8. Self-play actually runs now (2026-11-18, later)

The previous "self-play PPO" numbers were not measuring strength. Two defects
made every training run a no-op; both are fixed.

### 8.1 Option actions encoded identically

`make_choice_pair` / `choice_option_actions` / `named_option_actions` /
`make_pay_skip_pair` stamp an option's index into `card_id` — the "card" is a
label — and never set `card_index`. `ActionEncoding::from_action` read
`choice_option` from `card_index` alone, so every alternative of every option
prompt encoded as `choice_option = 65535` with `target_card_id = -1`:
byte-identical action rows. The policy was blind to Yes/No, pay/skip,
self/opponent, apply/don't-apply, and Rule 12-1's Stop/Continue.

Fixed in `encoding.rs` for `ChoiceOption | ChoiceDecision | ChoiceSkip`. Pinned
by `rule_12_1_options_encode_differently`, which goes end-to-end through
`generate_possible_actions` because the defect lived in the join between the
action builder and the encoder.

### 8.2 Setup phases must not be owned by the policy

v6 handed mulligan and live-set to the net "so it learns the card-economy
decisions". An untrained policy cannot complete the live-set phase: it
re-selects the same Live, the state hash repeats, Rule 12-1 fires, the prompt
is answered "Stop", and the game ends 0-0 **at turn 1**.

Measured before the fix: 8/8 draws vs v7, 20/20 in mirror, and
`bot_arena neural v7 --games 40` reporting 0-0 with 40 draws and
`avg turns/game 1.0`. Every earlier neural-vs-v7 gate number in this project is
that collapse. The corpora's "~40 steps per game" is the same collapse.

Fixed in both `ppo_collect.rs` (`structural`) and `bot_arena.rs`
(`policy_route` gate before the net path): setup phases go to
`choose_mulligan` / `choose_live_set` for BOTH seats, which is the same
rules-level routine the arena and the human UI already use, so neither seat
gains an edge and the policy learns nothing of v7's strategy. Main-phase
decisions remain entirely the policy's. `PPO_NET_SETUP=1` / `NEURAL_SETUP=1`
restore v6 for ablation.

### 8.3 Reward is no longer flat

- `PPO_DRAW_REWARD` (default -0.5): a draw paid 0.0, making "end the game now"
  free.
- `PPO_SHAPE_COEF` (default 0.25): potential-based shaping on the success-zone
  differential, credited around `execute_action`. Terminal-only reward was flat
  (every game -0.5, `mean_shaped = 0.000`), so PPO's advantage was a constant
  and `pg_loss` was 7e-4. Now `mean_shaped ≈ +0.26`, advantage std 0.60
  (was 0.15).

This is a deliberate exception to the "no hand-tuned dense reward" anti-goal:
the anti-goal assumes a reward that is merely sparse. Measured here it was
*constant*, which is not a tuning question. The shaping is potential-based, so
it does not change the optimal policy, only how fast it is found.

### 8.4 First honest result

Mirror self-play, no heuristic opponent in the loop, no imitation. 10 cycles of
150–200 games, `tools/selfplay_cycle.py`, lr 1e-4, 10 epochs/cycle.

| policy | vs v7 seed 11 | vs v7 seed 23 | pooled |
| --- | --- | --- | --- |
| Xavier init (cycle 0) | 15/200 = 7.5% | 28/200 = 14.0% | 43/400 = 10.8% |
| after 10 cycles | 46/200 = 23.0% | 40/200 = 20.0% | 86/400 = 21.5% |

Both seats, 100 games per seat per seed, no draws in any gate game. The pooled
gain is ~10.7 points at roughly 4 standard errors. Per-seat split for the
trained policy at seed 11: 34% as first attacker, 12% as second — the deal
favours P1 in this matchup, so both seats must always be reported.

Self-play diagnostics over the 10 cycles: draws 0/1500, progress reward
+0.23…+0.29, value loss 0.175 → 0.148, entropy 1.269 → 1.210.

**Not yet a rung.** 21.5% vs v7 is far below the 55% kill gate. What is now
true is that the loop is honest: the corpus contains real games, the gradient
is non-zero, and the gate moves in the right direction when it trains. The
next lever is compute per cycle (150 games ≈ 6.4k steps is a very small batch;
the KL early-stop also caps each cycle at 4–5 epochs), not a new architecture.


## 9. Training against the fixed bots: what the guidance actually says

The obvious objection to the league plan is: v7 and v8 are *set in stone*, so
beating them is a plain single-agent MDP with a stationary environment — PPO
applies directly, no self-play machinery required. That objection is correct,
and it is worth separating two questions that the codebase had conflated:

- **Can a policy learn a best response to a fixed scripted bot?** Yes. The
  opponent is part of the environment; nothing about PPO's assumptions breaks.
- **Does that best response generalise?** No, and it is not supposed to. A
  policy trained against one deterministic opponent will find *that*
  opponent's weaknesses, including its deal-specific ones.

The strongest published data point is the DeepMind StarCraft II agent
(arXiv 1811.03555). Three choices in it are directly relevant here:

1. **It never trains against the built-in bots.** "The agent never faces the
   built-in bots until test time." The training pool is self-play snapshots
   (every 3x10^6 policy steps, per Bansal et al. 2018) sampled uniformly, and
   the pool is *seeded* with a random agent and scripted modular agents with
   fixed build orders — purely to widen opponent diversity. So the literature's
   answer to "should I train against the scripted AI" is: use it as a
   *diversity source in a pool*, not as the sole opponent, because a single
   fixed opponent produces a narrow exploit rather than a strong player.
2. **Binary win/loss reward is too sparse.** Their words: "the win-loss
   provides too sparse training signals and thus slows down training." They use
   the per-step change in supply difference, `r_t = d_t - d_{t-1}`, which
   telescopes to the final supply difference and is zero-sum by construction.
   That is structurally identical to this project's `PPO_SHAPE_COEF` shaping on
   the success-zone differential, adopted independently in section 8.3 — the
   same fix, for the same reason.
3. **Scale.** One snapshot interval alone is 3x10^6 policy steps. The ten
   cycles in section 8.4 total ~6.4x10^4. The gap is two orders of magnitude
   before any claim about a 55% gate is meaningful.

Practical reading for this project:

- Training directly against v7 is legitimate *because the goal is beating v7*,
  and the deal varies per game (splitmix64 per game index), so the agent cannot
  memorise one line — it must beat v7 across many deals.
- It must still be gated on held-out seeds (11/23/31 selection, 41 holdout) and
  both seats, or a deal-specific exploit will read as strength.
- If the goal later becomes "a generally strong player", the same run should mix
  v7 with frozen self-snapshots — which is exactly `PPO_LEAGUE`, and the
  lineage in `training/run/sp/policy_1..10.bin` is a ready-made archive.

### 9.1 The third defect: `PPO_OPP_BOT` never played the bot

`PPO_SEATS` chose which seat the learner recorded, and it defaulted to 2 —
"record both seats". With `PPO_OPP_BOT=v7` that made *both* seats the network,
so v7 never acted. Measured on one seed, same command otherwise:

| env | learner steps seat 0 | learner steps seat 1 |
| --- | --- | --- |
| `PPO_OPP_BOT=v7` (default) | 113 | 131 |
| `PPO_OPP_BOT=v7 PPO_SEATS=1` | 0 | 79 |

No launcher in this repository ever set `PPO_SEATS`. So every recorded
"trained against v7" run in this project — including the 47.3% -> 37.5% PPO
regression that motivated the league — was a mirror with a v7 label, and the
opponent's strength was never in the loop.

Fixed: the learner's seat is derived per game in `play_one_game_inner` and
**alternates** when a fixed opponent is engaged (seat 0 on even games, seat 1 on
odd). Alternation matters because the matchup is strongly seat-dependent — the
trained net wins 34% as first attacker and 12% as second — so training a single
seat would train half the game and understate the policy. `PPO_SEATS` is gone;
setting it is now inert.

## 10. Search with a learned leaf: built, measured, negative (2026-11-18)

The chess-engine question — "look at potential game states, score them later" —
is the AlphaZero split: the policy supplies priors, the value supplies the leaf,
the search does the work. The search half already existed and was honest about
being a regression (`v7_ismcts`, 14 configurations, all below `v7plain`). The
missing half was a learned leaf, so the sampled game no longer had to be played
to the horizon by a hand-written policy that the root does not act on.

Built: `RolloutPolicy::NetLeaf` (`engine/src/bot/v7_ismcts.rs`). Same v6
development as `V6`, same horizon as every other arm, but the leaf is read from
`PolicyNet::evaluate_state_value` instead of v7's `value()`. One variable
changes between the two arms — the model that scores the leaf.

    V9_NET=<policy.bin> V9_ROLLOUT=netleaf bot_arena v9 v8 --games 400 --seed 11

### 10.1 The value head is not the problem (in-distribution)

`tools/value_probe.py` reads a trajectory corpus, takes the value the collector
stored at each decision, and correlates it with the terminal reward that seat
eventually received. `corpus_9.bin`, 150 games, 6170 steps:

| measure | pooled | seat 0 | seat 1 |
| --- | --- | --- | --- |
| Pearson r(V, outcome) | +0.454 | +0.391 | +0.364 |
| AUC(V -> win) | 0.763 | 0.724 | 0.711 |

AUC 0.76 is a real evaluator, not noise, on the distribution it was trained on.

### 10.2 The first measurement was inert, and that was a unit bug

`min_gain` — the paired-gain gate that stops the search overriding on near-ties
— is expressed in LEAF UNITS, and the two leaves do not share a scale. The v7
leaf pays 1000 for a placement, so its default 0.25 is a quarter of one life.
The net emits `tanh`, so a placement is not worth 1.0 and the same 0.25 is a
much higher bar: measured, **0 overrides in 81 decisions**. v9 stayed
byte-identical to v8 and the arm measured nothing.

The gate now defaults per leaf (`NET_LEAF_MIN_GAIN`, `V7_LEAF_MIN_GAIN`). The
net leaf's default is 0.07, the median of its measured override population
(h3: p25 0.030 / median 0.061 / p75 0.124 / max 0.375 over 48 overrides).

### 10.3 Truncating early is worse, not better

`leaf_plies` (stop after k ticks, hand the rest to V) was tried and removed. It
broke at the 16th tick of the *first* Main phase — mid-development, before any
live check — and measured 40.2 / 42.5 / 44.5% vs v8 at gate 0.03 / 0.07 / 0.15,
against a 49.0% baseline. The `horizon` knob already means "play this many
turns, then read the leaf", so both leaves now read the SAME position and the
comparison is a pure model swap. Confirming the direction: at gate 0.07, horizon
1 reads 39.5% and horizon 3 reads 45.0% on seed 11 — the further the rollouts
run, the less the net's opinion matters.

### 10.4 Result: the learned leaf loses to v7's eval

Paired, both seats, seeds 11/23/31, 400 games per seed per order (n = 2400 per
pairing), zero draws, `tools/netleaf_gate.sh`:

| v9 leaf | vs v7 | vs v8 | per-seed vs v7 |
| --- | --- | --- | --- |
| v7's `value()` (shipped) | **53.3%** | **48.1%** | 53.5 / 53.5 / 52.9 |
| net value head | 47.3% | 42.7% | 46.4 / 47.9 / 47.8 |

The net leaf is 6.0pp worse against v7 and 5.4pp worse against v8, on every
seed, with no overlap between the per-seed ranges. This is a regression, not a
null.

### 10.5 What that means

`V(s)` was fitted to the returns of a policy that reaches 21.5% against v7
(§8.4). A value function is a property of the policy it is fitted to, and the
leaf is asked a different question: "which of these two positions is better for
a player who will go on to play like v6/v8". The net answers the question it was
trained on, which is "…for a player who will go on to play like the net".

So the search is not the bottleneck and never was. The bottleneck is that the
evaluator has to be trained on the distribution the search evaluates.

**Next action, not yet done:** fit the value head only — policy frozen, value
target = final outcome — on positions taken from v8-vs-v6 games, then re-run
`tools/netleaf_gate.sh` unchanged. That is a supervised fit, not behaviour
cloning: it copies no move, only "how good is this position". Until that gate
clears 53.3% vs v7, `NetLeaf` stays opt-in and v9 keeps v7's leaf.

## 11. Depth is worth zero, and so is exactness in the check (2026-11-19)

Two measurements taken to decide where the next effort goes. Both are negative,
and together they relocate the problem.

### 11.1 Search depth contributes nothing

v9 as shipped (v6 rollout, v7 leaf, gate 0.25), horizon = turns of rollout
before the leaf is read. Both seats, seeds 11/23, n = 800 each:

| horizon | v9 vs v8 |
| --- | --- |
| 1 | 48.1% |
| 2 | 47.4% |
| 3 (shipped) | 48.8% |
| 5 | 48.8% |

SE 1.8pp; every pair is within 1.4pp. Playing three turns of v6 instead of one,
or five instead of three, changes nothing measurable. The search's depth was
never buying information — which is also why more search was monotonically
worse in the earlier sweep (§10, `search_bot.rs`): more depth bought more
overrides from a biased leaf, not better estimates.

### 11.2 The exact live-check DP is a wash

`v10` (§7) replaces v8's 192-sample Monte-Carlo pass estimate with an exact
multivariate-hypergeometric DP, and changes nothing else. First gate, both
seats, seeds 11/23/31, n = 2400 per pairing, zero draws:

| pairing | v10 | se |
| --- | --- | --- |
| vs v7 | 54.2% | 1.0 |
| vs v8 | **49.7%** | 1.0 |

Against the v9 baseline measured the same way (53.3% / 48.1%), exactness in the
live-set chooser is worth ~+1.5pp. Step 1's gate is >55% vs v7 and >50% vs v8;
v10 clears neither. It is not a rung, and it does not ship as one.

### 11.3 Where that leaves the problem

Three attempts, three places, all ~neutral or worse:

| change | where | effect |
| --- | --- | --- |
| exact DP for the check | live set | +1.5pp |
| more search depth | search | 0 |
| learned leaf | evaluator | −5.4pp |

Every one of those touches the LIVE CHECK or the machinery around it. The Main
phase — which cards get committed, i.e. whether the board can pass a check at
all — has never been touched: it is still v7's hand-tuned `score_actions` plus
`pick_best`. The check is the scoreboard; development is the game. The evidence
says the scoreboard is already priced well enough and the development is not.

### 11.4 The next thing to build

`v11`: a one-turn exact placement differential as the MAIN-PHASE evaluator.

For each candidate Main action: execute it on the real state, resolve the rest
of the turn (their Main, both performances, the cheer draws), and score

    P(I place this turn) − P(they place this turn)

using the DP that already exists (`exact_pass_probability_from_categories`),
extended from own-pass to a contested two-board check. This is the user's
"multiple outcomes of one turn with perfect information": the cheer deck is
enumerated exactly rather than sampled, and §11.1 says one turn is all the
depth that was ever doing any work.

Why this and not another search arm:

- The output is the win condition, not a proxy for it. No hand-tuned eval, no
  foreign policy's value function (§10.5).
- Cost is bounded: `v10` runs at 94 games/s, so resolving a turn per candidate
  is affordable if only the top-k static candidates are expanded — the same
  `top_k` gate the search already uses.
- It plugs in where `NetLeaf` did, so `tools/netleaf_gate.sh` measures it
  unchanged, and the pass bar is 54.2% vs v7 / 49.7% vs v8.

One piece is not exact and must not be claimed as such: their Main-phase
development inside the turn is a policy, not a rule. The check is exact given
both boards; the boards are not. Integrate over their hand from the deck-list
posterior (arena lists are open, so this is a fair player's information) and
report it as a model, not as an exact value.
