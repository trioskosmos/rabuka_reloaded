# Card-ability and game-rule execution audit — C and Rust engines

**Date:** 2027-01-02
**Scope:** the Rust engine (`engine/src/`) and the C port (`engine_c_wip/src/`,
`engine_c_wip/include/`), judged against the card text in `cards/cards.json`
and the official rulebook `engine/rules/rules_1_09.txt`.
**Method:** six independent audit passes (Rust rules/turn flow, Rust ability
effects, Rust conditions/triggers, C rules/turn flow, C ability
effects/conditions, cross-engine contradictions), each reading whole flows
(`trigger -> condition -> effect -> placement`) and citing the exact
`file:line` it read. Items already marked FIXED in `docs/FINDINGS.md` are not
re-reported. Structural/code-quality debt is out of scope here and lives in
`docs/RUST_ENGINE_SHIT_IMPLEMENTATIONS.md` and
`docs/C_ENGINE_SHIT_IMPLEMENTATIONS.md`.

Status column: **FIXED** = changed in this pass (`engine/` and/or
`engine_c_wip/`), **OPEN** = verified, not changed yet.

---

## Summary table

| ID | Engine | Sev | Finding | Status |
|----|--------|-----|---------|--------|
| RR-1 | Rust | high | Live-total constant bonus re-added on every success-zone evaluation (up to +4 for a +1 card) | FIXED (Rust + C twin) |
| RR-2 | Rust | medium | Non-turn player's ライブ開始時 abilities resolve during the first attacker's performance | OPEN |
| RR-3 | Rust | medium | Pass in a live-card-set phase draws for every card in the live zone, ignoring refresh (8.2.2/8.2.4) | OPEN |
| RR-4 | Rust | medium | Snapshot `total_hearts` never refreshed after 8.3.14 heart grants | OPEN |
| RR-5 | Rust | medium | Surplus counters aggregate historical/failed snapshots and are never reset | OPEN |
| RR-6 | Rust | low | `HandleSetLiveCard` loses the card when the live zone is full | OPEN |
| RR-7 | Rust | low | Energy/Draw phase check timings collapsed or run after the action (7.5.1–7.6.2) | OPEN |
| RR-8 | Rust | low | `play_double_baton` trusts raw indices (panic/duplicate discount) and skips the area-locked check | OPEN |
| RR-9 | Rust | low | Second attacker's non-live live-zone cards evicted during the first attacker's performance (8.3.4) | OPEN |
| RE-1 | Rust | high | `change_state` auto-selects the activating member for "choose 1 member" effects | OPEN |
| RE-2 | Rust | — | `select_number` offers a "67" option — deliberate easter egg (now commented in the code) | NON-DEFECT |
| RE-3 | Rust | medium | `same_group_name` hand cost only offers one qualifying group | OPEN |
| RE-4 | Rust | medium | `move_cards` distinct-name dedupe wipes the selection instead of re-prompting (latent) | OPEN |
| RE-5 | Rust | medium | `incomplete_placement_gate` only stops draw consequences, not other 「そうしたとき」 results | OPEN |
| RE-6 | Rust | low | Distinct deck draw skips the waitroom refresh (10.2.1) | OPEN |
| RE-7 | Rust | low | `has_change_state_target` ignores the effect's character/cost/limit filters | OPEN |
| RE-8 | Rust | low | `execute_reveal_until_chosen_card` mutates hand/waitroom directly, no movement events (latent) | OPEN |
| RC-1 | Rust | high | `all_revealed_match_heart_color` counts the global (both-seat) reveal pool | OPEN |
| RC-2 | Rust | medium | `activated_this_turn` counts the member's own group, ignores the cause and the stage | OPEN |
| RC-3 | Rust | medium | `activated_this_turn` early return drops the condition operator | FIXED |
| RC-4 | Rust | medium | Position-based cost comparison reads the printed cost, not the modified cost (Q304) | OPEN |
| RC-5 | Rust | medium | Blade superlative compares printed blade, not current blade | OPEN |
| RC-6 | Rust | medium | `same_name` duplicate check drops the condition's group/card-type filters | OPEN |
| RC-7 | Rust | low | State-change condition's cost filter reads the printed cost | OPEN |
| RC-8 | Rust | low | `temporal: this_turn` "appeared" counts any movement (position swaps) as an appearance | OPEN |
| RC-9 | Rust | low | `surplus_heart` fallback ignores heart modifiers and counts printed hearts | OPEN |
| CR-1 | C | high | Double-baton charge still priced by the removed hand-rolled cost formula | FIXED (`e264b837`) |
| CR-2 | C | medium | Q326 μ's baton-discount bonus applied in only 1 of 3 price sites | FIXED (`e264b837`) |
| CR-3 | C | low | Single-baton replaced-member cost not floored to 1 | FIXED (`e264b837`) |
| CR-4 | C | low | C-only "score ≥ 7 wins the game" rule in the victory phase | FIXED (`bf2e0c97`) |
| CR-5 | C | low | Mulligan replacement order lets set-aside cards return in the same mulligan (shared with Rust) | FIXED both (`3db60e55`, `0f11a772`) |
| CR-6 | C | low | Live-set limit reduction dropped at the live-card confirmation step (shared with Rust) | FIXED both (`eb3c2734`, `0f11a772`) |
| CE-1 | C | high | `dynamic_count` "self" resolves to the turn player, not the ability's master | FIXED |
| CE-2 | C | medium | Both-target `change_state` activation hard-codes the opponent as seat 1 | FIXED |
| CE-3 | C | medium | `conditional_on_optional`: unpayable optional `pay_energy` still runs the そうしたとき branch | FIXED |
| CE-4 | C | medium | `modify_yell_source` ignores its `live_end` duration and the deck_bottom-only restriction | FIXED (`592e6164`) |
| CE-5 | C | medium | `draw` records the requested count in `last_draw_count`, not the cards actually drawn | FIXED |
| X-1 | both | high | Both-win placement skip (8.4.7.1) tests the success zone instead of the live card zone | FIXED both (`46634276`, `0f11a772`) — ruled: the rule's ライブ置き場 is the live card zone |
| X-2 | both | medium | Baton touch allowed when nothing is left to pay (9.6.2.3.3) | FIXED both (`fdea6fc9`, `0f11a772`) |
| X-3 | both | medium | `check_heart_requirement` treats a colourless heart as an any-colour wildcard (2.11.3) | FIXED (both engines + test fixtures) |
| X-4 | C | medium | `rb_resolve_target_player_mut` silently defaults an unrecognised target to player 1 | FIXED (`43d86a21`) |
| X-5 | C | medium | 8.4.13 first-attacker re-election skipped on the C success-zone-choice re-entry | FIXED (`eb3c2734`) |
| X-6 | Rust | low | `determine_winners` snapshot lookup lacks the turn filter the sibling readers apply | OPEN |

**Totals:** 43 audited items — 8 high, 18 medium, 16 low, plus one intentional
easter egg (RE-2). Seven fixed in this pass.

---

## What was fixed in this pass

| Fix | Files | Behaviour now |
|-----|-------|---------------|
| RR-1 | `engine/src/core/game_modifiers.rs`, `engine/src/core/game_state/modifiers/success_zone.rs`, `engine_c_wip/include/rabuka.h`, `engine_c_wip/src/core/modifiers.c` | The success-zone pass records how much live-total score it added (`p*_success_zone_total_score_bonus`) and withdraws exactly that before re-applying, so a 「ライブの合計スコアを＋１」 constant contributes +1 at victory determination instead of stacking +1 per evaluation. |
| RC-3 | `engine/src/ability/condition/card_count.rs` | The `activated_this_turn` count now compares through `compare_counts` with the condition's own operator instead of a hard-coded `>=`. |
| CE-1 | `engine_c_wip/src/ability/dynamic_count.c` | `rb_dc_self_player` resolves the ability master (`rb_resolve_master_id`, the port of Rust's `resolve_master_id`) instead of `g->active`, so a non-turn player's 常時 `dynamic_count` reads that player's own hand/energy/stage. |
| CE-2 | `engine_c_wip/src/ability/effects/misc_both.c` | The both-target member-activation split inspects the opponent of the ability master (`1 - both_master(g, actor)`), not seat 1 unconditionally. |
| CE-3 | `engine_c_wip/src/ability/compound.c` | An unpayable optional `pay_energy` auto-skips without running the 「そうしたとき」 follow-up unless the clause is a negation (`conditional_negation`), mirroring `conditional_on.rs`. |
| CE-5 | `engine_c_wip/src/ability/effects/draw.c` | `last_draw_count` (and the rule log) record the cards actually drawn — measured from the draw helpers' return — for the normal, distinct/discard, both-target and draw-until-count paths, matching `deck.rs`. |
| X-3 | `engine/src/core/card/data.rs`, `engine_c_wip/src/ability/effects/state.c`, six test fixtures | `check_heart_requirement` / `rb_check_heart_requirement` now call the one rule definition (`hearts_satisfy`, rules 2.11.3 / 8.3.16.1.1): a colourless heart (index 0) only helps the total / heart0 bucket; only icon_all (index 7) is a colour wildcard. The C `ported_generated` assertion that pinned the old wildcard behaviour was corrected, and the six test files that seeded `Heart00: 20` as a "satisfy any need" filler now seed all six colours + heart00. |

Not touched (documented as OPEN): everything else in the table, including
X-1 (the 8.4.7.1 reading disagreeing with the bot/solver model's "2 successes"
assumption — it needs a ruling before the engine and the bots change together),
CR-1 (the double-baton price still calling the stale reduction helper), and
the findings whose fix requires new recorded state (RC-2, RR-4, RR-5, RE-1).

### Verification of the fixes

- **C:** `make -j6 all` in the devkitPro MSYS2 shell — clean. The parallel gate
  `bash tools/run_all_parallel.sh 6` is **60 PASSED / 0 RED** with these
  changes. A later run in the same session showed 59/1 with only
  `artifacts_consistent` red (committed `gen_data` table 858746 bytes vs the
  regenerated canonical blob 858765 bytes — artifact drift produced by another
  workstream's regeneration, unrelated to these edits).
- **Rust:** the library target compiled and the suite ran with the fixes
  (`--no-fail-fast`): after the X-3 fixture migration the previously failing
  heart-window tests were down to the ones this table lists as OPEN, plus
  failures in the concurrent jidou/event-bus workstream. Later runs could not
  reach the suite because that workstream's in-flight edits (removing
  `WatchEvent` / `watch_mask` / `watch_event` from `Ability`, the `EVENT_KIND_COUNT`
  constant) leave the library uncompilable; re-run `cargo test --tests` once it
  settles.

---

## Full findings

## A. Rust — rules and turn/phase flow

# Rust engine — rules / turn-phase flow audit

Scope: Rust engine (`engine/src`) turn flow and live performance flow against `engine/rules/rules_1_09.txt` (ver.1.09). Read-only audit, no code changed. Findings below are individually code-verified unless stated.

---

### Live-total constant bonus is stacked again on every success-zone re-evaluation

- **Engine:** Rust
- **Severity:** high
- **Where:** `engine/src/core/game_state/modifiers/success_zone.rs:520-551` (`ModifyScore`, `target == Some("live_total")`), `success_zone.rs:23-28` (`evaluate_success_zone_constant_abilities`), `engine/src/turn/live/resolution.rs:1358`, `engine/src/turn/trigger_scan.rs:486`, `engine/src/core/game_state/modifiers.rs:867` (`set_constant_total_score_bonuses`).
- **What the code does:** For a constant ability on a card in the success zone whose effect is "your live total score +1" (`target: "live_total"`), the evaluate pass calls `self.mods.add_constant_total_score_bonus(player_idx == 0, delta)` **additively, without clearing the previous pass's contribution**. Unlike the per-card blade/heart/score channels, there is no `success_zone_*_bonuses` clear-then-reapply pair for the total-score accumulator; `evaluate_success_zone_constant_abilities` clears only `need_heart_modifiers`. The pass runs once at `resolution.rs:1358` and again once per player inside `trigger_live_success_abilities` (`trigger_scan.rs:486`), which `resolve_live_success_extras` invokes for both players. `set_constant_total_score_bonuses` (the only place the accumulator is written wholesale) is called from `commit_recalculated_constants` (`modifiers.rs:867`), so before victory determination the bonus is already +1 from the last recalculate, and each evaluate pass adds another.
- **What it should do:** A 「常時 自分のライブの合計スコアを＋１する」 (e.g. `PL!-pb2-038-L` 嵐のなかの恋だから, constant, live zone, value 1, non-stackable) contributes exactly +1 to the live total at determination (8.4.6, 9.6).
- **Evidence:** `add_constant_total_score_bonus` is a pure `+=` on `mods.constant_total_score_bonus`; `evaluate_success_zone_constant_abilities()` clears only `need_heart_modifiers`; the live-success extra flow calls the pass repeatedly for both seats; `success_zone.rs:520-551` returns before any per-card channel so the `non_stackable` guard for the card channels never applies. Observed max: base recalc +1, first pass +1, second +1, third +1 → up to +4 instead of +1, inflating `compute_pregame_scores` and reversing the winner comparison (8.4.7).
- **Suggested fix:** Give the success-zone pass the same clear-then-reapply ownership as the blade/heart/score channels: track the total contributed by the pass (or subtract exactly what the previous pass added, keyed by card id) before re-adding, or recompute `constant_total_score_bonus` from scratch at each evaluate.

---

### Non-turn player's ライブ開始時 abilities resolve during the first attacker's performance

- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/turn/phases.rs:696-712` (`LiveCardSetSecondAttacker` → `FirstAttackerPerformance` arm of `advance_phase`).
- **What the code does:** When both seats have confirmed their live cards, the transition into the performance phase calls `trigger_live_start_abilities(game_state, &first_attacker_id)` **and** `trigger_live_start_abilities(game_state, &second_attacker_id)` back to back, then drains pending autos for both, all *before* `execute_performance_phase` runs for the first attacker. There is no later live-start scan inside `execute_performance_phase`.
- **What it should do:** Rule 8.3.8 / 11.6.2 define 「ライブ開始時」 as the live start of the performance phase **in which you are the turn player**. The second attacker's ライブ開始時 abilities must fire at the start of the second attacker's own performance phase, i.e. after the first attacker's yell/heart check (8.3.11–8.3.17) and before the second attacker's yell.
- **Evidence:** `trigger_scan.rs:486` scans per-player; both calls sit in the same write on the `advance_phase` transition. Concrete effect: `PL!-PR-007-PR` / `PL!-PR-009-PR` (ライブ開始時: wait an opponent member cost ≤4) owned by the second attacker waits the first attacker's member before the first attacker's blade sum (8.3.11), lowering the first attacker's yell count and thus the whole live outcome.
- **Suggested fix:** Scan the first attacker's live-start when entering the first attacker's performance; scan the second attacker's live-start when entering `Phase::SecondAttackerPerformance` (or when that seat's performance starts).

---

### Pass in a live-card-set phase draws for every card in the live zone instead of only cards placed this phase

- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/turn/actions/mod.rs:121-134` (`refill_live_zone_hand`), pass arms at `actions/mod.rs:226-236`.
- **What the code does:** On `ActionType::Pass` during `LiveCardSetFirstAttacker` / `LiveCardSetSecondAttacker`, the hand is refilled by `player.live_card_zone.cards.len()` draws, and those draws ignore the refresh rule (no refresh check at all, unlike `handle_live_card_confirmation` at `phases.rs:1560-1575`).
- **What it should do:** Rule 8.2.2 / 8.2.4: when you pass, draw exactly the number of cards you **placed into the live zone during this live card set step** (this action), and each draw follows the refresh sequence (10.2.2.1).
- **Evidence:** `cards_placed = player.live_card_zone.cards.len()`; the zone can already hold cards placed by card effects (e.g. `PL!HS-bp2-018 N`, `PL!N-bp4-026-L`, `PL!N-bp8-021-N` put cards into the live zone). Reaching Pass with 2 cards already in the zone and placing none draws 2 free cards; the loop `for _ in 0..cards_placed { let _ = player.draw_card(); }` swallows the `Err` (no refresh check). Reachability caveat: `generate_live_card_set_actions` does not offer Pass in these phases (only the main-phase Pass is generated at `game_setup.rs:2625`), so this is hit by direct Pass actions / action replay.
- **Suggested fix:** Track the count placed in the current live-card-set step (e.g. a `live_cards_placed_this_step` counter set in `handle_live_card_confirmation` and cleared on phase entry) and draw only that many; route the draws through a refresh-checked draw helper like the confirmation path.

---

### Snapshot `total_hearts` is not refreshed after 8.3.14 ("when you yell") heart grants

- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/turn/live/cheer.rs:459-663` (`player_perform_live` builds `perf.total_hearts`), `engine/src/turn/live/scoring.rs:800-920` (`check_live_success` recomputes `owned_hearts` and `allocations` but leaves `perf.total_hearts` untouched; see the comment at `scoring.rs:911-914`), consumers `resolution.rs:1005-1059` (`compute_snapshot_surplus`), `resolution.rs:756-836` (`compute_surplus_and_flags`), `cheer.rs:187-343` (`record_pretrigger_live_results`, `no_excess` at `cheer.rs:287-290`), per-colour surplus condition path `engine/src/ability/condition/count_eval.rs:618-646`.
- **What the code does:** `total_hearts` is frozen at 8.3.12 (stage hearts + yell card blade hearts, before the 8.3.14 auto-ability check). `check_live_success` later re-derives `owned_hearts` from the post-8.3.14 mods (so heart-granting "when you yell" abilities are included), computes `allocations` from it, and writes only `perf.allocations`. `perf.total_hearts` keeps the stale pre-ability pool.
- **What it should do:** The hearts considered for judgement, surplus and "no excess" are the pool after the 8.3.14 check timing (8.3.14, 8.3.16). Everything reading `total_hearts` (surplus totals, `no_excess`, 「余剰ハート」 conditions, heart-total displays) must see the same pool the allocation used.
- **Evidence:** A successful live propped up by a yell-granted heart (e.g. `PL!N-bp5-001` 上原歩夢, "when you yell: heart01") has `sum(allocations) > sum(snap.total_hearts)`; `saturating_sub` turns surplus into 0 and `no_excess` becomes true even with genuine excess hearts.
- **Suggested fix:** After recomputing `owned_hearts` in `check_live_success`, assign `perf.total_hearts` from it (keeping `yell_cards`/`member_contributions` in sync if they are additive).

---

### Surplus counters are computed from historical/failed snapshots and never reset

- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/turn/live/resolution.rs:1005-1059` (`compute_snapshot_surplus`), `resolution.rs:756-836` (`compute_surplus_and_flags`), `engine/src/core/game_state/tracking.rs:230-242` (`bound_sim_bookkeeping`, the only place `performance_snapshots` is cleared), reader `count_surplus_heart` and flag usage in `ability/condition/count_eval.rs`.
- **What the code does:** `compute_snapshot_surplus` loops over **all** `performance_snapshots` (accumulated across turns in a real game; only the sim bookkeeping helper clears them) with no `snap.turn == turn` and no `snap.success` filter, derives `required` from the player's *current* `live_card_zone.cards`, and writes `self_live_surplus_count` / `opponent_live_surplus_count` (lines 1034-1038). `live_surplus_ready_this_turn` is only initialized in `game_state/mod.rs`, never reset, so those counts are read for the rest of the game. `compute_surplus_and_flags` skips `!snap.success` snapshots, so when the current live fails, `p1_surplus`/`p2_surplus` keep the last successful snapshot's values from an earlier turn.
- **What it should do:** Surplus hearts exist only for a live that succeeded this turn, and only for that live's hearts (8.3.15, 8.3.16, Q142). A failed live or an empty live zone has 0 surplus; a new turn starts from 0.
- **Evidence:** For a failed live (or a seat that did not perform), current `live_card_zone.cards` is empty → `required == 0` → every snapshot heart counts as surplus and is written into `opponent_live_surplus_count`, so e.g. `PL!S-bp5-008` 小原鞠莉 「相手の余剰ハートが2つ以上あるかぎり、自分のライブの合計スコアを＋１する」 reads a failed opponent as having surplus. The comment at `resolution.rs:766-768` states the intended rule (failed ⇒ not a qualifying surplus), which the `!snap.success` skip implements for `p_surplus` but the totals are left from a previous turn.
- **Suggested fix:** Filter snapshots to the current turn (`snap.turn == turn`) and `snap.success`; derive `required` from the snapshot's own live cards, not the zone read at query time; zero the surplus counts and re-arm the ready flag when the turn advances.

---

### `HandleSetLiveCard` loses the card when the live zone is full

- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/turn/phases.rs:1446-1493`.
- **What the code does:** The handler removes the chosen card from hand (line 1477) and then, if the live zone is full, returns `Err("Live card zone is full")` (lines 1479-1481) without putting the card back anywhere.
- **What it should do:** The card must stay in the player's hand (or the handler must reject before removing). A card never belongs to no zone.
- **Evidence:** Removed from `hand.cards` before the capacity check; the error path performs no restore or rollback, so a rejected set destroys the card from the game state.
- **Suggested fix:** Check the zone size (or `max_live_cards`) before removing from hand; alternatively re-insert the card on the error path.

---

### Draw/Energy phase check timings are collapsed and run after the action

- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/turn/phases.rs:554-563` (`Phase::Energy`), `phases.rs:565-573` (`Phase::Draw`), callers of `advance_phase`.
- **What the code does:** `Phase::Energy` calls `draw_energy()` with no check timing before (7.5.1) or after (7.5.3) — an in-code comment says the checks were removed as "redundant with Draw". `Phase::Draw` calls `draw_card()` **before** `check_timing`, so an effect resolving at the draw-phase start check timing sees the hand after the draw.
- **What it should do:** Rules 7.5.1–7.5.3 (energy phase start check timing → put an energy card → end check timing) and 7.6.1–7.6.2 (draw phase start check timing → draw 1 → end check timing): triggers that fire at 「ドローフェイズ開始時」/「ドローフェイズ終了時」 must resolve before, respectively after, the draw.
- **Evidence:** `phases.rs:554-573` contains no `check_timing` call on the energy arm and a `draw_card()` before `check_timing` on the draw arm. Latent: card text scan of `cards/cards.json` finds no printed ドロー/エネルギーフェイズ trigger ability today (0 hits), so the ordering has no current observable card effect.
- **Suggested fix:** Call `check_timing` before and after the energy placement and before the draw; drain choices between steps.

---

### Duplicate/out-of-range member indices in `play_double_baton` (panic on out-of-range, double discount on duplicates)

- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/turn/phases.rs:1609-1783` (`play_double_baton`), `MemberArea::ALL[indices[0]]` around lines 1904-1914.
- **What the code does:** `card_indices` is used unchecked: a member index ≥3 indexes `MemberArea::ALL` and panics. Duplicate indices (e.g. `[0, 0]`) enter the `combined_reduction` loop twice, so the same member's cost is subtracted twice while the removal pass replaces the slot only once — the baton touch under-charges. The area-locked rule (9.6.2.1.2.1: a member that entered the stage this turn cannot be returned to hand) is not enforced on the baton targets here — only the action generator's `is_baton_touchable` (game_setup.rs:1920-1931) filters them.
- **What it should do:** Reject out-of-range indices without panicking, compute the reduction over the selected members' distinct costs once, and refuse to cost-reduce with (or target) a member that is area-locked by 9.6.2.1.2.1.
- **Evidence:** `play_double_baton` trusts `card_indices` from the action; the reduction loop iterates the raw vector and the removal loop does not dedupe; no `deployed_this_turn` check on the baton targets.
- **Suggested fix:** Validate indices against the seat's member area size, dedupe/require distinct areas, and check the area-locked flag on the selected members before accepting the action.

---

### Second attacker's non-live live-zone cards are evicted during the first attacker's performance

- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/turn/phases.rs:656-687` (both seats' live-zone eviction before entering `Phase::FirstAttackerPerformance`).
- **What the code does:** Entering the performance phase evicts *both* seats' non-live cards from the live zone (the first attacker's is right per Q213, but the second attacker's 8.3.4 reveal/evict is not due until the second attacker's own performance starts).
- **What it should do:** Rule 8.3.4 / Q213: each seat's live zone is revealed/validated at the start of that seat's own performance. The second attacker's zone should be untouched until then.
- **Evidence:** Both evictions run in the `LiveCardSetSecondAttacker` arm ahead of the first attacker's yell; nothing restores the second attacker's zone cards afterwards, so any ability that observes the second attacker's live zone during the first attacker's performance sees an already-evicted zone.
- **Suggested fix:** Move the second seat's eviction into `Phase::SecondAttackerPerformance` (or the start of that seat's performance function).

---

*Verdict notes (checked and found consistent, listed for traceability):* winner determination matches 8.4.3/8.4.6 (`resolution.rs:121-182`); successful-live condition `hearts_satisfy` matches 2.11.3 (`live/mod.rs:247-277`); refresh order per 10.2.2.1 (`core/player.rs:781-823`, ledger RULE-10-5-4 fixed); mulligan seat order matches 6.2.1.6 (`phases.rs:1389-1438`); check-timing order for the main loop matches 10.x (`actions/mod.rs:2160-2259`); live-success prompt sweep and re-entry via `stored_live_verdict` are consistent (`resolution.rs:1976-2082`); deck validation exists (`deck_builder.rs:31-105`).

## B. Rust — ability effects, costs and choices

# Rust engine audit — ability effects, costs and choices

Read-only audit of `engine/src/ability/effects/`, `cost/`, `util/`, `choice/`.
No builds or tests were run; every finding was verified against the engine
source and the card text / parsed effect in `cards/cards.json` +
`cards/abilities.json`.

### change_state auto-selects the activating member for "choose 1 member" effects

- **Engine:** Rust
- **Severity:** high
- **Where:** engine/src/ability/effects/change_state.rs:746-755 (with 822-834)
- **What the code does:** `is_self_target` is derived purely from `count == 1 && target != "opponent" && card_type == member_card && activating card is among the candidates`. When it is true, `needs_prompt` is forced false (so no selection choice is ever shown) and lines 822-828 silently redirect `actual_targets` to the activating card only. Nothing checks whether the ability text actually names "this member" (`self_target: true` in the parsed effect) or asks for a chosen member ("...メンバー1人を...").
- **What it should do:** a printed 「自分のステージにいる『Printemps』のメンバー1人をアクティブかウェイトにする」 (PL!-pb2-017-P＋ 小泉花陽 ab#1) is a player choice among every matching stage member; the engine must prompt (or use the explicit `self_target` flag when the text says 「このメンバー」). The printed text decides; the auto-select must only fire when the effect was parsed as a self-target (`effect.is_self_target()`), not for every single-target member clause that happens to include the activating card.
- **Evidence:** PL!-pb2-017-P＋ (`ab#1`, 「このメンバーの下にあるカードを3枚まで控え室に置いてもよい。これにより控え室に置いたカード1枚につき、自分のステージにいる『Printemps』のメンバー1人をアクティブかウェイトにする」) parses to `{"action":"change_state","state_change":"wait","count":1,"card_type":"member_card","group_names":["Printemps"],"per_unit":true,"per_unit_count":1,"per_unit_type":"discard","per_unit_source":"previous_moved_cards","per_unit_mode":"tally"}` — no `self_target` flag. With one card discarded, `per_unit_state_count` returns 1, `is_self_target` becomes true (花陽 is an active Printemps member and therefore a candidate for the `wait` transition), and lines 822-834 wait 花陽 herself with no prompt at all, never letting the player choose another member. The same heuristic silently picks the activating member for any other card whose count narrows to 1 and whose activating card is among the candidates: PL!-pb2-015-P＋ 西木野真姫 ab#0, PL!-pb5-111-P＋ 綺羅ツバサ ab#1 (`target: both`), PL!N-bp7-022-N 三船栞子 ab#0 (whose printed target is 「そのメンバー」, the triggering member — not necessarily Shioriko), PL!N-sd2-010-SD2 ab#1, PL!N-bp4-008-P エマ ヴェルデ ab#0.
- **Suggested fix:** replace the heuristic with `effect.is_self_target()` (the parser already stamps `self_target: true` on cards that print 「このメンバー」, e.g. PL!HS-bp6-006-P ab#2, PL!HS-bp6-008-P ab#0), and keep the count==1 auto-pick only for that flag.

### `select_number` offers a bogus "67" option

**Status: NON-DEFECT — the "67" option is an intentional easter egg.** It stays
in the option list, now with a comment in `selection.rs` saying so. The body
below is the original audit observation, kept for the record.

- **Engine:** Rust
- **Severity:** medium
- **Where:** engine/src/ability/effects/selection.rs:130-137
- **What the code does:** `execute_select_number` builds the option list `1..=max_card_cost` and then unconditionally pushes `"67"`. The choice is shown to the player with that value and `handle_choice_string_store` (compound/conditional_on.rs:323-346) persists the selected string; later comparisons read it through `comparison_entry_choice` (condition/comparison.rs:518-526).
- **What it should do:** the number-choice must be a sane, on-card option set (the card prints 「数1つを選ぶ」 and the condition compared is the revealed card's cost, which never exceeds the card database's maximum cost). A selectable 67 lets the player auto-win the 「選んだ数以下」 branch of PL!HS-pb1-005-P＋ (徒町小鈴 ab#0) for any revealed member card, because every member's cost is ≤ 67 and the opposite 「コストが選んだ数以上」 branch always fails.
- **Evidence:** PL!HS-pb1-005-P＋ (`ab#0`) effect steps: `select_number`; `reveal`; condition A `comparison_type: cost, operator: >=` → move revealed to hand; condition B `comparison_type: cost, operator: <=` → gain 2 blades for the turn. `execute_select_number` lines 136-137: `let mut options: Vec<String> = (1..=max_cost).map(|n| n.to_string()).collect(); options.push("67".to_string());`. Picking option "67" substitutes 67 as the `comparison_entry_choice()` threshold in `comparison_target_count` (condition/comparison.rs:501-509).
- **Suggested fix:** remove the hard-coded `"67"` push; build the option list from the card's actual permitted range (and if the printed card intends "any positive integer", bound it to the maximum cost in the database with no extra sentinel).

### `same_group_name` hand cost only allows one qualifying group

- **Engine:** Rust
- **Severity:** medium
- **Where:** engine/src/ability/cost/handlers.rs:897-935
- **What the code does:** for `group_reference == "same_group_name"`, the handler builds a `group -> indices` map over the hand, picks exactly ONE group (the one with the most members, ties broken by lexicographic group name) and returns only those indices as pay-able. Every other group that also has at least `count` cards is excluded from the prompt; there is no cross-card check when the answer comes back.
- **What it should do:** 「手札の同じグループ名を持つカード2枚を控え室に置いてもよい」 (PL!HS-bp5-006-AR 安養寺姫芽 ab#0) allows ANY pair of hand cards that share a group name. With e.g. two μ's cards and two Aqours cards in hand, the player must be able to choose either pair. Restricting to one group denies a legal payment.
- **Evidence:** PL!HS-bp5-006-AR ab#0 cost node: `{"source":"hand","destination":"discard","count":2,"group_reference":"same_group_name","optional":true,"action":"move_cards"}`. Handler comment lines 898-903 concedes the shortcut ("ONE qualifying group, not the union of all of them ... The group with the most members wins"). The choice answer path has no per-answer group check, so the prompt is the only gate.
- **Suggested fix:** offer the union of indices from every group with at least `count` members and carry the chosen group (or validate on answer) so the selected two cards share a group; alternatively build one choice per qualifying group.

### `move_cards` distinct-name dedupe wipes the selection instead of re-prompting

- **Engine:** Rust
- **Severity:** medium
- **Where:** engine/src/ability/effects/move/mod.rs:746-754
- **What the code does:** after the interactive selection returns `taken`, the distinct-name dedupe reduces `taken` to one card per normalized name and then, if `taken.len() < count`, calls `taken.clear()` — the whole move silently becomes a no-op with no re-prompt and no message. The selection filter that produced `taken` was built with `distinct: None` (move/mod.rs:702), so duplicate names are not prevented at pick time.
- **What it should do:** a 「名前の異なる…3枚」 move/selection must ensure the player picks 3 cards with distinct names (e.g. constrain the candidate list to the first pick per name, like the cost path's candidate dedupe in cost/handlers.rs:969-981 does with `dedupe_by_normalized_name`), or at least re-prompt on an invalid selection — not discard the accepted cards.
- **Evidence:** lines 747-753 read `let deduped = util::dedupe_by_normalized_name(&taken, ...); taken = deduped; if taken.len() < count { taken.clear(); }`. The comment in cost/handlers.rs:969-981 records that the effect path's selection "already dedupes" and was fixed to stop two prints of the same name counting twice, showing the candidate-set approach; the move-side branch is a post-selection wipe. No card currently uses a `move_cards` node with `distinct` and `count >= 2` in `abilities.json` (the `distinct` hits are the `card_count_condition` nodes or `count: 1` moves), so this is latent, but it is the branch a future such card would hit.
- **Suggested fix:** move the dedupe into candidate generation (pass `distinct` into `filter_from_parts_full` / dedupe the offered options by normalized name before the prompt) so the selection can never contain two same-named cards; drop the `taken.clear()` bail-out.

### Distinct deck draw skips the waitroom refresh (Rule 10.2.1)

- **Engine:** Rust
- **Severity:** low
- **Where:** engine/src/ability/effects/deck.rs:381-438 (compare the normal path at deck.rs:120-127)
- **What the code does:** the distinct-draw branch pulls cards with `player.main_deck.draw()` in a loop and, when the deck returns `None`, simply `break`s. The normal draw loop at lines 120-127 handles the empty-deck case by calling `player.refresh(card_db)` and continuing. So a 「名前の異なる…を引く」 draw stops early when the deck empties mid-draw, even when the waitroom still has cards.
- **What it should do:** Rule 10.2.1/10.2.2 (rules_1_09.txt): when the deck has no cards, the player shuffles the waitroom into the deck and continues drawing — the same rule the non-distinct path implements at line 121-123. The distinct path must refresh mid-draw too.
- **Evidence:** distinct branch lines 391-426: `let max_attempts = player.main_deck.cards.len(); while drawn.len() < final_count ... { if let Some(card) = player.main_deck.draw() { ... } else { break; } }` — no `refresh` call; contrast lines 121-126 in `draw_cards_for_player`.
- **Suggested fix:** factor the "draw one card with refresh" step into a helper and use it in both loops, or add the same `if player.main_deck.cards.is_empty() && !player.waitroom.cards.is_empty() { player.refresh(card_db); continue; }` arm to the distinct loop (guarding the attempt bound to avoid an unbounded spin).

### `incomplete_placement_gate` only stops draw consequences, not other 「そうしたとき」 results

- **Engine:** Rust
- **Severity:** medium
- **Where:** engine/src/ability/gates.rs:249-265
- **What the code does:** when the optional-move-all-moved flag is `Some(false)` (the accepted optional placement could not be completed), the gate only returns `stop` when `effect.action` is `DrawCard` or `DrawUntilCount`. Any other trailing consequence of the 「そうしたとき/そうした場合」 clause still executes.
- **What it should do:** a ConditionalOnOptional consequence is all-or-nothing regardless of which action the consequence is. E.g. PL!HS-PR-035-PR 百生吟子 ab#0 「相手の控え室にあるメンバーカードを3枚選び、相手のデッキの下に好きな順番で置いてもよい。そうした場合、相手のステージにいる元々持つブレードの数が3つ以下のメンバー1人をウェイトにする」: if the opponent's waitroom has fewer than 3 member cards (so the move completes with nothing), the printed consequence is still the wait — which must not happen, yet `action: change_state` is not gated. The same holds for PL!-bp8-002-P 絢瀬絵里 ab#0 (`change_state`), PL!N-bp7-028-L `gain_resource`, PL!SP-bp7-028-L `gain_resource`, PL!N-bp7-031-L `modify_score`.
- **Evidence:** `gates.rs:260`: `if placement_incomplete && matches!(effect.action, ActionType::DrawCard | ActionType::DrawUntilCount) { GateResult::stop(...) } else { GateResult::Continue }`. The flag is maintained at move/mod.rs:724-734 and only cleared/checked in this one gate (grep `optional_moves_all_moved` yields gates.rs:254-257, move/mod.rs:725-732, queue.rs:230, choice/position.rs:776).
- **Suggested fix:** drop the action-type restriction — when the optional placement is incomplete every subsequent effect in the same entry should be stopped (the flag is already only `Some(false)` inside a conditional_on_optional consequence), or gate at the `ConditionalOnOptional` level unconditionally.

### `has_change_state_target` ignores the effect's character / cost / limit filters

- **Engine:** Rust
- **Severity:** low
- **Where:** engine/src/ability/effects/change_state.rs:174-207
- **What the code does:** the pre-prompt "is there any valid target?" check used for optional change-state effects only tests orientation, card type and group name. It never checks `characters`, `cost_limit`, `cost_limit_operator`, `original_*` limits, `exclude_self` (which is only read later in `collect_member_candidates` via `CardFilter`). So an optional 「…コスト4以下の…メンバー1人をウェイトにしてもよい」 effect still offers its pay/skip prompt even when the only stage member is above the cost limit.
- **What it should do:** the offer gate must use the same candidate predicate as `collect_member_candidates` (the full `CardFilter` built at lines 644-662), so a "yes" is only offered when at least one legal target exists; otherwise the optional effect should be skipped without a prompt.
- **Evidence:** `has_change_state_target(gs, target, want_wait, card_type_filter, group_filter)` (lines 174-205) has no `characters` / `cost_limit` / `exclude_self` parameters; the call site (lines 552-573) passes only `card_type_filter.as_deref(), group_filter.as_deref()`. Compare the candidate collection at lines 254-286 which applies the full filter plus `matches_state`, and the self-target/exclude_self restriction at lines 292-326. For an optional card like PL!HS-bp6-003-P ab#0 (「自分のステージにいるウェイト状態の『みらくらぱーく！』のメンバー1人をアクティブにしてもよい」) the state filter is covered, but cost/character-qualified optional waits are not.
- **Suggested fix:** build the `CardFilter` once and use `util::matching_ids_filtered` inside `has_change_state_target` (or call `collect_member_candidates` read-only) so the gate and the effect share one predicate.

### `execute_reveal_until_chosen_card` mutates hand and waitroom directly (no movement events)

- **Engine:** Rust
- **Severity:** low
- **Where:** engine/src/ability/effects/look.rs:1717-1729
- **What the code does:** after the reveal, the handler removes the chosen card from the deck/revealed state and places it with `player.hand.add_card(chosen_card)` and `player.waitroom.add_cards(other_cards)`, then clears `gs.looked_at_cards`. This bypasses `place_card_in_zone_checked_player` / the move bookkeeping, so no `MovedCard` records / movement watchers (and no revealed-clear path) are produced for those cards; a card that was in the revealed buffer is only dropped from the buffer with `clear()`.
- **What it should do:** cards moved to hand / waitroom by an effect must go through the standard zone-placement helper so that 「控え室に置かれるたび」/ movement triggers and per-turn moved-card tracking see them; the revealed deck cards must be properly emitted from the reveal state.
- **Evidence:** look.rs:1722-1729 (`player.hand.add_card`, `player.waitroom.add_cards`, `gs.looked_at_cards.clear()`), contrasted with the standard path used by the reveal-until-live-card flow and by move effects (e.g. `util::place_card_in_zone_checked_player` used in deck.rs:427-438). The handler itself is marked by its own comment (line 1702) as having "No card in the corpus", so this is latent — but it is the wrong primitive and bypasses the movement recorder.
- **Suggested fix:** replace the raw add calls with the checked placement helper (one call per destination card, forwarding the revealed/owner info) so movement events and duplicate guards apply, mirroring the distinct-draw placement loop.

## C. Rust — conditions, triggers, gained/constant abilities

# Rust engine audit — conditions, triggers, gained/constant abilities

Read-only audit of `engine/src/ability/condition/**`, `engine/src/turn/trigger_scan.rs`,
`engine/src/core/game_state/abilities/**`, `engine/src/core/game_state/modifiers/**`.
Nothing here duplicates a row already marked FIXED in `docs/FINDINGS.md`.

---

### 「このターン中に自分の『Printemps』のカードの効果によって…アクティブにしていたメンバー」 counts the member's own group, ignores the cause and the stage
- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/ability/condition/card_count.rs:37-62` (count branch), `engine/src/ability/util/per_unit.rs:595-613` (per-unit branch), `engine/src/ability/effects/change_state.rs:391-393` (what gets recorded)
- **What the code does:** For `activated_this_turn: true` it walks `GameState::cards_activated_this_turn` and keeps a card when the card **itself** belongs to `condition.group_names` (`Printemps`) and matches `card_type`; it then returns `n >= count`, ignoring the condition's operator, its `target`, and where the member is now.
- **What it should do:** 「自分のステージに、このターン中に自分の『Printemps』のカードの効果によってウェイト状態からアクティブにしていたメンバーが1人以上いる場合」 (PL!-pb2-040-L Love marginal, ab#0; PL!-pb2-010-P＋/R 高坂穂乃果: 「…このターン中に自分の『Printemps』のカードの効果によってウェイト状態からアクティブにしていたメンバー1人につき、ブレードを得る」) narrows by (1) the CAUSE being an own 『Printemps』 card's effect, (2) the member currently being on the owner's stage, and (3) having gone wait → active. The group qualifier describes the cause, not the counted member.
- **Evidence:** Read end-to-end. `cards_activated_this_turn` is pushed by `apply_change_state_targets` for any `state_change == "active"` (`change_state.rs:391`), with no cause-group and no "was in wait" check; the history is global across both seats. The evaluator (`card_count.rs:41-61`) tests `card_matches_group_str(card_db, *cid, g)` against the activated card, never against the effect's source, and never checks `player.stage`. `resolve_gain_per_unit` for `PerUnitMode::ActivatedThisTurn` repeats the same member-side group test (`per_unit.rs:605-612`). Parsed data confirms `group_names: ["Printemps"]` is the only carrier of the qualifier (query of `cards/abilities.json` for `activated_this_turn`).
- **Suggested fix:** Record the causing card (or its group) with each `cards_activated_this_turn` entry and test it there, require the member to still be on the owner's stage, and compare with `condition.get_operator()`.

### `activated_this_turn` comparison ignores the condition operator and seat
- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/ability/condition/card_count.rs:62` (`return n >= count as usize;`)
- **What the code does:** The early return hard-codes `>=` for the whole `activated_this_turn` branch and never looks at `condition.get_operator()` or at `target` (it counts both players' activated cards from the shared history).
- **What it should do:** Apply the condition's own operator and scope as every other card-count branch does (`compare_counts(count_op, actual, count)`); the printed corpus forms only use `>=`, so this is dormant today but the operand is dropped.
- **Evidence:** branch read in full; the only other return in the function (`compare_counts(count_op, actual, count)`, line 221) does honour operator, so this early return is an outlier.
- **Suggested fix:** route the `activated_this_turn` count through the same `compare_counts(count_op, actual, count)` tail.

### Position-based cost comparison reads the PRINTED cost, not the modified cost
- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/ability/condition/comparison.rs:450-482` (`evaluate_position_cost`, `let card_cost = self.printed_cost(card_id);` at :469 and the opponent side at :475), and the sibling equality path `engine/src/ability/condition/location.rs:232-240` (`c.cost` for both positioned cards)
- **What the code does:** `ComparisonKind::PositionCost` compares `printed_cost(card_id)` against `printed_cost(opponent_card)` / the parsed threshold, and the `position` vs `position_compare` equality clause compares the two cards' `c.cost`.
- **What it should do:** Compare the CURRENT cost (`effective_condition_cost`, i.e. after 常時 cost changes), as the rest of the condition layer does — Q304 (cards/qa_data.json): a member whose cost a 常時 ability set to 10 is treated as a 10-cost member. The engine's own comment in `ability/util/filter.rs:412-421` states "condition-context callers pass mods (Q304: SET-to-10 partner fails 「コスト15以上」)".
- **Evidence:** PL!SP-bp4-024-L ノンフィクション!! ab#0 「自分のセンターエリアにいる『Liella!』のメンバーのコストが、相手のセンターエリアにいるメンバーより高い場合」 → parsed `comparison_type: cost, position: center, comparison_target: opponent` → `classify_comparison` → `PositionCost("center")` → `evaluate_position_cost` → `printed_cost`. PL!S-bp5-002-AR 桜内梨子 ab#0 「自分のステージの右サイドエリアと左サイドエリアにいるメンバーのコストが同じ場合」 → `evaluate_location_condition` `equality` branch → `c.cost`. Every neighbouring cost read (`comparison_self_count` at comparison.rs:557-559, `comparison_target_count`, `count_for_player_target`'s "cost" arm) uses `effective_cost`.
- **Suggested fix:** read `self.effective_condition_cost(card_id)` (and `effective_cost` for the opponent/equality side) instead of `printed_cost`/`c.cost`.

### Blade superlative compares PRINTED blade instead of the current blade
- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/ability/condition/comparison/superlative.rs:199-231` (`evaluate_blade_greater_than_all`, `c.blade` for the reference at :204-209 and for each other at :223-230)
- **What the code does:** `blade_greater_than_all` compares each stage member's printed `card.blade`; any blade modifiers (granted blades, set-to-N, yell blade hearts from abilities) are ignored.
- **What it should do:** Compare CURRENT blade, the same stat every other blade test in the engine uses (`effective_blade` via `stats_pipeline`, cf. `evaluate_selected_stat_greater_than_all`'s cost arm one screen below which does use `effective_condition_cost`, and Q116: the "ブレードの合計" condition uses the modified value).
- **Evidence:** PL!-bp8-025-L にこぷり♡女子道 ab#0 legacy second half: 「多くのブレードを持つ場合」 → parsed `blade_greater_than_all: true, condition_route: "blade_superlative"` → `route_comparison_condition` → `evaluate_blade_greater_than_all`. The heart/cost legs of the same card route to `evaluate_selected_stat_greater_than_all`, whose cost leg uses `effective_condition_cost` — so the same clause family disagrees on current vs printed.
- **Suggested fix:** use `crate::core::stats_pipeline::effective_blade(card_db, id, blade_modifiers)` for both the reference and the other members.

### State-change condition's cost filter reads the printed cost
- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/ability/condition/state.rs:293-305`
- **What the code does:** for a transitioned card's `cost_limit`, it reads `c.cost.unwrap_or(0)` from the database.
- **What it should do:** the same Q304 rule as above — the clause 「コスト4以下のメンバーがウェイト状態になったとき」 (PL!-pb1-015-P＋ 西木野真姫 ab#1) is about the member's current cost; a cost lowered/raised by a 常時 modifier is what should be tested.
- **Evidence:** `state.rs:293-305` uses `card_db.get_card(*cid).map(|c| c.cost)`, the only cost read in this evaluator; `evaluate_card_count_condition`/`evaluate_state_condition` elsewhere pass `mods` to the filter.
- **Suggested fix:** use `effective_condition_cost(*cid)` (with the operator from `get_cost_limit_operator`).

### `same_name` duplicate check ignores the condition's group / card-type / character filters
- **Engine:** Rust
- **Severity:** medium
- **Where:** `engine/src/ability/condition/card_count.rs:223-275`
- **What the code does:** after the group-filtered count passes, the same-name test rebuilds its set from the raw stage arrays (`player.stage.stage`, or both stages for `both`), filtered only by the condition's `state`; the group whitelist / `card_type` / `characters` that produced `actual` are not applied.
- **What it should do:** 「自分のステージに同じ名前の『虹ヶ咲』のメンバーが2人以上いる場合」 (PL!N-pb1-042-L Eternalize Love!!) requires two 虹ヶ咲 members sharing a name. The duplicate pair must be drawn from the same filtered set the count used.
- **Evidence:** branch read in full. `stage_cards` at :224-233 is taken straight from `player.stage.stage`; the only filter applied afterwards is `condition.get_state()`. Parsed condition for PL!N-pb1-042-L: `group_names: ["虹ヶ咲"], card_type: member_card, same_name: true, count: 2, location: stage`.
- **Suggested fix:** reuse `matching_card_ids`/`card_matches_count_filters` to build `stage_cards` for the duplicate scan.

### `all_revealed_match_heart_color` counts the GLOBAL reveal pool (both seats)
- **Engine:** Rust
- **Severity:** high
- **Where:** `engine/src/ability/condition/mod.rs:748-785` (`let cards = &self.game_state.revealed_cards;`)
- **What the code does:** the condition counts cards in the shared `revealed_cards` buffer — which holds BOTH players' yell reveals (never cleared between the two performances, see `revealed_card_meta.owner`) plus any effect reveals.
- **What it should do:** 「公開されたカードの中に指定した色のハートを持つメンバーカードと…ライブカードが合計5枚含まれる場合」 (PL!-bp6-006-P 西木野真姫 ab#0, which "reveals 5 cards from the top of YOUR deck") is about the five cards this effect revealed. The scoped reader `revealed_cards_scoped` / `revealed_cards_scoped_to` exists and is used by every other reveal condition (cf. the PR046-REVEAL-SCOPE-SELF row in FINDINGS).
- **Evidence:** the function reads `self.game_state.revealed_cards` directly and never scopes by seat or by the reveal being counted. Timeline: the first attacker's live resolves and leaves their yell reveals in the buffer; during the second player's メインフェイズ (same turn, cleared only after live victory determination at `phases.rs`) their 起動 resolves and the count includes the first player's cards.
- **Suggested fix:** use the scoped/owner-tagged view (and ideally the just-revealed set) instead of the raw pool.

### `temporal: this_turn` "appeared" condition counts any movement this turn as an appearance
- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/ability/condition/state/temporal.rs:26-57` (`.filter(|&&cid| self.game_state.has_card_moved_this_turn(cid))`)
- **What the code does:** when a `this_turn` temporal condition carries a group and a count, it counts group members currently on stage for whom `has_card_moved_this_turn` is true. `cards_moved_this_turn` is pushed by every `push_movement_event`/`record_card_movement` — including pure stage-area position swaps (`record_stage_position_swap`, tracking.rs:135-147).
- **What it should do:** 「このターン、自分のステージに『虹ヶ咲』のメンバーが登場している場合」 (PL!N-bp1-006-P 近江彼方 ab#0) is about a debut (登場), not "moved". `cards_appeared_this_turn` / `has_card_appeared_this_turn` is the tracking for appearance elsewhere.
- **Evidence:** the branch also ignores the operator (`>=`) and counts only members still on stage. `has_card_moved_this_turn` is exactly `cards_moved_this_turn.iter().any(..)` (tracking.rs:497-499) and position swaps push both cards into that list.
- **Suggested fix:** use the appearance tracker for the no-source-group "appeared" wording.

### `surplus_heart` fallback ignores heart modifiers and counts printed hearts
- **Engine:** Rust
- **Severity:** low
- **Where:** `engine/src/ability/condition/count_eval.rs:598-707` (fallback arms at :650-707, base_heart at :667 and `total_hearts()` at :697), and the duplicated computation in `engine/src/ability/condition/card_count.rs:830-857` (`evaluate_resource_condition`)
- **What the code does:** when `live_surplus_ready_this_turn` is false (before the LVD snapshot) it recomputes "surplus" as the sum of each stage member's printed base hearts (or `total_hearts()`) minus the live cards' printed need; hearts granted by constant abilities (`exp_heart` → `heart_modifiers`), heart overrides/copies, and blade hearts from yell are not included.
- **What it should do:** the quantity is the surplus of the CHECKS outcome, which is computed over the current (modified) heart pool — every other heart computation in the engine uses `stats_pipeline` (`member_original_hearts` + additive mods, as `evaluate_no_heart_color_from_choice` at mod.rs:449-461 does).
- **Evidence:** read end-to-end: the color branch reads `c.base_heart.hearts.get(&color)` and the total branch `c.total_hearts()`; no `mods.heart_modifiers` / `heart_override` / `heart_copy` anywhere in the function.
- **Suggested fix:** share one surplus helper built from the pipeline (base → copy/override → modifiers) for both the snapshot path and the fallback.

---

### Re-verified FIXED rows (still correct)
- `COND-DISTINCT-CHARACTERS`: `count_distinct_in_cards` applies `card_matches_characters` (card_count.rs:679-690) — fix present.
- `CMP-HEART-GROUP-IGNORED`: `heart_count_at_or_all` takes `group_names` and tests it (condition/card.rs:330-373) — fix present.
- `CONSTANT-HEART-TARGETS-IGNORED`: `accumulate_gain_resource_constant` heart arm resolves `all`/target/group recipients (modifiers/accumulate.rs:793-857) — fix present.

## D. C — rules and turn/phase flow

# C engine — rules / turn & phase flow audit

Scope: `engine_c_wip/src/turn/` (`phase.c`, `live.c`, `live_success.c`,
`triggers.c`), `src/core/` (`game_state_core.c`, `game_state_loop.c`, `zones.c`,
`stats_pipeline.c`, `modifiers.c`, `game_state_queries.c`,
`game_state_ability_process.c`, `game_state_gained.c`, `tracking.c`),
`src/game/game_setup.c`, `src/engine.c`, and the play-cost primitives the flow
depends on (`src/ability/util.c`, `src/ability/cost_reduction.c`).
Read-only audit: no repo file was modified. Each finding is compared against
`engine/rules/rules_1_09.txt`, card text in `cards/cards.json`, and the Rust
twin (`engine/src/...`) where the Rust is the reference implementation.

---

### Double-baton charge still priced by the removed hand-rolled cost formula

- **Engine:** C
- **Severity:** high
- **Where:** `engine_c_wip/src/engine.c:1258-1296` (`rb_play_double_baton_ex`), specifically `int card_cost = (int)c.cost;` at `:1267`, `int reduction = rb_calculate_play_cost_reduction(g, pl, P->hand.n, cid);` at `:1292`, and `final_cost = card_cost - reduction;` at `:1293-1296`. The stale helper is `engine_c_wip/src/ability/util.c:2380-2425`.
- **What the code does:** the double-baton play price is `printed_cost − rb_calculate_play_cost_reduction(…) − combined_replaced_cost`. `rb_calculate_play_cost_reduction` is a second, older reduction scan that (a) skips the success-live zone whenever a stage aura already produced a reduction (`util.c:2415` `if (reduction == 0)`), (b) never applies the condition of the `mod_cost` ability, and (c) says nothing about set-override costs or constant cost increases.
- **What it should do:** `util::compute_play_cost` is the single source of truth for a played card's price, and Rust uses it here: `engine/src/turn/phases.rs:1650-1652` `let final_cost = crate::ability::util::compute_play_cost(game_state, card_id, card_db).saturating_sub(combined_reduction);` with the comment "Single source of truth for the played card's own cost (conditions + set-override included — the old hand-rolled `card_cost − reduction` missed set-override)". C already has that function (`src/ability/cost_reduction.c:373+` `rb_compute_play_cost`) and uses it on the single-baton path (`engine.c:1014`) — the double-baton path was simply never migrated.
  The C's own `cr_calc_reduction` documents the difference (`src/ability/cost_reduction.c:341-345`: "§3 is scanned ALWAYS (the old `if cost_reduction == 0` gate silently masked a qualifying success-zone reduction whenever §1/§2 had found one)").
- **Evidence:** read `rb_play_double_baton_ex` end to end (`engine.c:1227-1380`) and both helper bodies. A card whose price is driven by a set-override (Q305), by a success-zone aura together with a stage aura, or by a conditional hand-reduction is charged a different amount in the double-baton arm than in the single-baton arm on the very same card — the same card has two prices depending on whether it replaced one member or two. Cards reaching this arm: `PL!-pb2-000-DUO/R`, `PL!S-pb2-000-DUO/R`, `PL!SP-bp4-004-P/P＋` (「このカードのプレイに際し、2人のメンバーとバトンタッチしてもよい」).
- **Suggested fix:** compute the played card's own cost with `rb_compute_play_cost(g, pl, cid, 0)` (keeping the `cost_mod > 0` saturation the single path applies, or simply share that helper), then subtract the combined floored replaced-member costs — i.e. reuse one price expression for single and double baton instead of two implementations.

### Q326 μ's baton-discount bonus applied on only one of the three price computations

- **Engine:** C
- **Severity:** medium
- **Where:** `engine_c_wip/src/engine.c:1034` (single baton — the only caller), missing from `engine_c_wip/src/engine.c:1276-1290` (double-baton combined cost) and from `engine_c_wip/src/game/game_setup.c:882-897` (`rb_setup_stage_play_cost`). Helper: `engine_c_wip/src/core/modifiers.c:658-704` (`rb_baton_grant_adjustment`).
- **What the code does:** the "μ's members' baton-touch discount equals this member's cost +1" aura (南ことり `PL!-bp8-003-P/P＋/R＋/SEC`, 「常時：自分の『μ's』のメンバーのバトンタッチコストを、このメンバーのコスト+1増やす」) is added to the replaced member's cost only in the single-baton charge. The double-baton arm reads the plain `rb_mods_get_cost`, and the main-phase price list reads the plain modifier too.
- **What it should do:** Rust applies the bonus at all three sites: `engine/src/turn/phases.rs:1972-1979` (single baton charge), `phases.rs:1636-1643` (double baton combined cost — with the comment "Q326: parity with single-baton payment (below) and with the offered price in game_setup::stage_play_cost"), and `engine/src/game/game_setup.rs:1910-1913` (`stage_play_cost`).
- **Evidence:** `rb_baton_grant_adjustment` has exactly one caller in the tree (`grep -rn rb_baton_grant_adjustment engine_c_wip/src` → `engine.c:1034` plus its definition and the missing sites named above). Consequence: the bonus is missing from the double-baton credit (under-charge by the aura member's cost + 1 per double baton), and the main-phase offered baton price under-quotes by the same amount, so a play row shown as affordable can be refused by the energy gate at `engine.c:1047`.
- **Suggested fix:** give `rb_setup_stage_play_cost` an `arriver_id` parameter (`game_setup.rs:1904` signature) and add `rb_baton_grant_adjustment(g, existing, cid)` to the double-baton loop at `engine.c:1288`, exactly as the single-baton line does.

### Single-baton replaced-member cost is not floored to 1

- **Engine:** C
- **Severity:** low
- **Where:** `engine_c_wip/src/engine.c:1025-1039` (`int old_base = (oldc.cost == 0) ? 1 : (int)oldc.cost; int old_cost = old_base + rb_mods_get_cost(...) + rb_baton_grant_adjustment(...); if (old_cost < 0) old_cost = 0;`).
- **What the code does:** clamps the replaced member's cost at 0 (`engine.c:1030`), so a member whose cost has been driven to ≤ 0 by modifiers contributes a 0 discount.
- **What it should do:** the floored cost is `saturate(base + mod).max(1)` — Rust `crate::constants::floored_cost` (`engine/src/core/player.rs:545-553`), the same rule the C's own double-baton arm applies (`engine.c:1288` `if (floored < 1) floored = 1;` with comment "floored_cost's .max(1)"). So when a cost-1 member carries a −1 cost modifier, the C discounts 0 and demands 1 energy Rust does not demand (and one more than the action list, which prices via `rb_setup_stage_play_cost` → `setup_floored_cost`, offers).
- **Evidence:** comparison of the two arms: the double arm floors to 1, the single arm floors to 0; Rust's `floored_cost` is used on the single path (`player.rs:551`) and its doc says the floor exists so a baton replacement is never free.
- **Suggested fix:** after the sum, `if (old_cost < 1) old_cost = 1;` (keeping the cost-0 printed member's `old_base = 1` fallback).

### C-only "score ≥ 7 wins the game" rule in the victory-phase arm

- **Engine:** C
- **Severity:** low
- **Where:** `engine_c_wip/src/turn/phase.c:634-637` in `rb_advance_phase`, `RB_PHASE_VICTORY` arm; constant `RB_SCORE_WIN` = 7 in `engine_c_wip/include/rabuka.h:344`.
- **What the code does:** after checking the success zone (`P->success.n >= RB_VICTORY_CARD_COUNT`), it also declares a winner when `g->p[pl].score >= RB_SCORE_WIN`.
- **What it should do:** rule 10.3.1 / 1.2.1.1 know exactly one victory condition — three live cards in the success zone. Rust's `check_victory_condition` (`engine/src/turn/actions/mod.rs:2261-2295`) has no score term, and no card or rule text in `rules_1_09.txt` produces a score threshold. `RbPlayer.score` is only bumped at `src/turn/live.c:1331` (`P->score += live_score;`) on the non-batch direct path of `rb_perform_live`; the live phase itself sets `live_batch_mode = 1` (`phase.c:583`) and `rb_perform_live` returns early (`live.c:1228-1241`) before that line, so the condition looks unreachable in normal flow — but it is a rule the C invents, and any path that populates `score` (e.g. an engine host driving `rb_perform_live` directly) ends the game on it.
- **Evidence:** rule text (10.3.1, 1.2.1.1), the Rust twin, and `grep -n "\.score" engine_c_wip/src` showing the single write site.
- **Suggested fix:** delete the `score` clause from the VICTORY arm (keeping the success-zone check), and drop `RB_SCORE_WIN`.

### Mulligan replacement order lets the set-aside cards come back in the same mulligan

**Status: FIXED (C, `3db60e55`)** — `rb_setup_handle_mulligan_confirmation` now sets the chosen cards aside, draws the replacement from the untouched deck, then returns them and shuffles. The Rust twin (`engine/src/turn/phases.rs:1422-1434`) still has the old order.

- **Engine:** C
- **Severity:** low
- **Where:** `engine_c_wip/src/game/game_setup.c:604-614` (`rb_setup_handle_mulligan_confirmation`).
- **What the code does:** it puts the returned cards back into the main deck, shuffles the whole deck, and then draws the replacement hand — so a card just returned can be redrawn.
- **What it should do:** rule 6.2.1.6 (`engine/rules/rules_1_09.txt:674-680`): the selected cards are set aside, the same number is drawn from the **top of the main deck**, and only then are the set-aside cards moved to the main deck and the deck shuffled. The set-aside cards therefore cannot appear in the replacement hand. Rust does the same as the C (`engine/src/turn/phases.rs:1422-1434`), so this is a shared-flow deviation rather than a C-only regression; fixing it in C alone would put the two engines out of parity.
- **Evidence:** read the C function and the rule paragraph; the Rust twin at `phases.rs:1422-1434` has the identical order (push back → shuffle → draw).
- **Suggested fix:** draw first from the untouched deck, then move the set-aside cards in and shuffle (both engines).

### Live-set limit reduction is dropped at the live-card confirmation step

**Status: FIXED (C, `eb3c2734`)** — `rb_handle_live_card_confirmation` caps at `RB_MAX_LIVE_CARDS - live_set_limit_reduction - P->live.n`, the same cap the selection toggle enforces. Rust `phases.rs:1545` still uses the bare `3 - live.n`.

- **Engine:** C
- **Severity:** low
- **Where:** `engine_c_wip/src/turn/phase.c:1680` (`int max_live = RB_MAX_LIVE_CARDS - P->live.n;` in `rb_handle_live_card_confirmation`).
- **What the code does:** the selection toggle caps the set at `3 − reduction` (`phase.c:1626-1629` uses `g->live_set_limit_reduction[g->active]`), but the confirmation recomputes the cap from the raw `RB_MAX_LIVE_CARDS` and ignores the reduction.
- **What it should do:** the same cap must be used at both ends of the same decision — Rust `game_setup.rs:3110` uses `3i32 - i32::from(active_player.live_card_set_limit_reduction)` for the *option list*, and `engine/src/turn/phases.rs:1545` has the same bare `3 - live.n` at confirmation as the C. Any card granting a live-set limit reduction therefore must be honoured at confirmation too (otherwise the reduction is enforced while choosing and ignored when the choice is committed — a choice of 2 lives can be confirmed when only 1 was allowed).
- **Evidence:** the two reads of the cap in `phase.c` (lines 1626-1629 and 1680) and the Rust counterpart noted above.
- **Suggested fix:** `int max_live = RB_MAX_LIVE_CARDS - g->live_set_limit_reduction[g->active] - P->live.n;` (and the Rust twin).

## E. C — ability effects, conditions, costs, choices

# C engine — ability effects / conditions / costs / choices audit

Scope: `engine_c_wip/src/ability/effects/`, `.../condition/`, `.../choice/`,
`cost.c`, `cost_reduction.c`, `compound.c`, `dynamic_count.c`, `per_unit.c`,
`resolver.c`, `executor.c`. Read-only audit, no repo files modified.
Each finding below is traced end to end: trigger → condition → effect →
placement, against `cards/cards.json` text and `engine/rules/rules_1_09.txt`.

---

### dynamic_count "self" resolves to the turn player, not the ability's master

- **Engine:** C
- **Severity:** high
- **Where:** `engine_c_wip/src/ability/dynamic_count.c:66-69` (`rb_dc_self_player`) and every arm that calls it (`dynamic_count.c:308, 323, 344, 373, 385, 391, 415, 473, 485`); reached from the constant pass at `src/turn/triggers.c:1368` / `:1465` (`rb_effect_count(g, pl, host_cid, e, 0)`) and from `src/ability/effects/misc.c:1459/2047/2099`, `draw.c:493`, `look.c:406`, `rules.c:251`.
- **What the code does:** `rb_dc_self_player(g)` returns `g->active` (the turn player) for every "self"-scoped DynamicCount arm — `energy_difference`, `hand_size_below_base`, `total_live_score`, `stage_member_count`, `unit_count`, `opponent_stage/member` counts — ignoring the `owner`/`actor` parameter and the host card that `rb_effect_count` was given.
- **What it should do:** "self" must resolve through the ability's master, exactly as the C's own `rb_master_seat()` (`src/core/game_state_queries.c:193-215`) computes it (queue entry `player_id`, else owner of `activating_card` — which the constant scan sets to `cid` at `triggers.c:2270`). Rust does this: `engine/src/ability/dynamic_count.rs` calls `self.try_resolve_target_player("self")` → `resolve_master_id()` → `ability_master_id().or_else(activating_card owner)` (`engine/src/core/game_state/abilities/mod.rs:616-657`).
  Concrete cards: 「自分のエネルギーが6枚より多いかぎり、その差に等しい数の heart02 を得る」 PL!N-bp7-007-P/P＋ (常時, `reference: energy_difference`, `base_reference: 6`); 「自分の手札が7枚より少ないかぎり、その差に等しい数のブレードを得る」 PL!HS-bp8-003-P/R (常時, `reference: hand_size_below_base`, `base_reference: 7`).
- **Evidence:** `rb_recalc_constants` (`src/turn/triggers.c:2179-2320`) loops `for (pl = 0..1)` over **both** players' stage cards and calls `apply_constant_effect(g, pl, cid, e, ...)` for the non-active player's 常時 too; the gain-resource arm of `apply_constant_effect` calls `rb_effect_count(g, pl, host_cid, e, 0)` (`triggers.c:1368` for blade, `:1465` for heart) → `rb_resolve_dynamic_count` → `rb_dc_self_player(g)` → `g->active`. So on the opponent's turn, PL!HS-bp8-003-P's blade amount is computed from the *turn player's* hand (`dynamic_count.c:344-346`) and PL!N-bp7-007-P's heart02 from the *turn player's* energy (`dynamic_count.c:323-327`). The condition gate (`rb_eval_condition_for_host_skip_phase(g, pl, cid, ...)`) uses the correct seat, so the card can pass the gate and still get the wrong count.
- **Suggested fix:** make `rb_dc_self_player` (or the `self_pl` lookups) resolve through `rb_master_seat(g)` — the queue entry / owner of `g->activating_card` — instead of `g->active`; pass the host card id through so the constant pass's `pl`/`cid` is used.

### both-target change_state activation hard-codes the opponent as seat 1

- **Engine:** C
- **Severity:** medium
- **Where:** `engine_c_wip/src/ability/effects/misc_both.c:193-211` (specifically the loop at `:200-206`).
- **What the code does:** For a `target: "both"` `change_state` → `active` on a `member_card` (the combined-pool activation), the "opponent also has a waited member → force the self half to a skippable prompt" check walks `g->p[1].stage[q]` unconditionally.
- **What it should do:** it must walk the **opponent of the ability master**, i.e. `1 - master` (Rust: `gs.try_resolve_target_player("opponent")`, `engine/src/ability/effects/target.rs:144-166`). When the master is player 2 (`master == 1`), the C inspects player 2's own stage instead of player 1's, so the forced-prompt decision is inverted.
  Card: PL!-bp5-111-P＋ 綺羅ツバサ ab#1 「ウェイト状態のメンバー1人をアクティブにする。これにより相手のステージにいるメンバーをアクティブにした場合…」 — this 起動 ability can be activated by either seat.
- **Evidence:** `both_master(g, actor)` is computed *below* this block (misc_both.c:216) and the block never uses it; `for_self->extras.x_max = 1` (`:207-210`) is applied only when seat 1 has a waited member. Rust resolves `opponent` via master (`target.rs:144-166`). The rest of the split (budget reset, dispatch, defer) is seat-aware.
- **Suggested fix:** replace `g->p[1]` with `g->p[1 - both_master(g, actor)]` (computing `master` before the `is_both_activation` block).

### conditional_on_optional: an unpayable optional pay_energy still runs the そうしたとき branch

- **Engine:** C
- **Severity:** medium
- **Where:** `engine_c_wip/src/ability/compound.c:742-756` in `rb_compound_conditional_on_optional`.
- **What the code does:** When the optional cost is `pay_energy` and the actor has fewer active energy than the cost, the C unconditionally executes `conditional_action` (`compound.c:749-753`) and returns.
- **What it should do:** Rust (`engine/src/ability/compound/conditional_on.rs:153-183`) distinguishes the two printed shapes: only for `is_negation` (「〜支払わないかぎり…」) is the consequence queued; for a normal 「〜を支払ってもよい。そうしたとき…」 an unpayable cost auto-skips and the follow-up **must not run** (`return Ok(())`). The C ignores `is_negation` entirely and runs the payoff either way.
  Cards: PL!HS-pb1-001-P＋ 日野下花帆 ab#0 (自動・ターン2回: 「Eを支払ってもよい。そうしたとき、…」, `optional_action: pay_energy count 1`, `conditional_action: change_state`, `conditional_negation` absent) and PL!SP-bp5-005-AR 葉月 恋 ab#1 (「自分のカードが…控え室に置かれるたび、Eを支払ってもよい。そうしたとき、控え室から…」, `conditional_action: move_cards`). With 0 active energy (common right after spending out), the C performs the paid follow-up (wait/activate or waitroom recovery) for free.
- **Evidence:** read the whole `rb_compound_conditional_on_optional` (compound.c:730-840) and compared with Rust `execute_conditional_on_optional` (`conditional_on.rs:144-265`). The C branch precedes the answer latch and the gate emit, so it applies both on entry and without any payment.
- **Suggested fix:** mirror Rust: `if (is_negation) { execute conditional_action } else return 1;` (and keep the is_negation path queueing the conditional).

### modify_yell_source ignores its duration and accepts any source spelling

**Status: FIXED (`592e6164`)** — only the deck-bottom spelling sets the flag, and a timed printing pushes an `RB_REVERT_YELL_SOURCE` temporary effect whose expiry clears `yell_source[seat]` and re-derives `yell_from_bottom` from the constant scan.

- **Engine:** C
- **Severity:** medium
- **Where:** `engine_c_wip/src/ability/effects/executor.c:572-586` (the `RB_ACTION_MODIFY_YELL_SOURCE` arm); related `src/core/tracking.c:220-245` (`rb_refresh_yell_sources`), `src/turn/live.c:293-295`.
- **What the code does:** sets `g->yell_source[target]` and `g->p[target].yell_from_bottom` with no temporary-effect registration and no expiry; nothing ever clears `g->yell_source` (only `yell_from_bottom` is recomputed, at `tracking.c:223-244`, and that recompute only looks at 常時 ModifyYellSource in the live/success zones).
- **What it should do:** the effect is temporary by its own `duration: "live_end"`: PL!S-cl1-007-CL 国木田花丸 ab#0 「ライブ開始時：手札を1枚控え室に置いてもよい：ライブ終了時まで、自分のエールは、デッキの上から行う代わりにデッキの下から行う」. Rust registers a `TemporaryEffectKind::YellSource` with the duration and keeps a separate `timed_yell_from_bottom` that `refresh_yell_sources` ORs in (`engine/src/ability/effects/ability_ops.rs:312-350`); it also ignores any source other than `deck_bottom`. In the C the flag is permanent: after this ability resolves once, every later yell (and every later turn) draws from the bottom until another ModifyYellSource rewrites `yell_source[pl]`, and no live-end expiry exists. `live.c:293` reads `yell_source[pl]` first, so even `rb_refresh_yell_sources`' reset of `yell_from_bottom` does not undo it.
- **Evidence:** `rb_refresh_yell_sources` only touches `yell_from_bottom`; `g->yell_source` appears only in `executor.c:579` (write) and `live.c:293` (read). No `rb_temp_effect_new`/`push_temporary_effect` call exists anywhere in the arm, and no `RB_REVERT_YELL`-like revert kind exists for it.
- **Suggested fix:** push a temporary effect with the parsed duration and clear `yell_source`/`yell_from_bottom` at expiry (or keep a `timed_yell_from_bottom` flag that the constant refresh ORs in), and reject a `yell_source` that is not `deck_bottom`.

### draw records the requested count in last_draw_count, not the cards actually drawn

- **Engine:** C
- **Severity:** medium
- **Where:** `engine_c_wip/src/ability/effects/draw.c:634-638` (discard/distinct path), `:640-643` (normal draw), also `:519` (both-target) and `:1420` (`draw_until_count`); read back by `dynamic_count.c:291-300` (`RB_DC_REF_PREVIOUS_DRAW`).
- **What the code does:** after drawing it sets `g->last_draw_count = final_count` — the number that was *asked for* — even when the deck/waitroom ran out, or the card-type/distinct filter rejected cards and fewer (or zero) landed.
- **What it should do:** `last_draw_count` is 「これにより引いた枚数」. Rust measures the destination zone before/after and stores the delta (`engine/src/ability/effects/deck.rs:290-302` and `:508-520`: "`last_draw_count` used to be the REQUESTED count … Asking to draw 2 from a deck holding 1 reported 2, so a following 「ドローした枚数につき」 multiplied by a number that never existed"; sets `drawn_now = get_zone_card_count(dest) - before`).
  Card: PL!S-sd1-020-SD 未来の僕らは知ってるよ ab#0 「自分のステージにいる『Aqours』のメンバー1人につき、カードを1枚引く。その後、これにより引いた枚数と同じ枚数を手札から控え室に置く」 (`move_cards` with `reference: previous_draw`). If the deck can supply fewer than `final_count`, the C forces the discard of the *requested* number (and the same over-count feeds every other `previous_draw` consumer).
- **Evidence:** read `rb_effect_draw_card` end to end and compared with `deck.rs`'s computed `drawn_now`; the C's own comments at `draw.c:1354-1355` / `:1418-1419` repeat the stale claim that Rust sets the requested count, which the current `deck.rs:290-302` contradicts. The C even has the actual figure available (`rb_draw_cards_for_player` returns `drawn`; `:638` returns `drawn` but stores `final_count`).
- **Suggested fix:** record the actual number placed: use the destination-zone before/after delta (or the `drawn` return value) for `last_draw_count` and the rule log in all four sites.

## F. Cross-engine and rulebook contradictions

# Cross-engine rule/ability audit (Rust vs C)

Scope: rule families implemented in both engines (`engine/` Rust and
`engine_c_wip/` C), checked against `engine/rules/rules_1_09.txt` and the card
text in `cards/cards.json`. Read-only audit; no repo files were touched.
FINDINGS.md was checked first (none of the items below is a row already marked
FIXED there).

---

### `check_heart_requirement` treats a colourless heart as an any-colour wildcard

**Status: FIXED (both engines).** `check_heart_requirement` /
`rb_check_heart_requirement` now call the one rule definition (`hearts_satisfy`,
rules 2.11.3 / 8.3.16.1.1). The six Rust test files that seeded
`HeartColor::Heart00: 20` as a "satisfy any need" filler for the ライブ成功時
window were migrated to seed all six colours plus heart00; the C
`ported_generated` assertion that pinned the old wildcard behaviour was
corrected to the printed rule. Everything below is the original observation.

## Both-win placement skip tests the success zone instead of the live card zone (8.4.7.1)

- **Engine:** Rust + C (shared — identical semantics in both)
- **Severity:** high
- **Where:** `engine/src/turn/live/resolution.rs:1703-1704` (`p1_must_skip`, `p2_must_skip`), `engine_c_wip/src/turn/live.c:2014-2015`; consumers `resolution.rs:1622` / `live.c:21`
- **What the code does:** when both players won the live, the engine skips the success-zone placement when `success_live_card_zone.cards.len() >= 2` (`p1_successes >= 2`).
- **What it should do:** rule 8.4.7.1: 「両方のプレイヤーが勝利している場合（8.4.6.2）、この時点で自身のライブ置き場にカードが2枚あるプレイヤーは、カードを移動しません。」 "ライブ置き場" in this rulebook is the live-card zone: 8.4.8 uses the same word for the cards still sitting in the live card zone after the winner moves one to 「成功ライブカード置き場」 (「自身のライブ置き場に残っているカード…をすべて自身の控え室に移動します」). So the skip condition is "the player has 2 cards in their LIVE CARD zone at this point" (normal after rule 8.2.2 / 8.2.4, which let a player set up to 3 live cards per turn), not "already has 2 success live cards".
- **Evidence:** Rust line 1701-1704 reads `p1_successes = player1.success_live_card_zone.cards.len()` and feeds it to `p1_must_skip`; C line 2014-2015 reads `g->p[0].success.n >= 2`. The C port's own comment at `engine_c_wip/src/turn/live_success.c:14-17` states the rule as "8.4.7.1: when both players won and two cards are in the live zone, no card moves (`must_skip`)" — the comment describes the live zone, the code checks the success zone. `process_player_live_result` (resolution.rs:1554-1585) then clears the whole live zone to the waitroom without placing anything. Consequence: a player at 2 success cards who ties a live (both win) is refused the placement that would win them the game (1.2.1.1), while a player with 2 live cards and 0-1 successes places normally (the actual 8.4.7.1 case is never implemented).
- **Suggested fix:** compute `must_skip` from the live card zone length (`player.live_card_zone.cards.len() >= 2`), matching the printed rule; keep the success-zone count out of the condition.

### Baton touch is allowed when nothing is left to pay (rule 9.6.2.3.3)

- **Engine:** Rust + C (shared)
- **Severity:** medium
- **Where:** `engine/src/core/player.rs:525-568`, `engine_c_wip/src/engine.c:939-941, 1025-1039`
- **What the code does:** the baton-touch flag is derived only from "is the target area occupied" (or from an explicit request). After the cost is reduced, a baton touch is accepted whenever `discounted == 0 || active_energy >= discounted` (Rust) / after `cost` is clamped to 0 (C). So with the play cost already 0 (a cost-0 member, or a member fully discounted by 常時 auras), playing into an occupied area is still performed as a baton touch: `baton_touch_used`/`g->baton_touch_used` is set, the replaced member's movement is recorded as a baton touch, and the 「バトンタッチして登場した」 family triggers.
- **What it should do:** rule 9.6.2.3.3: 「メンバーをプレイする際、支払うべき[E]が1つ以上残っている場合、エネルギーカードをウェイトにするのではなく、そのメンバーをプレイする際に指定したエリアにいる自身のメンバーを1人自身の控え室に置くことができます。そうした場合、支払うべき[E]の数がそのメンバーのコストに等しい数少なくなります。」 — the baton touch is a substitute for waiting energy and is only available when 1+ energy remains to be paid. When the cost is already 0 there is nothing to substitute, so the old member simply leaves by the normal placement rule (10.5.1), and 9.6.2.3.3.1's 「バトンタッチした」 event must not occur (no baton-touch triggers).
- **Evidence:** The 9.6.2.3.3 gate is never checked anywhere in either path: Rust's `should_use_baton_touch` (player.rs:526-529) is evaluated before any cost is known, and `affordable = discounted == 0 || ...` (line 562-563) makes a 0-remaining cost explicitly "affordable" as a baton touch; the caller then sets `baton_touch_used = true` (line 564-567) and `record_baton_touch` / `baton_touch_arriving_card_id` (phases.rs:2064-2069). C has the identical structure (`should_use_baton` at engine.c:939-941, `if (is_baton) cost = max(0, cost - old_cost)` at 1036-1037, then `g->baton_touch_used[pl] = 1; rb_record_baton_touch(...)` at 1098-1100).
- **Suggested fix:** after computing the pre-baton cost, refuse the baton-touch branch when `cost_to_pay == 0` (fall back to the ordinary non-baton placement into the occupied area) in both engines.

### `check_heart_requirement` treats a colourless heart as an any-colour wildcard

- **Engine:** Rust + C (shared; the "one definition" is duplicated verbatim)
- **Severity:** medium
- **Where:** `engine/src/core/card/data.rs:1690-1733` (esp. 1699-1705 `wildcard_00 + wildcard_all`), `engine_c_wip/src/ability/effects/state.c:2808-2836` (esp. 2814-2816); callers `engine/src/core/zones.rs:794-808` (`calculate_live_score` gate), `engine/src/core/game_state/abilities/mod.rs:1101` (`should_trigger_live_success`), `engine_c_wip/src/core/zones.c:511-516` (`live_score_hearts_satisfied`)
- **What the code does:** the provided-heart pools' bucket **0** (colourless: `Heart00` / `b_heart07`, 2 hearts per icon) is added to the wildcard budget and can pay a specific colour's deficit (`provided_val + wildcard_remaining < needed` → fail).
- **What it should do:** rule 2.1.1.2 defines the colourless icon as 「特に色を指定しないハートアイコン」, rule 2.1.1.3 defines the *any-colour* icon that may be treated as one of the six colours, and rule 8.3.16.1.1 allows only 「各[ALL]アイコン」 to be treated as a colour; rule 2.11.3 counts colourless hearts only toward the TOTAL. The same codebase's live-success predicate `hearts_satisfy` (`engine/src/turn/live/mod.rs:243-276`) implements exactly that and its comment (lines 243-246) says a colourless heart "can NEVER" cover a specific-colour deficit — the two predicates disagree on the same inputs.
- **Evidence:** both `check_heart_requirement` bodies sum `provided[0] + provided[7]` into `wildcard_remaining`; a live card needing `heart02×1 + heart04×1` against a stage pool of 2 colourless yell hearts passes this gate (total 2 ≥ 2, both colours filled from the wildcard) while `hearts_satisfy` (which the 8.3.16 live check actually uses) returns false. The gate is not dead: `zones.rs:794-808` runs it for every live card in `calculate_live_score` — which is also called from condition evaluation (`engine/src/ability/condition/count_eval.rs:44,68` for "live-card-zone score total" conditions) — and C's twin `rb_live_calculate_score` (`engine_c_wip/src/core/zones.c:522-550`) does the same.
- **Suggested fix:** drop the bucket-0 term from the wildcard budget in both `check_heart_requirement` ports (only `All`/index 7 may be a colour wildcard; bucket 0 only counts toward the total / `heart0` need), or route the callers through `hearts_satisfy`.

### C silently resolves an unrecognised target to player 1 (Rust fails closed)

**Status: FIXED (`43d86a21`)** — `rb_resolve_target_player_mut` now resolves through `rb_target_player_index` (self/opponent via the ability master, explicit seats directly) and returns NULL for anything else; the `draw_until_count` caller keeps an explicit `both` fallback and refuses on NULL.

- **Engine:** C-only (Rust is fail-closed here)
- **Severity:** medium
- **Where:** `engine_c_wip/src/core/game_state_queries.c:217-234` (`rb_resolve_target_player` / `rb_resolve_target_player_mut`), `engine_c_wip/src/ability/util.c:975-981` (`rb_target_player_index`); Rust counterpart `engine/src/core/game_state/abilities/mod.rs:645-678` (`resolve_target_seat` / `try_resolve_target_player_mut`)
- **What the code does:** C's mutable resolver ends with `return &g->p[0];` for any target string that is neither `self` nor `opponent` (including an unresolvable/typo'd target). The immutable variant returns `rb_target_player_index(...)`, which returns `-1` for those same strings, and callers index/compare with it without a `-1` check.
- **What it should do:** Rust's single seat-resolution rule (abilities/mod.rs:636-658 + 661-678) documents the contract: 「EVERYTHING else is `None`… there is deliberately no default seat, because defaulting is exactly how an ability choice ended up offered to the wrong player」 and the 67 callers of `try_resolve_target_player_mut` refuse with an error on `None`. Rule 4.1.6 / 3.1.2.4.1 also require that an effect that names no player acts for the ability's master, not seat 0.
- **Evidence:** the two C functions are adjacent in the same file and disagree with each other: `rb_resolve_target_player_mut(g, "both")` (or any unknown token) returns `&g->p[0]`, while `rb_resolve_target_player(g, "both")` returns `-1`. Many call sites use the `_mut` form for zone mutations (`choice_discard.c:112`, `choice_reveal.c:83`, `compound.c:701`, …), so a target spelling the C does not recognise mutates player 1's zone instead of being refused — exactly the failure mode Rust's `None` guard was written to stop.
- **Suggested fix:** make `rb_resolve_target_player_mut` return `NULL` when `rb_target_player_index` is `< 0` and audit the callers to refuse (mirroring Rust), rather than defaulting to `&g->p[0]`.

### 8.4.13 first-attacker re-election is skipped on the C success-zone-choice re-entry

**Status: FIXED (`eb3c2734`)** — `rb_move_to_success_and_update_attacker` now also counts a current-turn performance-snapshot live card sitting in the success zone as "moved this live" (`rb_placed_this_live`, the Rust `placed_this_live` predicate).

- **Engine:** C-only (Rust has the re-entry guard)
- **Severity:** medium
- **Where:** `engine_c_wip/src/turn/live.c:2289-2319` (`rb_move_to_success_and_update_attacker`, esp. 2292-2312) vs `engine/src/turn/live/resolution.rs:1300-1352` (esp. 1322-1343 `placed_this_live`)
- **What the code does:** C decides "this seat placed a card this live" solely from `success.n` increasing across the call (`p1_got = p1_n > p1_before`). On the re-entry after a success-zone choice pause the chosen card was already pushed into the success zone by `rb_handle_live_success_choice` (`live.c:2163`), so the before-count already contains it and `p1_got`/`p2_got` are both false — the first attacker is never re-elected for that live.
- **What it should do:** rule 8.4.13: 「8.4.7 において、一方のプレイヤーのみが成功ライブカード置き場にカードを移動していた場合、そのプレイヤーが先攻プレイヤーとなり、その相手が後攻プレイヤーとなります。」 The player who actually moved the card this live must become first attacker regardless of whether the placement happened in the same call or before the choice pause. Rust handles this precisely with the `placed_this_live` fallback (resolution.rs:1322-1343: a current-turn snapshot live card sitting in the success zone counts as "added").
- **Evidence:** `rb_execute_live_victory_determination` re-runs from the top after the choice resolves (`live.c:2445-2448` only returns early while a choice is pending); on re-entry `rb_move_to_success_and_update_attacker` measures `p1_before = g->p[0].success.n` (line 2292) after `rb_handle_live_success_choice` already ran `rb_success_add`, and lines 2301-2312 therefore log `first_attacker unchanged`. The Rust version has the snapshot-based fallback for exactly this case.
- **Suggested fix:** in C, also treat "a current-turn snapshot live card of seat N is now in success zone N" as `got` (the same `placed_this_live` predicate as Rust), or record the placement this live on the game state.

### `determine_winners` reads a player's latest snapshot without the turn filter the other passes use

- **Engine:** Rust-only (C uses the live_success flags instead)
- **Severity:** low
- **Where:** `engine/src/turn/live/resolution.rs:130-143` (`determine_winners`: `performance_snapshots.iter().rev().find(|s| s.player_id == p1_id)`), contrasted with `resolution.rs:195-197` (`snap.turn != turn`), `resolution.rs:97-106` (`stored_live_verdict` filters `s.turn == turn`), `resolution.rs:1328-1329` (`placed_this_live` filters `s.turn == turn`)
- **What the code does:** `p1_all` / `p2_all` look up the newest snapshot belonging to the player, ignoring `snap.turn`, then require `!lives.is_empty() && lives.iter().all(|l| l.passed)`. Every other snapshot reader restricts to the current turn because the list is the whole game's history.
- **What it should do:** the win verdict for this live may only use this turn's performance snapshot. If a player has no snapshot this turn (possible: `begin_fresh_performance` returns early at `phases.rs:930-949` when a ライブ開始時 ability emptied the live zone after `live_start_had_live_cards` was captured, so that seat's performance never builds a snapshot), the lookup falls back to a stale snapshot from an earlier turn with `all passed`, where `populate_live_verdicts` (which filters `snap.turn == turn`) and `finalize_snapshot_fields` no longer write anything.
- **Evidence:** `determine_winners` is reached only for a live where at least one snapshot from this turn exists for the OTHER seat; `p1_has` (`live_card_zone.cards` non-empty) still gates the result, so the exposure is when a seat's live zone still holds cards at victory determination without a current-turn snapshot for it. That is narrow, hence "low", but the turn filter is present in three sibling readers and missing here for no stated reason.
- **Suggested fix:** add `.find(|s| s.player_id == p1_id && s.turn == turn)` (and the same for p2) in `determine_winners`.
