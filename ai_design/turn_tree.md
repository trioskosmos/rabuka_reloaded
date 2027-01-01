# `turn_tree` — the turn's line space, measured, and the search shape that follows

**Status:** shipped as a tool. Not a bot, not in the ladder.
**Binary:** `engine/src/bin/turn_tree.rs`
**Policy inside it:** `PolicyNet` only. v7 and v8 were removed on 2026-11-19.

## 1. What this is for

Three questions, in order, and the tool now answers all three:

1. **How big is a turn?** §6. Answer: ~4,000 states, 1.1 seconds.
2. **Can the search be shaped like the VGC self-play bot's?** §7. Answer: not as published — this game's turns are sequential, and that breaks the simultaneous-move matrix unless the horizon is 2.
3. **Is generate-then-rank the right approach?** §8. Answer: yes, but only if the ranker is a value of the *position you leave behind*, not of this turn's outcome.

## 2. Modes

```
cd engine
cargo run --release -p rabuka_bins --features bot-archive --bin turn_tree -- --scan --game 9                       # list positions
cargo run --release -p rabuka_bins --features bot-archive --bin turn_tree -- --game 9 --turn 2 --depth 2 --weights W  # viewer
cargo run --release -p rabuka_bins --features bot-archive --bin turn_tree -- --tree --game 9 --turn 2 --depth 8 --weights W
cargo run --release -p rabuka_bins --features bot-archive --bin turn_tree -- --matrix 4 --game 9 --turn 2 --weights W
cargo run --release -p rabuka_bins --features bot-archive --bin turn_tree -- --audit 3 --branch 0 --weights W
```

`W` = `../training/run/eps_probe_0.5_policy.bin` (schema v8). Without `--weights` the network is randomly initialised and the tool says so, because a random policy still finishes a turn and a missing file must not look like a working run.

## 3. What a "play" is

**A play is a Main-phase action, not a decision.** A `PlayMemberToStage` that opens a discard prompt is one play; the prompt is resolved by the same policy in both enumeration and replay and never enters the scripted prefix.

**A play is not an offer.** The engine emits one offer per physical card. `play_key = (action_type, description, card_no, stage_area, use_baton_touch, ability_index)` collapses duplicates; `card_id` is excluded because copies are interchangeable.

**Toggle windows are set choices.** Mulligan and live-set are a set wearing a sequence of buttons. A stateless argmax over `[x] card` flips forever — measured: 20,000 steps without pressing Continue. `Brain::choose_set` greedily adds the toggle whose resulting Confirm the network rates highest, then confirms. Terminating by construction, and still the network's opinion.

## 4. Assumptions

**Perfect information for the tree; the network's own information for the policy.** The explorer reads the whole state including deck order. `PolicyNet` consumes `PublicObservation`; `oracle_features` is train-only and the exported forward pass never sees it. The split is deliberate.

**The opponent passes in the viewer.** Every viewer row is a **ceiling**. `--matrix` and `--tree` do not assume this.

## 5. Columns

| column | source | meaning |
|---|---|---|
| `hearts` | `stats_pipeline::stage_hearts` | hearts the board supplies (engine) |
| `live` | card data | printed score of the live being played |
| `succ` / `hit` | engine | success zone before→after, and whether it moved |
| `value` | `PolicyNet::evaluate_state_value` | the network's own estimate |
| `n` | engine | Main actions the line took |

Nothing comes from v7 or v8. `v8_model::stage_cost` / `lives_in_hand` survive as display helpers; they compute numbers, they do not choose.

## 6. How big is a turn

`--tree` walks the full play tree, keyed on state, and counts **distinct** states per depth. Largest position found (game 9 turn 2, seat P1):

| depth | new states | repeats | ratio | wall |
|---|---|---|---|---|
| 4 | 1,192 | 475 | 1.40x | 0.21s |
| 6 | 3,356 | 1,668 | 1.50x | 0.87s |
| 8 | 4,053 | 2,044 | 1.50x | 1.12s |
| 10 | 4,060 | 2,047 | 1.50x | 1.13s |

**The turn saturates at ~4,060 distinct states and enumerates exhaustively in 1.1 s.** Depth 10 equals depth 8 because the Main phase physically ends — every play spends a card and energy, so depth is bounded by the hand, not by a search limit. Across 48 sampled positions the depth-6 tree ran from 143 to 3,356 states in 0.02–0.9 s.

Two caveats that must not be dropped:

- These are under the **current** network, which under-develops the board (§7). A policy that plays more cards widens the tree. The saturation argument survives — hand size is the bound — but the constant would rise.
- Duplication is **1.1–1.7x**, not the 20–59x an earlier column-based estimate claimed. That estimate grouped rows by printed columns (hearts, cost, hand count, energy), which is lossy: different states share all of them. Dedupe is worth ~33% of nodes, not an order of magnitude.

**A note on the state key**, because the first one was wrong. Hashing `encode_state`'s output gave 1.04x duplication: the obs-v2 encoding includes `history`, the last N decisions, so two orders of the same plays always hashed differently. History is the path, not the position. `Brain::key` now hashes the position — both seats' views, hands and zones sorted, deck order *not* sorted — and the 1.5x above is what that gives.

## 7. The VGC self-play bot, and what does not transfer

Reference: *mikumiku37 — a self-play VGC bot that reached #1 on the Reg M-C ladder* (Smogon, 2026). The load-bearing facts:

| | |
|---|---|
| training | PPO self-play from scratch, terminal rewards only, no human replays |
| network | ~8.7M-param transformer, state + static dex only |
| search | **one turn**, as a simultaneous-move matrix: our top 8 joint actions × their top 8 replies, solved by **regret matching**, no tree growth, no playouts |
| chance | each cell stepped with **several RNG seeds**, value averaged |
| compute | 48 h on one RTX 5090, **330M games**, 8,192 parallel battles, 262k samples/update |
| bottleneck | **~70% of wall time in the PPO gradient update** — compute-bound on learning, not on the sim |
| decisive result | bare network peaked **1747** over 100 games; **with search, #1 at 1857** |

The transferable lesson is the last row: **the policy alone underperformed and search carried it.** That is the opposite of the assumption behind the last four failed `vN`s, each of which tried to win by making the network smarter.

**What does not transfer is the matrix itself, and the reason is a fact about this game that was measured rather than assumed.** `--matrix` with horizon 1 produced a payoff table in which every row was constant — `worst == expect` for every play. Instrumenting `resolve_vs` showed why:

```
DBG opp_script consumed 0/1   end turn 3 (start 2)
```

**In Rabuka only one player acts per turn number.** Our Main phase and live resolve, the turn increments, and only then does the opponent act. So the opponent's answer to our turn is in the *next* turn, and a one-turn simultaneous-move matrix has nothing to be simultaneous about. VGC resolves both sides' actions at once; this game does not.

With `horizon = 2` — our turn, then theirs — the reply becomes reachable and the solve is no longer degenerate:

```
  5 of our plays x 5 of their replies = 25 cells, solved in 0.73s
  #  prob   worst   expect   play
   1  0.960  -0.082   -0.082   E0 桜小路きな子 → Left bt from 桜小路きな子
   5  0.001  -0.130   -0.120   Pass - End Main Phase
  game value (our mix vs their best reply)  -0.082
```

Developing beats passing by 0.048, and only the Pass line's payoff moves when they answer — which is what you would expect when passing leaves them more to work with.

So the shape is right, the horizon is not 1, and **the minimum interaction horizon in this game is two turns.** Any search shallower than that is a ceiling, not a value.

## 8. Is generate-then-rank the answer?

Yes — with one substitution that decides whether it works.

The case against generate-then-rank is usually a size argument, and §6 kills it: a turn is ~4,000 states and 1.1 s. Enumeration is not the problem and never was.

The real case against it is that the naive version ranks lines by **this turn's outcome**, and that is myopic in exactly the ways that matter here: spending cards now to thin the hand, or holding them to dig for a better live, both make "place nothing this turn" correct. An audit that counts "missed placements" scores those as errors. The metric is a diagnostic, not the objective.

The substitution: **rank by the value of the position you leave behind, learned from terminal results, not by this turn's placement.**

```
enumerate (cheap, exhaustive, done)
   → label each end-of-turn state by playing the game out with a real opponent
   → fit V(position, line) on those terminal results
   → play argmax V, optionally refined by a 2-turn matrix as in §7
```

That is generate-then-rank, and it is the same shape as AlphaZero once you notice that search there exists to *generate targets*, not to be the product. The product is the value function; the tree is how it gets trained.

What makes this affordable now, and did not before: enumeration is cheap, so the cost centre has moved from search to **labelling**. That inversion is the answer to "what is the right approach".

## 9. The blocker

**The network does not set live cards.** Across 128 audited Main phases it placed a card in **9.4%** of them, against 65.4% for the v7/v8 pipeline it replaced; `some play placed` fell from 72% to 23%. The cause is structural — `ppo_collect` routes mulligan and live-set to a rules-level setup routine, so the network was never trained on them.

Until that is fixed, every label produced here is a no-placement label and the value function in §8 would be trained on a board that never converts. This is the first thing to fix, ahead of any search work.

Second: the network's play was the best line by its own value in only 26.6% of phases, with 40 of 128 exact ties. Swapping the policy did not solve the ranking problem; §8 is how it gets solved.

## 10. Next

1. **Train the live-set window.** `PPO_NET_SETUP` already exists as an ablation switch; the default needs to move. Without it nothing downstream is meaningful.
2. **Label with a real opponent**, horizon 2 at minimum, terminal result as the target.
3. **Fit the value function** and gate it against the network's own value on the same lines.
4. **Then** the 2-turn matrix on top, which is where the VGC bot's 110 Elo came from.

## 11. Non-goals

- Not a bot. No `vN`, no registry entry, no ladder rung.
- Not a win-rate tool in viewer mode. `--matrix` is the mode that prices an opponent.
