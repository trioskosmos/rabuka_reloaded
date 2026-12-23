# Odd-ability cards: same process as Awakening Promise

The AP pass (see `AWAKENING_PROMISE_FINDINGS.md`) was: read the card's parsed
ability against its printed text, deep-test the engine behaviour, then check
what the bot actually does at the card's prompt and fix it if it never takes
the payoff. This note repeats that on other cards with unusual shapes.

## PL!SP-bp5-025-L 常夏☆サンシャイン (ライブ成功時)

Printed: *pay any number of energy; for every 4 paid, this card's score +1.*

**Engine - works as written.** `pay_energy` any-number → `modify_score`
`per_unit_count: 4`, `per_unit_type: paid_energy`. The existing tests only
pinned 0 and 8 paid. Added the block boundary (1/3/4/7 paid → 0/0/1/1) and a
two-live walk (p1 score 6 vs p2 score 7) proving the paid score really feeds
the live comparison:

| energy paid | score | result |
|---|---|---|
| 0 | 6 vs 7 | p2 wins, p1's live to the waitroom |
| 4 | 7 vs 7 | tie → both win |
| 8 | 8 vs 7 | p1 wins |

**Bot - defect found and fixed.** At the pay prompt the chooser evaluated one
card at a time; paying one energy costs energy immediately while the score
arrives only when the chain ends, so "Done" always won. With 8 energy and the
+2 score deciding the live, the bot declined every time (baseline proven by
stashing the fix: the test fails). Fix (BOT-ANYNUM-CHAIN, `choice_eval.rs`):
any-number prompts also get whole-chain candidates for every k, including
k = n, the only answer guaranteed to close the chain. The bot now pays 4 to
tie and 8 to win, and still declines at 3 energy (no complete block → no
score → pure cost).

`cards/ability_dials.json` can dial this card's `effect.per_unit_count`
(score per N energy), but the direct two-live walk above already measures
take/avoid without a rebuild sweep.

## PL!S-bp3-003-P 松浦果南 ab#1 (ライブ開始時)

Printed: *discard up to 2 cards from hand; for each card discarded this way,
gain ブレード ブレード.*

**Engine - works as written.** No dedicated test existed for ab#1 (only
ab#0's debut test). Added `live_start_blade_per_hand_discard_pl_s_bp3_003_test.rs`:
2 discarded → 4 blades, 1 → 2, 0 → 0, and the 「2枚まで」 cap (a third card is
not offered even with 3 in hand). All pass.

## PL!-pb1-008-R 小泉花陽 ab#0 (登場)

Printed: *wait up to 3 members; draw 1 per member waited this way.*

**Engine - already covered.** `optional_wait_members_draw_per_cost_member_q183_test.rs`
pins self-only scope (Q183), active-only cost targets (Q137), the
「これにより」 per-unit scope, skip pays nothing, and the exact draw count.
No gap found.

**Bot - measured.** Added `bot_wait_members_choice_tests.rs`: the real
chooser answers the wait prompts, and the per-unit invariant holds under its
chosen k (drawn == waited, waited ≤ 3). On a full board it currently waits
all 3 for 3 draws - a legal, deliberate use of the ability (a strategy
preference, not a rule violation; the engine test above pins the rules).

## Gate

`cargo test --tests` (all 9 roots): **6,141 tests, 0 failed** - 46 + 117 + 4008 +
218 + 549 + 299 + 0 + 766 + 138.

## Bot fix detail (BOT-ANYNUM-CHAIN)

`choice_eval::choose_choice_action_inner` now appends whole-chain candidates
for any-number (`count 0`) `SelectCard` prompts: the chain answered in one
multi-card selection for every k (2..=min(n, 6)) plus k = n. After ANY
candidate at such a prompt, `close_any_number_chain` answers the re-prompt
with "Done" on the clone, so every candidate is priced as a complete
"take exactly this, then stop" strategy instead of mid-chain (a k-selection
below n used to be priced as pure cost, with none of the payoff).

The live-comparison payoff itself is no longer a flat win bonus.
`eval_performance_state`'s `LiveVictoryDetermination` branch now computes the
exact determination outcome from the visible state: at LVD the yell has
already happened and hearts are public, so each side's pass/fail is
`v8_model::feasible(board_pool, summed life_need)`, and the winner rule
mirrors `TurnEngine::determine_winners` (lone passer wins; both passing
compare effective scores; tie -> both win). The resulting success counts feed
the macro table directly. A literal determination rollout on the search
clone is not possible: `main_dag::clone_for_search` deliberately drops
`performance_snapshots` (they carry hidden yell/deck information), so
re-entering `execute_live_victory_determination` on the clone fails both
lives (measured `snap_totals=[]` while the real game logs 6/7/8). The exact
visible-state outcome is the correct determination model that remains.

Verified on `PL!SP-bp5-025-L`: paying 0 keeps 6 vs 7 (`me_won=false`), paying
4 ties 7 vs 7 (`me_won=true opp_won=true`), paying 8 wins outright, and the
4-energy candidate now outscores "Done" 0.5897 to 0.3605 - the bot pays a
complete block and declines with 3 energy.

