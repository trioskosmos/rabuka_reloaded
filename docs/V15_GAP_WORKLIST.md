# v15 gap worklist (from guide-vs-code review, 2026-11-25)

Rule: every engine change is A/B-measured with `bot_arena` (paired both seats,
same seeds) before it is shipped. Neutral or negative arms are gated behind an
env flag, default OFF, or removed. Status legend: [ ] pending, [~] implemented /
awaiting measurement, [x] measured and resolved, [!] measured negative/neutral.

## Tier 1 — concrete bugs

- [x] **B1. `project_live_start_full_cached` missing Rule 8.2.2 draw-on-set.**
  Fixed: uses `make_fair_search_root` (no deck-order peeking) and draws
  `live_hand_indices.len() + junk_hand_indices.len()` cards (previously only
  drew `live_ids.len()` and read real deck order), so hand size and
  `main_deck.len()` are fair and exact for LiveStart hand-size checks and
  mid-yell refresh.
- [x] **B2. `choice_eval::choose_choice_action` blind spots.** Fixed:
  card-quality hand value instead of `hand.len()*0.025`; dedup key now includes
  card indices / ability index / baton flag so modal `ChoiceOption`s with
  `card_id=None` are not collapsed; fair-shuffled root via
  `main_dag::make_fair_search_root` instead of real deck order.
- A/B for B1+B2 (200 games/seat, both seats, same seeds, vs pre-fix binary):
  `aqours_cup` 25/24 (p=1.00), `fade deck` 24/33 (p=0.29), `_tmp_sumire22`
  27/19 (p=0.30), `5CP3Z idou` 7/11 (p=0.48). All neutral; kept as
  correctness fixes (no significant strength change in either direction).
- [!] **B3. `settle_main_clone` resolves in-DAG Main choices with v8.**
  Tried `V15_MAIN_CHOICE=1` using `choice_eval::choose_main_choice_action` in
  every pending choice inside every DAG leaf. Measured ~30× slower (200-game
  run exceeded 5 minutes vs 17s) because each leaf recursively evaluates more
  leaves. Reverted; top-level Main choices already use the v15 choice evaluator
  in `solver/mod.rs`. Do not retry this shape.
- [x] **B4. `estimate_live_success_score_bonus` misses mid-yell refresh.**
  It checked `deck_refreshed_this_turn` before yell, so a refresh caused by
  `blades > main_deck.len()` during yell did not grant the `リフレッシュ`
  score+2 bonus. Fixed: mid-yell refresh is now detected from `blades` vs
  remaining deck. A/B pending.
- [ ] **B5. `choose_main_choice_action` / in-DAG choice chains >4 abort.**
  `settle_main_clone` gives up after 4 pending choices; branches with a longer
  chain are dropped from Pass 2 instead of evaluated.
- [x] **B6. `v8_model::commitment_of` returned `Observed` during `Phase::Main` for Second Attacker (SHIPPED).**
  Found by reading `v15 vs v8` losses turn-by-turn (Nijigaku G2 T6, Aqours G8 T5):
  during `Phase::Main`, `opp.live_card_zone` is always empty (`0` cards), so
  returning `Commitment::Observed` caused `OppModel::build` to read `0` as
  "opponent already folded (`pass_prob = 0`)", flattening `live_v` to a constant
  100% win (`1.0500` / `1.1750`) on every Second-Attacker Main phase (including
  `2-2` match point). Fixed by returning `Commitment::Unobserved` during
  `Phase::Main` (`V15_OLD_MAIN_COMMIT=1` restores pre-fix for ablation).
  Paired A/B (`v15 vs v8`, 200g/seat = 400g/deck, seed 11, 5 decks):
  `aqours_cup` 74.75→78.00% (**+3.25 pp**, 4/17, **p=0.0072**),
  `nijigaku_cup` 69.25→72.50% (**+3.25 pp**, 11/24, **p=0.0410**),
  `5CP3Z idou` 71.38→73.75% (+2.38 pp, 12/22, p=0.1215),
  `bp8_1YCV04` 67.88→68.88% (+1.00 pp, 13/17, p=0.5847),
  `bp8_2K6640` 66.12→69.00% (+2.88 pp, 17/29, p=0.1038);
  **pooled (2,000 games): 69.88→72.42% (+2.55 pp, 57/109, p=0.00007)**. Zero speed cost.
- [x] **B7. `live_game::continuation_adjustment` 0-live > 1-live monotonicity inversion (SHIPPED).**
  Found by reading post-B6 `5CP3Z` G8 T3 (where `v15` held five 2-costs and 1 live
  card, yet discarded its *only* live to `bp2-007-R`'s Debut cost): `live_dig_credit`
  added a positive bonus `+(p_with - p_base) * fold_pen` (~+0.15) when folding with
  `hand_lives_after == 0` vs `0.0` when `>= 1`, making 0 lives score strictly higher
  than 1 live across Main/Choice states. Fixed to `-(1 - p_with) * fold_pen` on
  0-live folds (`V15_OLD_STARVE_SIGN=1` restores pre-fix).
  Incremental A/B over B6 (2,000g, 5 decks): +0.30 pp (13/19; `5CP3Z` +0.75 pp,
  `bp8_1YCV04` +0.75 pp). **Combined B6+B7 vs original v15 (2,000g, 5 decks):**
  `aqours_cup` 74.75→78.00% (**+3.25 pp, p=0.0106**),
  `nijigaku_cup` 69.25→72.75% (**+3.50 pp, p=0.0288**),
  `5CP3Z idou` 71.38→74.50% (**+3.12 pp, p=0.0470**),
  `bp8_1YCV04` 67.88→69.62% (+1.75 pp),
  `bp8_2K6640` 66.12→68.75% (+2.62 pp);
  **pooled: 69.88→72.72% (+2.85 pp, 58/116 = 2:1 discordant, p=0.00001)**.
- [x] **B8. `shuffle_fair_deck` hashed `action_history.len()`, causing `LiveCardSet` oscillation → engine repetition DRAW (SHIPPED).**
  Found by inspecting `hasunosora_cup` G9 T3 (up `2-0`, ended in a Draw): each
  `SelectLiveCard` click incremented `gs.action_history.len()`, changing the
  `shuffle_fair_deck` permutation inside `project_live_start_full_cached` and
  flipping close portfolios back and forth until the engine's repetition
  detector forced a draw. Fixed by using a phase-invariant seed during
  `LiveCardSet*` / `Mulligan*` (`V15_OLD_FAIR_SEED=1` restores pre-fix).
  Eliminated **8/8 loop draws across 1,600 games** (`hasunosora_cup` 1→0,
  `aqours_cup` 2→0, `nijigaku_cup` 2→0, `muse_cup` 3→0).
- [x] **B10. Q213 non-live eviction short-circuited on the first seat (SHIPPED, default ON).**
  Found by reading `bp8_1YCV04` G1/G7 turn-by-turn: a player set **member**
  cards (`PL!HS-bp8-004-P` 百生吟子 / `HS-bp8-008-P` 桂城泉) as live-set junk;
  the engine left them in the live zone, awarded a free success via rule
  8.4.3.2, and moved a **member card into the success zone** (8.4.7 violation).
  Root cause: the Q213 eviction at the `LiveCardSetSecondAttacker →
  FirstAttackerPerformance` transition used `.any()` over the two seats, which
  stops at the first `true`; when the first attacker had junk, the second
  attacker's zone was never evicted. Fixed to evict both seats unconditionally,
  and `first_placeable_index` now also requires `c.is_live()` (defence in depth
  — `can_place_card_in_zone` only checks printed/dynamic restrictions).
  `V15_OLD_Q213=1` restores the old behaviour for ablation and the new
  `both_seats_junk_members_are_evicted_and_never_reach_success_zone` regression
  fails under it. Paired A/B (200g/seat × 6 decks, seed 11): pooled
  **71.71%→71.62% (−0.08 pp, 274/−276, p=0.966)** — neutral overall, with
  large per-deck swings (hasu +4.0 pp p=0.037, muse +4.0, niji −4.5, aqours
  −2.0), so it is shipped as a rule-correctness fix like B1/B2.
- [x] **B9. `cannot_live_players` skipped junk-cycling AND returned pre-live-phase `table.value` in `main_dag` (SHIPPED).**
  Found by reading `hasunosora_cup` G1/G5/G6/G7 (cards with `ライブできない` like
  `PL!HS-bp2-014-N` 大沢瑠璃乃 and `PL!SP-bp1-001-R/P` 澁谷かのん):
  (a) `solve_live_set_adversarial_inner` early-returned `(Vec::new(), Vec::new())`,
  refusing to cycle up to 3 junk cards (violating Official Q68 / Rule 8.2.2) and
  broadcasting open `c1=0` folds as First Attacker;
  (b) `evaluate_live_phase_value_v14_ext` early-returned pre-live-phase
  `table.value(my_succ, opp_succ, i_am_first)` instead of evaluating the Fold
  portfolio against `opp`, giving `cannot_live` a +0.12–0.25 phantom EV bonus
  in `main_dag` (tricking `v15` into playing `cannot_live` on `1-2` opponent
  match point). Also fixed `observed` in `build_opponent_archetypes` to only
  be true in `LiveCardSetSecondAttacker`. (`V15_OLD_CANNOT_LIVE=1` restores
  pre-fix.)
  **Paired A/B B8+B9 (`v15 vs v8`, 400g/deck, both seats, seed 11):**
  `hasunosora_cup` 69.38→73.00% (**+3.62 pp**, +42/-27, p=0.091, draws 1→0),
  `aqours_cup` 78.00→77.25% (-0.75 pp, +4/-6, draws 2→0),
  `nijigaku_cup` 72.75→72.75% (+0.00 pp, +7/-6, draws 2→0),
  `muse_cup` 64.38→64.50% (+0.12 pp, +5/-3, draws 3→0);
  **pooled (1,600g): 71.12→71.88% (+0.75 pp, +58/-42, draws 8→0)**. Zero speed cost.

## Tier 2 — structural blind spots

- [!] **S1. Double-baton reachability.** `V15_DOUBLE_BATON=1` arm added (two
  stage costs + bonus). Paired A/B neutral on three decks (p = 1.00 / 0.85 /
  0.25). Default OFF; v15 unchanged.
- [!] **S2. Stage geometry / Center anchoring.** Pass 1 tied all three slots
  when no immediate Center ability. Added `V15_CENTER_SETUP=1` (default OFF)
  to give a small Pass-1 boost to Center placement when a Center-gated card is
  in hand/deck. A/B pending.
- [ ] **S3. Tribal/unit continuity and group/name Baton restrictions.**
  `c > max_stage_cost && c <= next_budget` assumes any stage member can Baton
  into any higher-cost card. Deferred: a blanket group filter would wrongly
  reject legal cross-group batons; needs card-level restriction decoding, not
  a heuristic.
- [!] **S4. Match-point (`千秋楽`) continuation discount.** `live_p_cont` was
  discarded. Added `V15_MATCHPOINT=1` (default OFF): a thread-local root dev
  value lets the leaf price next-turn development as
  `p_cont * (dev_v - dev_v_root)` only at 2-2/2-x match points. A/B pending.
- [!] **S5. Mulligan archetypes.** Added `V15_MULLIGAN_FIX=1` (default OFF):
  credits kept T1 starter abilities (draw/dig/recover/untap/ramp) and blades,
  rewards a deliberate 2+2 opening, and classes early lives by actual
  `need_heart <= 6` instead of `score <= 4`. T2→T3 bridge and
  first/second-attacker awareness still pending. A/B pending.
- [!] **S6. Waitroom economy / deck thinning / refresh timing.** Added
  `V15_WAITROOM=1` (default OFF) crediting recoverable cheap members in the
  waitroom; measured **inert** (0/0 discordant on both decks). Mid-yell refresh
  bonus blind fixed in B4. `JunkCtx` refresh-distance and blade-density terms
  not attempted.
- [!] **S7. Multi-live pair ordering.** Pairs sorted by `need_sum` ascending
  and capped at 6, so high-score closeout pairs were starved. Added
  `V15_PAIR_ORDER=1` (default OFF) to rank pairs by printed score and raise the
  cap to 8. A/B pending. `allow_2live` on 0-0 turns still untouched.
- [x] **S8. Binomial yell-score distribution.** `yell_score_distribution_from_count`
  used with-replacement sampling even on small late-game decks. Fixed to exact
  hypergeometric `C(K,k)·C(N-K,n-k)/C(N,n)`. A/B pending.
- [!] **S9. Narrow `LiveSuccess` bonus recognition.** Added `V15_S9_SCORE_BONUS=1`
  (default OFF) in `estimate_live_success_score_bonus` covering stage-heart
  superiority (`PL!-bp3-026-L`), excess-color-heart scaling (`PL!N-bp8-029-L`),
  flipped `b_heart05 >= 5` (`PL!-bp8-022-L`), top-5 mill hit (`PL!N-bp8-030-L`),
  and energy thresholds. Paired A/B (400g/deck, both seats, seed 11):
  `muse_cup` 64.50→64.75% (+0.25 pp, +1/-0), `bp8_2K6640` 68.00→68.00% (+0.00 pp,
  +2/-2); pooled +0.12 pp (+3/-2, p=1.0). Stays OFF.
- [!] **S10. Energy/colour-blind `board_adv`.** Added shared `board_advantage()`
  and `V15_BOARD_ADV=1` (default OFF) to add a bounded energy-lead term.
  Colour alignment is still only priced in `main_dag`'s leaf, not here. A/B pending.
- [ ] **S13. BP08 prerequisite planning (NEW).** Reading BP08 games shows v15
  executes the abilities (e.g. `PL!HS-bp8-004`'s ability-theft 起動 on T4/T5/T6)
  but its leaf prices only resulting hearts/blades/stage cost. It cannot plan
  around the conditions those cards need: deck ≥35 for `bp8-019`'s +2 score,
  keeping 桂城泉 active for `bp8-007`'s activation lock, flashing 徒町小鈴 for
  `bp8-001`'s +2 energy, or choosing a high-value 登場 to steal. None of the
  existing neutral arms addresses this. Added `V15_BP8_COND=1` (small leaf
  bonus while a deck-size-gated live is still payable); paired A/B changed
  **0 of 200 games on each of the three decks**, so it never affects a decision
  and stays OFF. S13 remains open — the prerequisite effect is real in the
  card text, but a coarse leaf bonus is not the lever.
- [ ] **S11. Stochastic root noise.** `make_fair_search_root` uses one shuffle;
  a `look-top-N` or `draw` root can be accepted/rejected on one permutation.
  Deferred: full-DAG 4-world CRN was already measured neutral (§4.9), and a
  correct targeted fix needs per-action multi-root DAG evaluation plumbing.
- [!] **S12. Static follow-up ordering.** Pass 2/3 ranked by `cost + 2*blade`
  (+6 for abilities), pruning cheap colour fixers / untappers / rampers.
  Centralised into `followup_priority`; added `V15_FOLLOWUP_ORDER=1` (default
  OFF) crediting recovery/look/untap/ramp ability text and cheap cost-2 cards.
  A/B pending.
- [!] **S14. `opp_pass = 0` from `bar = score_median_hearts(2 * set_size)`
  (found by game-reading 2026-11-26, measured NEUTRAL — stays OFF).** Reading
  `hasunosora_cup` G1 T3 (P2 at `1-2` match point, holding `PL!HS-bp2-025-L`
  score 3 with `p_pass = 0.944`): v15 chose the score-1 `PL!HS-PR-012-PR`
  instead. `V15_TRACE_SET=1` showed `p_opp=0.000` — the calibrated opponent
  model derived `bar = score_median_hearts(2*3) = 14` hearts for the first
  attacker's 3-card set, so `clears` asserted an automatic opponent fold even
  though their 6-heart / 3-blade board cleared a 2-point live (they scored).
  With `p_opp=0` the score comparison is dead, so a 94% score-3 live is valued
  *below* a 100% score-1 live. `V15_OPP_BAR=1` caps the bar by the score their
  public `score_dist` can plausibly reach (`bar >= 10` only) via a new
  v15-only `OppModel::build_for_solver` (v8 keeps the original bar so paired
  A/B is clean). The arm flips the exact decision to the score-3 live, but
  paired both-seats A/B (`v15 vs v8`, 200g/seat × 5 decks, seed 11) is flat:
  final late-game-only arm (`bar >= 10 && both successes >= 1`) pooled
  **72.40%→72.55% (+0.15 pp, 11/−8, p=0.6476)**; the ungated cap was −0.15 pp
  (p=0.76) and the all-bars cap −0.50 pp (p=0.30). Kept default OFF per the
  arm rule. The permanent
  `V15_TRACE_SET=1` diagnostic (prints every live-set portfolio's `p_opp`,
  `p_pass`, score distribution and value to stderr) stays in the code.

## Japanese guide cross-check (2026-11-26)

Read miya_duel「ラブカの基本的なプレイについて」(温存 / score-band doctrine),
kasiwamoti「教科書」「本気で強くなりたい人に向けて」(先取 tempo / per-turn
score curves), miumi「よくある盤面のライブ成功確率」, 信綱「ラブカの基本のき」,
the official comprehensive rules v1.09 and wikiwiki. Already modelled:
score→heart bands (1pt 3–4, 2pt 5–6 = `SCORE_MEDIAN`); exact live-success from
the actual deck's blade-heart mix (`FlipSampler` / `exact_pass_probability_with_refresh`);
reading the opponent's max score from their public hearts/blades (`OppModel.score_dist`);
ALL set lives must pass (portfolio `p_pass`); 千秋楽 tie cannot place at 2 and
the sole placer takes first (`tie_next_scores`, rule 8.4.13); the 3-card
face-down bluff + junk draw (`max_slots = 3`, forced junk); the second-attacker
information advantage (`commitment_of`). Remaining gaps are (a) the bot is
deck-agnostic — guides memorise per-deck score curves (果林 `2→3→6→7`,
エマ `1→3→5→9→15`) and per-deck mulligan keeps (S5); (b) lead-tempo — guides say
a 1-point lead buys a whole hand-fixing / conservation turn. Tested
`V15_LEAD_FILTER` (`filter_credit × 1.5` when ahead): pooled 72.40→72.50%
(+0.10 pp, 14/−12, p=0.845) — neutral, reverted. S14 is the third gap: the
guide says read the opponent's score off their board, but `bar = 14` asserted
an automatic fold. Fixes on these knobs are neutral, so the live-phase model is
at a local optimum for the current leaf; further gains likely need a
deck-specific game plan rather than another scalar knob.

## Do not re-chase (already measured flat/negative)

- Opponent Live-Set hidden info / bluffing / CFR+ — even omniscient `vbr15`
  ~0 pp (`docs/MATH_SOLVER_DESIGN.md` §4.9).
- 2-turn Main lookahead (`v13`/`v14`/`v16`), wider DAG, SPSA leaf weights,
  naive offline value-net regression.

## Arm A/B results (200 games/seat, both seats, paired, seed 11)

| Arm | `aqours_cup` | `fade deck` | Verdict |
|---|---:|---:|---|
| `V15_PAIR_ORDER` | 55.0→55.0 (2/2, p=1.00) | 57.0→57.5 (0/1, p=1.00) | neutral |
| `V15_FOLLOWUP_ORDER` | 55.0→53.0 (8/4, p=0.39) | 57.0→57.5 (2/3, p=1.00) | neutral |
| `V15_MULLIGAN_FIX` | 55.0→52.5 (52/47, p=0.69) | 57.0→53.5 (52/45, p=0.54) | negative trend, no win |
| `V15_BOARD_ADV` | 55.0→54.0 (2/0, p=0.50) | 57.0→57.0 (0/0, p=1.00) | neutral |
| `V15_CENTER_SETUP` | 55.0→55.0 (0/0, p=1.00) | 57.0→51.5 (23/12, p=0.09) | negative trend |
| `V15_WAITROOM` | 55.0→55.0 (0/0, p=1.00) | 57.0→57.0 (0/0, p=1.00) | inert |
| `V15_MATCHPOINT` | 55.0→55.5 (15/16, p=1.00) | 57.0→57.5 (10/11, p=1.00) | neutral |
| `V15_DOUBLE_BATON` (earlier batch) | 15/16 p=1.00 | 13/15 p=0.85 | neutral |

No arm cleared promotion in the earlier 200g/seat pass — **however**, a follow-up
code audit (2026-11-25) found concrete bugs in several of those arms (`V15_WAITROOM`
was computed and never added to `dev_v`, `V15_CENTER_SETUP` ran after Pass 1 already
chose `best_root_idx`, `V15_MULLIGAN_FIX` credited two 4-costs as a `2+2` opening,
and B1 only drew `live_ids.len()` from the unshuffled real deck).

## Follow-up audit, bug fixes & Main-phase ceiling probe (2026-11-25)

### 1. Main-phase ceiling probe (`v15probe` vs `v15`, both seats)
Unlike the Live-Set phase (`vbr15` ≈ 49.75%, ~0 pp ceiling), the **Main phase has
+8–10 pp of real headroom** left on the table:

| Probe | Deck | P1 (`v15probe`) | P2 (`v15probe`) | Both Seats |
|---|---|---:|---:|---:|
| `V15_PROBE_OMNISCIENT=1` (100g/seat) | `aqours_cup` | 66–31 (3d) | 52–48 | **118–79 (59.9%)** |
| `V15_PROBE_OMNISCIENT=1` (100g/seat) | `5CP3Z idou` | 60–40 | 55–43 (2d) | **115–83 (58.1%)** |
| **Omniscient combined (400g)** | 2 decks | 126–71 | 107–91 | **233–162 (59.0%, +9.0 pp)** |
| `V15_PROBE_DETS=8` (100% fair CRN, 50g/seat) | `aqours_cup` | 32–14 (4d) | 20–29 (1d) | **52–43 (54.7%, +4.7 pp)** |

### 2. Re-measured fixed arms (`v15` vs `v8`, 400g/deck, seed 11 + holdout seed 23)

| Arm | `aqours_cup` | `5CP3Z idou` | `nijigaku_cup` | Total | Δ vs Base |
|---|---:|---:|---:|---:|---:|
| **`v15` Base (seed 11)** | 301–97 | 294–106 | 279–120 | **874–323 (73.02%)** | — |
| **`V15_WAITROOM=1` (seed 11, wired into `dev_v`)** | **307–91** | **299–99** | **293–104** | **899–294 (75.36%)** | **+2.34 pp (+25 wins)** |
| **`V15_WAITROOM=1` (holdout seed 23)** | **303–96** (vs 300–99) | 288–112 (vs 294–106) | **297–100** (vs 293–106) | **888–308** (vs 887–311) | **+0.25 pp** (pooled 2,400g: **+1.27 pp**, 5/6 cells positive) |
| **`V15_MULLIGAN_FIX=1` (seed 11, `cost<=2` fix)** | **310–88** | 290–110 | **283–116** | **883–314 (73.77%)** | **+0.75 pp** |
| **`V15_FAST_CHOICE=1` (seed 11, O(1) in-DAG)** | 301–97 (25.8s vs 52.5s) | 290–110 (11.1s vs 15.3s) | 275–123 (15.5s vs 47.8s) | **866–330 (72.41%)** | −0.61 pp, **2.2× faster** |
| **`V15_CENTER_SETUP=1` (seed 11, wired into `dev_v`)** | 301–97 | 295–105 | 279–120 | **875–322 (73.10%)** | +0.08 pp |

All arms remain default OFF pending full 6-deck both-seats validation. The strategic
takeaway is clear: **1-turn linear `dev_v` nudges cap out at ~1–2 pp**, while
**multi-turn Main-phase planning (`v15probe`) has +8–10 pp of real Elo headroom**.

### 3. New ladder candidate `v17` (`BotKind::V17`) — beats `v15` across all 3 decks & holdout seed
`v17` ([`pimc::choose_action_v17`](../engine/src/bot/solver/pimc.rs)) keeps `v15`'s exact
Mulligan, Live-Set, and Choice evaluators and triggers **100% fair full-game CRN
terminal rollouts** (`V17_DETS=12`, `horizon=12`) only on contested Main actions within
`V17_GAP=0.15` of the top DAG move, regularized by `V17_PRIOR_W=0.15` and accelerated by
`choose_live_set_fast` + O(1) `settle_main_clone_fast` (~1.0–1.6 gps, 0 timeouts).

| Matchup (`v17` vs `v15`, both seats) | P1 (`v17`) | P2 (`v17`) | Combined | Win Rate |
|---|---:|---:|---:|---:|
| `aqours_cup` (seed 11, 200g) | 55–44 (1d) | 48–51 (1d) | **103–95** | **52.02%** |
| `5CP3Z idou` (seed 11, 200g) | 62–38 | 44–55 (1d) | **106–93** | **53.27%** |
| `5CP3Z idou` (**holdout seed 23**, 200g) | 53–47 | 59–40 (1d) | **112–87** | **56.28%** |
| `nijigaku_cup` (seed 11, 200g) | 53–46 (1d) | 52–47 (1d) | **105–93** | **53.03%** |
| **Total (800g, 3 decks, 2 seeds)** | **223–175** | **203–193** | **426–368** | **53.65% (+3.65 pp, p=0.043)** |

Ablations confirming mechanism:
- Dropping prior regularization (`V17_PRIOR_W=0, V17_GAP=0.25, D16` on `5CP3Z idou` seed 11): **98–102 (49.0%)** vs default **106–93 (53.3%)** — prior regularization + tight gap is load-bearing.
- Switching rollout live-set to `v8` (`V17_LIVE_MODE=2` on `aqours_cup`): **101–97 (51.0%)** vs `L1` (`choose_live_set_fast`) **103–95 (52.0%)**.
- Late-game `include_multi` in `choose_live_set_fast` + Successive Halving (`D14`): helped `nijigaku_cup` (**111–88 = 55.8%**) but regressed `aqours_cup` (**94–104 = 47.5%**) and `5CP3Z idou` (**88–111 = 44.2%**); both reverted/default OFF so `v17` keeps the 426–368 (53.65%) default.
- Fixed `bot_arena.rs` `ChooseFirstAttacker` P1/P2 symmetry bug (`policy_is_p1` was stuck `true`, giving P1 Second Attacker 75% of games) and wired `BotKind::choose_first_attacker` into `registry.rs` + `match_runner.rs`: `v15 vs v15` on `aqours_cup` (200g) is now **P1 100 – P2 97 (50.8%)** vs **109–88 (55.3%)** previously.

## BP08-specific arm A/B (worst/best BP08 decks, 200 games/seat, paired)

| Arm | `bp8_1YCV04` | `bp8_2K6640` | `bp8_8BQ0C` | Result |
|---|---:|---:|---:|---|
| `V15_PAIR_ORDER` | +0.5 pp (0/1) | 0 (0/0) | 0 (0/0) | neutral |
| `V15_FOLLOWUP_ORDER` | +0.5 pp (0/1) | −1.0 (2/0) | 0 (2/2) | neutral |
| `V15_MULLIGAN_FIX` | +2.0 (16/20) | +0.5 (27/28) | −3.0 (38/32) | mixed, no win |
| `V15_BOARD_ADV` | −1.0 (2/0) | 0 | −0.5 | neutral |
| `V15_CENTER_SETUP` | 0 | 0 | 0 | no effect |
| `V15_WAITROOM` | 0 | **−6.5 pp (19/6, p=0.015)** | +1.5 | harmful on the search deck |
| `V15_MATCHPOINT` | +2.0 (12/16) | 0 | −1.5 | neutral |
| `V15_BP8_COND` | 0 (0/0) | 0 (0/0) | 0 (0/0) | no decision changed |

No arm unlocks the BP08 search decks; all stay default OFF. Reading the games
shows v15 **does** use the abilities (it plays `bp8-004`'s ability-theft 起動
three times across T4–T6 in one game) — the missing piece is planning *around*
their prerequisites (deck-size for `bp8-019`, keeping 桂城泉 active for
`bp8-007`, theft-target quality), which the 1-turn leaf cannot price. That is a
new gap, distinct from the already-measured arms. See
[`docs/archive/BOT_NEXT_ARCHITECTURE.md`](archive/BOT_NEXT_ARCHITECTURE.md) for the Zero-ML vs.
Neural roadmap and 2024–2026 TCG AI reality check.

## Strong-decks value reading (subagent, re-mapped values)

- Both strong decks win on **card identity**, not on fine-grained value:
  8BQ0C L147 (winner) played `bp7-007-P` at **2.3639 vs Pass 1.4433**
  (Δ0.92); 16WAQ8 L111 (winner) played `bp6-007-P` at **1.8041 vs 1.2128**
  (Δ0.59). These are the clear calls.
- 16WAQ8 nonetheless lives on near-ties: 8/10 valued decisions <0.1 apart,
  median 0.0123. Its decisive `bp8-008-SEC` 起動 at L85 ranked **2.5593 vs
  2.5565** for a plain deploy (Δ0.0028) — the replay that feeds
  `bp6-007-P`'s auto-weight is worth ~zero in the leaf.
- `bp8-017-N[ab0]` (sacrifice → recover a live) at 8BQ0C L151 ranked 1.4109,
  only 0.0659 over Pass; the recovered score-3 live became the winner's
  second success. Recovery's downstream score is invisible to one turn.
- **Root dedup bug candidate:** `deduplicate_main_actions` (`main_dag.rs:1106`)
  keys on `(type, card_id, stage_area, ability_index)` and omits
  `use_baton_touch` / `card_index`, while `dedup_choice_indices` keeps them.
  The audit shows actions for the same card at `final_cost 0` (baton) and
  `final_cost 4` in one list (8BQ0C L101/L111). New default-off arm
  `V15_DEDUP_BATON=1` adds those fields; A/B MEASURED and retested (see
  verdict summary). Behavioural check:
  inert in the 8BQ0C and 16WAQ8 one-game audits, but in 1YCV04 it flips the
  T5 decision from `UseAbility PR-026-PR` to a baton-touch `bp8-015-N` deploy
  (and shifts the following 20 decisions). Which is better is undecided until
  the win-rate A/B finishes.

## Weak-decks value reading (subagent, corrected join)

Harness caveat found and fixed: `V15VAL idx=` indexes `available_actions`,
**not** the hand, so an audit join on `card_index` paired cards with the wrong
values. `valblocks.py` now parses value blocks directly (totals descend inside
a block); its numbers reproduce the subagent's hand-corrected read exactly.

Near-ties (`total`, gap to best distinct runner-up):
- `bp8_1YCV04` L105 T4: Pass 2.4172 vs `bp8-004` theft 2.4144 — **gap 0.0028**,
  live/dev near-identical.
- L137 T5: `PR-026` recover-live 0.7191 vs deploy 0.7123 — **0.0068**.
- L157 T5: Pass 2.7137 vs `bp8-004` theft 2.7057 — **0.0080**, identical
  live/dev; the gap is exactly the hand-cost drop, so the copied 登場 is worth
  zero.
- L67 T2: exact **3-way tie at 0.3575** between Pass and two recover-live
  abilities, resolved to Pass by index order.
- `bp8_2K6640` L101 T4: deploy 2.4347 vs `N-bp8-017` recover-live 2.3971 —
  **0.0376**, with **identical `hand_v` 0.1180** despite the ability adding a
  live card.

Payoffs invisible to the decomposition: `bp8-015` deck-top-2 reorder, the
「add a live from waitroom」 起動 family, `bp8-004`'s copied 登場, and
`bp2-003`'s look-3 reorder. All are priced only through later turns. The
entire pending-choice layer is outside `V15VAL` (`main_dag.rs:1389` routes it to
`strategy_v8`), so no value numbers exist for those decisions.

Three concrete arms proposed but NOT implemented (awaiting measurement):
`V15_DIG_CREDIT` (credit realized look/search), `V15_COPY_DEBUT_CREDIT`
(price the copied 登場 on `bp8-004`), `V15_LIVE_PAYOFF_TIEBREAK` (+0.02–0.04
per live actually added, only as a near-tie tie-break). Guard: the existing
static `V15_WAITROOM` arm *hurt* 2K6640 59.5→53.0 (p=0.015), so the credit must
be tied to a realized card gain, not waitroom occupancy.

## V15_DEDUP_BATON A/B (200 games/seat, seed 11, four decks)

```
bp8_8BQ0C  disc=4/5  p=1.00000 rate=56.0->56.5
bp8_16WAQ8 disc=6/6  p=1.00000 rate=52.0->52.0
bp8_1YCV04 disc=3/11 p=0.05737 rate=47.5->51.5
bp8_2K6640 disc=6/7  p=1.00000 rate=58.0->58.5
```

Independently re-verified from the paired CSVs. **Neutral**: no deck reaches
p<0.05, three are flat, no regressions. The weak deck shows a +4.0 pp trend
(11 candidate-only vs 3 baseline-only flips) that just misses significance —
the only arm so far with a consistent *positive* direction on 1YCV04. Stays
default OFF. **Large-N retest (500 games/seat, same deck):** seed 29
`disc=14/15 p=1.0000 rate=50.2->50.4` (flat), seed 47
`disc=18/6 p=0.02266 rate=50.2->47.8` (**significant harm**). The +4 pp trend
was seed-specific noise; the arm does NOT reproduce and stays OFF.

## Delayed-payoff corpus scan (subagent, read-only)

- **Biggest invisible family: live-success score bonuses.** `estimate_live_success_score_bonus`
  (`live_solver.rs:273-328`) recognises only `リフレッシュ` and `ALLブレード`.
  ~36% of committed lives in the audits carry a different score clause — e.g.
  `PL!-bp8-022-L` +1 if ≥5 revealed cards carry `b_heart05` (**39 commits**),
  `PL!N-bp8-029-L` +1 per 2 surplus heart02 cap +3 (16), `PL!N-bp3-026-L`
  +1/+2 by success-zone scores (13). These must be added to `total_score`
  BEFORE the pass probability and score distribution are computed, not as a
  flat dev nudge (which is why `V15_BP8_COND` was inert).
- **Not a gap:** live-START score modifiers (`bp8-019` deck≥35 +2, `bp8-023`
  +3 per Edel Note in success) ARE read through `mods.effective_score`
  (`live_solver.rs:556`). Do not re-chase those.
- Counts of deferred-payoff shapes in the corpus: ライブ成功時 157 cards,
  ライブ終了時まで 282, 控え室から 242, 枚数条件 62, バトンタッチ-gated 38,
  好きな順番でデッキの上に置く (reorder) 25, 次のターン 8.
- **Game-level proof of missed payoffs:** `PL!HS-bp8-020-L` +1 at stage cost≥30
  failed **6/6** times in `theft_base` (two at 29/30 — one cost point short),
  each with an engine `gate BLOCK … action=modify_score`. `PL!N-bp8-019-N`
  +1 heart failed 2/2; in g2t5 the 3-member precondition WAS met but the
  chosen heart colour was wrong. On the two 29/30 cases the stage base cost was
  24 and the printed +5 can only reach 29, so the miss was board-limited, not
  a wrong +5 target — no planner arm warranted. Conversely `sd2-003-SD2`'s −2 cost worked
  three turns later, `-pb2-035-N`'s recovered live was set and won in MB4MA,
  and `bp6-007-P`'s auto-weight fired one decision after entry.

`V15_LIVESUCCESS_SCORE` was implemented then REMOVED: the `b_heart05 ≥5`
density estimate is inert because the decks that commit `PL!-bp8-022-L`
have **0–1** `b_heart05` cards out of 72 (measured with
`bheart05_density.py`). The 39 "committed lives" are real but their bonus
condition is unsatisfiable in those decks — no payoff was ever available.

## Under-utilized abilities across all nine decks (`declined_abilities.py`)

Offered-vs-taken for printed 起動 abilities (offers / takes / declines):
- `PL!-pb2-022-N` (sacrifice → recover a **member**): 86 / 14 / 72
- `PL!-pb2-035-N` (recover a **live**): 52 / 6 / 46
- `PL!SP-pb2-016-R` (recover a live): 46 / 2 / 44
- `PL!HS-PR-026-PR` (recover a live): 36 / 1 / 35
- `PL!N-PR-009-RM` (recover a live): 28 / 4 / 24
- `PL!HS-sd1-009-SD` 23/3, `sd1-015-SD` 21/1, `N-bp8-017-N` 25/7,
  `N-bp7-021-N` 15/0, `N-bp8-021-N` 13/1

Across the nine decks, the UseAbility/play ratio does **not** correlate with
win rate (r = −0.18): 16WAQ8 activates most (0.245) and NQ51N least (0.094)
yet both win >59%. Under-activation is a real pricing gap but not the cause of
the strong/weak split.

The whole "sacrifice → recover from waitroom" family is offered ~250 times
and taken ~35 (≈14%). Caveat: the audit view does not expose the waitroom, so
"declined" is not proof a recoverable card existed. The leaf prices a recovered
live at only 0.012 in `hand_v`, and Pass-1 values sit within 0.0068–0.0659 of
the sacrifice. Note the existing Pass-2 rescue keeps up to 2 hand-gaining
`UseAbility` branches, but Pass-1 still picks the winner.

New default-off arm `V15_RECOVER_LIVE=1`: +0.03 per live card that ACTUALLY
reached hand in the simulated child of a `UseAbility` root action. Realized-only
by design — the earlier static `V15_WAITROOM` arm hurt 2K6640 by 6.5 pp.
Behavioural check (debug, seed 11): 1YCV04 changed 31 valued decisions, while
2K6640 and 16WAQ8 were bit-identical — so the realized-only guard works.
A/B result (200 games/seat, seed 11): 1YCV04 0/3 p=0.25 (47.0→48.5),
2K6640 1/0 p=1.0 (58.0→57.5), 16WAQ8 0/0 p=1.0, 8BQ0C 5/1 p=0.21875
(56.0→54.0). **Neutral / slight negative** — the realized credit does not
turn the ~14% recovery activation rate into wins. Stays OFF.

## V15_REALIZED_PAYOFF (implemented, A/B measured — see below)

Default-off leaf term that credits payoffs which only exist AFTER a pending cost
choice resolves: `+0.05` per staged member with a non-empty `gained_abilities`
entry (bp8-004 theft) and `+0.03` per staged member also in
`recently_moved_cards()` (bp8-008 replay re-entry, which re-triggers bp6-007-P's
auto-weight). Both are real facts on a settled clone, so this prices the
*realized* effect rather than guessing from ability text. Motivation: the
bp8-008 起動 ranks 2.5593 vs 2.5565 for a plain deploy, and 16WAQ8 wins on
0.0123 median margins. Behavioural check (debug, seed 11): inert on 16WAQ8 (identical values), but
on 1YCV04 T4 the `bp8-004` theft leaf rises from 2.4144 to **2.4644** —
exactly the +0.05 gained-ability credit — and now outranks Pass. A/B result (200 games/seat, seed 11): 16WAQ8 0/0 p=1.0, 1YCV04 **5/16
p=0.02660 rate=47.5->53.0 (+5.5 pp)**, 8BQ0C 0/0 p=1.0, 2K6640 12/9
p=0.66362 rate=58.0->56.5. Pooled 17/25 p=0.27996 (+1.0 pp over 800 games).
The weak-deck gain is real and localized but does not survive Bonferroni
across 4 decks (0.1064); large-N retest: seed 29 `disc=14/14 p=1.0 rate=50.2->50.2` (flat), seed 47
`disc=14/24 p=0.14331 rate=50.2->52.2` (positive but not significant). The
+5.5 pp gain does not reproduce; arm stays **OFF**.

## What IS priced (positive check)

`choice_eval::eval_performance_state` reads `get_score_set_modifier` /
`get_score_modifier` when summing live scores (`choice_eval.rs:74-81`), so
live-start score bonuses that the engine applies as modifiers (e.g.
`bp8-019` +2 while deck≥35 and a Sumire is staged, `bp8-020` +1 at total
cost≥30) ARE visible to the check EV once they fire. The blind spot is not
score modifiers; it is effects that change future board/turn structure without
becoming a modifier (stolen 登場, replay-triggered autos, deck reorder,
recovered live cards).

## Energy-usage check (`pass_with_energy.py`)

Across the nine audits, ~40% of Pass decisions have active energy left, but
only 10–25% of those have an affordable `PlayMemberToStage` alternative. The
one striking case (16WAQ8 g1t4: Pass with 7 energy and 15 affordable plays)
resolves one decision later into a baton-touch `bp6-007-P` deploy and a 6-energy
spend — not wasted energy. No bot change from this angle.

## Measurement budget (measured, not guessed)

Release `bot_arena`, 200 games on `bp8_1YCV04`, `--jobs 8`: **27.3 s wall clock**
(~0.14 s/game). A paired 200-games/seat A/B ≈ 55 s/deck; a 1000-games/seat
single-deck retest ≈ 4.5 min. Multi-seed validation at N=1000 is therefore
cheap — the bottleneck is deciding what to test, not compute. From
`MATH_SOLVER_DESIGN.md:456-492`, ~99% of leaf cost is LiveStart projection,
and `main::choice` is 37.6% of runtime; probability code is <1%, so optimizing
the maths cannot help strength or speed materially.

## Arm verdict summary (all measured on BP08 decks)

| Arm | Effect | Verdict | Default |
|---|---|---|---|
| `V15_CHOICE_BRANCH` | expand up to 4 pending-choice options | neutral (p=.50/.21/.23) | OFF |
| `V15_STATE_KEY_FULL` | deck/cost/opponent in transposition key | inert (0/0 in 600 games) | OFF |
| `V15_COST_COND_BONUS` | price `preceding_moved` cost gates | neutral (3/600 games) | OFF |
| `V15_DEDUP_BATON` | keep baton/card index in root dedup | non-reproducing; harmful at N=500 | OFF |
| `V15_REALIZED_PAYOFF` | credit realized stolen ability / replay | weak-deck gain did not reproduce | OFF |
| `V15_RECOVER_LIVE` | credit a live actually added to hand | neutral / slight negative | OFF |
| `V14_W_COST=0.010` | lower stage-cost weight | neutral (p≥.69) | OFF |
| `V14_W_POWER=0.045` | higher board-power weight | neutral (p=1.0) | OFF |
| `V15_BP8_COND` | deck-size live bonus | inert (0/200/deck) | OFF |
| `V15_MATCHPOINT` | root-centred continuation at match point | neutral | OFF |
| `V15_WAITROOM` | static waitroom credit | neutral / harmful on 2K | OFF |

## Conclusions from the nine-deck game reading

1. **v15 is a flat local optimum.** Every generic lever tried on these decks —
   Z1 choice branching, Z2 full state key, Z6 cost-gate bonus, lower stage-cost
   weight, higher board-power weight, and the earlier SPSA/matchpoint/waitroom
   arms — is neutral or inert under paired A/B. Root actions are frequently
   near-ties (median gap 0.012–0.16 between the best two distinct actions).
2. **Deck construction, not policy, separates strong from weak.** The nine
   decks' round-robin win% correlates −0.64 with average played cost and −0.70
   with game length. Coherent same-unit cheap decks finish in 4.6–5.2 turns;
   the incoherent 24/4/20 deck drags to 7.0. v15 still beats v8 56.9–84.7% on
   the weak decks, so it is playing its cards, just slowly.
3. **Static deck scoring is not a reliable proxy.** The optimizer's highest
   static gain (+5.99, mid-band repair) produced 104 vs 95 wins over 200
   paired games — a slight loss. `candidate_pool` additionally cannot cross
   cost bands and rejects every live with heart00 "orphan" supply.
4. **The only payoff leak found is payoff pricing, not parser support.** All
   17 BP08 abilities decode to typed effects. Z6 fixes the one measured case
   (theft discarding a non-qualifying card) but does not move win rate, so the
   remaining gains must come from larger structural changes, not more knobs.

## Next-architecture triage (see `BOT_NEXT_ARCHITECTURE.md`)

- **Z3 (v17 on BP08, 120 games/seat, paired): neutral/mixed.** `bp8_2K6640`
  60.0→53.3% (24/16 discordant, p=0.27), `bp8_1YCV04` 45.0→50.8% (15/22,
  p=0.32), `bp8_NQ51N` 50.8→53.3% (19/22, p=0.76). No deck improves
  significantly, so existing full-game rollouts do not recover the BP08 gap.
- **Z1 `V15_CHOICE_BRANCH=1` (default OFF) — MEASURED NEUTRAL:** Pass 1 expands
  up to 4 distinct pending-choice options instead of collapsing them through
  `strategy_v8`, with a full choice-key dedupe (modal choices with
  `card_id=None` are preserved). Mixed −3.0 / +4.5 / −4.5 pp, all p > 0.2.
- **Z2 `V15_STATE_KEY_FULL=1` (default OFF) — MEASURED INERT:** transposition
  key optionally includes main-deck length, effective stage-cost total and the
  opponent's public stage/success counts — the three fields `bp8-019`,
  `bp8-002/020` and `bp8-007` depend on. Zero discordant pairs in 600 games.
- **Parser support ruled out (background audit):** all 17 abilities on the ten
  BP08 cards in `bp8_1YCV04` decode to typed effects with executor arms; none is
  `Custom`/`DoNothing`. `bp8-004` ability theft is unusually well pinned by
  Q341–Q346 tests. Only `bp8-002` ab#1 (ライブ開始時 +5 cost → activate → draw)
  and `bp8-007` ab#1 (look-5 heart06 live tutor) lack card-specific behavioural
  tests (shared/parser-level coverage only). The weak-deck symptom is therefore
  a **bot evaluation** gap, not an engine no-op.
- **Action-value trace (`V15_TRACE_VALUES`, diagnostic-only):** at T5 the
  `bp8-004` theft was ranked `total=0.7191 (live=-0.6492, dev=1.2583,
  hand=0.1100)` against a deploy at `0.7123` — a 0.0068 margin decided by a
  `dev_v` that cannot see the stolen ability. T4/T2 show similar near-ties.
- **Z6 implemented as `V15_COST_COND_BONUS=1` (default OFF):** a hand-discard
  cost followed by an effect gated on `source: "preceding_moved"` now gives a
  +0.4 bonus to discarding a card that actually satisfies that gate (type /
  group / cost-limit). This targets the measured `bp8-004` theft waste: the
  printed cost is 「手札を1枚」 (unfiltered), but only a cost≤13 Hasunosora
  **member** yields the stolen 登場 ability. The flat evaluator could not see
  the gained ability and kept the qualifying member. **Behavioural check
  (debug, 10 games, seed 11):** theft-cost validity went from **2/4 → 4/4** —
  baseline discarded `pb1-009-R` (off-group) and `pb1-030-L` (live card); the
  arm discarded `bp8-005-R` / `bp8-007-P` (qualifying Hasunosora members).
  This is choice correctness, not a win-rate claim; release A/B MEASURED
  NEUTRAL (3 discordant pairs in 600 games, all p=1.0).
  The same bonus is now applied inside `choose_fast_in_dag_choice` for discard
  costs, so the DAG's own leaf valuation no longer assumes a junk discard.
  Game-reader diff (`game_reader.py --diff`, 448 paired decisions): Z6 changed
  2 theft-cost choices and the 13 downstream decisions of g5t6. Concrete:
  g5t5 baseline L1069 discarded `HS-pb1-030-L` (a **live** card, gate fails);
  arm L1067 discarded `HS-bp8-007-P` (cost-13 Hasunosora member, gate passes)
  and the stolen 登場 resolved on the next choice. g1t6 L179 changed index
  5→2. A hand-built audit reader lives at `%TEMP%\game_reader.py` and prints
  chosen action/card, alternatives and hand/energy deltas; use `--diff` to
  line up two audit runs.
  Scope audit: only **3 abilities in the whole corpus** carry a
  `preceding_moved` condition with type/group/cost filters — `bp5-003` ab#1
  (μ's → look 4 take 2), `bp8-004` ab#1 (the theft) and `bp7-006` ab#1
  (Nijigasaki → energy/blades). All three gate a positive payoff, so the
  bonus is directionally safe.
- **Deck experiment (`bp8_1YCV04_mid`):** replaced `4× bp1-002-R (cost 11)` with
  `4× bp5-012-N (cost 5)` to repair the 24/4/20 curve. Seat-A 100 games:
  first attempt had a confound (11 energy cards in the variant instead of 12),
  so its first seat results are DISCARDED. File corrected to 72 cards; clean
  paired rerun: original 104 wins, mid 95 (1 draw) out of 200 — **neutral /
  slight negative (~4.5 pp, p≈0.3)**. The optimizer's +5.99 static score did
  not translate into wins; static deck scoring is not a reliable proxy here.
- **Weak-deck optimizer gap (background analysis):** `candidate_pool` locks
  swaps to the same cost band, so it cannot repair the 24/4/20 curve; it also
  treats heart00 (yell) as an orphan colour, which eliminated all 15
  same-group/same-curve live candidates. Highest-value missed swaps:
  `4× bp1-002-R(cost 11) → 4× BP5-012-N(cost 5)` (+5.99 static, mid band
  4→8, `p_t2` 52.8→79.0) and `4× bp8-005-R(cost 0) → 4× BP8-012-N(cost 7)`
  (+2.57). These are deck experiments, not engine arms.
- **Z5 (cross-deck belief) deprioritised:** omniscient `vbr15` ~0 pp implies the
  opponent hidden-information ceiling is saturated.
- **Neural Role B rejected for now:** card-id embeddings cannot generalise to
  BP09 and require fixed-meta fine-tuning; Role A (ID-free residual/rollout
  helper) is the only defensible neural track if zero-ML plateaus.

## Trace findings (bp8_1YCV04, 10 games / 3-game CSV)

- Cross-deck check: in `bp8_285TFW` both thefts discarded `bp8-012-N` (HS
  member, cost 7) — valid. So the invalid-cost waste is deck-dependent: it
  appears when the hand has no qualifying Hasunosora member, not always.
- **`bp8-004` theft cost is picked INVALIDLY in 2 of 4 activations.** The printed
  cost is a Hasunosora (`蓮ノ空`) **member**, cost ≤13. g1t6 discarded
  `PL!-pb1-009-R` (Love Live!/BiBi member) and g5t5 discarded
  `PL!HS-pb1-030-L` (Hasunosora but a **live** card); both were rejected, no
  stolen ability resolved. g5t6/g8t5 correctly discarded `PL!HS-bp8-007-P`
  (cost-13 HS member) and did steal. → bot choice filter bug, not an engine no-op.
- **`bp8-008` 起動** — CORRECTED: the bounce/replay DOES fire one decision after
  the cost prompt (g5t6 stage `008/015-N/004 → 008/007-P/004`; g7t5
  `008/015-N/pb2-016 → 008/007-P/pb2-016`; g10t5 `007/008/None → 007/008/007`).
  The earlier "no payoff" read was an off-by-one in the audit. The ability is
  fine; only its leaf value is coarse.
- **`bp8-001` +2 energy** never fired in 10 games — expected: only 8/48 deck
  copies are スリーズブーケ, so P(all 3 milled) ≈ 0.3%. Not a bug.
- **`bp8-006`** paid the optional cost 23/24 times and always took "gain a
  heart" over the deck filter; **`bp8-007`** always took a card from the top-5
  (never skipped). v15 consistently pays optional costs.

## Moves taken / not taken (audit reading, bp8_1YCV04)

- **`bp8-004` theft cost**: 4 activations; 2 discarded an ineligible card
  (`pb1-009-R` off-group, `pb1-030-L` a live card) and gained nothing. Z6 fixes
  the choice; no engine change needed.
- **`bp8-008` 起動**: 3 activations, all paid the discard. The bounce/replay DOES
  happen on the *following* decision (stage `015-N → 007-P` etc.) — not a dead
  ability. Its leaf value is just coarse.
- **`pb2-016-R` / `PR-026-PR` 起動** (sacrifice a staged member → recover a live
  from waitroom) was offered repeatedly and declined every time in game 1; the
  value trace ranks it 0.06–1.53 below a deploy. The audit view does not expose
  waitroom contents, so whether a live was actually recoverable is unproven —
  do NOT turn this into a change without a trace that pins the waitroom.
- **`bp8-006`**: optional cost paid 23/24; the 2-option branch always took
  「gain a heart」 over the deck-reorder line.
- **`bp8-007`**: top-5 look taken in 6/9 plays, never skipped; 3 plays had no
  qualifying heart06 live in the window.
- **Mulligan** (86 decisions): lives are dropped heavily (`bp8-019-L` 49 drops)
  while expensive members are kept (`bp8-007` 9, `bp8-002` 8, `bp1-002` 7) —
  consistent with an expensive-payoff deck, not an obvious misplay.
- **Action values** (`V15_TRACE_VALUES`, 1 game): `dev_v` dominates totals
  (≈1.25–1.82) while `live_v` is often negative; the theft/deploy near-tie at
  T5 was 0.0068. Declined-ability gaps range 0.06–1.53 pp of value.

## Cross-deck move audit (5 games/deck, `%TEMP%\deck_behavior.py`)

| deck | v15 RR win% | avg turns | plays | avg/mid played cost | UseAbility | ChoiceSkip |
|---|---:|---:|---:|---:|---:|---:|
| `bp8_8BQ0C` | 68.3 | 5.2 | 70 | 5.33 / 4 | 16 | 7 |
| `bp8_16WAQ8` | 63.6 | 4.8 | 49 | 6.55 / 4 | 12 | 20 |
| `bp8_RGV00` | 39.4 | 5.0 | 62 | 7.55 / 9 | 14 | 0 |
| `bp8_2K6640` | 26.5 | 5.0 | 61 | 6.48 / 5 | 7 | 16 |
| `bp8_1YCV04` | 16.7 | 7.0 | 147 | 6.83 / 4 | 30 | 1 |
| `bp8_NQ51N` | 59.7 | 4.6 | 64 | 4.83 / 2 | 6 | 3 |
| `bp8_MB4MA` | 61.9 | 4.8 | 65 | 4.48 / 2 | 5 | 1 |
| `bp8_19RX9A` | 54.7 | 4.6 | 62 | 4.90 / 3 | 12 | 2 |
| `bp8_285TFW` | 54.6 | 4.8 | 60 | 5.68 / 4 | 4 | 4 |

Implications:
- The weak deck's signature is **7.0-turn games** (others 4.8–5.2) and 17
  plays of cost-17 finishers. v8 loses to v15 on the same decks (56.9–84.7%),
  so the bot is not failing to play the cards — the deck's 24/4/20 curve is.
- Across all nine audited decks, round-robin win% correlates negatively with
  both avg played cost (r = −0.64) and game length (r = −0.70). Suggestive
  (n=9, still not significant) but consistent: deck speed dominates v15's results,
  and none of the generic leaf knobs move it.
- Skip rate varies wildly by deck (1YCV04 1 skip in 10 games vs 16WAQ8 20
  in 5), so v15 CAN decline optional costs; not a hard-coded pay bias.
- `bp8_16WAQ8` activates `bp8-008-SEC` ab#1 nine times in five games — the
  bounce/replay engine is a real source of its strength, and its leaf value
  is still coarse in v15.

## Quantified value margins (`value_margins.py`, 1 game/deck)

Median gap between the best and second-best DISTINCT root action (same action
type + card collapsed): `bp8_8BQ0C` 0.153 (38% of valued decisions <0.1),
`bp8_16WAQ8` 0.0123 (80% <0.1), `bp8_1YCV04` 0.149 (25%), `bp8_2K6640` 0.157
(25%). The coherent Edel Note deck lives almost entirely on near-ties — which
is why generic leaf knobs move 0–5 games out of 120. Targeted payoff pricing
(the Z6 cost gate) is the only arm so far that changes a decision by a whole
card identity rather than by noise.

## Z6 A/B result (200 games/seat, both seats, seed 11)

```
V15_COST_COND_BONUS  bp8_1YCV04  disc=2/1 p=1.00000 rate=46.5->46.0
V15_COST_COND_BONUS  bp8_2K6640  disc=1/0 p=1.00000 rate=58.0->57.5
V15_COST_COND_BONUS  bp8_8BQ0C   disc=0/0 p=1.00000 rate=56.0->56.0
```

**Neutral**: only 3 discordant pairs across 600 games, no significant result.
The arm fixes a real choice error (2/4 thefts wasted → 4/4 valid in the
behavioural audit) but that error almost never decides a game. Per the
worklist rule it stays **default OFF**; shipped v15 is unchanged. Treat it as
a correctness fix with no strength gain, like B1/B2.

## Leaf-weight A/B (N=120/seat, seed 11, three BP08 decks)

```
V14_W_COST=0.010  1YCV04 disc=2/4 p=0.6875 rate=45.0->46.7
V14_W_COST=0.010  8BQ0C  disc=5/4 p=1.0000 rate=56.7->55.8
V14_W_COST=0.010  16WAQ8 disc=2/3 p=1.0000 rate=49.2->50.0
V14_W_POWER=0.045 1YCV04 disc=2/2 p=1.0000 rate=45.0->45.0
V14_W_POWER=0.045 8BQ0C  disc=3/2 p=1.0000 rate=56.7->55.8
V14_W_POWER=0.045 16WAQ8 disc=0/1 p=1.0000 rate=49.2->50.0
```

Both **neutral**: win deltas ≤ ±1.7 pp, mixed direction, all p ≥ 0.69. This
rules out the simplest "prefer cheaper/faster board" knob as the lever behind
the strong decks' 4.8–5.2 turn games. Defaults unchanged.

## Z1/Z2 A/B result (200 games/seat, both seats, seed 11)

```
V15_CHOICE_BRANCH   bp8_1YCV04  disc=30/24 p=0.49662 rate=47.5->44.5
V15_CHOICE_BRANCH   bp8_2K6640  disc=16/25 p=0.21102 rate=58.5->63.0
V15_CHOICE_BRANCH   bp8_8BQ0C   disc=27/18 p=0.23269 rate=56.0->51.5
V15_STATE_KEY_FULL  bp8_1YCV04  disc=0/0  p=1.00000 rate=47.5->47.5
V15_STATE_KEY_FULL  bp8_2K6640  disc=0/0  p=1.00000 rate=58.5->58.5
V15_STATE_KEY_FULL  bp8_8BQ0C   disc=0/0  p=1.00000 rate=56.0->56.0
```

Verdicts: **Z1 neutral** (mixed −3.0 / +4.5 / −4.5 pp, none significant),
**Z2 inert** (zero discordant pairs in 600 games — the extra key fields never
changed a decision). Both stay default OFF; shipped v15 unchanged. The zero
discordance on Z2 also confirms the harness is deterministic, so Z1's
discordance is a real flag effect, not run noise. Independently re-verified
with `%TEMP%\verify_ab.py` (reads the paired outcomes CSVs and recomputes exact
McNemar) — discordant counts and p-values match exactly.

## Concurrent-tree caveat

Another session is rewriting the 自動 (`jidou`) trigger system in
`engine/src/ability/**` while this work is in flight. Any test failure or
compile break in `ability/` is theirs until proven otherwise; re-check the
tree with `git log/status` before diagnosing. Do not edit those files here.

## Measurement log

- 2026-12-10: **Mira-deck counterfactuals (`ZF7R6` / `D5V7A`) + random deck (`9Q6T2`): PERF no-overshoot PROMOTED DEFAULT ON; `V15_PROJ_NEED` gated OFF; `V15_BATON_LIVE_SEQ` measured then REMOVED.**
  - **Bug found (Performance choice evaluator):** `choose_choice_action_inner` scored every candidate on a clone settled via `execute_and_settle`, which advances automatic phases through yell → LiveVictoryDetermination → next-turn Main and CLEARS every transient live-end effect (heart conversion/gain, blade gain, need rewrite, score modifier). Proven three ways: both `PL!HS-bp5-021-L` conversion targets scored `val=1.0361`; clone diag showed post-settle phase `Main` with `heart_color_multiplier` empty vs correct per-colour boards with execute-only; in 100 `D5V7A` mirror audits 56/161 (35%) conversion picks were suboptimal by non-pink gain (30 zero-gain picks). This also blinded Bloom-style modal need rewrites (`PL!HS-bp2-019-L`) in the real chooser.
  - **Fix (`choice_eval.rs:exec_candidate`, ships default ON, opt-out `V15_OLD_PERF_SETTLE=1`):** execute the candidate and drain queued auto abilities WITHOUT advancing automatic phases, so `eval_performance_state` reads the post-choice board/need/score and its exact p_pass branch. Conversion suboptimality in traces fell 56 → 16/162 (zero-gain 30 → 2).
  - **Paired A/B `v15 vs v8` (200g/seat, both seats, `--vs` discordants pooled v15-perspective):** seed 11 — `D5V7A` +15/−4, `ZF7R6` +12/−12, `aqours_cup` +3/−3, `hasunosora_cup` +7/−8, `5CP3Z idou` +3/−0; holdout seed 23 — `D5V7A` +10/−4, `ZF7R6` +10/−4; random deck `9Q6T2` (seed-42 draw from `tools/decklog/decks.txt`) +31/−18. **Pooled +91/−53 (144 discordant, z≈3.2, p≈0.0015), zero speed cost** (`gps` unchanged). Default-OFF binary verified bit-identical to pre-arm base (0 discordant, 20g sanity).
  - **`V15_PROJ_NEED=1` (default OFF, stays in tree):** need-aware clone scoring for the fast projection chooser's Stage prompts + no-overshoot modal execution. Seed 11 pooled **+10/−11** (`D5V7A` +4/−1, `ZF7R6` inert 0/0, `aqours_cup` +6/−10, others inert) — neutral overall, slightly negative on `aqours_cup`; stays gated OFF.
  - **`V15_BATON_LIVE_SEQ=1` (removed):** follow-up baton boost + Pass-2 baton-root rescue for `PL!HS-bp2-025-L` (ココン東西, 2+ baton arrivals → heart01 −1). Leaf-pricing probe (`bot_perf_conversion_choice_tests::leaf_prices_two_baton_discount_for_kokon`) proves the discount IS priced (live_v 0.7325 with baton tracking vs 0.4751 cleared; projection need `[2,4,…]` vs `[2,5,…]`), so the arm had nothing to fix: `ZF7R6` sets with ≥2 batons unchanged (44/232 → 44/230), paired A/B `ZF7R6` +3/−4 / `D5V7A` +1/−5. The printed −1 rarely binds in real positions and the available second batons are cheap low-heart targets whose board loss offsets it. Arm removed; probe kept as a regression pin.
  - Other mira lives checked and already priced correctly: ド！ド！ド！ (`ライブ成功時` energy) via projection resource terms, Eutopia 3-card bonus via exact multi-live projection, ファンファーレ blade grant via sim execution. Regression pins: `bot_perf_conversion_choice_tests` (conversion pick + ココン leaf pricing).
  - **Second bug found on random deck `1AHBM6` (スリーズブーケ): revealed-cards action generation dropped every candidate at the Rule 8.3.14 pause.** `select_card_candidates` (`game_setup.rs`) filtered `revealed_cards` by zone membership, but at the pause the yell cards sit in the boxed `PendingPerformance.resolution_zone` (live zone was `mem::take`n) — in NO player zone — so the prompt generated only empty-select + skip. `PL!HS-bp6-027-L`'s extra-yell discards went **0-for-32** in audits: the bot had no legal pick actions at all (existing reyell tests select by raw index, bypassing action generation, so they never saw it). Fix: accept cards in `pending_performance.resolution_zone` (+ permanent `[REVEALED_CANDS]` debug line). Regression pin `mitsuki_revealed_prompt_offers_per_card_actions`. Bot now discards for extra yells (29 picks / ~10 episodes in 60g audit); isolated paired A/B on `1AHBM6` (200g/seat, seed 11) **+11/−7** vs PERF-only binary. Shipped as a correctness fix alongside PERF.
  - Systematic audit sweeps on two further random decks (`MZNCC` μ's, `1SNVXE` 虹ヶ咲, 60g mirrors each): skip-scan clean (no prompt shape answered empty ≥80%); Eutopia (`PL!N-bp1-029-L`) padding verified deliberate on `ZF7R6` (48/70 sets size-3 with junk to trigger the +2); position-change destination choices checked on `MZNCC` — the dominant prompt is `PL!-bp4-005`'s forced move OUT of center, left/right destination is board-neutral, no defect.
  - Junk/pass audits (no defect): live-set junk is never a live card across audits (members only, avg cost tracks deck curve); Main passes leaving ≥2 active energy with affordable plays run 13–17% but energy persists across turns and the leaf prices Pass vs play directly — leftover energy is not waste by construction. RPS picks uniform.
  - **Live-set p_pass calibration VERIFIED (no defect):** joined `V15_TRACE_SET` projections to game-log LIVE rows (per-card `FAIL(...)` = heart-check ground truth; the earlier succ-increase metric conflated heart-pass with placement-win and showed phantom ECE 0.28). Correct join (212/212, index-exact): ECE **0.055**, mean proj 0.906 vs realised hearts-pass 0.893; size-1 0.89/0.88, size-2 0.98/0.95; first-attacker 0.91/0.91, second 0.90/0.88. Full-chooser-in-sim (`V15_OLD_PROJ_CHOICE=1`) and skip-optional sim arms do not move calibration — projection inputs were right all along.
  - Random Liella! deck `1Z8UPJ` (seed-99 draw, 71/72 SP cards): skip-scan flags only the two already-cleared shapes — Performance discard-or-skip 118/126 (「Welcome to 僕らのセカイ」discard→wait-opponent; multi-step chaining only moves takes 8→12, exact pricing genuinely prefers skip) and Main rest+discard tutor 13/18 (stochastic-root variance). No new defect.
  - Bloom (`PL!HS-bp2-019-L`) rewrite audit on `D5V7A`: post-PERF the bot takes the mono-colour rewrite 30/62 (pre-PERF 57/66, mostly blind heart01-first); exact pricing now finds the printed 1/1/1/1 often ≥ the rewrite on mixed boards, and heart01 picks are always board-aligned. No defect.
  - **`V15_MULLIGAN_FIX=1` re-measured NEGATIVE (stays OFF):** paired 200g/seat seed 11 on `ZF7R6` (−13 net), `D5V7A` (+5), `aqours_cup` (−24), `hasunosora_cup` (−6) → pooled **+115/−153**, confirming the 2026-11-25 reading. Lower-threshold skip-scan (≥8 prompts, ≥70% empty) across all session audits flagged only `PL!N-bp5-009`'s 登場 tutor cost (self-wait + discard → look-5 take cost9+; skipped 60/76 on `1SNVXE`) — that is the known stochastic-root variance (S11), takes are priced when the sampled top-5 hits; no clean defect.
  - **First-Attacker election PROMOTED DEFAULT ON for solver bots (`registry.rs:choose_first_attacker`, opt-out `V15_OLD_SECOND_ATTACKER=1`):** every bot historically took Second Attacker by doctrine (observe the face-down set count), never A/B-measured. Arm (solver kinds only, 400g/seat × both seats, RPS-diluted ~50%): seed 11 — `ZF7R6` +85/−70, `D5V7A` +72/−54, `aqours_cup` +82/−78; holdout seed 23 — `ZF7R6` +99/−74, `D5V7A` +66/−57, `aqours_cup` +75/−79. **Pooled +479/−412 (891 discordant, z≈2.24, p≈0.025)**, per-deck ZF +40 net (p≈0.028), D5 +27, aqours 0. Default-on reproduction verified bit-exact vs the arm run (`D5V7A` A: 28/36, +2.00 pp). Non-solver bots (v8 etc.) keep Second, preserving ladder opponents.
  - **Engine bug fixed: LiveCardZone select-action peek destroyed the selected card (conservation crash).** `take_live_card_zone_selection` physically removed the picked live from the zone; peek-only consumers (`PL!N-bp4-010-P` choose-to-check + conditional heart gain) never put it back — arena conservation audit caught card found in NO zone (all 4 decks containing bp4-010 crashed: `BKEBN`/`101PNG`/`2R2NKE`/`1264QQ`, 8/16 games on BKEBN). Fix: peek semantics (collect into `selected_cards`, leave in zone; downstream movers remove from physical zone themselves via `atomic_take_for_transfer`), plus `live_card_zone` added to `remove_card_from_any_zone`'s search so legitimate selected-card transfers (kuroe topdeck step) still execute instead of being refused by the conservation guard. Regression pins: `mifune_peek_leaves_selected_live_in_live_zone_both_branches`, existing kuroe/topdeck tests. All 4 crash decks rerun clean; suite 5329/0.
  - **Corpus mass audits (148 decks × 16 mirror games, 231k decisions):** zero empty-fallback prompt shapes — generation class closed. Remaining skip shapes are chained-payoff costs: Performance discard-2 230/232 skipped, same-name-pair discard 46/46, LVD Honoka dig taken only at hand ≥12 (0/147 below — evaluator threshold artefact), rest+discard tutors gated by turn/energy (0/268 at T1). Chain-cost arm (`V15_PERF_CHAIN_COST`, scoped multi-step for skippable cost prompts) moves take-rates (0→11/4 picks on discard-2 decks, 0→3 same-name) but pooled A/B is neutral-to-slightly-negative (**+33/−40** broadened scope incl. Performance; D5 inert 0/0) — stays gated OFF pending an LVD-scoped extension test.
  - Retries under the fixed execution: `V15_MULTI_PERF_CHOICE=1` re-measured **+5/−4** pooled (`D5V7A` −1, `9Q6T2` −1, `aqours_cup` +3; 200g/seat seed 11) — still neutral, stays OFF. `v18` sanity vs post-PERF `v15` on `aqours_cup` (100g/seat): **111–89 (55.5%)** — no regression from the stronger leaf. Extra-yell projection follow-up (`V15_EXTRA_YELL_PROJ`, measured then REMOVED): pricing BP6-027-style 自動 exchanges in `project_live_start_full_cached` as `blades + extra` draws double-counts (credits icons for the exchanged bladeless flips, which gave none) — **+6/−20 pooled on `Q08SY`** (200g/seat). The corrected mixture (`blades − eligible + min(cap, eligible)`) is mathematically ≈ the base sampler (the exchange is icon-neutral when eligible ≤ cap, the common case): **inert on `1AHBM6` (0/0), −1 net on `Q08SY`**, ~5% slower where active. Removed; the base projection was already right to first order.
  - **Third generation gap found by the systematic skip-scan (`success_live_zone`):** scanning every audit for prompts answered empty ≥80% flagged `SelectCard{zone:"success_live_zone"}` in Main on `9Q6T2` (26/26 empty). `select_card_candidates` had no `SuccessLiveZone` arm (executor side existed; only bot action generation missing), so `PL!-pb2-014-R`'s success-zone take could never be offered. Fix: `SuccessLiveZone`/`LiveCardZone`/`Deck`/`EnergyDeck` arms + permanent `[SELECT_CANDS_UNHANDLED_ZONE]` debug for any future unhandled zone (0 hits across 5-deck debug sweep). Regression pin `generated_actions_offer_the_success_zone_pick_and_the_swap_runs` drives the swap through generated actions. Post-fix audits: success picks 17/17 taken; paired A/B on `9Q6T2` (200g/seat, seed 11, vs PERF-only binary) **+15/−12** pooled with the revealed fix. The other scan flag — optional hand-discard-or-skip in Performance skipped 65/68 on `D5V7A` — was checked: multi-step chaining only moves it to 5/38 takes and multi globals neutral, so the skip is mostly correct play (discard > +1 heart value); no change.

- 2026-12-02: **Fixed `V15_OPP_LIVE_DEPLETE` math + tested `V18_FAST_RESIDUAL=1` (both neutral, stay default OFF):**
  - **Fixed `V15_OPP_LIVE_DEPLETE=1` (`belief.rs`, stays OFF):** Fixed three bugs in the depletion pass-prob scaling (true public hidden-pool denominator `opp.hand + opp.main_deck + face-down live_zone` instead of `full_deck - removed_lives`, relative `p_post / p_prior` ratio scaling + hard `0.0` when `remaining_lives == 0`, pre-commit `opp_draw_n`, and post-opponent-Main guard). Paired 2,000g `v15 vs v8` (5 decks, seed 11, both seats): eliminated the `aqours_cup` regression (`−8 → −1`) and shifted from negative to dead-neutral `1455/2000 → 1456/2000` (`+23/−22`, `+1` net, `p=1.00`; `nijigaku +3`, `5CP3Z idou +3`, `aqours −1`, `hasunosora −1`, `bp8_2K6640 −3`). Stays gated OFF.
  - **`V18_FAST_RESIDUAL=1` (`main_dag.rs:choose_main_action_fast`, stays OFF):** Wired baked `pair_residual_v2` into `v18`'s 1-ply rollout actor. Paired 720g `v18 vs v15` across 5 decks + holdout seed: initial 360g (`hasunosora s11`, `5CP3Z idou`, `bp8_2K6640`) measured `+13` net (`197 → 210`, `+39/−26`, `p=0.136`), but 360g holdout (`muse_cup s11`, `nijigaku_cup s11`, `hasunosora s23`) gave `−6` net (`182 → 176`, `+17/−22`, `p=0.522`), pooling to `+7` net (`379/720 = 52.64% → 386/720 = 53.61%`, `+56/−48`, `p=0.493`, `1.01×` runtime). Statistically neutral; stays gated OFF.

- 2026-12-01: **`V15_OPP_LIVE_DEPLETE=1` (default OFF) — MEASURED NEUTRAL-TO-NEGATIVE, GATED OFF.** True 控え室カウント in `belief.rs`: the opponent's publicly spent Lives (`waitroom` + `success_live_card_zone`) are removed from the mirror pool by printed `card_no` (never by instance id, never from hidden zones), and the surviving count scales `pass_prob` by the hypergeometric chance that their public hand still holds a Live. Also feeds the existing count/hidden-hand score arms. Four new unit tests pin depletion, no-hidden-leak, multiplicity clamping and the hand-live probability. Full `cargo test --test run_all` green at **5,049 passed / 0 failed**.
  - Paired `v15 vs v8`, seed 11, `--jobs 4`, both seats, 0 draws:
    - `5CP3Z idou` (300g/seat, both seats): P1 `221→218` (`73.7%→72.7%`, **−1.00 pp**, `p=0.72010`); P2 `215→217` (`71.7%→72.3%`, **+0.67 pp**, `p=0.82380`).
    - `aqours_cup` (200g/seat): P1 `154→149` (`77.0%→74.5%`, **−2.50 pp**, `p=0.26685`); P2 `151→148` (`75.5%→74.0%`, **−1.50 pp**, `p=0.50781`).
  - All four cells non-significant, three of four slightly worse for `v15`; the correction is real but too small and too rarely active to ship on this evidence. Stays default OFF and re-runnable via `--env V15_OPP_LIVE_DEPLETE=1`.

- 2026-12-01: **Promoted DEFAULT ON — Baked ID-free `pair_residual_v2` (`W=0.50`, `V15_NO_PAIR_RESIDUAL=1` opt-out) + pooled `ranked_main_choice_candidates` (`V18_ROLLOUT_CHOICE_MODE` OFF):**
  - **Baked `models/pair_residual_v2.bin` (21 KB, 48-dim ID-free MLP, `W=0.50`) — PROMOTED DEFAULT ON:**
    6,000-game paired `v15 vs v8` verification across 5 decks (`aqours_cup`, `nijigaku_cup`, `hasunosora_cup`, `bp8_2K6640`, `5CP3Z idou`) × 3 independent seeds (`11`, `23`, `37`) × both seats:
    - **Overall (6,000g):** `4313/6000 (71.88%) → 4369/6000 (72.82%)` (**+0.93 pp, +56 net (`+388 / -332`), `p = 0.0403`**), `1.10×` runtime (`272.2s → 299.7s`).
    - **Strictly unseen decks (`aqours_cup` + `bp8_2K6640`, 2,400g across 3 seeds):** `1643/2400 (68.46%) → 1704/2400 (71.00%)` (**+2.54 pp, +61 net (`+182 / -121`), `p = 0.000545`**; `aqours_cup` `+26, p=0.038`; `bp8_2K6640` `+35, p=0.0065`; 6/6 unseen deck-seed cells positive).
    - **Holdout seeds:** Seed 23 (2,000g) `+45 net (p=0.0043)`, 5/5 decks positive; Seed 37 (2,000g) `+15 net`, 5/5 decks ≥ 0. (`W=0.35` on 4,000g was `+32 net` / unseen `+35`, confirming `W=0.50` is stronger.)
  - **Pooled `take_pooled_sim`/`recycle_sim` in `ranked_main_choice_candidates` (`choice_eval.rs`) — PROMOTED DEFAULT ON (100% bit-identical).**
  - **`V18_ROLLOUT_CHOICE_MODE` (`1`: `choose_main_choice_rollout`, `2`: always `choose_fast_in_dag_choice` in rollouts) — MEASURED NEGATIVE, GATED OFF:** Across 300 clean paired `v18 vs v15` games (`hasunosora_cup`, `5CP3Z idou`, `aqours_cup` P1), `rcm=1` lost `−15` net (`hasunosora −11`, `5CP3Z −1`, `aqours P1 −3`) and `rcm=2` lost `−10` net (`hasunosora −8`, `5CP3Z −1`, `aqours P1 −1`, `1.28×` faster), proving faithful `choose_main_choice_action` on the first rollout choice is load-bearing.

- 2026-11-29: **Forensic profiling & fast pooled `proj::sim` choice evaluator (PROMOTED DEFAULT ON) + `V15_MULTI_PERF_CHOICE` / `V18_LIVE_CRN` arms (OFF):**
  - **Promoted DEFAULT ON — `choose_choice_action_fast_proj` (`choice_eval.rs` / `live_solver.rs:647`, opt-out `V15_OLD_PROJ_CHOICE=1`) + pooled `take_pooled_sim`/`recycle_sim` in `choose_main_action_fast` (`main_dag.rs:2536`):**
    `--features profiling` on 2 games of `aqours_cup` showed `proj::sim` taking ~50% of total CPU time (`158,547` calls, `540,615` inner `execute_and_settle` calls = `8.0` per `proj::sim`) because `proj::sim` ran full `eval_performance_state` (6× unpooled `sim_clone` + 6× hypergeometric yell DP) inside `choose_choice_action_1step`. Replacing the inner `proj::sim` choice evaluator with O(1) zero-clone fast paths for `Zone::Stage`/`Zone::Hand` prompts + pooled O(1) board/score eval for modal prompts (keeping full `choose_choice_action` for real game `Performance`/`LiveStart` choices) and pooling `choose_main_action_fast` delivered:
    - **2,000g paired `v15 vs v8` (5 decks, both seats):** `1454/2000 (72.70%) → 1459/2000 (72.95%)` (**+5 net**, `+20/-15`; `5CP3Z idou` `+4`, `bp8_2K6640` `+3`, `aqours_cup` `+0`, `nijigaku_cup` `-1`, `hasunosora_cup` `-1`) and **`104.3s → 85.5s` (1.22× faster overall**; `1.31×` on `bp8_2K6640`, `1.27×` on `aqours_cup`, `1.24×` on `5CP3Z idou`, `1.14×` on `hasunosora_cup`, `1.12×` on `nijigaku_cup`).
    - **120g paired `v18 vs v15` (`aqours_cup`, both seats):** `61–59 (50.8%) → 63–57 (52.5%)` (**+2 net**, `+2/-0`, P1 `30–30` 0 discordant, P2 `33–27` `+2/-0`, 0 timeouts) and **`716.2s → 601.6s` (1.19× faster**, P1 `1.26×`, P2 `1.13×`).
  - **`V15_MULTI_PERF_CHOICE=1` (default OFF) — MEASURED NEGATIVE:** 2,000g paired `v15 vs v8` (`depth == 0` multi-step `choice_eval` + `LiveVictoryDetermination` waitroom-live tiebreak): `1454 → 1448` (`-6` net, `+21/-27`, `1.11×` slower; `nijigaku_cup +3`, `aqours_cup +1`, `5CP3Z idou -1`, `hasunosora_cup -3`, `bp8_2K6640 -6`). Stays gated OFF.
  - **`V18_LIVE_CRN=1` (default OFF) — MEASURED NEGATIVE:** 360g paired `v18 vs v15` (`aqours_cup`, `hasunosora_cup`, `5CP3Z idou`, both seats, `topk=2, gap=0.08, dets=8`, fair `determinize_fair_live` with realistic `k`-card opponent live sets): `192/360 (53.33%) → 186/360 (51.67%)` (`-6` net, `+7/-12`, `1.11×` slower). Just like `V15_MULL_CRN`, exact hypergeometric + Bellman + CFR+ math beats 8 noisy rollouts. Stays gated OFF.

- 2026-11-26: **Post-B10 `v18` benchmark & general CRN arms (`V15_MULL_CRN`, `V17_CHOICE_CRN`, `V18_LIVE_MODE`):**
  - **`v18` vs post-B10 `v15` (600g, 2 decks, 2 seeds, both seats, 0 draws):**
    `5CP3Z idou` seed 11: `58–42` P1 / `52–48` P2 (**110–90, 55.0%**);
    `5CP3Z idou` holdout seed 23: `50–50` P1 / `55–45` P2 (**105–95, 52.5%**);
    `hasunosora_cup` seed 11: `52–48` P1 / `55–45` P2 (**107–93, 53.5%**).
    **Pooled: 322–278 (53.67%, +3.67 pp, 6/6 cells ≥ 50%, 0.7–0.9 gps).**
    By contrast, `v17 vs v15` on the exact same post-B10 `5CP3Z idou` seed 11 cell
    scored `52–48` P1 / `44–56` P2 (**96–104, 48.0%** — −7.0 pp behind `v18`),
    confirming that faithful rollout continuation is load-bearing once `v15` has
    B6–B10. `V18_LIVE_MODE=3` (fast synergy live-set) was nearly the same speed
    (`146.4s` vs `151.6s`) and slightly weaker (`56–44` vs `58–42` P1), showing
    `v18`'s cost is the faithful Main-DAG continuation, not live-set.
  - **`V15_MULL_CRN=1` (top-4 mulligan CRN rerank, default OFF) — MEASURED NEGATIVE:**
    `5CP3Z idou` (`v15 vs v8`, 400g): P1 `73.5→67.5%` (−6.0 pp, 21/9, p=0.043),
    P2 `75.0→71.0%` (−4.0 pp, 15/7, p=0.134); `aqours_cup` P1 `76.5→70.0%`
    (−6.5 pp, 25/12, p=0.047). 12 full-game rollouts at Turn 0 are too noisy and
    override the exact hypergeometric mulligan math. Stays OFF.
  - **`V17_CHOICE_CRN=1` (contested Main-choice CRN, default OFF) — MEASURED NEUTRAL:**
    `5CP3Z idou` P1 (`v17 vs v15`, 100g): `52.0→52.0%` (8/8 discordant, p=1.00),
    1.5× slower. Stays OFF.
  - **`v18` promoted improvements (DEFAULT ON) & ablations (DEFAULT OFF):**
    - **Multi-threaded rollout pool (`V18_JOBS`, default up to 8 cores; auto-pinned to `1` in multi-lane `bot_arena`):**
      Fixed-order `(cand, det)` collection makes multi-threaded execution **100% bit-identical** to `V18_JOBS=1`
      (10g `--jobs 1` `5CP3Z idou`: `5–5`, `345` actions, identical histograms/stage costs) with **4.07× real-time
      wall-clock speedup** (`64.7s → 15.9s`, `1.59s/game`).
    - **Empty-slot symmetry dedup with Center-first preference in `choose_main_action_fast` (`V18_OLD_EMPTY_DEDUP=1` opt-out):**
      Collapses duplicate empty-slot placements for slot-agnostic members (preferring slot 1 / Center when empty).
      Paired both-seats vs post-B10 `v15` (1,000g, 6 decks + holdout seed, 0 draws, 0 timeouts):
      `5CP3Z idou` s11 **113–87 (56.5%, P1 62–38, P2 51–49)**, `5CP3Z idou` s23 **107–93 (53.5%)**,
      `hasunosora_cup` s11 **107–93 (53.5%)**, `bp8_2K6640` s11 **65–55 (54.2%)**,
      `muse_cup` s11 **66–54 (55.0%, P1 33–27, P2 33–27)**, `nijigaku_cup` s11 `59–61 (49.2%)`,
      `aqours_cup` s11 `16–24 (40.0%, 40g, 0 timeouts)`.
      Pooled **533–467 (53.30%, +3.30 pp, p=0.037)** across 1,000g / 6 decks (matched 600g **327–273 = 54.50%**,
      +0.83 pp over old `v18`; 4-deck core 720g **392–328 = 54.44%, p=0.017**).
    - **`v18` profiling & speed ablations (all default OFF):** `--features profiling` (5g `5CP3Z idou`, 38.4s
      single-threaded) attributed `v18` wall time to `act_fast_main` 31.9%, `act_full_main` 28.3%, `act_live`
      22.7% (93% `proj::sim`), `act_main_choice` 11.9%, `rollout_exec` 1.9% — **`proj::sim` = 43.0% of total**.
      Skipping `proj::sim` in `choose_main_action_fast` + tail turns (`V18_FAST_NOSIM=1 + V18_TAIL_FAST_LIVE=1`)
      cut `dets=12` time **1.41×** (`328s → 233s`, `103–97 / 51.5%`), and at `DETS=20` hit **117–83 (58.5%)** on
      `5CP3Z idou` s11, but pooled **386–334 (53.61%)** across the 720g 4-cell suite vs **392–328 (54.44%)** for
      full-sim `dets=12` (and timed out on 8/60 `aqours_cup` P1 games at `dets=20`). Both stay default OFF.
      Other OFF arms: `V18_RICH_FAST_LEAF=1` (`aqours_cup` 40g `17–23` vs `16–24`, `nijigaku_cup` 120g `59–61` vs `59–61`,
      `5CP3Z idou` 200g `106–94 / 53.0%` vs `113–87 / 56.5%` → pooled 360g `182–178` vs `188–172`),
      `V18_RESCUE=1` (deck-profile-gated `UseAbility`/`Pass` rescue within `0.35`: `aqours_cup` `18–21–1` vs `16–24`,
      `nijigaku_cup` `58–61–1` vs `59–61`, 2 timeouts from 4th candidate),
      `V18_LIVE_MODE=3` (`56–44` in `146.4s` vs `58–42` in `151.6s`),
      `V18_RACE=1` (`6..20, z=1.75`: `107–93 / 53.5%` in `479s`), `V18_ROLLOUT_V15=1`
      (`dets=12` `5CP3Z idou`: `106–94 / 53.0%` in `459s`; `dets=8` `hasunosora_cup`: `65–55 / 54.2%`),
      `V18_NARROW_FULL=1` (`104–96 / 52.0%` in `291s`), `V18_PER_SEAT_FULL=1 + V18_NARROW_FULL=1`
      (`102–98 / 51.0%` in `404s`), `V18_BAYES_DET=1` (`109–91 / 54.5%` in `330s`),
      `GAP=0.10, DETS=20, PRIOR_W=0.10` (`5CP3Z idou` s11 `111–89 / 55.5%`, s23 `102–98 / 51.0%`,
      `hasunosora_cup` s11 `105–95 / 52.5%`, `bp8_2K6640` s11 `61–59 / 50.8%` → matched 600g `318–282 / 53.00%`
      vs `v18` default `322–278 / 53.67%`).
    - **Game-reading & Deck-Pattern (`deck_profile.rs`, 100% card-ID-free) `v15` arms (paired `--vs`, 200g/seat, all default OFF):**
      - `V15_REFRESH_FIX=1` (pending set-draws + `>=` Rule 10.2.2.1 refresh boundary in `estimate_live_success_score_bonus`):
        1,600g paired across 4 decks — neutral (`p=1.00` on all 8 cells).
      - `V15_LIVE_START_UTIL=1` (realized hand/energy/opp-blade delta from `proj::sim` `LiveStart` abilities):
        1,600g paired across 4 decks — neutral (`p=1.00` on all 8 cells).
      - `V15_DECK_PROFILE=1` (structural `Aggro`/`RampBig`/`Midrange` + `hand_cost_scale` + `live_start_energy` profiler in `deck_profile.rs`):
        **+2.25 pp on `nijigaku_cup`** (`273–127 → 282–118`, P1 +3.0 pp p=0.070, P2 +1.5 pp), neutral on `5CP3Z idou` / `bp8_2K6640`,
        −3.5 pp on `aqours_cup` (`302–98 → 288–112`, from `hand_cost_scale` over-hoarding).
      - `V15_LS_ENERGY_RESERVE=1` (isolated paid `ライブ開始時` active-energy reservation):
        2,000g paired across 5 cells (incl. `nijigaku_cup` holdout s23) — neutral (`p>=0.50` on all 10 cells).
      - `V15_RAMP_PROFILE=1` (isolated `DeckArchetype::RampBig` energy + Baton-ladder weight):
        2,400g paired across 6 cells — `+10` on `nijigaku_cup` s11 did not reproduce on holdout s23 (`−4`) or
        `aqours_cup` (`−7`), pooling `−1` net (neutral). Stays OFF.
      - `V15_MULL_PROFILE=1` (`DeckProfile`-driven Mulligan weights in `mulligan.rs`):
        2,000g paired across 5 cells — `−7` net (neutral). Stays OFF.
    - **Promoted lossless `proj::sim` fast-path (`live_solver.rs`, DEFAULT ON):**
      Removed dead opponent `ライブ開始時` from `SIM_NEED_OPP_STAGE` (`trigger_live_start_abilities(&mut sim, &me_id)`
      only scans `me_id`'s stage) and added `SIM_NEED_STAGE_PAID_LS` to skip `proj::sim` for paid-only `ライブ開始時`
      stage cards when `active_energy == 0`. Paired 1,600g `v15 vs v8` across 4 decks: **+7 net** (`aqours_cup`
      `301→304`, `nijigaku_cup` `273→274`, `5CP3Z idou` bit-identical `297`, `bp8_2K6640` `268→271`, 0 regressions
      across all 8 seat cells) and ~4–6% faster; `v18 vs v15` `5CP3Z idou` bit-identical `113–87 (56.5%)`,
      `aqours_cup` `18–22` (up from `16–24`), 0 draws, 0 timeouts.
    - **Promoted Center-first empty-slot dedup in `main_dag` Pass 1/2/3 + `ranked_main_candidates` (`V15_OLD_EMPTY_DEDUP=1` opt-out, DEFAULT ON):**
      Eliminates 2×–3× duplicate empty-slot evaluations on T1–T3, unclogs `pass2_top=5` beams, and fixes `v18`
      wasting top-3 CRN rollouts comparing the same card across empty slots.
      - Paired 1,600g `v15 vs v8` across 4 decks: **+5 net** (`nijigaku_cup` `+8` / +2.00 pp, `bp8_2K6640` `+3` / 12%
        faster, `aqours_cup` `−3`, `5CP3Z idou` `−3`) and **6–12% faster** across all 4 decks.
      - `v18 vs v15` (880g, 5 decks + holdout seed, 0 draws, 0 timeouts): **1.15× faster overall** (`1,700s → 1,484s`,
        up to **1.25× faster** on `aqours_cup`: `301s → 240s`), `hasunosora_cup` **114–86 (57.0%, +3.5 pp)**,
        `aqours_cup` **19–21 (47.5%, +7.5 pp)**, `bp8_2K6640` **63–57 (52.5%)**, `5CP3Z idou` s23 **104–96 (52.0%)**,
        `5CP3Z idou` s11 **102–98 (51.0%)**, `muse_cup` **60–60 (50.0%)** → pooled **462–418 (52.50%)** against the
        now-stronger `v15`.
    - `V18_ADAPTIVE_DETS=1` (8 dets T1–T2 0–0, 12 mid, 20 match point): `100–100 (50.0%)` in 366s on `5CP3Z idou`
      (slower and weaker than fixed `dets=12` 296s) → stays default OFF.
  - **`v19` (`BotKind::V19`, Exact Paired-CRN Adaptive Engine Search — 100% zero-ML, zero card-ID hardcoding):**
    Implemented in `pimc::choose_action_v19` and wired in `registry.rs`:
    (1) unbiased candidate set (`V19_TOPK=3`, `V19_GAP=0.20` + `UseAbility`/`Pass`
    rescue within `V19_RESCUE_GAP=0.35` so `dev_v` never prunes combos/conservation
    before engine playout); (2) faithful multi-turn engine playout (`V19_HORIZON=3`
    Rao-Blackwellized Bellman horizon, `V19_FULL_MAIN=2`, `V19_FULL_CHOICE=1`,
    exact `v15` Live-Set on every Live phase); (3) adaptive paired-CRN
    t-elimination (`V19_MIN_DETS=6..V19_MAX_DETS=16`, `V19_Z=1.75`).
    Measured head-to-head vs post-B10 `v15` (both seats, seed 11, 0 draws):
    - `5CP3Z idou` (120g): Config B default (`H=3, full_main=2`) **66–54 (55.0%,
      P1 35–25 / P2 31–29)** vs Config A (`H=12, full_main=1`) `64–56 (53.3%)`
      and Config C (`H=2, full_main=4`) `62–58 (51.7%)`.
    - `bp8_2K6640` (100g, where `v17` regressed −6.7 pp): **52–48 (52.0%, P1
      32–18 / P2 20–30)** — reverses `v17`'s BP08 regression.
    - `hasunosora_cup` seed 11 (120g): `60–60 (50.0%, P1 25–35 / P2 35–25)`.
    - `5CP3Z idou` holdout seed 23 (120g): `60–60 (50.0%, P1 30–30 / P2 30–30)`.
    - **Pooled 460g: 238–222 (51.74%)** — weaker and 2× slower than **`v18`**
      (`H=12` full-game terminal: **322–278 = 53.67%** across 600g, 6/6 cells ≥ 50%,
      0.7–0.9 gps). Three `v19` arms all measured worse on `5CP3Z idou` (120g)
      and stay default OFF: `V19_2PLY=1` `60–60 (50.0%)`, `V19_RB_LEAF=1`
      `61–59 (50.8%)`, `V19_WHOLE_TURN=1` `60–60 (50.0%)` (freezes Turn `T`
      draw across CRN worlds). Key lesson: **playing to real terminal ±1 (`H=12`,
      like `v18`) beats truncating at `H=3` with a horizon leaf.**
  - **Role-A ID-free Pairwise `ΔQ` Distillation `v2` (`models/pair_residual_v2.bin`, default OFF — SIGNIFICANT ZERO-SHOT UNSEEN-DECK GAIN):**
    Hardened all 48 feature clamps + bounded residual output (`0.35 * tanh(v)`)
    in `pair_residual.rs` and `train_pair_residual.py` (dropout 0.15, cosine LR).
    Collected 12,602 rows / 4,821 `v18` (`V18_DETS=8`) decision groups (4,215
    train / 1,058 val pairs, min margin 0.04) across 21 diverse cells: 17 decks
    (fast cup, midrange, slow/double-baton `fade deck`/`_tmp_sumire22`, BP08,
    and forged `forged_diverse`/`forged_nodag`) + 4 cross-deck pairings
    (seeds 101/102), keeping `aqours_cup`, `bp8_1YCV04`, `bp8_2K6640`, and
    seeds 11/23 strictly held out. Trained in ~5 s on mobile RTX 3050 Ti:
    held-out pairwise agreement vs `v18` rose **43.5% → 57.3%** (+13.8 pp;
    margin-weighted **48.1% → 58.1%**, +10.1 pp) with zero overfitting.
    Paired both-seats A/B (`v15 + pair_residual_v2`, `W=0.50`, vs `v8`, 0 draws,
    ~0–2% speed overhead):
    - **Seed 11 (1,600g):** `aqours_cup` (unseen) `75.25→77.50%` (**+2.25 pp**),
      `bp8_2K6640` (unseen) `67.00→69.00%` (**+2.00 pp**), `bp8_1YCV04` (unseen
      slow T9) `66.50→67.00%` (**+0.50 pp**, 0 stall draws vs 6 in v1),
      `5CP3Z idou` `74.25→72.00%` (−2.25 pp).
    - **Holdout Seed 23 (1,200g):** `5CP3Z idou` `73.25→76.25%` (**+3.00 pp**),
      `aqours_cup` (unseen) `72.00→73.25%` (**+1.25 pp**), `bp8_2K6640` (unseen)
      `65.75→68.50%` (**+2.75 pp**, P1 +7.00 pp p=0.0161).
    - **Pooled 2,800g:** `70.57% → 71.93%` (**+1.36 pp**, 217 vs 179,
      p=0.0629, 6/7 deck-seed cells & 11/14 seat cells positive).
    - **Pooled 2,000g on strictly UNSEEN decks (`aqours_cup`, `bp8_1YCV04`, `bp8_2K6640`):**
      `69.30% → 71.05%` (**+1.75 pp**, 156 vs 121, **p=0.0409 SIGNIFICANT**,
      5/5 deck-seed cells & 9/10 seat cells positive).
  - **Role-A ID-free Pairwise `ΔQ` Distillation (`pair_residual.rs`, `tools/train_pair_residual.py`, `models/pair_residual_v1.bin`, default OFF):**
    Collected 1,445 contested `v18` decision groups (1,305 train / 353 val pairs,
    min margin 0.04) across 5 decks (`5CP3Z idou`, `hasunosora_cup`, `muse_cup`,
    `nijigaku_cup`, `bp8_NQ51N`, seed 101; `v18` went 101–79 = 56.1% during
    collection). Trained a 48-dim ID-free `48→64→32→1` MLP (5,249 f32 weights =
    21 KB) in ~3 s on the mobile RTX 3050 Ti: held-out pairwise agreement vs
    `v18` rose **45.0% → 53.5%** (+8.5 pp; margin-weighted **48.4% → 58.4%**,
    +9.9 pp). Paired both-seats A/B (`v15 + pair_residual_v1`, `W=0.25`, 400g/deck,
    held-out seed 11, vs `v8`, ~1–2% speed overhead):
    `5CP3Z idou` `74.25→76.50%` (**+2.25 pp**),
    unseen `aqours_cup` `75.25→78.75%` (**+3.50 pp**, P2 +6.50 pp p=0.0146),
    unseen `bp8_1YCV04` `66.50→64.25%` (−2.25 pp, 6 stall draws — training set
    had no T8–T14 slow decks). **Pooled 1,200g: 72.00% → 73.17% (+1.17 pp)**
    at `v15` speed. Stays gated behind `V15_PAIR_RESIDUAL` pending larger
    multi-speed training corpus + `W` sweep + holdout seeds.
  - **Correctness fix shipped:** `choice_eval::choose_main_choice_action` dedup key
    now includes `card_indices`, `ability_index`, `selected`, and `use_baton_touch`
    (matching B2 in `choose_choice_action`) and extracts `ranked_main_choice_candidates`.
- 2026-11-26: **v15 speed pass (zero-strength-change).** First real attribution
  via a `--features profiling` build + `bot_arena` timer dump: `main::dag` 59.5%
  / `main::choice` 37.6% of solver time; inside the DAG the leaf is 36% and
  `leaf::live` is 99% of it; `proj::sim` (Live-Phase projection) is 54% of
  `leaf::live` while the exact DP is **0.8%** and the opponent model **0.4%**.
  Shipped: one root leaf instead of two, one `stage_hearts` fold instead of two
  (`v8_model::hearts_and_pool`), one board scan instead of ten
  (`BoardStats`/`board_advantage_from`), recycled speculative `GameState`s
  (`main_dag::SIM_POOL`). Measured `aqours_cup` 100g `v15 vs v15`:
  **13.2 s → 9.2 s (1.43×)** with byte-identical play (50–48–2, 4,287 actions);
  `idou` 200g ≈7.9 s → **6.3 s**; `nijigaku` 200g **18.0 s**. Details and the
  strength-comparison caveat in `docs/MATH_SOLVER_DESIGN.md` §4.11.
- 2026-11-26: `bot_arena --time SECS` was **broken** with `--jobs > 1`: it
  scheduled a flat 4096 games and ignored the clock (`--jobs 1` instead spun the
  budget away building the index list). Fixed by checking a real deadline inside
  the lane loop; time mode remains a screening tool (no pairing, no `--vs`).
- 2026-11-25: full `cargo test --test run_all` green at 4,920 before B1/B2/B3.
- 2026-11-25: full suite green at 4,920 with all arms compiled.
- 2026-11-25: final full `cargo test --test run_all` **4,927 passed, 0 failed** after removing the slow `V15_MAIN_CHOICE` arm.
- 2026-11-25: `V15_DOUBLE_BATON` paired A/B: 15/16 (p=1.00), 13/15 (p=0.85),
  3/0 (p=0.25) → neutral, arm gated OFF.
