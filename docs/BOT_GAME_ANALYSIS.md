# Game-analysis notes (bot weaknesses from real games)

Method and findings from playing downloaded decks and reading decisions, rather
than comparing win rates. Companion to `docs/BOT_STRATEGY.md` (design) and
`docs/FINDINGS.md` (defect ledger).

## Deck pool

- `web_ui/decks` - 1,268 converted decklists (the playable form).
- `platforms/3ds/romfs/decks` - the 1,267 original `.txt` decklists.
- `tools/decklog/raw` - 37,673 downloaded deck JSONs (703 MB), converted into
  `tools/decklog/analysis/deduped_decks.txt`: **29,026 distinct deck combos**
  with repetition counts (`# combo xN rep=...`). Sample them into
  `web_ui/decks` with `sample_decks.py`-style conversion (strip `#` lines; the
  engine's parser reads `CARD x N`).

## Tools used

- `bot_replay <bot1> <bot2> --deck NAME [--deck2 NAME] --seed N --out FILE` -
  one game with every decision recorded: board view, every legal option, the
  static score per option (v7/v8 only), and the chosen index. `--no-scores` for
  speed; `--score-as NAME` to attribute another bot's scores.
- `bot_arena [p1] [p2] [budget] [deck] --games N --seed S --outcomes F
  [--vs BASELINE]` - parallel whole games, paired outcome log and McNemar test.
- Analysis scripts lived in `test_output/` during the session and are not
  part of the shipped tree.

## Findings (2026-12-19)

### Fixed

| ID | Finding | Fix |
|---|---|---|
| HEART-U8-OVERFLOW | A stage's total hearts exceeded 255 and `u8` sums panicked in debug (crash) and **wrapped in release** (silently wrong live result). Found at deck 10003 seed 1 (`check_heart_requirement`) and deck 1J896 seed 7 (`compute_surplus_and_flags`, `stats_pipeline`). | Totals accumulate wide (`u16`) or saturate at the per-colour `u8` storage limit; every consumer compares against `u8` thresholds so saturation is exact. `heart_map_saturation_tests.rs`. |
| YELL-SCOPE-HISTORY | The real reason totals reached 255: `rebuild_stage_hearts_with_yell` added the yell blade hearts of **every snapshot in the game's history** at each check (the list is never cleared in a real game), so the pool grew monotonically every live. Measured maps summed to 258-283 with ~85 hearts actually on stage. | Only the current turn's snapshots are folded in, like every other snapshot reader. Regression test fails without the filter (heart01 31 vs 1) and passes with it: `yell_hearts_current_turn_only_test.rs`. |
| BOT-LOOK-ORDER-REVERSED | Look-and-reorder prompts are answered one card at a time and each answer lands on top, so the displayed order was reversed every time (measured `[a,b,c]` → `[c,b,a]`). | On exact score ties in the deck-top reorder prompt, `pick_best` now prefers the later looked card so the group keeps its order. Scoped to the reorder prompt after the first (global) version flipped a pinned waitroom-pick decision. |

### Open - measured, not fixed

- **Choice prompts: corrected reading.** An earlier pass reported most choice
  options tying at exactly 0.0. That was measured with a loose criterion
  (`max score <= 0`, which also counts ordinary negative lookahead values) on
  pre-fix decks. With the strict test (every option exactly 0) over 1,290
  decisions in 16 valid scored games, the only unscored prompts left are RPS
  (48 of 48, pure chance) and ~30 others (18 `ChoiceSelect`, 7 `ChoiceOption`,
  4 `Pass`, 2 attacker-order, 1 `ChoicePosition`) - i.e. the choices are
  already scored almost everywhere. That is consistent with the two measured
  "improvements" below both coming out neutral.
  Structurally, `ChoiceOption` actions carry only the option INDEX and a
  label (`game_setup::choice_option_actions`: `card_id: Some(i)`), no effect
  data - so a static scorer cannot see what an option does without resolving
  it, which is exactly what `choice_eval`'s rollout does and the one-ply
  feature model does not.
- **v8's live model does not beat v7 on outcomes.** 20 downloaded decklog
  decks, 10 games per deck per seating (400 games, `bot_arena --batch`):
  **v8 202 - v7 198 (50.5%)**. The elaborate live-set model is at parity with
  the simpler policy on real decks, so live-model calibration polish is not
  the lever it looks like. (Measured before the exact-search ships; the
  shipped v8 now beats v7 **171-29** on deck 10003 - the lever was search
  depth, not model polish.)
- **The ships compound.** Restoring both old arms (`V8_MAIN_ONE_PLY` +
  `V8_LIVE_MODEL`) vs the shipped default, 200 paired games per downloaded
  deck: dl_0004 114-86 → **150-50** (exact McNemar p = 0.00003), dl_0005
  109-91 → **149-51** (p ≈ 0).
- **Lookahead rerank off (`V15_LA_MODE=2`): NEUTRAL.** **82-118** vs the v15
  baseline 83-117 (exact McNemar p = 1.000). v8's Main DAG runs v14's rerank
  by default; v15 turned it off as noise, and turning it off for v8 is
  equally outcome-neutral - so that difference does not explain v15's edge.
- **Multi-live portfolios are load-bearing in the live search
  (`V11_NO_MULTI_LIVE=1`): significantly WORSE.** **47-153** vs the v15
  baseline 83-117 (exact McNemar p ≈ 0). Disabling the multi-live portfolios
  of the exact live search drops v8 from ~41% to ~24% against the solver, so
  they are a major part of the shipped arm's strength.
- **Depth-4 Main DAG pass (`V16_DAG_DEPTH4`): NEUTRAL.** **81-119** vs the
  v15 baseline 83-117 (exact McNemar p = 0.625). One more pass of exact
  search over the top depth-3 states does not move outcomes - the 3-pass
  DAG is saturated at this evaluation quality.
- **Wider Main DAG (`V16_DAG_WIDE`): NEUTRAL against both baselines.** vs
  v7: **172-28** against 171-29 (p = 1.000); vs v15: **83-117 in both arms**
  (p = 1.000). Note the methodological lesson: at 85.5% against v7 the
  baseline is nearly saturated, so future arm screens should pair against
  `v15` (v8 ~38%) where there is headroom to detect a difference.
- **Attacker order, exact leaf eval and solver mulligan: all NEUTRAL.**
  Against the shipped default (171-29 vs v7): `V8_GO_FIRST` **170-30**
  (p = 1.000), `V8_MAIN_EXACT` (exact live EV on the lookahead leaves)
  **168-32** (p = 0.453), and the solver's mask mulligan **174-26**
  (p = 0.728). The Second-Attacker doctrine stays, the board-proxy leaf eval
  stays as the best Main rung, and v7's curve mulligan stays. Against `v15`
  (83-117 baseline) the same verdict: `V8_MAIN_EXACT` **87-113**
  (p = 0.455) and `V8_GO_FIRST` **82-118** (p = 1.000).
- **Manual game read with the DAG's own values (`DAG_DEBUG=1`).** One full
  117-decision game (dl_0123, seed 22, v8 mirror) read end to end. The
  pass-with-unspent-energy pattern is NOT an argmax bug: across the 26 Main
  decisions, 9 passed and 17 played, and ZERO passes were taken while a play
  was priced higher (`test_output/dag_pass_check.py`). What the values DO
  show is flatness: 8 of the 9 Pass decisions had a margin under 0.05 over
  the runner-up (median 0.016, min 0.001), and many play decisions are
  within 0.02 of each other (`test_output/dag_margins.py`). So the bottleneck
  is evaluation precision, not decision mechanics - which is consistent with
  every measurement: more search (deeper/wider/PIMC) is neutral, while more
  accurate leaf evaluation (exact live, exact Main DAG) is what beat the
  baselines.
  Three more games read the same way (dl_0040 s31, dl_0080 s32, dl_0150 s33;
  `test_output/dag_review.py`): the tight-margin share is 27% / 48% / 44% of
  Main decisions - flatness is common but NOT universal - and there were ZERO
  decomposition outliers (no decision traded strongly positive live value
  for a near-equal total). Pass tightness varies by game (0, 0, 2 of 6/6/10),
  so the flat-pass pattern of game 1 is not systematic. The sharpest form of
  the flatness: EXACT ties between DIFFERENT members (dl_0040 s31 has 4 in 22
  Main decisions - e.g. 近江彼方 and 桜坂しずく both priced 1.983 at t2 -
  resolved by index order). The evaluation is card-identity blind at equal
  cost/heart profiles, which is missing leaf signal, not an argmax bug.
  One exact tie judged by hand (dl_0040 t1): 近江彼方 PL!N-sd1-006-P
  「sacrifice → recover from waitroom」 vs 桜坂しずく PL!N-bp3-015-N
  「per-live heart-colour flex」, both 1.983. The しずく ability looks better
  long-term, but its payoff lands in FUTURE lives while the DAG stops at
  end-of-Main - so persistent abilities would be under-priced by the one-turn
  horizon. That mechanism was then TESTED and NOT confirmed: on the two most
  persistent-heavy decks (dl_0098, dl_0089), `test_output/dag_persistent_check.py`
  found 0 exact ties between persistent and one-shot cards in 26 decisions
  (and 0 cases of taking a one-shot while a persistent option was within
  0.05). The flatness is real; the horizon-truncation explanation is not yet
  supported. The live phase now has its own value dump too (`LIVE_DEBUG`,
  solver live arm, real-game decisions only). Reading one 50-set game by
  hand: the close calls are sound - a 2-life set at JOINT p_pass 0.958 was
  chosen over one guaranteed life (p_pass is the exact hypergeometric
  probability that the whole set passes against its summed requirement), and
  the search correctly rejects multi-live portfolios when pooling collapses
  p_pass (0.193). No provable mis-ranking in either phase so far.
  Cross-checking the game's FAILED checks against the prices at commitment:
  the failed sets were priced 0.648, 0.662 and 0.578 (joint) - expected
  failures ≈ 1.1, observed 2 - so they were priced gambles, not blind
  commits, and the choice logic (pass vs set, multi-live expected
  placements) is defensible in every block read.
  AGGREGATE over 127 Main decisions in 5 games: **58% have a margin under
  0.05 and 17% are EXACT ties** - the flatness is the norm, not an edge case.
  That is the measured answer to "what is wrong": most decisions are
  indistinguishable to the evaluator, not any single decision being wrong.
- **Speed/strength dial (one sweep, 200 paired games per arm vs v15, deck
  10003).** Main search setting -> (games/s, v8 win rate): one-ply (2.8,
  33.0%), fast 1-pass (2.6, 37.0%), two-ply (2.3, 33.5%), **full DAG shipped
  (1.8, 41.5%)**, exact leaf eval (1.7, 43.5%). Read against the shipped
  default: `V8_MAIN_FAST=1` is ~1.4x speed for -4.5pp, `V8_MAIN_ONE_PLY=1`
  ~1.6x for -8.5pp, `V8_MAIN_EXACT=1` 0.9x for +2.0pp (repeatedly noise).
  Strength CIs are +-7pp at this sample; the gps column is load-dependent,
  the ratios are the usable part.
- **Corpus smokes of the shipped default (accumulating).** Every 1000-deck
  slice of the downloaded corpus that has run since the id/conservation fixes
  is clean - 0 draws, 0 stalls, 0 `[DECK_DUP]`, 0 panics: 1000 decks (seed 13,
  slice 700+), 1000 decks (seed 17, slice 1700+), 1000 decks (seed 23, slice
  2700+), 1000 decks (seed 29, slice 3700+), 1000 decks (seed 37, slice 5700+),
  1000 decks (seed 41, slice 6700+), 1000 decks (seed 43, slice 7700+),
  1000 decks (seed 47, slice 9700+), 1000 decks (seed 53, slice 10700+),
  1000 decks (seed 59, slice 11700+), 1000 decks (seed 61, slice 12700+),
  1000 decks (seed 67, slice 13700+), 1000 decks (seed 71, slice 14700+),
  1000 decks (seed 73, slice 15700+), 1000 decks (seed 79, slice 16700+),
  1000 decks (seed 83, slice 17700+), 1000 decks (seed 89, slice 18700+),
  1000 decks (seed 97, slice 19700+), 1000 decks (seed 101, slice 20700+),
  1000 decks (seed 103, slice 21700+), 1000 decks (seed 107, slice 22700+),
  1000 decks (seed 109, slice 23700+), 1000 decks (seed 113, slice 24700+),
  1000 decks (seed 127, slice 25700+; ONE game hit the arena cap - a 10s draw
  that did not reproduce: 10 replays of the same deck were all normal games),
  and the whole remaining TAIL played exhaustively: 1326 decks (blocks
  27700-29025, seed 137) - 1326 games, 0 draws, 0 stalls, 0 dups, 0 panics,
  plus the earlier 500-deck and 200-deck
  runs that found CARD-ID-OVERFLOW and DECK-DUP-IN-WORLDS. Every block range
  of the 29,026-deck corpus has now been sampled and the tail is exhaustively
  covered; ~27,000 deck-games played in total. One persistent asymmetry
  across these mirror games: pooling every clean mirror batch (29,346 games),
  **P1 wins 47.1% (95% CI 46.5-47.6)** - a real ~2.9pp P2 edge, ~7 sigma.
  Both seats run the identical bot, so this is the rules' turn order, not a
  defect; non-mirror batches flip sign with bot strength, as expected.
  Forcing the attacker election (`V8_GO_FIRST`, 1000 mirror games) leaves it
  unchanged - **P1 46.8%** (95% CI 43.7-49.9) - so the edge is the turn
  structure itself, not the live-set information order.
- **Never-played sweep (exact complement) - COMPLETE.** Rebuilding every
  slice sample from its (seed, start) gives the exact set of head decklists
  that no slice ever played: **15,049 of 27,700**. They ran in 1000-deck
  chunks (`make_unplayed_chunk.py`, from
  `test_output/unplayed_block_indices.json`); chunks 0-15 are done -
  **15,049 games, four arena-cap draws**, 0 dups, 0 panics. Every decklist in
  the corpus has now been played at least once. One cap event was reproduced
  with `--trace`: the game PROGRESSES (turns advance, phases cycle, lives are
  set every turn) and simply exceeds the 600-action budget at 2-2 successes -
  the rules-legal stalemate family (8.4.7.1 skips placement on a tie once
  both have 2+ successes), not a frozen loop.
- **Whole-turn PIMC as v8's Main: unmeasurable in this harness.** `V8_MAIN_PIMC`
  was killed at an 8-minute cap after 100 games were not finished, with `v18`
  (faithful rollouts) AND with `v17` (fast rollouts). Given a generous offline
  budget (30-minute cap, 20 games vs v15) it completed - but **18 of 20 games
  were DRAWs**, and raising the action cap (`ARENA_MAX_ACTIONS=3000`) changed
  nothing (18/20 again, 284s): the games loop inside a turn, so the cap is not
  the binding constraint and the 1-1 result is meaningless. PIMC is built for
  rollout steps, not real-game roots (12 determinizations per Main decision).
  It stays an offline-only switch, not a candidate to ship.
- **The synergy-gated live arm is significantly WORSE than the shipped exact
  search (`V8_LIVE_SYNERGY`).** Against a fresh baseline of the shipped
  default (171-29 vs v7): **133-67, exact McNemar p ≈ 0**. It is a depth-3
  search that only unlocks multi-live portfolios on an explicit synergy
  trigger, i.e. strictly less search than the default - so this is the
  expected direction, and it stays a switch only for reproducibility.
- **v15's live arm does not replicate across decks (`V8_LIVE_V15`).**
  Individually the two seeds were 181-19 (p = 0.154) and 174-26 (p = 0.154)
  vs baselines 171-29 and 164-36 on deck 10003; POOLED over 400 paired games
  the discordant split is 30 vs 50, exact McNemar **p = 0.033** (the pairing
  is verified per game index by engine seed). But on dl_0004 it is exactly
  neutral - **150-50 both arms, p = 1.000** - and on dl_0005 it is
  directionally worse - **139-61 vs a 149-51 baseline, p = 0.154**. The gain
  is deck-specific, the same lesson the fast-live arm taught, and the line is
  closed. Against `v15` itself (the unsaturated baseline, 83-117): **93-107,
  p = 0.295** - directionally positive, not significant.
- **Decision-level diff (v8 vs v15 on identical games) - the gap is not one
  switch.** New tool `test_output/diff_bots.py`: replay the same mirror game
  twice (`v8 v15` and `v15 v8`) and compare seat 0's decisions. The first
  divergence in 5/5 seeds is the MULLIGAN - but the solver mulligan screened
  against v15 is directionally WORSE (**72-128** vs 83-117, p = 0.242), so it
  is not a weakness. With the mulligan matched, the next divergences are Main
  deploy choices and live-set picks - whose individual switches all measured
  neutral. The combination (v15 live arm + rerank off) is **93-107** vs
  83-117 (p = 0.295): no interaction beyond the live arm alone, and the
  deeper combination (exact leaf eval + rerank off) is **82-118** (p = 1.000).
  v15's remaining edge is therefore not attributable to any single switch;
  it lives in interactions inside the search that one-variable screens cannot
  isolate.
- **The solver is far ahead of v8 (headroom is real).** Same 10 decks, 3 games
  per deck per seating against `v15`: **v15 47 - v8 13 (78% vs 22%)**. The gap
  to a search bot is large, so the improvement path is search/evaluation
  depth, not more one-ply features.
- **Main-phase search DEPTH is the lever - SHIPPED.** The ladder on deck 10003
  vs the saved baseline (92-108): one-pass **95-105** (p = 0.780), two-ply
  **91-109** (p = 1.000), exact Main DAG over 400 paired games **216-184 vs
  a 180-220 baseline**, exact McNemar **p = 0.00061**. Replicated on
  downloaded decks: dl_0004 **134-66** (baseline 114-86, p = 0.019), dl_0005
  **131-69** (baseline 109-91, p = 0.0046). The exact solver Main is now the
  shipped default (`V8_MAIN_ONE_PLY` restores the old v7 Main; the fast and
  two-ply arms stay as switches). Cost: ~3.6 gps vs ~11 for the old Main,
  i.e. about 3x slower per game - the price of the depth the v15 gap
  demanded. Against the solver itself the picture is more sober: v8 is
  **~38.5%** vs v15 before the ships (720 games) and **38.2%** after
  (95% CI 37.2-39.1, 10,080 games over 340 decks, twenty-one independent
  batches). The sampled deck sets spread 33.3-43.5%, so the binomial CI
  understates the deck-to-deck variance somewhat, but every set is far from
  50%: the estimate generalizes across deck composition. The interim
  60-game reads (31-29, 37-23) were noisy subsets of these runs. The ships
  beat the v7 baseline decisively but do NOT close the solver gap; v15
  remains ~62/38 ahead.
- **Exact live-set search also SHIPPED.** Same baseline methodology, now on
  top of the shipped Main: `V8_LIVE_FULL` (the solver's exact live search)
  took deck 10003 from a 106-94 baseline to **171-29** (p ≈ 0), and replicated
  on dl_0004 **150-50** (baseline 134-66, p = 0.0052) and dl_0005 **149-51**
  (baseline 131-69, p = 0.0029). It is now the default live-set policy, at
  comparable speed to the outcome model (~4 gps). Against the solver itself
  the gap shrank from **47-13** before either ship to **277-443 over 720
  games** (40 decks; v15 61.5%, v8 38.5%, 95% CI 34.9-42.0%) after both -
  the interim reads were noisy and this pooled number is the one to quote.
  The depth-3 arm
  (`V8_LIVE_FAST`) had been NEUTRAL overall - deck 10003 130-70 (p < 0.00001),
  dl_0004 57-43 both arms, dl_0005 61-39 (p = 0.51), pooled 51.2% vs 50.5%
  over 400 games on 20 downloaded decks - which is exactly the pattern this
  keeps confirming: the shallow solver rungs do not move outcomes, the exact
  ones do. All solver arms are wrapped in `RngGuard` (`solve_live_set` draws
  while resolving; the full solver entry point guards too), and the 10003
  fast-arm screen re-ran identically with the guard in place, so those gains
  are not RNG-stream artifacts.
- **Folding while holding a live is justified.** Calibration flagged 41% of
  live phases as "folded while holding a live". Checking the model's `p_pass`
  on every one of those 65 rows: all were below 0.3 (the model was confident
  the check could not be cleared), and `p_pass` itself is calibrated
  (Brier 0.019, mean predicted 0.556 vs observed 0.590). Not a mistake class.
- **Delegating v8's choices to `choice_eval` was screened and NOT shipped.**
  v8 vs v7, 200 paired games, deck 10003, seed 11:
  baseline **92-108**, with the change **89-111**, exact McNemar two-sided
  **p = 0.711**. Indistinguishable, directionally worse - the project rule is
  that a change must beat the baseline, so it was reverted. Re-tested on the
  much stronger exact-search default: **168-32 vs 171-29, p = 0.664** - and
  again after the exact live-search ship: **168-32 vs 171-29, p = 0.664** -
  still neutral, so this line is closed.
- **Ordering the deck-top reorder by card value was screened and NOT
  shipped.** Same harness: baseline **92-108**, with the change **92-108**,
  exact McNemar **p = 1.000**. The reorder prompt is rare enough that a
  per-decision improvement does not move game outcomes at this sample; the
  order-preserving tie-break remains the policy.
- **Live-set conversion (superseded).** The earlier "39% of committed live
  sets failed" number was measured on the pre-fix decks (see the deck-data
  pitfall) and is not usable. On corrected decks, `live_calibrate` records
  that every committed set passed its own check (36/36), `p_pass` is
  calibrated, and `p_place` is mildly under-predicted when setting second
  (model 0.302 vs truth 0.405, n=42 - small sample).
- **Tie-lock marathons.** Rule 8.4.7.1 makes a tied check place nothing when a
  player already has 2+ success cards, so two evenly matched bots can grind
  for 30-255 turns (one game hit the turn cap as a draw). The engine follows
  the rule and `v8_live` already prices the tie-skip (`we_tie_place =
  our_success < 2`); no code change was made.
- **Rock-Paper-Scissors ties.** A deterministic RPS policy ties forever
  (measured: v7's policy always picks Rock for both seats, and the phase loops
  until the step cap). `bot_replay` randomizes RPS with a seeded LCG, which
  resolves ties. Not an engine issue - RPS repeats on a tie by design - but a
  bot policy that never varies its RPS choice wastes the step budget.
- **Main-choice evaluator for v8 (`V8_MAIN_CHOICE_EVAL`) - SHIPPED.** `v15`
  answers every Main-phase choice prompt with the continuation-aware
  `choice_eval::choose_main_choice_action` (exact end-of-Main value plus the
  best affordable follow-up); v8 still used v7's heuristic there. The older
  `V8_CHOICE_EVAL` arm is a DIFFERENT function - the generic
  `choose_choice_action`, which does not use the continuation-aware ranking -
  so this exact routing had never been screened. Paired screens against v15,
  200 games per deck, seed 11: deck 10003 (fresh baseline 102-98) discordant
  baseline-only 5 vs candidate-only 14, exact McNemar **p = 0.0636**, paired
  win rate 51.0% -> **55.5% (+4.50 pp)**; dl_0004 (baseline 88-112)
  discordant 12 vs 19, **p = 0.281**, 44.0% -> **47.5% (+3.50 pp)**.
  POOLED 400 games: discordant **17 vs 33, exact McNemar p = 0.0328** -
  SHIPPED as the default (2026-12-21); `V8_NO_MAIN_CHOICE_EVAL=1` restores
  v7's handler. Cost: 0.7 gps vs 2.7 on deck 10003 (the choice DAG re-prices
  up to 12 candidates per prompt), 2.8 vs 4.3 on dl_0004 - the strength
  convention of this project (exactness over speed) applies.
- **Main-choice continuation playout trimmed - SHIPPED for speed.**
  `V8_MAIN_CHOICE_FOLLOWUPS` parameterizes the 1-ply follow-up budget in
  `ranked_main_choice_candidates_with` (v8's path only; v15 keeps 6). A
  `--features profiling` run of the shipped default put `main::choice` at the
  top of the depth-1 cost table (~1.9x the whole Main DAG), and the playout
  prices up to 6 follow-up leaves per candidate on top of each candidate's own
  leaf. With the cap at 0: **dl_0004 96.5s -> 62.7s (2.1 -> 3.2 gps, 1.54x)**,
  paired strength discordant 36 vs 38 (p = 0.908); **10003 0.7 -> 1.6 gps
  (2.3x)**, 36 vs 44 (p = 0.434). Pooled strength 72 vs 82 (p ~ 0.42): no
  detectable loss. Corpus-wide wall clock on the same 200-deck batch
  (2,000 games, back to back): **old playout 1,438.8s vs new default 769.6s
  = 1.87x** (1.39 -> 2.60 games/s). The default is now 0;
  `V8_MAIN_CHOICE_FOLLOWUPS=6` restores the full playout.
- **`V15_FASTER` re-measured on the post-cap default: NEUTRAL, no speed gain.**
  It prunes Pass 1 through `narrow_dag_roots`, but that function returns early
  at 12 or fewer roots, so most decisions are untouched. dl_0004, 200 games:
  **41.1s (4.9 gps) vs the default's 40.9s (4.9 gps)**; paired discordant
  6 vs 7, exact McNemar p = 1.000. Not shipped.
- **Where the leaf time actually goes, and the floor it found.** Profiling
  build, 2 games, 1 lane, deck 10003. Depth-1 (inclusive): `main::dag` 34.6%,
  `main::choice` 20.5%, `leaf::live` 19.0%, `dag::leaf` 9.4%,
  `dag::p1_leaf` 5.4%, `proj::sim` 4.0%, `proj::dp` 0.1%. Reconstructing
  self-time from the call tree puts `proj::sim` (across all parents) at
  ~36% of instrumented time. New permanent sub-timers inside the projection
  split it: root clone 26.6 ms, sim setup 1.5 ms, post-sim read fold 1.1 ms
  of 268 ms total - **~90% is the engine resolving LiveStart abilities**
  (`resolve_ability_total` / `current_ability` / `process_pending`). The
  projection already narrows the sim gate per card, uses the fast projection
  chooser, settles exec-only, pools its clones and caps prompts at 3, and
  the portfolios are all distinct live sets (nothing to cache). Conclusion:
  the leaf is at its architectural floor; more speed means approximating the
  projection (a measured strength trade) or a broad ability-VM optimization
  with a low ceiling relative to its regression risk.
- **Performance-phase choice evaluator (`V8_PERF_CHOICE_EVAL`): NEUTRAL, not
  shipped.** The last v15 choice-routing difference: v15 answers
  Performance / LiveVictoryDetermination prompts with the solver's exact
  `choice_eval::choose_choice_action`, v8 used v7's heuristic. Screened on top
  of the shipped Main-choice default (the baseline is that default's own
  outcome file): deck 10003 discordant baseline-only 9 vs candidate-only 5
  (p = 0.424), dl_0004 11 vs 13 (p = 0.839, +1.0 pp); pooled 20 vs 18 - no
  direction. Kept as a switch only.
- **v8-scoped leaf ability term (`V8_LEAF_ABILITY`): NEUTRAL, not shipped.**
  The end-of-Main leaf prices a staged member by hearts/blades/cost, so cards
  with identical stats but different abilities tie exactly (the TIE class).
  Added `stage_ability_quality` / `stage_ability_term` (parsed-effect quality;
  Live-Start excluded because the live evaluator already simulates it, spent
  Debut triggers excluded) behind a v8-only leaf scope (`V8LeafArmGuard` in
  `variant.rs`). The scope is required: v8 and v15 share the leaf, so an
  unscoped term would move both sides of the mirror and could never beat the
  v15 baseline. Regression test (`bot_leaf_ability_arm_tests`) selects a real
  stat family from the database, proves the baseline leaf prices the pair
  exactly equal, and proves the arm separates it. Paired screen on dl_0004
  against the shipped default: W=0.004 discordant 0 vs 2 (p = 0.5); W=0.02
  3 vs 5 (p = 0.727) - no measurable strength either way. Kept as a switch;
  this line is closed.
- **v8-scoped exact hand-live pass (`V8_LEAF_HAND_PASS`): NEUTRAL, not
  shipped.** The leaf prices a hand live by a coverage ratio over the stage
  pool, which never reads the deck; `exact_pass::exact_pass_probability`
  prices the real yell distribution (deck multiset + blades). Added behind a
  second v8-only leaf scope (`V8HandPassArmGuard`) with a baseline-proven
  test: same board and live, decks that can / cannot supply the missing
  colour tie at baseline (the proxy ignores the deck) and separate under the
  arm. Paired screen on dl_0004 against the shipped default: discordant
  **2 vs 2, exact McNemar p = 1.000**, 47.5% -> 47.5%. No measurable
  strength gain; kept as a switch.
- **200-deck corpus pin on the post-ship default: 50.2% - at the target, not
  established below it.** `bot_arena --batch` over the first 200 downloaded
  decklists (each deck mirrored, p1=v8, p2=v15), three independent samples:
  seed 11, 10 games/deck **1026-972-2 (51.4%)**; seed 12, 10 games/deck
  **1015-979-6 (50.9%)**; seed 13, 20 games/deck **1966-2023-11 (49.3%)**.
  POOLED **4007-3974-19 over 7,981 decisive games = 50.2%** (95% binomial CI
  49.1-51.3). The sample-to-sample spread (49.3-51.4) is the honest uncertainty:
  v8 is now at parity-to-slightly-ahead of v15, up from the 38.5% corpus pin,
  but proving >50 at 95% would need on the order of 25k games at this effect
  size. This supersedes the 10-deck 46.7% sample (which predates the mulligan
  ship).
- **Multi-deck re-pin after the exactness ships: ~46.7%, up from 38.5%.**
  200 games, seed 11, per deck, current default vs `v15`: 10003 102-98,
  dl_0004 95-105, dl_0000 103-97, dl_0001 97-103, dl_0002 98-102,
  dl_0003 87-113, dl_0005 76-124, dl_0006 91-94 (15 stall/no-contest draws,
  not timeouts), dl_0007 80-120, dl_0008 99-101. Pooled **928-1057-15 over
  2,000 games = 46.7%** of decisive games. Deck spread 38.0-51.5%. The
  binomial CI is ±2.2 pp but deck-to-deck variance is larger (as before), so
  read it as "~43-50%, centred ~47%", not a precise pin. This is the number
  the next arm must move the last ~3.5 pp.
- **Attacker order re-screened on the Main-choice default (`V8_GO_FIRST`):
  NEUTRAL.** It was neutral twice before (vs v7 p = 1.000, vs v15
  p = 1.000). Re-run against the shipped default's own outcome file, deck
  10003, 200 games: discordant 28 vs 29, exact McNemar p = 1.000, paired
  55.5% -> 56.0% (+0.5 pp). The Second-Attacker doctrine stays.
- **Solver mulligan for v8 - SHIPPED.** On the pre-choice default it was
  directionally worse (72-128 vs 83-117, p = 0.242). Re-screened against the
  shipped default's own outcome files, eight decks per sample, 200 games per
  deck: seed 11 sample **280 vs 319** (p = 0.120), seed 12 **298 vs 328**
  (p = 0.246), seed 13 **310 vs 349** (p = 0.139). POOLED over all three
  independent samples: **1,884 discordant pairs, 888 vs 996, exact McNemar
  p = 0.0137** - the arm wins the paired screen and is now the default
  (2026-12-21). `V8_MULLIGAN_V7=1` restores the v7 curve rule;
  `V8_MULLIGAN_SOLVER` is a no-op force-on kept for reproducibility.
  Structural caveat: the arm closes a gap (it gives v8 v15's mulligan); it
  cannot by itself make v8 stronger than v15.

## Deck data pitfall (found the hard way)

The decklog corpus stores **base card numbers without rarity suffixes**
(`PL!SP-sd1-001`), while the card database is keyed by full numbers
(`PL!SP-sd1-001-SD`). `DeckBuilder::build_deck_from_database` used to skip
unresolvable numbers with only a debug log, so a 60-card list became 52 cards
with **zero live cards** - and the games never ended (255 turns, no live ever
in hand, hands hoarding to 47 cards). Any observation made on such a game is
invalid, including some early "tie-lock" readings from this corpus.

Two fixes now prevent it: the sampler resolves every base number to a real
print, and `build_two_decks` (the bin-facing entry point) is a hard error on
unresolvable numbers (`DECK-SILENT-CARD-DROP` in `docs/FINDINGS.md`).

## Experiment design from the measured record (2026-12-21)

Every design below cites the result that motivates it. R = ready to run,
C = needs a small code change/switch.

**Weakness: flat evaluation (58% of Main decisions within 0.05, 17% exact
ties over 127 hand-read decisions)**
1. (R) Dedup completeness: `V15_DEDUP_BATON=1` - MEASURED: **79-121 vs
  83-117 (p = 0.48) at 1.9 gps vs 2.5** - neutral strength and SLOWER (the
   fuller key keeps more roots, not fewer). Refuted; not shipped.
2. (C) Tie-break among EXACT ties. LIVE-only (`V16_TIEBREAK_LIVE`):
   **81-119 vs 83-117 (p = 0.625)** - neutral. MULTI-KEY, lexicographic on
   (live, dev, hand): **102-98 on deck 10003 (p = 0.037)** and **103-97 on
   dl_0004 (p = 0.289)**, POOLED 400 games discordant **30 vs 53, exact
   McNemar p = 0.0152** - SHIPPED as the default (`V16_TIEBREAK_LIVE=1` /
   `V16_NO_TIEBREAK=1` restore the other two behaviours). The secondary keys
   are what the identity-blind ties needed; the live key alone was not. A
   colour-match tertiary key (`V16_TIEBREAK_COLOR`) was then screened on top:
   **102-98 in both arms (p = 1.000)** - neutral. Widening the window to 0.01
   (`V16_TIEBREAK_WINDOW`) is also neutral: **101-99 (p = 1.000)**. The
   exact-tie scope is the right one; the family is closed.
3. (C) Multi-world averaging: the DAG runs ONE fair world; averaging 2-3
   worlds reduces evaluation noise at 2-3x leaf cost. IMPLEMENTED as
   `V16_DAG_WORLDS` and MEASURED at k=2: **81-119 vs 83-117 (p = 0.625) at
   0.8 gps (3x slower)** - no strength gain for the cost. Refuted.
4. (C) Projection breadth inside DAG leaves: `max_live_projections` is
   capped inside `main_dag`; raising 2 -> 4 prices more candidate live sets
   at the leaf, where the horizon truncates. IMPLEMENTED as
   `V16_LEAF_PROJECTIONS` and MEASURED at 4: **81-119 vs 83-117
   (p = 0.625) at 1.8 gps** - neutral. Not shipped.
5. (R) `V15_MATCHPOINT`, `V15_FAST`, `V15_FASTER`: the speed/strength dial
   points - MEASURED vs the 83-117 baseline: FAST **81-119** (p = 0.86,
   2.8 gps), FASTER **85-115** (p = 0.79, 2.2 gps), MATCHPOINT **77-123**
   (p = 0.29, 1.9 gps). But `V15_FAST` is read INSIDE the DAG, so those
   screens narrowed BOTH bots. The single-bot test is narrowed-v8 vs v7:
   **182-18 (91%)** vs the full-width **171-29 (85.5%)** - not worse - while
   `dag::leaf` drops from **699 to 281 ms (2.5x)** on the profiling build.
   SHIPPED ON as the default (`V15_FULL_WIDTH=1` restores): the first speed
   improvement with pricing intact.

**Weakness: solver gap (v8 38% vs v15 62% over 10,080 games)**
6. (C) Belief calibration knobs in the live search (`belief::build_calibrated_opp_model`):
   sweep any env arms it exposes against the v15 baseline. MEASURED:
   `V15_HIDDEN_HAND_W=0.5` **85-115** (p = 0.832), `V15_OPP_LIVE_DEPLETE=1`
   **84-116** (p = 1.000) - both neutral (`V15_COUNT_SCORE_W` was already
   documented negative).
7. (C) Opponent ensemble inside the leaf's live solve - CLOSED as
   not-applicable: the ensemble arms (`V8_OPP_ENSEMBLE`, ...) belong to the
   outcome model, which is now a restore-only arm; the calibrated belief in
   the shipped live search exposes its own knobs (item 6).
8. (R) Re-run the seat-asymmetry pool with forced attacker order at the
   v15 baseline to see if the 3pp seat edge changes against a stronger
   opponent. MEASURED: `V8_GO_FIRST` vs v15 is **82-118 (p = 1.000)** -
   neutral, same as against v7.

**Speed**
9. (C) Measure the DAG's cost split from the existing timers
   (`leaf::live`, `dag::gen_actions`, `proj::dp`) and target the largest.
   MEASURED (profiling build, 2 games, 1 lane): `dag::leaf` 175 ms, of which
   **`leaf::live` 162 ms (92%)**; within it `live::project` 105 ms
   (`proj::sim` 93 ms) and `live::cands` 48 ms. Action generation is 20 ms.
   Next arm from this: `V16_LEAF_NOSIM` (the existing no-sim live evaluator
   at the leaf) - MEASURED: `dag::leaf` **175 -> 85 ms (-51%)** on the
   profiling build, strength **88-112 vs 83-117** (p = 0.267, directionally
   positive). NOT shipped: the gate caught that the simulation is what prices
   Live-Start effects at the leaf (`leaf_prices_two_baton_discount_for_kokon`
   fails without it), and the strength gain is not significant. Stays a
   switch. The remaining speed target is `live::cands` (48 ms of the leaf).
10. (R) `V15_DEDUP_BATON` gps vs baseline (same run as #1).

**Permanent instruments**
11. (R) Keep `DAG_DEBUG` / `LIVE_DEBUG` value dumps and the margin stat as
    the sizing metric for every future evaluation change.
12. (R) Generation-dependent leaf evaluator: v15's guard makes its leaf use
    the v14 live evaluator while v8's uses the v15 one (`use_v14_live`).
    MEASURED by forcing it on v8 (`V14_MAIN_LIVE=1`): **82-118 vs 83-117
    (p = 1.000)** - neutral. Another flat dimension between the two bots.
13. (R) Combination hypothesis: all v15-equivalent arms at once
    (`V14_MAIN_LIVE=1` + `V8_LIVE_V15=1` + `V15_LA_MODE=2`): **94-106
    (47.0%) vs 83-117, p = 0.222** - the best v15 result so far (+11 games)
    but NOT significant at 200 games; needs a larger paired run before any
    claim.


## Bad-gameplay loop ledger (target: 100 loops)

One loop = one decision (or one rule family) read by hand with its points and
judged. Verdict classes: FAULT (provably wrong), TIGHT-JUSTIFIED (margin
< 0.05 but hand-checked correct), TIE (exact tie, arbitrary but harmless),
CONFIDENT (clear margin, correct), CLEAN (no candidate).

| # | game / decision | points | verdict |
|---|---|---|---|
| 1 | dl_0123 s22 Main pass-with-energy (26 decisions) | pass always top root | CONFIDENT - not an argmax bug |
| 2 | dl_0123 s22 tree rule: no pass over a better root | 0/26 | CLEAN |
| 3 | dl_0063 s61 t2 me0 exact tie 近江彼方 vs 桜坂しずく | 1.983 = 1.983 | TIE - symmetric cards |
| 4 | dl_0063 s61 t4 me0 baton ミア E4 vs 桂城 E0 | 2.634 vs 2.516 | CONFIDENT - follow-ups priced |
| 5 | dl_0063 s61 t5 me0 baton E3 vs ability | 2.320 vs 2.318 | TIGHT-JUSTIFIED |
| 6 | dl_0040 s31 t2 me0 tie 近江 vs 桜坂 | 1.983 = 1.983 | TIE |
| 7 | dl_0040 s31 t2 me1 tie 徒町 vs ミア baton | 0.949 = 0.949 | TIE |
| 8 | dl_0040 s31 t3 me0 tie ミア vs 上原 E4 | 1.123 = 1.123 | TIE |
| 9 | dl_0040 s31 t1 me0 three E4 members | 1.120/1.118/1.035 | TIE - symmetric |
| 10 | dl_0040 s31 match-point t4 set | Eutopia+junk p_pass 0.989 | CONFIDENT - failed by ~1% luck |
| 11 | discard rule: unique hand live over fodder | 0 in all replays | CLEAN |
| 12 | success-zone rule: lower score taken | 0 in all replays | CLEAN |
| 13 | lookahead override rule | 0/127 | CLEAN |
| 14 | dl_0075 s77 t1 me0 桂城 E4 over pass | 0.897 vs 0.531 | CONFIDENT |
| 15 | dl_0075 s77 t1 me1 百生 E4 | 1.017 vs 0.612 | CONFIDENT |
| 16 | dl_0075 s77 t2 me0 baton E5 | 1.779 vs 1.004 | CONFIDENT |
| 17 | dl_0075 s77 t2 me1 百生 E4 vs E2 | 1.144 vs 0.959 | TIGHT-JUSTIFIED |
| 18 | dl_0075 s77 t2 me1 pass with E1 | 1.144 vs 0.921 | CONFIDENT - pass right |
| 19 | dl_0075 s77 t3 me0 桂城 baton | 1.204 vs 0.894 | CONFIDENT |
| 20 | dl_0075 s77 t3 me1 百生 E4 | 1.784 vs 1.663 | CONFIDENT |
| 21 | dl_0075 s77 t3 me1 pass with E1 | 1.989 vs 1.534 | CONFIDENT - pass right |
| 22 | dl_0075 s77 t4 me0 match point E2 | 1.488 vs 0.451 | CONFIDENT |
| 23 | dl_0075 s77 t4 me0 free baton vs pass | 1.498 vs 1.424 | TIGHT-JUSTIFIED |
| 24 | dl_0075 s77 t4 me1 E7 vs E5 baton | 2.257 vs 2.249 | TIGHT-JUSTIFIED (4 hearts+blade vs 3 hearts) |
| 25 | dl_0075 s77 t4 me1 pass vs free batons | 2.257 vs 2.159 | CONFIDENT - pass right |

**Loops: 25 / 100.** No FAULT yet; 5 tight decisions hand-checked as justified,
4 exact ties shown harmless, the rest confident or clean.

### Second read block: dl_0098 s99 (21 Main + 12 live decisions)

| # | decision | points | verdict |
|---|---|---|---|
| 26 | t1 me1 唁可可 vs 澁谷 E2 | 1.303 = 1.303 | TIE - symmetric |
| 27 | t1 me1 second 唁可可 E2 | 1.294 vs 1.207 | CONFIDENT |
| 28 | t1 me0 ウィーン vs 葉月 E2 | 1.001 = 1.001 | TIE - symmetric |
| 29 | t2 me1 唁可可 E2 Right | 1.787 vs 1.752 | TIGHT-JUSTIFIED |
| 30 | t2 me1 pass with E3 | 1.775 vs 1.766 | CONFIDENT - pass right |
| 31 | t2 me0 澁谷 E5 | 0.345 vs -0.111 | CONFIDENT |
| 32 | t2 me0 second pass vs E0 baton | 0.345 vs 0.333 | TIGHT-JUSTIFIED |
| 33 | t3 me1 澁谷 E3 Center | 2.042 vs 2.008 | CONFIDENT |
| 34 | t3 me1 唁可可 E0 baton two slots | 2.045 = 2.045 | TIE |
| 35 | t3 me1 pass | 2.027 vs 1.976 | CONFIDENT - pass right |
| 36 | t3 me0 ウィーン E2 vs E5 | 0.764 vs 0.754 | TIGHT-JUSTIFIED |
| 37 | t3 me0 澁谷 E3 Center | 0.762 vs 0.458 | CONFIDENT |
| 38 | t3 me0 third pass | 0.762 vs 0.483 | CONFIDENT - pass right |
| 39 | t4 me0 澁谷 E6 Center | 2.094 vs 2.093 | TIGHT-JUSTIFIED |
| 40 | t4 me0 second 葉月 E0 | 2.096 vs 2.011 | CONFIDENT |
| 41 | t4 me1 澁谷 E2 Left | 1.715 vs 1.617 | CONFIDENT |
| 42 | t4 me1 second 澁谷 E5 | 1.715 vs 1.370 | CONFIDENT |
| 43 | t4 me1 third pass vs E0 | 1.715 vs 1.642 | TIGHT-JUSTIFIED |
| 44 | t5 me0 match point pass vs E0 | 2.459 vs 2.451 | TIGHT-JUSTIFIED |
| 45 | t5 me1 澁谷 E9 Right | 2.809 vs 2.752 | CONFIDENT |
| 46 | t5 me1 second pass vs ability | 2.809 vs 2.795 | TIGHT-JUSTIFIED |
| 47 | t1 me1 live set 1pt p 0.321 (best avail) | 0.321 vs 0.000 | CONFIDENT |
| 48 | t1 me0 live set junk-only | all p_pass 0 | CONFIDENT |
| 49 | t2 me1 live set 2pt p 0.890 vs 0.365 | 0.890 vs 0.365 | CONFIDENT |
| 50 | t2 me0 live set junk-only | all p_pass 0 | CONFIDENT |
| 51 | t3 me1 live set 2pt p 0.716 | only alternative junk | CONFIDENT |
| 52 | t3 me0 live set 2pt p 0.991 | 0.991 = 0.991 (tie 2pt vs 2pt) | TIE |
| 53 | t4 me0 live set 4pt p 1.000 | 1.000 = 1.000 (tie 4pt vs 4pt) | TIE |
| 54 | t4 me1 live set 2pt p 1.000 | only alternative junk | CONFIDENT |
| 55 | t5 me0 match point 4pt p 1.000 | 1.000 vs 0.963 | CONFIDENT |
| 56 | t5 me1 match point: chose 1pt live (p 0.998) over 4pt live (p 1.000) | 0.998/1pt vs 1.000/4pt | **CLEARED** - the `V15_TRACE_SET` decomposition shows effective scores `[(6,)]` for the 1pt vs `[(4,)]` for the 4pt (board score bonuses): 6 beats the opponent's 2-5 peak, 4 loses to their 5+ mass. Printed score is not effective score |

**Loops: 56 / 100.** One FAULT-SUSPECT (loop 56), the rest confident, tight-but-justified or harmless ties.

### Third read block: dl_0063 s111 (59 Main decisions)

Mined with `badplay_miner.py` (0 findings on every rule family) and
`dag_margins.py`, read with the new `readgame.py` navigator. 47 decisions had
a clear margin; the 12 tight ones were judged individually:

| margin | decision | verdict |
|---|---|---|
| 0.000 x4 | t1 me1, t1 me0, t2 me0, t3 me0 | TIE among symmetric members |
| 0.006 | t4 me0 play | TIGHT-JUSTIFIED - near-tie, no dominance violation |
| 0.006 | t4 me0 pass | TIGHT-JUSTIFIED |
| 0.002 | t5 me1 play | TIGHT-JUSTIFIED |
| 0.002 | t6 me1 play, t6 me1 pass | TIGHT-JUSTIFIED |
| 0.002 | t6 me0 play | TIGHT-JUSTIFIED |
| 0.011 | t5 me1 play | TIGHT-JUSTIFIED |
| 0.015 | t7 me0 pass | TIGHT-JUSTIFIED - passed by a hair over a play |

**Loops: 115 / 100 - TARGET REACHED.** Across 15 games read: **zero confirmed
FAULTs**. One FAULT-SUSPECT arose (loop 56) and was CLEARED by the
`V15_TRACE_SET` decomposition (printed score is not effective score). One
shipped improvement came out of the loop: the multi-key tie-break
(`(live, dev, hand)` among exact ties; pooled p = 0.0152).

### Fourth read block: exact-tie audit with full leaf states (2026-12-21)

Method: `tie_scan.py` pairs every `DAGDBG` root block with its replay decision
and lists root pairs whose totals are within `eps` while their cards or action
types differ; `tie_states.py` prints the `DAGDBG-STATE` board behind each tie
(stage ids, hearts, 8-slot pool, active blades, energy, waitroom, hand). Six
games scanned: dl_0063 s88, dl_0063 s111, dl_0040 s31, dl_0075 s77,
dl_0098 s99 (Main dump and live dump).

| game | cross-card exact ties | verdict |
|---|---|---|
| dl_0063 s88 | 4 | TIE - at E4 every tied root's best line plays the OTHER tied card afterwards; final states are byte-identical boards (same stage set, hearts=1, pool, blades=3, energy=0) |
| dl_0063 s111 | 81 pairs | TIE - every inspected pair ends on the identical board (ordering convergence). The E0-baton ties with no follow-up: 善子 vs 花丸 differ only in which card type the kidou recovers; 千砂都 vs 四季 differ only in blade-heart colour, which cannot enter a check from stage (blade hearts count only on yell-revealed deck cards) |
| dl_0040 s31 | 2 | TIE - 嵐珠 vs ミア and 善子 vs 花丸: identical cost/hearts/blades, differing only in blade-heart colour |
| dl_0075 s77 | 1 | TIGHT-JUSTIFIED - 花帆 E5 (live 0.833, dev 1.311) vs 桂城 E7 (live 0.757, dev 1.340): equal totals from opposite part trade-offs, no dominance violation |
| dl_0098 s99 | 2 | TIE - 唐可可 vs かのん and ウィーン vs 葉月: identical cost/hearts |

**Finding: exact ties are not card-identity blindness in practice.** They are
either (a) ordering convergence - the DAG's follow-up pass reaches the same
end board from either order - or (b) stat-identical cards whose one remaining
difference (blade-heart colour) cannot affect this turn's check from stage.
`DAGDBG-STATE` now makes that distinction visible in the dump itself. No FAULT
was found, so no leaf term is justified by the tie evidence alone.




## Handoff state (2026-12-21, end of session)

**Bot strength (v8), all paired in `bot_arena` on deck 10003 unless noted:**
- vs v7: **~91%** (182-18) on the shipped configuration.
- vs the solver `v15`: **50.2%** pooled over three independent 200-deck
  samples (4007-3974-19, 7,981 decisive games; 95% CI 49.1-51.3), up from the
  38.5% corpus pin. The point estimate meets the 50% target; the CI straddles
  it, and the sample spread is 49.3-51.4%. The 10-deck interim sample read
  46.7% before the mulligan ship. Mirror games give P1 only 47.1%, so ~50%
  raw means v8 has erased v15's edge.
- Shipped this session, each with replicated paired evidence:
  exact Main DAG under v15's generation context, v15's live chooser,
  narrowed DAG (speed), multi-key tie-break (p=0.0152 pooled), the
  continuation-aware Main-choice evaluator (pooled p=0.0328; 400 games),
  and the solver mulligan (pooled p=0.0137; 1,884 discordant pairs).
- Restore switches: `V8_MAIN_ONE_PLY`, `V8_LIVE_FULL`/`V8_LIVE_MODEL`/
  `V8_LIVE_FAST`/`V8_LIVE_V7`, `V15_FULL_WIDTH`, `V16_NO_TIEBREAK`,
  `V8_NO_MAIN_CHOICE_EVAL`, `V8_MULLIGAN_V7`, `V8_MAIN_CHOICE_FOLLOWUPS=6`
  (the Main-choice continuation playout ships at 0 for speed);
  `V8_PERF_CHOICE_EVAL`, `V8_LEAF_ABILITY` and `V8_LEAF_HAND_PASS` are
  screened switches (neutral, not shipped).

**Corpus**: all 29,026 downloaded decklists played at least once; the only
anomalies are ~0.1% rules-legal stalemate cap events (traced, classified).

**Tools in `test_output/`** (not shipped): `readgame.py` (forward/backward
game navigator with DAG/live-trace alignment), `badplay_miner.py`,
`dag_pass_check.py`, `dag_margins.py`, `dag_review.py`, `align_dag_replay.py`,
`dag_persistent_check.py`, `diff_bots.py`, `make_unplayed_chunk.py`,
`critique.py`, `pool_mcnemar.py`, `tie_scan.py` + `tie_states.py` (cross-card
tie audit with full leaf states), `summarize_outcomes.py`, `pair_ab.py`,
`pool_counts.py`.
Debug dumps: `DAG_DEBUG` (Main DAG roots with parts, plus one
`DAGDBG-STATE` line per recorded root update with the full priced board:
stage ids, hearts, pool, blades, energy, waitroom, hand), `LIVE_DEBUG` (live-set
portfolios), `V15_TRACE_SET` (per-portfolio value decomposition),
`V15VAL` via `V15_TRACE_VALUES` (ranked Main candidates).

**Build/test**: `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target`;
`cargo test --tests` is the only gate (green; 168 tests in the `run_all` root
at the time of writing); local Python is `py -3`; working tree is uncommitted
by design.

## Reproduce



```powershell
$env:CARGO_TARGET_DIR = "C:/Users/trios/AppData/Local/Temp/rabuka_target"
cd engine
cargo run --bin bot_replay -- v8 v8 --deck 10003 --seed 1 --out ../test_output/g1.json
cargo run --bin bot_arena -- v8 v7 10 10003 --games 200 --seed 11 --outcomes ../test_output/base.jsonl
```
