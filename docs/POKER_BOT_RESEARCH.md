# Poker-bot techniques vs our strategy bots

*Research note, 2026-12-22. Scope: how the strongest poker agents are built, which of
those techniques our bots already use, which they do not, and what to build next on a
midrange laptop. No engine code was changed for this note.*

**Resources read:** `docs/BOT_GAME_ANALYSIS.md`, `ai_design/rabuka_bot_design.md`,
`ai_design/bot_v10_structured_selfplay.md`, `docs/MATH_SOLVER_DESIGN.md`,
`docs/archive/top_bots_gap_analysis.md`, `ai_design/turn_tree.md`, and the bot sources
under `engine/src/bot/`. External sources are listed in [§10](#10-sources).

---

## TL;DR

1. **Poker's decisive move was abandoning sampled-world search.** PIMC and ISMCTS
   search one plausible hidden state at a time and suffer *strategy fusion* and
   *non-locality*. The dominant line since 2015 instead solves the
   **information-set game**: CFR (or a variant) over ranges, with a value function at
   the depth limit and re-solving at the table. Our strongest bots are very good
   sampled-world searchers; our ISMCTS is unmeasured and unused; our PIMC arm timed
   out in the arena and produced 18 draws in 20 games when given a long budget. That
   is the central structural gap.
2. **We already have in one place the exactness poker usually only approximates.**
   The live check is solved exactly (hypergeometric DP + Bellman), which poker gets
   only by running CFR to convergence. Keep that; it is the asset to build the rest
   around.
3. **Our measured leaf flatness is the classic symptom of a non-counterfactual
   value.** 58% of Main decisions land within 0.05 and 17% are exact ties
   (`docs/BOT_GAME_ANALYSIS.md`). A poker-style diagnosis: the evaluator scores the
   board from our seat, not the information-set value of each private hand against
   the opponent's range. More search will not fix that; a learned counterfactual
   value function will.
4. **Our multi-world null result does not refute range-based search.** `V16_DAG_WORLDS`
   averaged *uniform* sampled worlds and measured neutral at 3x cost. Poker weights
   worlds by **opponent reach probability** and re-solves with **counterfactual
   values**; uniform averaging is precisely the version poker abandoned.
5. **CFR is affordable here only on small subgames.** One turn of this game saturates
   at ~4,000 distinct states (`ai_design/turn_tree.md`). A one-turn CFR+ table is
   megabytes, not gigabytes. A full-game blueprint at poker scale is not.
6. **This machine is a hard compute ceiling.** Measured now: Ryzen 5 5600H
   (6 cores / 12 threads), 7.3 GB RAM, RTX 3050 Ti Laptop 4 GB. Pluribus used a
   64-core server, <512 GB RAM and 8 days for its blueprint
   ([KDnuggets](https://www.kdnuggets.com/2019/08/inside-pluribus-facebooks-new-ai-poker.html)).
   That is ~10x the cores, ~64x the RAM and days of uninterrupted runtime. Any plan
   requiring poker-scale blueprint compute is dead on arrival.
7. **The best poker imports for this machine, in order:** (a) counterfactual-value
   targets for the leaf, (b) reach-weighted range belief, (c) AIVAT-style
   variance-reduced evaluation, (d) regret-based policy targets instead of pure PPO,
   (e) a mixture of opponent continuation policies at the leaves.
8. **What not to import:** poker's card abstraction (our cards are public and
   identified), million-dollar blueprint training, nested safe subgame solving at
   every decision, and any multi-hundred-GB data structure.

---

## 1. Why poker is the right donor and the wrong template

Poker and Rabuka are both two-player, zero-sum, imperfect-information card games, so
the *theory* transfers. But the shape of the hidden information is different enough
that the *machinery* mostly does not. This table is the lens for everything after it.

| Property | Heads-up no-limit hold'em | Rabuka | Consequence |
|---|---|---|---|
| Private information | Two hole cards, fixed for the hand | Opponent hand + both deck orders; a permutation of large multisets | Poker's "range over 1,326 combos" becomes a distribution over deck permutations and hand multisets; needs compression, not card bucketing |
| Public state | Board, bets, stacks | Almost everything: stage, energy, waitrooms, live zones, success zones, modifiers | Our opponent model can condition on far more public evidence than poker's |
| Chance | Board cards, one street at a time | Initial shuffle, then draws reveal deck order; cheer colours for live checks | The initial shuffle concentrates randomness; determinization is natural, but the belief is over orderings, not identities |
| Action space | Fold/check/call/bet sizes, small | Play any card, activate any ability, multi-step choice prompts; 50-200+ actions | Poker's action abstraction is a core lever; ours is ad-hoc top-k pruning |
| Horizon | One hand, then reset | 15-30 turns, persistent board and 3-lives win condition | Sparse terminal reward and long credit assignment: the problem PPO struggled with |
| Turn structure | Alternating actions within a street | One player acts per turn number (turn is a large block) | Our natural subgame is "one turn", which is exactly what the Main DAG solves |
| Dynamics | Almost pure betting | Development, draw, resource, and a check with exact combinatorics | Exact DP is possible in places poker must approximate |
| Opponent diversity | Humans, near-equilibrium bots | A league of deterministic bots plus humans | Exploitation is more valuable, equilibrium less |
| Compute for a top agent | Hundreds of cores / GPUs / days | One midrange laptop | Subgame methods only |

The practical reading: **poker's algorithms are a menu of ways to reason about
information sets, not a blueprint to copy.** We should copy the reasoning patterns
(range, counterfactual value, re-solve, regret targets, variance reduction) and keep
our exact solvers where the rules let us be exact.

---

## 2. The poker stack, layer by layer

Each layer states what it is, the evidence/users, and whether our stack has it.

### 2.1 The objective: equilibrium, best response, exploitability

Poker agents are evaluated two ways: **exploitability** (how much a best response
beats them, in mbb/g) and **head-to-head results**. The equilibrium is a safety
net; against weak opponents an exploitative best response is worth more, and the
literature is explicit about the trade-off
([CMU lecture](https://www.alankuhnle.com/631-f26/m9/week4-lecture17-poker-case-study.pdf)).

- **Have it?** No. We have win rates against named bots and McNemar tests, but no
  best-response/exploitability number for any bot, and no equilibrium reference.
- **Why it matters:** win rate against a saturated baseline (v8 at 85-91% vs v7)
  cannot see whether a change is real. Exploitability can, on any subgame small
  enough to solve.
- **Verdict:** cheap and high value. The live-set matrix game is small enough to
  compute an exact best response, which would give us a second, opponent-independent
  number for the first time.

### 2.2 Regret minimization: the CFR family

CFR iterates: traverse the game tree, compute **counterfactual regret** for each
action at each information set (weighted by the opponent's and chance's reach
probability), and move the strategy toward **regret matching** (play actions in
proportion to positive regret). For two-player zero-sum games the average strategy
converges to a Nash equilibrium; in all finite games counterfactual regret grows
sublinearly.

The family, with what each buys:

| Variant | Idea | Where it mattered |
|---|---|---|
| Vanilla CFR | Full tree, regret matching | Zinkevich et al. 2007; the foundation |
| CFR+ | Regret matching+, alternating updates, weighted averaging | Cepheus solved limit hold'em; the modern default |
| Linear CFR | Weight iteration *t* by *t* | Pluribus blueprint: early random iterations decay fast |
| Discounted CFR (DCFR) | Discount cumulative regrets and strategy | Faster convergence than CFR+ in HUNL subgames |
| MCCFR | Sample chance/actions; external, outcome, or chance sampling | Pluribus, Libratus-scale trees |
| Deep CFR | Train neural nets to approximate regret/strategy | Scales past tabular size |
| Regret matching+ | Clamp regrets at zero each update | The standard modern building block |

- **Have it?** Barely. We have a 32-iteration CFR+ over the live-set opponent matrix
  (`engine/src/bot/solver/live_game.rs`), but it is only built under ablation
  switches (`V15_FA`), and the one measured arm was **negative**: wiring the
  equilibrium response in cost 0.75-1.00 pp (`docs/MATH_SOLVER_DESIGN.md` §4.6).
  That result is about the opponent model it was fed, not about CFR.
- **Measured now (2026-12-22):** with a permanent gap diagnostic, one real
  `v8` vs `v15` game produced 22 live-set CFR solves; the worst Nash gap of the
  32-iteration average was **0.0017** on a payoff scale spanning about
  [-0.9, 0.53]. The solver is converged - so the `V15_FA` arm's measured loss
  really was the opponent model, not the iteration budget.
- **Verdict:** keep CFR for the small adversarial subgames where the opponent's
  strategy is genuinely unknown (live-set with an uncertain opponent, mulligan,
  choice prompts). Do not try to CFR the full game here.

### 2.3 Abstraction

The full game is too large, so poker bots solve an abstraction and translate back:

- **Information (card) abstraction:** bucket private hands with k-means or
  potential-aware clustering over equity distributions. The abstraction quality is
  a first-order strength lever, and naive bucketing has known *pathologies*
  ([Waugh et al.](https://www.cs.cmu.edu/afs/cs/Web/People/kwaugh/publications/aamas09.pdf)).
- **Action abstraction:** discretize bet sizes; then map an off-tree opponent bet to
  a nearby on-tree size (Pluribus uses pseudoharmonic mapping). Refine the
  abstraction based on best-response gains
  ([Ganzfried & Sandholm](http://www.cs.cmu.edu/~sandholm/abstraction.pdf)).

- **Have it?** Partially, and not as a principled pipeline. Our action "abstraction"
  is `narrow_dag_roots` / top-k candidate pruning by heuristic score; our belief
  compression is a single sampled world plus a calibrated score histogram. There is
  no information abstraction over belief states and no best-response refinement of
  the action set.
- **What maps:** card abstraction -> **belief-state bucketing** (cluster deck/hand
  posteriors for the value net); action abstraction -> **candidate pruning** with a
  best-response guarantee; abstraction pathologies -> the exact ties and card-identity
  blindness already measured.
- **Verdict:** port the *discipline* (abstraction is a measured pipeline with a
  refinement criterion), not the poker bucketing code.

### 2.4 Depth-limited solving and re-solving

This is the part that made superhuman poker practical, and it is the closest match
to our DAG:

- **CFR-D / depth-limited solving:** at the depth limit, instead of a terminal
  payoff, give each player a choice among continuation policies; the value of the
  leaf is the equilibrium of that smaller game. This fixes the failure of naive
  depth-limited search in imperfect-information games (every action looks like
  value zero because the opponent's nodes are merged).
- **Safe subgame solving:** re-solve a subgame with the opponent's counterfactual
  values as constraints, guaranteeing no increase in exploitability relative to the
  blueprint.
- **Nested subgame solving (Libratus):** re-solve at multiple depths, including
  opponent bet sizes not in the abstraction.
- **Continual re-solving (DeepStack):** maintain only *our range* and *the
  opponent's counterfactual value vector*; re-solve at every public state; use a
  learned counterfactual value network beyond the lookahead
  ([DeepStack, Science 2017](https://arxiv.org/html/1701.01724v3)).
- **Multi-policy depth-limited search (Pluribus):** the opponent at the leaf chooses
  among k=4 continuation policies; more robust than one opponent model.

- **Have it?** Structurally yes, theoretically no. The Main DAG is a one-turn exact
  search with a horizon evaluator - i.e. a depth-limited solver. But:
  - the leaf is a **single fixed evaluator**, not a set of continuation policies;
  - the search runs **one fair world**, not a range;
  - there is no **safety check** that a re-solve cannot be worse than the fallback
    (and we have measured regressions: `NetLeaf` -5.4 pp, `v16` -2.75 pp, PIMC
    draws);
  - no **counterfactual value vector** is carried across turns.
- **Verdict:** the highest-value theoretical import. Concretely: (1) let leaves
  offer k opponent continuation policies, (2) carry a counterfactual value vector
  instead of a scalar board proxy, (3) adopt a safety floor so search overrides
  only when it clears the fallback by a margin.

### 2.5 Search + learned values

- **DeepStack:** CFR re-solve inside a lookahead, value net at the leaf.
- **ReBeL:** value-based search over public belief states (PBS), trained by self-play
  with CFR-D targets, no domain knowledge
  ([arXiv 2007.13544](https://arxiv.org/pdf/2007.13544)).
- **Student of Games:** guided search + self-play learning + game-theoretic reasoning
  in one algorithm, strong in both perfect- and imperfect-information games
  ([Science Advances 2023](https://arxiv.org/abs/2112.03178)).
- **AlphaHoldem:** end-to-end RL without CFR, K-best self-play; competitive but not
  the equilibrium lineage
  ([AAAI 2022](https://cdn.aaai.org/ojs/20394/20394-13-24407-1-2-20220628.pdf)).

- **Have it?** Inverted. We have a learned policy/value net (PPO, MLP, self-play
  league) and a hand-built exact searcher, but the net is not used as the leaf of
  the exact search, and the one measured attempt (`NetLeaf`) lost 5.4 pp because the
  value was fitted to a different policy than the search asks it to evaluate
  (`ai_design/bot_v10_structured_selfplay.md` §10.5).
- **Verdict:** the lesson is *fit the value to the search's distribution*, not "nets
  are bad". A value net trained on one-turn DAG leaves (or CFR solves) is a
  different object from the current PPO value head.

### 2.6 Opponent modelling and exploitation

- **Bayesian best response:** maintain a posterior over opponent strategies from
  observed actions, then best-respond (Bayes' Bluff; Ganzfried & Sandholm 2016).
- **Restricted Nash response:** optimize a best response constrained to a minimum
  exploitability - the formal dial between equilibrium and exploit.
- **Multi-policy search:** Pluribus searches against a small set of continuation
  policies rather than one model.
- **Archetype/population models:** cluster opponents into types, mix responses.

- **Have it?** A prior, not a posterior. `engine/src/bot/solver/belief.rs` builds a
  calibrated opponent model from board supply, printed live scores, blade-yield
  posteriors and mirror-deck assumptions. It does **not** update on the opponent's
  actual actions with a likelihood. Determinization samples uniformly from a
  `MAX_COPIES = 4` pool (`engine/src/bot/determinization.rs:64`), except for the
  opt-in `V18_BAYES_DET` weighting.
- **Two measured warnings:** a "rational opponent" hand model (`V15_HIDDEN_HAND_W`)
  cost 1.17 pp, and a count-conditioned score distribution (`V15_COUNT_SCORE_W`)
  cost 0.75 pp. Both are the same mistake poker documents: model the opponent who is
  actually there, not the ideal one.
- **Verdict:** model actual opponent policies (from the league and the 29k-deck
  corpus), not idealized hand distributions. k-policy leaves are the natural form.

### 2.7 Evaluation methodology

Poker's evaluation tricks:

- **Duplicate / paired deals:** same cards both ways to cancel deal luck. We already
  do this (paired seeds, both seats, McNemar).
- **AIVAT:** uses a per-decision baseline estimate of the state value to remove
  variance without biasing the mean, reported to give statistically significant win
  rates with roughly a tenth of the sample
  ([Burch et al. 2018](https://arxiv.org/abs/1612.06915)).
- **Exploitability:** exact best response in small games.
- **mbb/g:** a scale-free unit for cross-bot comparison.
- **Held-out seeds and holdout decks:** we already do this.

- **Have it?** Partially. Paired seeds/McNemar is the right skeleton. Missing:
  variance reduction, exploitability, a scale-free metric, and an Elo ladder that
  is not saturated.
- **Verdict:** AIVAT-style control variates are the cheapest high-leverage import in
  this whole document: every future experiment gets cheaper, and our search already
  computes per-decision values to use as baselines.

### 2.8 Engineering and scale

Poker's engineering lessons: alternating updates, dynamic pruning of negative-regret
actions (Pluribus skips them in 95% of iterations), vectorized CFR, chance-sampling
CFR, parallel CFR, and final-iteration play instead of the average in some cases.
The scale reference: Pluribus blueprint on 64 cores / <512 GB / 8 days, no GPUs;
Libratus used large-scale compute for its blueprint; DeepStack needed a GPU for its
value net.

- **Have it?** Our engineering is good where it exists: pooled simulators,
  transposition DAG, exact DP, timers, `--jobs` parallel arenas. What we lack is a
  *cheap state transition* for CFR-scale iteration: the engine clones `GameState`,
  and the profile notes that resolving abilities dominates leaf time
  (`docs/BOT_GAME_ANALYSIS.md` §"where the leaf time actually goes").
- **Verdict:** a CFR loop needs a compact info-set key + incremental transition, or
  it will be dominated by clone overhead. That is a prerequisite, not a detail.

### 2.9 Adjacent card-game agents (the "and so on")

Poker is the deepest donor, but four near neighbours carry techniques that map
more directly to our game shape. The repo already documents some of these in
`docs/archive/top_bots_gap_analysis.md` and `research/README.md`.

| Game / agent | Technique | Maps to Rabuka as |
|---|---|---|
| Mahjong / **Suphx** | Oracle guiding: train with hidden state visible, anneal it to observations-only; global reward prediction; run-time policy adaptation | The training lever for our belief net. The v10 design already documents the oracle idea; the anneal (not plain distillation) is the part that worked |
| DouDizhu / **DouZero** | Deep Monte Carlo (full-episode returns, no bootstrapping); rich action encoding; many parallel actors | Confirms terminal-reward PPO is not crazy; our action encoding (`encoding.rs`) is the same idea. Parallel actors are the part we lack |
| LOCM / **ByteRL** (COG 2022) | One end-to-end policy owns draft *and* battle; MCTS ablated out as a waste of sample budget; per-card attribute vectors with ability-keyword bits | Our mulligan/live-set phases are still heuristic for both seats; ability tokens on hand cards are the documented gap |
| Hearthstone / **SabberStone AI** | Search-based, no neural net; terminal states short-circuit before weighted terms; board presence as a discrete term | Directly applicable to the Main leaf: our measured exact ties are a discrete-presence problem, not a gradient one |
| Bridge | Auction with hidden hands + declarer play as a POMDP | Structurally the closest cousin: hidden *distribution* over a known set, sequential public bids, planning under uncertainty |
| Hanabi / cooperative convention learning | Theory-of-mind opponent models | Less relevant (cooperative), but the "model what the other player believes" idea is what our opponent model lacks |

The consistent theme across all of them: the agents that got strong did it by
owning *all* decision phases with one learned policy and by giving the evaluator a
representation of hidden state, not by adding another hand-tuned term.

---

## 3. What our stack actually is (the one-paragraph version)

`v7` is a hand-tuned heuristic scorer. `v8` is the shipped default: an exact
one-turn Main DAG, exact live-set search (hypergeometric pass DP), the
continuation-aware Main-choice evaluator, the solver mulligan, and a calibrated
opponent score model. `v15` is the solver reference it is benchmarked against,
built from the same exact-search family with a 32-iteration CFR+ available for an
ablation-sized opponent matrix. `v18` is PIMC with fair determinizations
and common random numbers. `ISMCTS` exists in `engine/src/bot/ismcts.rs` but is
unmeasured and unused in training. The learning stack (`engine/src/bot/neural.rs`)
is an MLP policy/value net trained with PPO + GAE and potential-based shaping in a
self-play league, with auxiliary opponent-action prediction. There is no
equilibrium blueprint, no reach-weighted range, no counterfactual value function,
no exploitability metric, and no variance-reduced evaluation.

Measured strength anchors: v8 ~91% vs v7, v8 ~50.2% vs v15 (pooled, 95% CI
49.1-51.3), v15 61.5% vs v8 in earlier pools. Mirror games give P1 only 47.1%,
so ~50% is genuinely level. Every one of these is a paired arena number; none is an
exploitability number.

---

## 4. Gap table

Legend: **[HAVE]** used and load-bearing; **[PARTIAL]** exists but not load-bearing;
**[MISSING]** not in the stack; **[N/A]** does not transfer.

| # | Poker technique | What it buys | Our status | Evidence / location | Verdict |
|---|---|---|---|---|---|
| 1 | CFR / CFR+ on the full game | Equilibrium safety net | **[MISSING]** | 32-iter CFR+ only in an ablation (`live_game.rs:893`) | Not full-game. Use on small subgames. |
| 2 | Linear / Discounted CFR | Faster convergence | **[MISSING]** | - | Only relevant if we run CFR at all |
| 3 | MCCFR (external sampling) | CFR at scale | **[MISSING]** | - | Needed for any real CFR blueprint |
| 4 | Regret-matching+ | Stable regret updates | **[PARTIAL]** | CFR+ in `live_game.rs` | Keep |
| 5 | Information abstraction | Shrink private-state space | **[MISSING]** | belief is a sampled world, not buckets | Translate to belief buckets |
| 6 | Action abstraction + refinement | Shrink action space safely | **[PARTIAL]** | top-k pruning in `main_dag` | Add best-response refinement |
| 7 | Depth-limited solving (CFR-D) | Sound horizon value | **[PARTIAL]** | DAG + board-proxy leaf | Replace leaf with k policies / value net |
| 8 | Safe subgame solving | No exploitability increase | **[MISSING]** | DAG has no safety floor; measured regressions exist | Add an override floor |
| 9 | Continual re-solving (DeepStack) | Carry range + opponent CFVs | **[MISSING]** | - | Long-term core |
| 10 | Counterfactual value network | Accurate leaf per hand | **[MISSING]** | board proxy / macro DP only | Highest-value single item |
| 11 | ReBeL-style PBS search | Value-based imperfect-info search | **[MISSING]** | - | Long-term |
| 12 | Pluribus k-policy leaves | Robust vs opponent uncertainty | **[MISSING]** | single evaluator | Cheap to try |
| 13 | Opponent Bayesian posterior | Adapt from actions | **[PARTIAL]** | `belief.rs` priors, `V18_BAYES_DET` | Fit to actual policies |
| 14 | Restricted Nash / exploit dial | Equilibrium vs exploit | **[MISSING]** | - | Later |
| 15 | Archetype/population model | Exploit opponent clusters | **[PARTIAL]** | mirror-deck assumptions | Use 29k deck corpus |
| 16 | AIVAT evaluation | Several-fold cheaper experiments | **[MISSING]** | paired McNemar only | Do this first |
| 17 | Exploitability / best response | Opponent-independent metric | **[MISSING]** | win rates only | Do this on live matrices |
| 18 | Duplicate / paired deals | Cancel deal luck | **[HAVE]** | `bot_arena`, McNemar | Keep |
| 19 | Neural value + search (DeepStack/SoG) | Strong play with less search | **[PARTIAL]** | PPO net; `NetLeaf` failed | Retrain on search distribution |
| 20 | End-to-end RL (AlphaHoldem) | Avoid CFR entirely | **[PARTIAL]** | PPO self-play | Already the current road; compare to regret targets |
| 21 | Dynamic pruning of bad actions | Speed CFR | **[MISSING]** | - | Only with CFR |
| 22 | Vectorized / parallel CFR | Throughput | **[MISSING]** | `--jobs` is arena-only | Rust threads, small trees |
| 23 | Final-iteration play | Avoid averaged-strategy blunders | **[N/A]** | - | Not relevant now |
| 24 | Oracle guiding (Suphx, adjacent) | Train with hidden info, anneal | **[PARTIAL]** | documented in v10 design | Keep as training lever |
| 25 | Exact endgame solver | Perfect play where solvable | **[HAVE]** | live check DP, `exact_pass.rs` | Our differentiator |

---

## 5. Where the lessons transfer cleanly, need translation, or do not apply

**Transfer cleanly**

- **Paired evaluation + variance reduction.** Same statistical problem; AIVAT
  applies directly to a bot game with a value estimate.
- **Range-weighted reasoning.** Our determinization is a range with uniform weights;
  the fix is weighting by opponent reach probability.
- **Regret-based targets.** CFR regret is a better policy target than a PPO
  advantage when the game is adversarial and the signal is sparse.
- **Subgame decomposition.** We already decompose by turn; poker's re-solving theory
  tells us how to carry values across the boundary.
- **Abstraction as a measured pipeline.** Our top-k pruning should be validated by
  best-response gain, exactly as poker validates bet-size abstractions.

**Need translation**

- **Card abstraction -> belief abstraction.** Bucket public belief states (deck
  composition posterior, hand posterior) for the value net. Do not bucket card IDs.
- **Counterfactual values over 1,326 combos -> CFVs over private hand/deck
  hypotheses.** The vector is over our possible hands (and maybe their hands), which
  is larger but compresses via counts.
- **River endgame solving -> one-turn subgame solving.** Our "river" is the current
  turn's Main + live, with exact DP inside it.
- **Action abstraction -> candidate pruning.** Refine by measured best-response
  loss, not heuristic score.
- **Blueprint + real-time search -> self-play net + DAG/re-solve.** We already have
  the two halves; they are just not connected.

**Does not apply**

- Poker's hole-card bucketing (our cards are public once played; identity matters
  less than position/ability text).
- Million-hand human replay corpora (we have none; decklog recipes are the only
  human data).
- Bet-size abstraction machinery.
- Any compute plan at Pluribus/Libratus scale.

---

## 6. What has to be done

Ordered by (expected value x fit to this machine) / cost. Each item has a gate so it
can fail cleanly. Gates use the project's existing convention: paired arena, both
seats, held-out seeds, n >= 400 for screening, 800-2,000 for a rung.

### P0 - Decide the objective and freeze a baseline (1 day)

- Write down the target: "beat v15 by >= 3 pp on a 200-deck corpus" is a different
  project from "maximize robust strength vs unknown opponents". The poker lesson
  differs for each (exploit vs equilibrium).
- Re-pin v8 and v15 on the same 200-deck corpus with the current default and record
  gps. Every later claim is against this file.
- **Gate:** a reproducible baseline JSONL and a one-line target sentence.

### P1 - Evaluation uplift: variance reduction + exploitability proxy (2-4 days)

This is first because it makes every later item cheaper and more trustworthy.

1. **AIVAT-style control variate in `bot_arena`.** Use the root search value already
   computed at each decision as the per-decision baseline; accumulate
   `sum(actual - baseline)` corrections. The baseline must be a function of the
   public state and our policy, not of the sampled hidden world, or the estimator
   is biased - document the choice. Expected effect: if the baseline correlates
   0.5-0.7 with the outcome (our value probe measured AUC 0.76 in-distribution),
   the sample-size requirement drops several-fold.
2. **Exact best response for the live-set matrix.** The live-set game is small
   (our candidate sets x their possible sets). Compute an exact best response
   against a fixed opponent model and report exploitability of the current live
   policy. This is the first opponent-independent number in the project.
3. **An unsaturated ladder.** Round-robin v7/v8/v15/v18 plus the shipped default and
   report Elo with CIs. v8-vs-v7 at ~91% is saturated and hides changes.

- **Gates:** AIVAT estimate within 1 SE of the raw estimate on 10,000 existing games
  (unbiasedness check) and lower variance; exploitability computed for two decks;
  ladder reproducible.
- **Compute:** CPU only; existing arenas; hours.
- **Done 2026-12-22 (training-free): wired into `bot_arena`.** `--aivat` records
  each Main decision's static score for both seats, the outcome log carries
  `baseline_p1`/`baseline_p2`, and the paired report prints the raw vs adjusted
  effect with the fitted coefficient, correlation and variance ratio. Measured on
  100 paired games, `v8 vs v15`, candidate = `V8_MAIN_ONE_PLY=1`:

  | baseline used | rho | variance ratio | raw -> adjusted |
  |---|---|---|---|
  | P1 scores only | 0.185 | 0.97x | -0.0800 -> -0.1680 |
  | P1 - P2 advantage | **0.333** | **0.89x** | -0.0800 -> -0.2459 |

  The symmetric potential is the right one (11% variance removed rather than 3%),
  but rho = 0.33 is the ceiling of a score-sum baseline: it is in heuristic
  evaluation units, not win probability. A counterfactual-value baseline (P3)
  is what would make this a large win. Full suite 6,513 passed / 0 failed.

**P1.1 design note: which baseline is admissible.** AIVAT is a control variate, so
the baseline must be a function of the acting player's **information set** (public
state + our own hand), never of the hidden world. Our DAG root value is computed on
one sampled determinization, so using it raw would be biased: the action
distribution is measurable on the information set, but the baseline is not, and the
martingale-difference property breaks. Two admissible choices:

1. `evaluate_state` on `PublicObservation::from_state(gs, me)` - cheap, public-only;
2. the DAG value **averaged over K fair determinizations** - an estimate of the
   information-set value, at K times the cost.

The estimator is the terminal payoff minus the accumulated per-decision
differences `V(I, a) - sum_a pi(a|I) V(I, a)`, which has the same mean as the raw
payoff by construction. The second baseline is the one that should actually remove
variance, because it sees the same thing the bot sees; the first is the cheap
unbiasedness check.

### P2 - Reach-weighted range belief (3-5 days)

Current sampler: uniform pool with `MAX_COPIES = 4`. Poker's version: a range
weighted by the probability the opponent would have played their observed actions.

1. Represent the opponent's hidden state as a weighted particle set (hand + remaining
   deck composition). Start with the archetype prior from `tools/decklog` recipes
   (design doc step 2), then update weights by a **behaviour likelihood** fitted to
   actual league bots - not an idealized rational player.
2. In the DAG leaf, average values over particles weighted by reach probability.
   Re-run the `V16_DAG_WORLDS` experiment with weights; the uniform version was
   neutral at 3x cost, and the poker explanation is exactly the missing weights.
3. Gate the archetype posterior first: top-3 accuracy >= 80% by turn 3 on self-play
   games where the true deck is known (design doc step 2's own gate).

- **Gates:** posterior calibration (Brier) on held-out games; then paired strength
  vs v15 with reach-weighted worlds at k=2-4.
- **Compute:** CPU; particle counts 8-32; the leaf gets 2-4x more expensive, so run
  on 200 games per screen.

**P2 design note: what "reach-weighted" requires, and why it is not a one-line
change.** For a world `w` at a decision, the correct weight is

```
L(w)  ∝  P(w) · product over opponent decisions t of pi_opp(a_t | I_t(w))
```

`P(w)` is a decklist/archetype prior; the product is the opponent's reach. What
exists today: `determinization.rs` conditions on public information and samples
uniformly from an anonymous `MAX_COPIES = 4` pool; `belief.rs` has a calibrated
prior over scores but never updates on actions; `V18_BAYES_DET` is a one-step
hand weighting. What is missing is `pi_opp(a_t | I_t(w))`: the engine stores
movements and the current state, not a replayable decision history, and the
league bots are deterministic argmax, so a hard likelihood would be 0 or 1.

Three ways to get it, in increasing cost:

| Option | How | Honest limit |
|---|---|---|
| A. Offline decision log | Record `(public state, legal action scores, chosen action)` at every opponent decision in arena games; fit `pi_opp` as a temperature-softmax over those scores; weight worlds offline by recomputing the scores with the world's hidden cards substituted in | Needs a side log and a temperature fit; the public state snapshot is what makes it work without an undo/replay interface |
| B. Decklist prior only | Weight worlds by `P(w)` from the 29k-deck corpus | This is a belief prior, not reach; it cannot explain the opponent's choices |
| C. Current-turn one-step | Weight by the likelihood of the opponent's public commitments this turn | Partial reach; cheap, but the count reveals little about the hidden world |

Recommended order: A as the real experiment (with B as the prior inside it), C
only as a probe. The `V16_DAG_WORLDS` re-run must compare equal-k uniform vs
reach-weighted, because the uniform version measured neutral at 3x cost - the
claim under test is that the weights, not the extra worlds, are the missing
ingredient.

****Measured 2026-12-22: the offline world set cannot match the arena.** `RBWS`
world sets are written and read (8 worlds, header `RBWS`, round-trip and
weighted-average tests green), and `V16_DAG_WORLD_FILE` is wired into the DAG
with a turn/phase/acting-hand match gate. But a world set produced from a
`bot_replay` game never matches the arena's game: `bot_arena` derives its engine
seed from `game_seeds(--seed, game)` (splitmix), while `bot_replay` seeds the
engine RNG directly with `--seed`. Measured for `(--seed 2, game 1)`: arena
engine seed **3,579,653,688** vs replay seed **2**. Two debug arena runs with an
emitted world set therefore logged **0** `V16 world-file` hits. The world set has
to be emitted from inside the arena process (or the reach computed online);
otherwise a uniform-vs-weighted run would just be two identical runs, i.e. a
fake null.

**The in-arena design that follows from that.** A world set has to be produced
by a *persistent* particle filter inside `bot_arena`, not by an offline replay:

1. After the mulligans, sample K full worlds from the acting seat's first
   observation and keep them as `Vec<GameState>` with log-weights.
2. Every time the real game executes an action, execute the same action on each
   particle (public actions are legal in any consistent world); a particle on
   which it fails is dead and gets weight 0.
3. Before an opponent action, reweight each particle by the soft likelihood of
   that action under the particle's own pre-decision state, then resample when
   the ESS is low (systematic resampling).
4. At our decision, the weighted particle set is the reach-weighted range; it
   feeds `V16_DAG_WORLD_FILE` (or an in-memory equivalent).

That is the build that makes the uniform-vs-weighted screen meaningful. It is
not a one-line change: it needs a persistent world vector in the arena loop and
K executions per real action (K=8-16 is the affordable range on this laptop).

**Measured 2026-12-23: the separable-opponent retry is also a null.** The
standard poker weighting uses the OPPONENT's likelihood rather than our own,
and the existing probe already reports both seats separately on the corpus (89
decisions, 49 seat 0 / 40 seat 1, 32 particles):

| seat | loglik range | ESS | weights | calibrated |
|---|---|---|---|---|
| 0 (own policy) | [-221.401, -221.401] | 32.00/32 | [0.0312, 0.0312] | T=1024, heldout ESS 32.00/32 |
| 1 (opponent) | [-370.608, -351.162] | 1.12/32 | [0.0000, 0.9424] | T=128, heldout ESS 31.94/32 |

The opponent's likelihood IS separable where ours was exactly tied - but it
discriminates by collapsing onto one world (ESS 1.12), and after calibration
(T=128) the held-out ESS is back to ~uniform (31.94/32). The separability is
overconfidence, not information, so weighting by the opponent's likelihood does
not rescue P2 either.

**Measured 2026-12-23: the in-arena filter is built, but it emits uniform
weights.** `V16_REACH_EMIT` already exists in `bot_arena::play_game` with
`V16_REACH_AT`, `V16_REACH_PARTICLES` and `V16_REACH_SEAT`: a persistent
`ReachTracker`, per-opponent-action likelihood updates, systematic resampling on
ESS collapse, and `write_world_set` at the chosen Main decision. What it emits
today is uniform: ESS was exactly k on every configuration tried -

| decision | particles | ESS at emission |
|---|---|---|
| 3 | 8 | 8.00 |
| 12 | 8 | 8.00 |
| 12 | 32 | 32.00 |

The tracker resamples whenever the ESS collapses, and the likelihoods are too
tied to survive, so the weights at the next emission are uniform again. Running
the equal-k uniform-vs-weighted `V16_DAG_WORLD_FILE` screen on these files would
be exactly the fake null the design note warns about, so it was not run. The
in-arena hook is no longer the blocker; the non-separable likelihood is, and it
is the same finding as the offline probe.

**Measured 2026-12-23 (final for P2): every in-arena update ties, for both
seats.** The filter was generalized to the documented design - it now updates on
BOTH seats' Main decisions (before, only the target seat's own actions), with
worlds anchored on the target seat's known hand, and a permanent
`V16_REACH_UPDATE` diagnostic prints the pre-resample ESS. Over a full game
(19+ updates, actors 0 and 1): pre-resample ESS **exactly 8.00/8 on every
update**, **0 resamples**. `world_action_scores(..., PolicyModel::V8Static)` does
not read the hidden cards that the worlds disagree on, so the likelihood is
world-blind by construction - no temperature, particle count or seat choice can
separate worlds. The equal-k uniform-vs-weighted screen therefore cannot be run
meaningfully, and P2 closes with a mechanism: the weighting signal does not
exist in the current policy model, not that the filter is missing.

**Ready-to-apply hook (all callees are public and tested as of 2026-12-22).**
In `bot_arena::play_game`, behind `V16_REACH_EMIT=<path>`:

```rust
// once, at the first decision of the target seat:
let mut tracker = ReachTracker::new(k, base_seed);
// at every decision of that seat, after the action is chosen:
let mut ll = vec![0.0; k];
for slot in 0..k {
    rng::seed(mix(tracker.stream_seeds()[slot], decision));
    let world = sampler.sample(&obs);
    if let Some(scores) =
        world_action_scores(&world, &actions, me, PolicyModel::V8Static, db)
    {
        ll[slot] = softmax_likelihood(&scores, chosen, T).max(1e-12).ln();
    }
}
tracker.update(&ll);              // resamples when ESS < k/2
// at the first matching Main decision:
let weights = tracker.weights();
let worlds: Vec<WeightedWorld> = tracker
    .stream_seeds()
    .iter()
    .zip(&weights)
    .map(|(&s, &w)| WeightedWorld { state: sample_world(&obs, &sampler, s), weight: w })
    .collect();
write_world_set(Path::new(path), &worlds)?;
```

Then the two arms are exactly:

```powershell
V16_DAG_WORLD_FILE=worlds.rbws V16_DAG_WORLD_UNIFORM=1 bot_arena v8 v15 10 10003 --games 200 --seed 2 --jobs 4 --outcomes uniform.jsonl
V16_DAG_WORLD_FILE=worlds.rbws bot_arena v8 v15 10 10003 --games 200 --seed 2 --jobs 4 --outcomes weighted.jsonl --vs uniform.jsonl
```

Expected read, from the measured ESS: the weighted arm will be close to a
single-world average, so the paired result should be neutral or worse than
uniform at small k. A positive result would be the surprise worth chasing.

**Screen mechanics (planned).** The DAG must evaluate the *same* k worlds in
both arms or the comparison is just another sampler-noise measurement. So:
(1) a producer emits a world set - k determinized root states plus their
normalized reach weights - from one logged decision; (2) `main_dag` grows a
`V16_DAG_WORLD_FILE` path that evaluates those states instead of sampling fresh
ones, with `V16_DAG_WORLD_UNIFORM=1` overriding the weights to uniform; (3) the
paired screen runs both arms on the same seeds. The ESS printed by
`reach_probe` is the go/no-go: if it is near 1, reach weighting collapses onto
one world and the screen would be noise, so it should not be run.

**Done 2026-12-22 (training-free): the decision-log and likelihood half of A.**
`engine/src/bot/reach.rs` writes and reads a versioned binary log of the acting
seat's `PublicObservation`, the legal actions and the chosen index (`RBDL` v3;
`bot_replay --dump-states PATH` produces one), and accumulates per-particle
log-likelihoods by re-scoring each decision in determinized worlds
(`reach_log_likelihoods`). `reach_probe` reports the resulting weights and their
effective sample size. Verified end to end: one real game wrote **89 decisions
(seat0 49, seat1 40) / 395,914 bytes**, header `RBDL v3`.

**Measured 2026-12-22, the go/no-go number: reach weighting is not usable yet.**
`reach_probe` on that log, 8 particles:

| temperature | seat 0 ESS | seat 1 ESS | seat 1 weight range |
|---|---|---|---|
| 0.25 | 8.00 / 8 | **1.02 / 8** | [0.0000, 0.9911] |
| 1.0 | 8.00 / 8 | **1.03 / 8** | [0.0000, 0.9837] |
| 2.0 | 8.00 / 8 | **2.02 / 8** | [0.0000, 0.6667] |

More particles do not help: at `T = 1.0`, seat 1's ESS is **1.07 / 32** and
**1.00 / 128**. The collapse is therefore not an under-sampling artifact - the
per-decision likelihood is so small (~-8 nats per decision even for the best
particle) that the product is dominated by whichever particle fits slightly
better. The opponent model is misspecified for the opponent, which is the same
lesson as the two earlier negative arms.

**Temperature calibration makes it worse, not better.** Fitting `T` on
even-indexed decisions and reading odd ones, the best temperature runs to the
edge of a wide grid (`T = 64`) for both seats. At that point the held-out
weights are essentially uniform (seat 1 ESS **7.96 / 8**) but the held-out
mixture log-likelihood is still **-6.72 nats per decision**: the optimizer is
not finding a sharp calibrated model, it is flattening a misspecified one to
uniform. A high ESS obtained that way is trivial - reach weighting would be a
no-op - so the weighted `V16_DAG_WORLDS` screen is still not worth running. The
likelihood has to come from the opponent's own policy (v15's solver for v15),
not from v8's scores.

**Screen run 2026-12-22: null by construction, move to P3.** The full chain now
works (arena-side decision capture, offline `RBWS`, DAG gate hit
`worlds=8 uniform=false`, paired `--vs`), but the emitted weights were uniform
(ESS 8, [0.125, 0.125]), so the two arms were bit-identical:

```
DISCORDANT: baseline-only 0 | candidate-only 0
exact McNemar two-sided p = 1.00000
paired win rate P1: 47.0% -> 47.0%  (+0.00 pp)
```

The P2 question is unanswered, and the evidence says reweighting particles is
the wrong place to keep spending: the score-based likelihood does not separate
worlds. The next rung is P3 - a counterfactual value function for the DAG
leaf - which fixes the measured flatness directly instead of trying to weight
around it.

**Own-policy likelihood measured 2026-12-22: not separable on this corpus.**
The v15 leaf model exists (`PolicyModel::V15Leaf`: execute every legal action in
the world, price it with `evaluate_end_of_main`) and can be calibrated per
model. Across four logged games (89 / 110 / 130 / 135 decisions) and a wide
temperature grid (0.05 ... 1024), the result is consistent:

- the best temperature always runs to the grid edge (1024 for the v15 seat),
  i.e. calibration wants to flatten the model to uniform;
- on the seed-2 log, 14 Main decisions for seat 0 and 12 for seat 1, of which
  only **4 each** are separable (neither model floors the chosen action), and
  every separable pair is an exact **tie at 0.0** - the chosen action has
  probability 1 because it is the only finite option.

So the action sets are dominated by `-inf` (unplayable) entries and single
finite options; there is no decision in the corpus where both models price two
real alternatives differently. The comparison cannot distinguish the models,
and a weighted `V16_DAG_WORLDS` average built on these weights would be a no-op.
Reaching a separable likelihood needs decisions with several finite options -
a different corpus or a behaviour-fitted policy, not another temperature.

Two readings, both important:

1. **Seat 0 is exactly uniform (ESS = 8)**: v8's scores for its own decisions do
   not depend on the opponent's hidden cards at all in this game. That is
   direct evidence for why `V16_DAG_WORLDS` measured neutral - there was nothing
   for extra worlds to average.
2. **Seat 1 collapses to one world (ESS ~1 of 8)**: after ~40 observations the
   particle weights concentrate, which is the expected degeneracy of
   importance-weighted samples without resampling. Raising the temperature does
   not fix it. This is the poker lesson in its deeper form: raw particle
   reweighting is the wrong mechanism; range-based *re-solving* with
   counterfactual values (CFR-D / ReBeL) is the mechanism that avoids explicit
   particle weights. The weighted `V16_DAG_WORLDS` screen should not be run
   until that is built - with ESS ~1 it would compare one world against itself.

### P3 - Counterfactual value function for the leaf (1-2 weeks)

This is the single highest-value item and the direct answer to the measured
flatness.

1. Define the target: for a public state and each of our private hand/deck
   hypotheses, the counterfactual value (expected outcome if we hold that hand and
   both players follow the current policy). Generate targets from exact one-turn
   DAG solves and from arena outcomes with reach weighting.
2. Train a small net (<= 2M params) on public-state encoding + private hypothesis
   embedding. Input must be public-only plus the hypothesis, or the value is
   cheating. Reuse `PolicyNet` infrastructure or add a head.
3. Plug it into the DAG leaf in place of the board proxy. Keep the board proxy as a
   fallback and the macro DP as a sanity check.
4. Retrain on the search's own distribution after each change (the `NetLeaf`
   post-mortem).

- **Gates:** leaf calibration (Brier / AUC) on held-out decisions; paired strength
  vs v15 at n >= 800; the flat-margin share (currently 58% < 0.05) must drop
  measurably - that is the mechanism check, not just the win rate.
- **Compute:** training a 1-2M net on a few hundred thousand leaves is minutes per
  epoch on the 3050 Ti; data generation is the cost (exact DAG solves at ~2-4 gps
  whole-game equivalent, so run in background for hours).
- **Done 2026-12-22 (the first measured rung):** `RBVT` target capture, a linear
  value head over 32 public features (held-out MSE **0.16173** vs 0.94385 global
  mean), a persisted checkpoint, and `V16_VALUE_HEAD` / `V16_VALUE_HEAD_ONLY` in
  `main_dag`. **Retrained on four games (731 targets, 366/365 split): held-out
  MSE 0.22348 vs per-action baseline 0.82354 (3.7x better).** The absolute MSE
  rose against the single-game split, but the splits are different games - the
  honest read is "still a strong head, 3.7x over baseline", not a regression. Paired arena, 200 games, seed 11, default vs head-only:
  **59.5% -> 51.0% (-8.50 pp)**, discordant 52 vs 35, exact McNemar
  **p = 0.08569**; AIVAT CV **rho 0.400**, variance **0.84x**. The head is a
  distillation and loses strength, as expected - it is not yet a leaf
  replacement, which is the next rung.
- **Prior/pruner arm measured 2026-12-22: NEUTRAL.** `V16_VALUE_HEAD_PRIOR=1`
  only reorders the root actions (the action set and exact DAG values are
  unchanged), 200 paired games, seed 11: **59.5% -> 60.0% (+0.50 pp)**,
  discordant 4 vs 5, exact McNemar **p = 1.00000**; AIVAT CV `rho = 0.066`,
  variance 1.00x. Reordering barely reaches the decision: the DAG prices every
  root anyway, so order only matters for near-ties and early exit. A real
  pruner (drop roots) would change that, but it trades exactness for speed and
  needs its own safety measurement.
- **Pruner arm `V16_VALUE_HEAD_TOP=2` measured 2026-12-22: strength-neutral,
  speed NOT reproduced.** Keep the head's top-2 roots plus Pass. At n=200
  (seed 11) and again at **n=800 (seed 21)** the arms are **outcome-identical**:
  59.5% -> 59.5% and **47.9% -> 47.9%**, **0 discordant pairs**, exact McNemar
  **p = 1.00000**. The first 200-game run looked **1.43x faster** (43.4 s vs
  30.2 s), but the 800-game pair ran at **6.3 vs 6.2 games/s** - no speed gain.
  Per the project's own rule, a single unpaired wall-clock is not a speed
  claim: the 1.43x was load noise. What 1,000 paired games do establish is that
  pruning to the head's top-2 + Pass never changed an outcome; it is safe, not
  yet useful. Any speed claim needs interleaved timing.
- **Interleaved timing, 2026-12-23: no speed gain.** Six alternating 100-game
  blocks (identical games each block, order flipped per block): per-block
  base/pruner ratios 1.197, 0.876, 1.315, 1.090, 0.934, 0.973 - total
  **58.6 s -> 54.6 s, 1.072x**, and without the cold first block **1.03x**.
  Block-to-block spread swamps the effect, so the honest read is **~1.0x**.
  That is expected in hindsight: the pruner narrows only the root set, while the
  DAG's cost is dominated by per-world leaf evaluation, which pruning does not
  touch. The pruner is strength-neutral and speed-neutral.
- **Leaf-term arm `V16_VALUE_HEAD_LEAF=0.1` measured 2026-12-22: directionally
  positive, not significant.** The retrained head is blended into the leaf
  (root and child leaves priced consistently), 200 paired games, seed 21:
  **45.0% -> 50.0% (+5.00 pp)**, discordant 17 vs 27, exact McNemar
  **p = 0.17417**; AIVAT CV `rho = 0.239`, variance **0.94x**. This is the first
  arm in the P3 line with a positive strength direction, but n=200 cannot call
  it - the confirming run needs n >= 800, and the leaf term's weight should be
  swept rather than fixed at 0.1.
- **n=800 sweep (seed 21, same 800-game baseline) did NOT confirm it:**

  | weight | paired win rate | delta | discordant | McNemar p | AIVAT rho | variance |
  |---|---|---|---|---|---|---|
  | 0.05 | 47.9% -> 49.1% | +1.25 pp | 63 / 73 | 0.44038 | 0.233 | 0.95x |
  | 0.10 | 47.9% -> 49.2% | +1.38 pp | 93 / 104 | 0.47627 | 0.258 | 0.93x |
  | 0.20 | 47.9% -> 48.4% | +0.50 pp | 137 / 141 | 0.85725 | 0.365 | 0.87x |

  The n=200 +5.00 pp was noise. The honest estimate is about **+1 pp, not
  significant**, with the best weight near 0.1; 0.2 is weaker, so the term does
  not scale. The leaf term is a measured maybe, not a win.
- **n=2000 resolution (seed 101, weight 0.1): NULL.** Even the best weight does
  not reproduce: **49.5% -> 48.4% (-1.05 pp)**, discordant 275 / 254, exact
  McNemar **p = 0.38456**, AIVAT `rho` 0.257, variance 0.93x. With ~530
  discordant pairs this run resolves roughly ±2 pp at 95%, so the pooled
  best estimate is about **0 pp**: the leaf term neither helps nor clearly
  hurts. The earlier positive signs were noise from small n.

### P4 - CFR where the game is genuinely adversarial (1 week)

Do not CFR the whole game. CFR the small matrices where mixing matters and the
opponent is uncertain:

1. **Live-set matrix with the real opponent mixture** (not a fixed prior): CFR+
   with 1,000+ iterations is trivial on a 5x5 to 10x10 matrix. The earlier negative
   `V15_FA` result was one fixed model; re-run with the P2 posterior.
2. **Choice prompts with option indices** (`ChoiceOption`, `ChoiceSelect`): these
   are small simultaneous-ish decisions where a mixed strategy is meaningful. Use
   the existing `choice_eval` rollouts to build the payoff matrix and regret-match
   over options.
3. **Mulligan**: a small matrix with a known deal distribution.
4. **RPS**: not CFR-able meaningfully (pure chance), but a stochastic tie-break is
   already the correct fix.

- **Gates:** exploitability of the live policy drops vs the fixed-prior policy;
  paired strength vs v15.
- **Compute:** negligible per decision (thousands of iterations on tiny matrices);
  the cost is building the payoff matrices from rollouts.
- **Done 2026-12-22 (training-free):** `engine/src/bot/solver/matrix_game.rs`
  implements exact best responses, Nash gap/exploitability and CFR+, pinned by
  8 tests in `engine/tests/unit_tests/matrix_game_tests.rs`. The live-set CFR
  now logs its gap, and `v8_live::commitment_game` (the one genuinely
  simultaneous commitment) uses CFR+ instead of 24 rounds of fictitious play.
  Measured live gap: max 0.0017 over 22 solves in one real game.
- **Measured 2026-12-22, chosen-action exploitability:** the new read logs the
  action actually chosen, not just the CFR average. Over the same 22 solves the
  pick was **maximin-safe every time** (`safety_gap = 0`), while the opponent
  model valued it **0.019-0.276 above the safe floor** (`optimism`). So the
  commitment decision rests on the belief for up to ~0.28 of payoff on a ~1.4
  scale - the concrete quantity a better range model has to earn back.

### P5 - Regret-based policy targets instead of pure PPO (2-3 weeks)

The poker lineage says policy-gradient on sparse terminal reward is the slow path;
regret targets are the fast path in zero-sum games.

1. Use the exact one-turn DAG as a **teacher**: for each root action, its DAG value
   is a counterfactual value. Convert to regrets against the root value and
   regret-match to get a target distribution (this is expert iteration with a
   game-theoretic teacher).
2. Train the policy head by cross-entropy to that target on states visited by the
   current policy; train the value head on the DAG leaf values.
3. Keep PPO as the comparison arm. If regret targets win, this is the new training
   loop.

- **Gates:** BC holdout accuracy >= 65% (the v10 doc's own gate, vs the 53%
  ceiling), then >= 55% vs v7 and > 50% vs v15 within a fixed step budget.
- **Compute:** the DAG teacher runs at a few games/s; a 100k-state dataset is hours
  in the background. Training is minutes per epoch on 4 GB.

**Status 2026-12-22/23 - pipeline done end to end, gate measured, not yet significant.**
`RBVT` v2 records carry a `decision_id`; `group_value_targets` +
`policy_target_for_decision` turn each decision's DAG root values into a
regret-matched target; `LinearPolicyHead` is trained by full-batch cross-entropy
and persisted; `V16_POLICY_HEAD` / `V16_POLICY_HEAD_ONLY` gate it in `main_dag`.

- Corpus: 4 games, **29 decisions** (15 train / 14 eval). Eval CE 3.15062 vs
  uniform 3.15973, argmax accuracy 0.000 - the corpus is far too small for a
  32-feature softmax, so the head is weak by construction.
- Paired arena vs the default DAG (`--aivat`, v8-vs-v15, identical seeds):

  | seed | n | paired win rate | delta | discordant | McNemar p | AIVAT rho | variance |
  |---|---|---|---|---|---|---|---|
  | 31 | 400 | 45.8% -> 50.8% | +5.00 pp | 87 / 107 | 0.17237 | 0.431 | 0.81x |
  | 41 | 800 | 47.5% -> 50.0% | +2.50 pp | 179 / 199 | 0.32845 | 0.420 | 0.82x |

  Both runs are positive and neither is significant; the effect halved with n, so
  the honest estimate is **~+2-3 pp, unproven**. Unlike the value head (-8.50 pp),
  the regret-target policy was never worse than the DAG in these runs.
- The binding constraint is data, not the method: 29 decisions is nothing. A
  100k-decision corpus is the documented next cost (hours of background DAG
  solves), after which the same gate decides whether regret targets beat PPO.

**Follow-up 2026-12-23 - semantic action features, and a hard arm failure.**
`RBVT` v3 stores the real encoded action type per record, and the policy head now
uses its own 40-dim feature space (25 action-type one-hots + board scalars;
`value_features` is untouched so value-head checkpoints stay valid).

- Corpus: 40 games, **1,046 decisions** (523/523). Eval CE **1.85188** vs uniform
  1.87334, argmax accuracy **32.3%** - statistically indistinguishable from the
  bucket-hash head (1.85247 / 32.1%). The ceiling is card identity within an
  action type, not the type encoding.
- **The head-only arm FAILED the gate:** on seed 41 it stalled **20/20 games**
  (`stuck/iteration-cap ends=20`, ~4.7 s/game vs 0.5 s normal), so the 800-game
  run was stopped. The v2 bucket head had zero stalls in 1,200 games.
- Mechanism, from `RUST_LOG=debug` captures: p2's LiveStart abilities for lives
  in the success live zone are re-scanned and re-enqueued on state changes
  during Main, each failing its `during_live` phase gate. **Attribution run
  (same seed, default bot): this is general search cost, not an arm-specific
  bug** - a normal game logs 317k debug lines with 6,936
  `LIVE_START_SCAN_ONE` enqueues; the head game logs 827k / 28,934 (~4x), because
  its long games keep more lives in the success zone across more state changes.
  The arena iteration cap ends such games; there is no corrupt state and no
  proven infinite loop, so no engine fix is warranted on this evidence. The
  policy arm is rejected as a gate candidate until it plays reasonable games.
- Net: the head is a verified distillation with a small unproven game edge (v2)
  and a pathological arm (v3). It is not a win, and more feature engineering on
  the same linear form is not the next best spend.

**v4 head (card cost in the features), measured 2026-12-23.** `RBVT` v4 stores
the printed cost of the card each root action plays, and the policy features add
two cost slots to the 25 type one-hots. Retrained on the 40-game corpus (1,046
decisions): eval CE **1.76660** (type-only 1.85247), argmax accuracy **37.5%**
(type-only 32.1%) - card identity really was part of the ceiling. But the paired
arena gate, 400 games, seed 71, `--aivat`, against the fixed v15 seat baseline:
**50.0% -> 46.5% (-3.50 pp)**, discordant 106/92, exact McNemar
**p = 0.35559**, AIVAT `rho` 0.351, variance 0.88x, **0 stalled games** (the v3
stall did not recur). Better supervised fit did not become better play: the head
line has no confirmed strength win at any feature version.

### P6 - k-policy leaves and opponent mixtures (1 week)

1. At DAG leaves, let the opponent choose among k continuation policies (the
   league's styles: aggressive, control, live-hoarding, mirror-v8, mirror-v15).
2. Solve the leaf as a small matrix (max over their policy choice, min over ours) or
   take the worst case, Pluribus-style.
3. Compare with the single calibrated model.

- **Gate:** paired strength vs v15, especially on non-mirror decks where opponent
  style actually differs.
- **Compute:** k times the leaf cost; start at k=3-4.

**Status 2026-12-23 - closed at the commitment node by measurement.** The only
genuinely simultaneous decision in the game (the live-set commitment) already
has the k-response matrix solve: `v8_live::commitment_game` prices our
candidates against the opponent's visible-count responses and solves it with
CFR+, and `v8cg` (`BotKind::V8Commit`) is exactly that at full trust. Fresh
single-variable measurement on the current rung, 400 paired games, seed 81,
`--aivat`, baseline `v8` vs `v8`:

| arm | P1-P2 | P1 win rate | delta | discordant | McNemar p |
|---|---|---|---|---|---|
| v8 (mirror) | 191-209 | 47.8% | - | - | - |
| v8cg vs v8 | 45-355 | 11.2% | **-36.50 pp** | 151 / 5 | ~0 |
| v8cg vs v8, margin guard | 40-360 | 10.0% | **-37.75 pp** | 155 / 4 | ~0 |

**A significant regression**, not a null. A follow-up diagnosis added a permanent
`commitment pick` debug line (shipped vs equilibrium index, both payoffs,
margin) and unified the override rule: the old `w >= 1.0` branch overrode on ANY
positive margin, including a measured **5e-6 float-noise** override; now every
weight needs `margin * w > 1/3` of a placement. That guard did NOT rescue the
arm - the harmful overrides are large-margin ones (e.g. shipped payoff 0.0 vs
equilibrium 0.333), i.e. the commitment matrix's opponent model is the defect,
which is exactly the family `docs/archive/BOT_GAP_ANALYSIS.md` already closed.
`v8cg` is therefore rejected as a ladder candidate; nothing shipped selects it
(`commit_game` defaults to 0).

**Headroom probe 2026-12-23 (`vbr15` oracle): the k-opponent axis at the live
node has almost no room.** Before building a `V16_K_OPP` worst-case arm over
opponent models, the ceiling was measured: `v15`'s live solver with an
**omniscient** opponent model (`vbr15`, which cheats by reading the opponent's
hidden live set - an upper bound no legal k-model can beat) against plain
`v15`. Paired, 400 games, seed 71, `--aivat`: **48.2% -> 51.8% (+3.50 pp)**,
discordant 50/64, exact McNemar **p = 0.22323**, AIVAT `rho` 0.250, variance
0.94x. Even perfect knowledge of the opponent's continuation is not significant
at this n, so a worst case over *plausible* policies is bounded below that.
That is why no `V16_K_OPP` arm was built: its best case is an illegal oracle
worth ~+3.5 pp unproven, and the probe was going to be the arm's first
measurement anyway.

**Design trace (if that axis is ever revisited):** the only place an opponent
policy enters the Main-phase next-turn eval is `live_solver::solve_live_set`,
which builds exactly one `OppModel` (`build_calibrated_opp_model`, lines
1086/1097) and threads it through `MacroValueTable` and the candidate
projection. A k-opponent worst case means parameterizing that whole solve and
taking the minimum over {calibrated, omniscient} - a large refactor whose best
case is the +3.50 pp oracle above. That is the measured reason it is not worth
building.

### P7 - League and meta-game (ongoing, cheap)

- Add best-response exploiter snapshots to the league; weight opponents by
  optimistic smooth fictitious play instead of a fixed 0.90/0.05/0.05 mix.
- Keep a frozen copy of each shipped rung as an evaluation anchor.

- **Gate:** the ladder (P1.3) shows no rung collapses against an exploiter.

**Status 2026-12-23:** the weighting solver is done and tested -
`matrix_game::solve_osfp` (softmax responses to the opponent's average
strategy, one-step payoff extrapolation, average strategies out, `nash_gap`
always reported so convergence is never assumed). Tests cover matching pennies
(where plain fictitious play cycles), elimination of a strictly dominated
action, and degenerate/deterministic shapes. **Arena wiring now exists:**
`bot_arena --mix kind=weight,...` replaces the p2 seat per game via
`registry::weighted_kind_pick` (deterministic in game index, seed and seat, so
paired runs still join game-for-game; tested for zero weights, unusable mixes
and 50/50 - 75/25 aggregate shares). Verified end to end on identical seeds:
`--mix v15=1` is byte-identical to the plain `v15` seat, `--mix v8=1` differs,
and a 50/50 mix differs from both. What remains is the actual meta-game
measurement: a round-robin payoff matrix from paired runs, OSFP weights over it,
and a paired `--aivat` gate of the weighted mix against the fixed seat.

**Measured 2026-12-23 (the meta-game rung).** Round-robin over {v8, v11, v15},
200 paired games per matchup, seed 61, wins minus losses as win rate - 0.5
(the matrix came out exactly antisymmetric, as both-seats zero-sum runs must):

| matchup | P1-P2 | win rate |
|---|---|---|
| v8 vs v15 | 92-108 | 46.0% |
| v8 vs v11 | 116-84 | 58.0% |
| v11 vs v15 | 77-123 | 38.5% |

`solve_osfp` over that matrix (via `reach_probe --osfp`) gives
**v8 0.340, v11 0.157, v15 0.503** with Nash gap 0.063 (row = col, the symmetric
equilibrium of an antisymmetric game). Paired `--aivat` gate of v8 against the
OSFP mix vs the fixed v15 seat, 400 games, seed 71: **50.0% -> 50.0%
(+0.00 pp)**, discordant 35/35, exact McNemar **p = 1.00000**, AIVAT `rho` 0.242,
variance 0.94x. The weighted league is calibration-equivalent to the fixed seat
for this matchup: the weights are now derived rather than hand-picked, but they
do not change the measured strength. A mix only earns its keep on a wider
league where members differ a lot.

**Widened league {v7, v8, v11, v15}, measured 2026-12-23** (150 paired games per
matchup, seed 91; v18 excluded on purpose - its PIMC rollouts are orders slower
and the run would not stay time-boxed). Win rates for the first-named seat:
v7 8.7% vs v8, 16.0% vs v11, 7.3% vs v15; v8 52.0% vs v11, 51.3% vs v15;
v11 46.7% vs v15. The matrix is again exactly antisymmetric, and `solve_osfp`
now gives **v7 0.006, v8 0.370, v11 0.275, v15 0.349** with Nash gap 0.0255
(tighter than the 3-member solve). The paired gate of the weighted mix against
the same fixed-seat baseline, 400 games, seed 71: **50.0% -> 48.8%
(-1.25 pp)**, discordant 47/42, exact McNemar **p = 0.67181**, AIVAT `rho` 0.275,
variance 0.92x. Neutral again - heterogeneous members do not make the weighting
change the measured strength either.

**Five-member league with v18, measured 2026-12-23.** v18 is the slow member
(~10 s/game vs ~0.15 s for the others), so its rows are small-n and seat-fixed
(v18 as P1): 40 games each vs v7/v8/v11 and 12 games vs v15.

| v18 vs | record | net payoff |
|---|---|---|
| v7 | 36-2-2 | +0.85 |
| v8 | 22-18 | +0.10 |
| v11 | 32-8 | +0.60 |
| v15 | 5-5-2 | 0.00 |

With the four 150-game rows from above, `solve_osfp` gives **v7 0.001,
v8 0.215, v11 0.019, v15 0.316, v18 0.450** (Nash gap 0.0667) - v18 takes the
largest share on the measured payoffs. The paired gate is bounded at 40 games
per arm because v18's share makes each game ~5 s: **60.0% -> 52.5%
(-7.50 pp)**, discordant 4/1, exact McNemar **p = 0.375**, AIVAT `rho` -0.136,
variance 0.98x. Underpowered and directionally negative; it does not confirm
v18's matrix strength in the mix, and the v18 rows themselves carry ±8-16 pp
noise at n=40/12. The matrix weights are the informative output here; the gate
is a smoke test, not a verdict. A well-powered v18-heavy gate is not affordable
on this machine: v18 runs at 0.1 games/s, so at the 0.450 share each paired game
costs ~4.8 s and n = 800 is ~64 minutes per arm.

**v18 vs v15 confirmation, 2026-12-23 (40 games, both seats, seed 111,
`--aivat`, paired against a `v15` mirror): NOT confirmed.** v18 won 22-18
(55.0%) with 0 stalls; the paired report gives **+17.50 pp** (baseline mirror
37.5% -> 55.0%), discordant 3/10, exact McNemar **p = 0.09229**, AIVAT `rho`
0.248, variance 0.94x. The raw 55% is within noise of 50%, and the +17.5 pp
rides a 40-game mirror baseline that is itself 37.5% (the mirror is not
symmetric at this n). So the small-n v18 rows beat the *weaker* members but do
not show v18 beating v15; and at 0.1 games/s v18 is ~20x slower than v15, so
even a real +5 pp would need to justify that cost.

**v18 vs v15, n = 100 (2026-12-23, seed 121, paired, `--aivat`): still not
significant.** v18 won **57-40-3** (3 stall/iteration-cap ends and 3 timeouts in
its arm), paired **+9.00 pp** (baseline 50.0% -> 59.0%), discordant 8/17, exact
McNemar **p = 0.10775**, AIVAT `rho` 0.349, variance 0.88x. Pooling every
v18-vs-v15 sample (12 + 40 + 100 = 152 games): 84 wins, 63 losses, 5 draws -
about **57% of decided games, two-sided p ~ 0.08**. The signal is consistently
positive and consistently unproven, at ~20x the cost per game. This closes the
P-line as a measured null: no model-based or opponent-model arm has produced a
significant strength win, and the best remaining one (v18) is unconfirmed and
expensive.

**v18 vs v15, n = 150 (2026-12-23, seed 131, paired, `--aivat`): paired delta
exactly zero.** v18 won **86-59-5** (5 stall ends, 5 timeouts), but the `v15`
mirror baseline at this seed is itself **58.0%**, and the paired report is
**58.0% -> 58.0% (+0.00 pp)**, discordant 19/19, exact McNemar **p = 1.00000**.
Pooling ALL v18-vs-v15 games (12+40+100+150 = 302, 10 draws): raw **170-122 =
58.2% of decided games, binomial p ~ 0.005**; the pooled mirror baseline is
**152/290 = 52.4%** (p = 0.41 vs 50%). So the raw edge is nominally significant
but the seat baseline is not 50%, and the seat-adjusted edge is ~+5.8 pp with a
wide interval - consistent with anything from 0 to +8 pp. Final verdict: v18 is
**probably stronger** than v15 and **not proven stronger**, at ~20x cost per
game. The P-line is a measured null in the sense that matters: no arm has a
reliable, confirmed win.

**De-confounded v18, 2026-12-23 (seed 141, `ARENA_ATTACKER_ORDER=random`, 40
games, paired): v18 is NOT stronger than v15.** With attacker order randomized
the mirror baseline is 47.5% (≈50%, as symmetry requires), and v18 went
**19-21 (47.5%)**, paired **+0.00 pp**, discordant 5/5, exact McNemar
**p = 1.00000**. The earlier raw 58% pooled rate was contaminated by the
deterministic attacker-order rule. v18 is closed: no strength edge over v15
demonstrated, at ~20x cost. The 5-member OSFP weights above (v18 0.450) are
also contaminated by the same non-randomized v18 rows and should not be used
as a league mix; the maintained league artifact is the 4-member mix measured
without v18: `--mix v7=0.0064,v8=0.3698,v11=0.2749,v15=0.3489`.

**De-confounded confirmation, n = 150 (seed 151): still null.** Mirror 49.3%,
v18 **77-69-4**, paired **+3.33 pp**, discordant 15/20, exact McNemar
**p = 0.49956**, AIVAT `rho` 0.207, variance 0.96x (4 stall ends, 4 timeouts).
Together with the n=40 de-confounded run (+0.00 pp) the clean estimate is
**~+1-3 pp, unproven**, at ~20x the per-game cost. v18 is closed for good: it is
not a reliable strength win.

### Consolidated verdict (2026-12-23)

Every model-based arm has now been measured against the board-proxy DAG on
paired seeds with `--aivat`; none shows a reliable win.

| item | what was built | measured result |
|---|---|---|
| P0 baseline | arena, AIVAT reporting, outcome logs | infrastructure only |
| P1 evaluation | AIVAT control variate in `bot_arena`; exploitability/Nash-gap diagnostics | AIVAT `rho` 0.24-0.43 across arms (variance 0.81-0.94x); live CFR max Nash gap 0.0017 over 22 solves |
| P2 reach weighting | `RBDL` log, per-particle ESS, calibration, `ReachTracker`, `RBWS` world sets | **null by construction**: ESS stayed ~1 at 8/32/128 particles; own-policy likelihood not separable (4 of 12/14 Main decisions, all exact ties); weighted screen 47.0% -> 47.0%, 0 discordant, McNemar p = 1.000 |
| P3 value head | `RBVT` targets, 32-feature linear head, checkpoint, prior/pruner/leaf arms | held-out MSE **0.22348** vs 0.82354 baseline (731 targets); standalone **-8.50 pp** (p = 0.086); prior +0.50 pp (p = 1.0); pruner 0 discordant over 1,000 games and **~1.0x speed** interleaved; leaf term **-1.05 pp at n=2000** (p = 0.385) |
| P4 CFR in small matrices | `matrix_game`: CFR+, OSFP, exact best response, Nash gap, exploitability; `commitment_game` on CFR+ | solver pinned on known games; commitment subgame solved |
| P5 regret targets | `regret_matching_target`, `RBVT` v2/v3 with `decision_id`+action type, grouped targets, cross-entropy policy head | v2 head-only **+2.50 pp at n=800** (p = 0.328); v3 semantic head **rejected**: 20/20 stalled games |
| P6 k-policy leaves | already existed as the commitment matrix | `v8cg` at full trust: **-36.50 pp**, 151/5 discordant, p ~ 0 -> closed at that node |
| P7 league weighting | `solve_osfp`, `--mix`, `--osfp` probe mode | 3-member league: 0.00 pp (p = 1.0); 4-member league: **-1.25 pp** (p = 0.672) |
| P8 not-do list | - | unchanged |

What this means: the search, not the learned pieces, is carrying the bot. The
honest engineering conclusion is that small supervised/equilibrium heads over
public features do not beat the exact DAG at this scale, and the useful
training-free artifacts are the evaluation instruments (AIVAT, exploitability,
paired arena, league mix) plus the matrix solvers, all of which are verified and
in the tree.

### Which items train a model

Short answer: the plan does **not** avoid training, but it defers it, and the
first two phases are training-free.

| Item | Trains? | What is fitted |
|---|---|---|
| P0 baseline | No | - |
| P1 evaluation (AIVAT, exploitability, ladder) | No | Uses values the search already computes |
| P2 reach-weighted belief | Marginally | A behaviour likelihood (can start as counting / a small logistic fit) |
| P3 counterfactual value net | **Yes** | Supervised regression on DAG/CFR leaf values |
| P4 CFR in small matrices | No | CFR converges a strategy table; it is not gradient training |
| P5 regret-based policy targets | **Yes** | Policy/value net on regret targets |
| P6 k-policy leaves | No (if the policies are frozen league snapshots) | Search only |
| P7 league weighting | No | Meta-game weights |

A deliberately training-free variant exists: P1 + P4 + P6 + exact DP. It is worth
doing as a control, but the measured evidence says the leaf evaluator is the
bottleneck (P3), so avoiding training entirely would avoid the highest-value item.
On this machine small training is not the constraint: a 1-2M-param net at batch
2048 measured 133 MiB of VRAM, and the 4 GB card is idle, not full.

### P8 - What to explicitly not do

- Full-game tabular CFR over 2,280 cards. The state space is astronomic; 8 GB is
  nothing.
- Libratus-style nested safe solving at every decision. Compute.
- Pluribus-scale blueprint training. 64 cores / 512 GB / 8 days is not this machine.
- An 8.5M-param transformer or 100M self-play games. The repo's own notes say the
  smaller-net-longer-training result is the transferable one.
- More uniform-world PIMC. Measured neutral; the poker fix is weighting, not count.
- Poker card bucketing. Our belief is over permutations and abilities, not hole-card
  equity classes.
- Any "rational opponent" hand model before a behavioural one. Measured negative
  twice.

---

## 7. Compute plan for this laptop

Measured this session: **AMD Ryzen 5 5600H, 6 cores / 12 threads; 7.3 GB RAM;
NVIDIA RTX 3050 Ti Laptop 4 GB.** The repo already pins the target dir to
`C:/Users/trios/AppData/Local/Temp/rabuka_target` because rustc cannot delete temp dirs
under OneDrive.

| Workload | Feasible? | Why / budget |
|---|---|---|
| Paired arena, 10k games | Yes | At ~2-4 games/s/process and ~8 jobs, tens of minutes; run in background |
| AIVAT evaluation | Yes | CPU-only post-processing of existing outcomes + values |
| One-turn CFR+ table (10^4-10^5 info sets) | Yes | Tens of MB; minutes to hours per solve |
| Full-game MCCFR blueprint | No | Poker-scale, needs far more memory and iterations |
| Value net (1-2M params), batch 2048 | Yes | 4 GB VRAM is ample (measured: 133 MiB at batch 2048 in the repo notes) |
| 8.5M transformer, large batches | Marginal | Fits VRAM but training data/compute is the limit, not memory |
| Deep CFR over an abstracted full game | Marginal | Only with aggressive belief abstraction; days, not hours |
| Self-play PPO at current scale | Yes | Existing 5k steps/s collector; keep cycles to minutes |
| Nested subgame solving per decision | No | Hundreds of CFR solves per turn at real-game roots |
| Parallel CFR (12 threads) | Yes | The trees are small; memory bandwidth is not the limit |

Practical rule: every experiment in §6 must fit a **1-3 minute arena screen** or an
**overnight offline job**. If it needs days of continuous search, it is a paper, not
a task on this machine.

---

## 8. The one-paragraph answer to "what really has to be done"

Stop trying to win by making the sampled-world search deeper or the heuristic terms
finer. Poker's measured path is: build a **belief/range** representation weighted by
opponent reach, replace the leaf with a **counterfactual value function** trained on
the search's own distribution, use **CFR only in the small adversarial subgames**
(where exact DP does not apply), carry **values across turn boundaries** instead of
restarting, and make **evaluation cheap and opponent-independent** (AIVAT +
exploitability) so each change can actually be judged. On this laptop that is a
weeks-long program of small, gated experiments - not a blueprint run - and the first
three items (evaluation, reach-weighted belief, counterfactual leaf) are the ones
that change the trajectory.

---

## 9. Open decisions for the user

1. **Objective:** maximize win rate vs the bot league, or robust strength vs unknown
   humans? The answer picks exploit-first vs equilibrium-first.
2. **How much of `engine/src/bot/` may be restructured?** A CFR loop wants a compact
   info-set key and incremental transitions; the current clone-based simulator is
   the bottleneck.
3. **Is a new doc + experiments branch acceptable, or do you want a single small
   experiment first?** The recommended first experiment is P1 (AIVAT + exploitability
   proxy) because it improves every later measurement.

---

## 10. Sources

External:

- Zinkevich et al., *Regret Minimization in Games with Incomplete Information* (CFR).
- Lanctot et al., *Monte Carlo Sampling for Regret Minimization in Extensive Games* (MCCFR), 2009.
- Tammelin, *Solving Large Imperfect Information Games Using CFR+*, 2014.
- Brown & Sandholm, *Superhuman AI for heads-up no-limit poker: Libratus*, Science 2018.
- Brown & Sandholm, *Superhuman AI for multiplayer poker: Pluribus*, Science 2019 -
  <https://www.science.org/doi/10.1126/science.aay2400>; LRAM scale summary:
  <https://www.kdnuggets.com/2019/08/inside-pluribus-facebooks-new-ai-poker.html>.
- Moravcik et al., *DeepStack: Expert-level AI in heads-up no-limit poker*,
  Science 2017 - <https://arxiv.org/html/1701.01724v3>.
- Brown, Sandholm et al., *Combining Deep Reinforcement Learning and Search for
  Imperfect-Information Games* (ReBeL) - <https://arxiv.org/pdf/2007.13544>.
- Schmid et al., *Student of Games*, Science Advances 2023 -
  <https://arxiv.org/abs/2112.03178>.
- Brown et al., *Deep Counterfactual Regret Minimization*, ICML 2019.
- Heinrich & Silver, *Deep Reinforcement Learning from Self-Play in Imperfect-
  Information Games* (NFSP), 2016.
- Zhao et al., *AlphaHoldem*, AAAI 2022 -
  <https://cdn.aaai.org/ojs/20394/20394-13-24407-1-2-20220628.pdf>.
- Burch et al., *AIVAT: A New Variance Reduction Technique for Agent Evaluation in
  Imperfect Information Games*, 2018 - <https://arxiv.org/abs/1612.06915>.
- Waugh et al., *Abstraction Pathologies in Extensive Games*, AAMAS 2009 -
  <https://www.cs.cmu.edu/afs/cs/Web/People/kwaugh/publications/aamas09.pdf>.
- Ganzfried & Sandholm, *Abstraction for Solving Large Incomplete-Information Games* -
  <http://www.cs.cmu.edu/~sandholm/abstraction.pdf>.
- Ganzfried & Sandholm, *Bayesian Opponent Exploitation in Imperfect-Information
  Games* - <https://arxiv.org/pdf/1603.03491>.
- Southey et al., *Bayes' Bluff: Opponent Modelling in Poker*, UAI 2005 -
  <https://poker.cs.ualberta.ca/publications/UAI05.pdf>.
- CMU lecture, *Poker Case Study: Libratus and Pluribus* -
  <https://www.alankuhnle.com/631-f26/m9/week4-lecture17-poker-case-study.pdf>.
- Pluribus supplementary materials -
  <https://noambrown.com/papers/19-Science-Superhuman_Supp.pdf>.

Internal:

- `docs/BOT_GAME_ANALYSIS.md` (measured strengths, flatness, profile).
- `docs/MATH_SOLVER_DESIGN.md` (v15 construction and ablations).
- `ai_design/rabuka_bot_design.md`, `ai_design/bot_v10_structured_selfplay.md`
  (design history and post-mortems).
- `docs/archive/top_bots_gap_analysis.md` (earlier comparison to non-poker bots).
- `ai_design/turn_tree.md` (one-turn tree size, 4,060 states saturation).
- `engine/src/bot/{ismcts,determinization,neural}.rs`,
  `engine/src/bot/solver/{mod,belief,live_game,pimc}.rs`.
