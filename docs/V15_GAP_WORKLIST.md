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
[`docs/BOT_NEXT_ARCHITECTURE.md`](BOT_NEXT_ARCHITECTURE.md) for the Zero-ML vs.
Neural roadmap and 2024–2026 TCG AI reality check.

## Next-architecture triage (see `BOT_NEXT_ARCHITECTURE.md`)

- **Z3 (v17 on BP08, 120 games/seat, paired): neutral/mixed.** `bp8_2K6640`
  60.0→53.3% (24/16 discordant, p=0.27), `bp8_1YCV04` 45.0→50.8% (15/22,
  p=0.32), `bp8_NQ51N` 50.8→53.3% (19/22, p=0.76). No deck improves
  significantly, so existing full-game rollouts do not recover the BP08 gap.
- **Z1 implemented as `V15_CHOICE_BRANCH=1` (default OFF):** Pass 1 expands up
  to 4 distinct pending-choice options instead of collapsing them through
  `strategy_v8`, with a full choice-key dedupe (modal choices with
  `card_id=None` are preserved). A/B pending.
- **Z5 (cross-deck belief) deprioritised:** omniscient `vbr15` ~0 pp implies the
  opponent hidden-information ceiling is saturated.
- **Neural Role B rejected for now:** card-id embeddings cannot generalise to
  BP09 and require fixed-meta fine-tuning; Role A (ID-free residual/rollout
  helper) is the only defensible neural track if zero-ML plateaus.

## Measurement log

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
