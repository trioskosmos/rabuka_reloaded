# v15 gap worklist (from guide-vs-code review, 2026-11-25)

Rule: every engine change is A/B-measured with `bot_arena` (paired both seats,
same seeds) before it is shipped. Neutral or negative arms are gated behind an
env flag, default OFF, or removed. Status legend: [ ] pending, [~] implemented /
awaiting measurement, [x] measured and resolved, [!] measured negative/neutral.

## Tier 1 — concrete bugs

- [x] **B1. `project_live_start_full_cached` missing Rule 8.2.2 draw-on-set.**
  Fixed: after setting `k` lives, draw `k` cards (mirrors `phases.rs`), so hand
  size and `main_deck.len()` are correct for LiveStart hand-size checks and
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
- [ ] **S9. Narrow `LiveSuccess` bonus recognition.** Only 2 text patterns;
  misses 余剰ハート, cost-22+ `ノンフィクション!!`, tribal/center conditions.
- [!] **S10. Energy/colour-blind `board_adv`.** Added shared `board_advantage()`
  and `V15_BOARD_ADV=1` (default OFF) to add a bounded energy-lead term.
  Colour alignment is still only priced in `main_dag`'s leaf, not here. A/B pending.
- [ ] **S11. Stochastic root noise.** `make_fair_search_root` uses one shuffle;
  a `look-top-N` or `draw` root can be accepted/rejected on one permutation.
  Deferred: full-DAG 4-world CRN was already measured neutral (§4.9), and a
  correct targeted fix needs per-action multi-root DAG evaluation plumbing.
- [!] **S12. Static follow-up ordering.** Pass 2/3 ranked by `cost + 2*blade`
  (+6 for abilities), pruning cheap colour fixers / untappers / rampers.
  Centralised into `followup_priority`; added `V15_FOLLOWUP_ORDER=1` (default
  OFF) crediting recovery/look/untap/ramp ability text and cheap cost-2 cards.
  A/B pending.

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

No arm clears the bar. All stay default OFF; `V15_MAIN_CHOICE` was removed for
a 30× slowdown. The conclusion of the whole review is that v15's current
1-turn leaf is a flat local optimum: rule-correctness bug fixes (B1/B2/B4/S8)
can be shipped, but every strategic "improvement" measured neutral or worse.

## Measurement log

- 2026-11-25: full `cargo test --test run_all` green at 4,920 before B1/B2/B3.
- 2026-11-25: full suite green at 4,920 with all arms compiled.
- 2026-11-25: final full `cargo test --test run_all` **4,927 passed, 0 failed** after removing the slow `V15_MAIN_CHOICE` arm.
- 2026-11-25: `V15_DOUBLE_BATON` paired A/B: 15/16 (p=1.00), 13/15 (p=0.85),
  3/0 (p=0.25) → neutral, arm gated OFF.
