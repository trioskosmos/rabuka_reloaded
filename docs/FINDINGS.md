# Findings ledger (canonical)

**This is the single place to record and track defects.** Do not start a new
numbered family (`D#`, `F#`, `A#`, `PE#`, edge-case handover numbers, …) — add a
row to the **OPEN** table below, or close one. Detail docs are history; **status
lives here.**

Conventions:
- One row per defect. `ID` keeps the legacy label so old references still resolve.
- `Status`: `OPEN` · `MITIGATED` (engine works around a parse/runtime artifact) ·
  `FIXED` (with date) · `NON-DEFECT`/`DATA`/`COVERED` (recorded negative).
- `Where` points at long-form detail when it still exists. Otherwise the write-up
  is in `git log` / the fixing commit.

---

## OPEN

_No open rows._ The Q288/Q289 row that claimed no exercisable card pair was
**wrong and is CLOSED (2026-11-24)** — see the closed block below.

---

### Closed rows

### 「エネルギーカード1枚」 swept EVERY energy under the member (FOUND BY THE TRIGGER-GAP AUDIT, FIXED 2026-12-08)

- Print: `PL!N-bp8-001-P` 上原歩夢, ab#1 (ライブ成功時) — 「自分のステージにいる
  メンバー1人の下にある**エネルギーカード1枚**を、自分のエネルギー置き場にウェイト状態で
  置いてもよい。そうしたとき、カードを1枚引き、手札を1枚控え室に置く」.
- `drain_under_cards_to_energy_zone` (`effects/move/transport.rs`) took the whole
  under-card stack, kept only the non-energies, and moved every energy to the
  zone — the effect's `count: 1` was never consulted. Burn!! (`PL!N-bp7-029-L`,
  「すべてのエネルギーカード」) is the drain-ALL clause and shares the helper, so
  the fixed-count shape had no way to express itself.
- Fix: the helper takes a `limit` (`None` = all). `resolve_from_under_member`
  computes it from `all_any()` / `count` and stashes it on
  `awaiting.stage_select_drain_limit` when the member-selection prompt is
  emitted; the `StageSelectIntent::UnderMemberMove` answer handler in
  `choice/stage_discard.rs` drains under that budget across the selected
  members. The stash is needed because the resume path can only see the
  sequential ROOT from the queue entry — reading `count` there would default to
  1 and break Burn!!'s drain-all.
- Guard: `pb8_001_ayumu_live_success_under_energy_to_zone_draw_discard_test.rs`
  (4 tests, real `LiveVictoryDetermination` walk) — accept path (zone +1 in WAIT
  state, under drained, draw+discard exactly once each), skip path (そうしたとき
  gates draw AND discard — the deferred gate already handled this), zero-candidates
  auto-skip, and `count=1` with two energies under (the surplus stays).
- Suite after: **5118 passed / 0 failed**; Burn!!'s drain-all tests unchanged.
- idx 118 certified; `TRIGGER_PATH_BASELINE` 177 → 176.

### 「控え室に置かれるたび」 fired for the OPPONENT's card (FOUND BY THE REAL-DECK ARENA, FIXED 2026-12-08)

- Print: `PL!SP-bp5-005-R＋` 葉月 恋, ab#1 (自動・ターン1回) — 「自分のメインフェイズの間、
  **自分のカード**が1枚以上いずれかの領域から控え室に置かれるたび、Eを支払ってもよい。
  そうした場合、**それらのカードの中から1枚手札に加える**」.
- The legacy `preceding_moved` path in `condition/movement.rs` takes EVERY card that
  moved this turn (the enqueue snapshot, else `recently_moved_cards`) and never
  consulted `target`. The condition carries `target: "self"`, so the clause was
  evaluated against the opponent's moves too: the Q213 live-card eviction moved a
  **p2** live card into **p2's** waitroom, p1's 葉月恋 was enqueued with
  `trigger_moved_cards=[<p2 card>]`, the condition counted it as "moved", and the
  following `those_cards → hand` move placed it into **p1's** hand. `direct_take`
  removes via `remove_card_from_any_zone(player, …)` — the ACTING player — so
  nothing was removed and the same physical card ended up in `p1.hand` **and**
  `p2.waitroom`.
- Found by `tools/rare_deck_arena.py` → 12 genuine `tools/decklog/decks.jsonl`
  decks: `card 3822 (PL!SP-bp5-005-R＋): expected 1, found 2 at ["p1.hand",
  "p2.waitroom"]` at `game=1 decision=38 action=choose_option`. Replay reproduced
  it deterministically; the trace showed
  `[Q213_EVICT] seat=1 player=p2 evicting [3018]` → `[THOSE_RESOLVE] entry:
  trigger_moved_cards=Some([3018])` → `[MOVE_COMMITTED] p1: 1 card from those
  cards to hand`.
- Fix: `moved_source` is filtered by owner when the condition names a target —
  `owner_of_card(cid)` must be the resolved target player. Only a POSITIVE
  ownership match on the other player rejects a card (an in-flight card has no
  owner, and the `-1` energy pseudo-card is skipped), so the historic behaviour of
  the 49 `preceding_moved` conditions with no target is untouched.

### 「控え室に置かれるたび」 accepted a card that never entered the waitroom (FOUND BY THE REAL-DECK ARENA, FIXED 2026-12-08)

- Same ability, second hole, exposed by the same sweep once the owner gate landed:
  `card 3740 (PL!SP-bp4-026-L): expected 1, found 2 at ["p1.hand",
  "p1.success_live_card_zone"]`.
- For a `preceding_moved` condition with only `location` and no `locations` pair,
  `dest_zone` is `None`, and the whole zone check (`if let Some(ref dest) =
  dest_zone`) is skipped. So the count accepted ANY card that moved this turn: the
  live-success placement put `PL!SP-bp4-026-L` into the **success live zone**, that
  woke 葉月恋's 「控え室に置かれる」 watcher, the condition said "1 moved", and the
  `those_cards → hand` step copied the live card into hand — `remove_card_from_any_zone`
  does not search `success_live_card_zone`.
- `location` is not uniformly a destination in this corpus: `discard`/`waitroom`
  and `energy_zone` are placement zones (`PL!SP-bp5-005 ab#1`, `PL!HS-pb1-003 ab#1`,
  `PL!N-bp7-029-L`), while `stage` is a **state** check (`PL!S-bp7-021-L`
  「自分のステージにメンバーが3人以上いる場合」). So the fix is scoped to the
  placement zones: a moved card that provably sits in a DIFFERENT zone is rejected,
  and "no zone at all" (a transient buffer, or a fixture that seeds
  `recently_moved_cards` directly) still counts — `zone_holding` returns `None`
  there and the caller must not read that as "not there".
- Guard: `those_cards_return_to_hand_no_duplicate_test` now models a VALID trigger
  (card in the waitroom) and then resolves a second copy on the same event, which
  must offer no cost gate and add nothing. The old setup only reached the guarded
  code because the gate was permissive.

### 「公開して手札に加える」 — in-place reveals drained to the waitroom (FOUND BY THE CONSERVATION GATE, FIXED 2026-12-07)

- Print: `PL!SP-bp1-005-R` 葉月 恋, 登場 — 「自分のデッキの上からカードを5枚見る。
  その中から『Liella!』のカードを1枚まで**公開して手札に加えて**もよい」.
- `revealed_cards` is not "the cards that were yelled" — it is "the cards the UI
  should show as revealed", and a reveal that does not MOVE a card lands in it
  too. `execute_performance_phase` rebuilt the resolution zone from
  `revealed_cards` wholesale and let `check_live_success` drain it to the
  waitroom, so every in-place reveal during a live produced a phantom duplicate:
  the original stayed in hand while a second copy went to the discard pile.
- Found by the arena's card-conservation gate on its first real run:
  `card 2903: expected 1, found 2 at ["p1.hand", "p1.waitroom"]` at
  `decision=27 action=confirm_live_card_set`. Triage chain: pre-action check
  pinned the break inside the action window → per-phase stepping pinned it to
  `FirstAttackerPerformance -> SecondAttackerPerformance` → a drain probe showed
  `card=2903 in_hand=true` → the reconcile probe showed
  `revealed=[2903] metas=[(source=PL!SP-bp1-005-R, "ability")]` with 2903 in hand.
- Fix: the reconcile skips entries whose `RevealType` is `Ability` or `Cost`
  (reveals that leave the card where it is, or move it themselves). `Yell` /
  `ReYell` / `Untracked` — cards actually taken off the deck — still drain.
  Zone membership was tried first and REJECTED: a card id is shared by every
  copy of a print, so "is this id still in a zone" cannot tell the yelled copy
  from its siblings still in the deck, and the guard test below fails on it.
- Pinned in `live_reveal_into_hand_not_drained_test.rs` with BOTH halves: 恋's
  debut reveals a Liella! card into hand, the live runs, and the card must still
  be in hand and absent from the waitroom; plus a guard that a yelled deck card
  still reaches the waitroom, so the fix cannot regress into "never drain".
  Suite: 5091 passed / 0 failed. Arena clean on 5 seeds × 8 games. Trigger-path
  ratchet 190 → 189 (恋's own path is now directly driven).

### Arena failure recipes lost `stage_area_index` through serde skip (TOOLING, FIXED 2026-12-07)

- The seeded replay (`--replay`) diverged from the recording at a baton-touch
  play: the original resolved the recorded lane, the replay fell back to the
  first empty area and failed with "Cannot baton touch - no member in target
  area" from a byte-identical pre-state.
- Root cause: the lane travels ONLY in `ActionParameters::stage_area_index`,
  which is `#[serde(skip)]` — invisible to serialization AND deserialization —
  while `stage_area` (the string) is null in headless recordings.
  `stage_area_from_parameters` resolves from the index first. The recorder's
  history entries used a plain `serde_json::to_value(chosen)`, so the written
  recipe had no lane at all; the replay's `from_value` then re-produced a
  laneless action. (The engine itself was correct both times — this is a
  recipe-fidelity defect, not an engine defect.)
- Fix: the recorder re-injects `stage_area_index` into every history entry
  (mirroring `audit_action`), and the replay re-hydrates it from the JSON
  after deserialization, stripping it before the legality byte-match since
  freshly generated actions never serialize the skip field. Both recorded
  recipes (g1 27 actions, g2 46 actions) now reproduce their original
  conservation breaks at the identical step with the identical error.
  Write-up: TEST_AUDIT_PLAN.md, "Failure recipes".

### Certification engine hashes were line-ending sensitive (TOOLING, FIXED 2026-12-07)

- `certify_abilities.py` hashed engine files over raw bytes, so an editor
  round trip that flipped `engine/src/turn/phases.rs` between LF and CRLF
  invalidated entry 572 with zero content change, while two entries pinned
  on the opposite ending invalidated the moment hashing was normalized.
- Fix: `sha256_engine_file` hashes LF-normalized bytes, and the three mixed-
  ending registry entries were re-recorded with it. Content-only invalidation:
  the hash tracks the dispatch arm's logic, not the checkout's line-ending
  policy.

### `PL!SP-pb2-048-L` Distortion — 「このカード」 heart gate summed the whole zone (FIXED 2026-12-07)

- Print: ライブ開始時, after the per-CatChu heart00−2 / heart02+1 modifications,
  **this card's** heart02 requirement ≥ 9 → score +1.
- The parsed `score_threshold_condition` reached the generic aggregate-total
  heart path, which summed heart02 need over every card in BOTH the live and
  success zones. An unrelated ability-free live card with heart02 2 pushed
  Distortion's own 7 to 9 and granted the score.
- Fix: the parser now marks 「このカードの必要ハート…」 aggregate conditions
  `self_target: true` (one unique ability affected); `check_aggregate_total`'s
  live/success branch keeps only the activating card for that flag.
- Pinned in `live_success_distortion_heart_requirement_test.rs` with a second
  ability-free live card in the zone. Suite: 5089 passed / 0 failed.

### `PL!N-bp8-030-L` Stay — 「控え室からライブカード置き場に置かれたとき」 lost its destination (FIXED 2026-12-07)

- Print: 自動, when THIS CARD is placed from the waitroom into the live-card zone,
  its own heart00 requirement is reduced by 3.
- `_try_zone_placement` recognised the から…に置かれた event and set
  `source: "discard"`, but `_ZONE_TO_PHRASES` did not list
  `ライブカード置き場`. The parsed condition therefore had no `destination`.
  With only a source, `evaluate_card_count_condition` fell through to a plain
  zone count (`any_location`, empty location) and saw zero cards, so the effect
  never fired even though `CardMoved { Discard → LiveCardZone }` was emitted.
- Fix: added `ライブカード置き場 → live_card_zone` to `_ZONE_TO_PHRASES`.
  Corpus blast radius was exactly one unique ability before the change (the two
  Riko/璃奈 live-zone → discard clauses already resolved `discard` correctly).
- Pinned in `stay_test.rs` by driving the real movement-event scan and asserting
  the card's own `HeartColor::Heart00` modifier is −3. Suite: 5088 passed / 0 failed.

### `PL!SP-pb2-046-L` Butterfly Wing — suppression applied to the whole live-start scan (FIXED 2026-12-07)

- Print: 「自分の**ステージにいるメンバー**が持つライブ開始時能力は発動しない」.
- `is_trigger_suppressed` returned one boolean for the player and
  `trigger_live_start_abilities` returned early, so a DIFFERENT LIVE CARD in the
  same live zone lost its own ライブ開始時 ability as well.
- Fix: the flag now skips only `position.is_some()` (stage) candidates; live
  cards stay in the scan. `is_trigger_suppressed`'s doc now states it answers
  "the rule is in play", not "everything is suppressed".
- Pinned in `butterfly_wing_suppress_test.rs`: Special Color's live-start
  set-blade fires beside Butterfly Wing, while 鬼塚夏美's stage-member live-start
  remains suppressed (positive control).

### `PL!S-bp5-010-N` / `PL!S-bp5-011-N` — 「相手のライブ開始時」 discarded, modifier applied at debut (FIXED 2026-12-07)

- Print: 登場, if own stage has ≥5 heart02 / heart05, **at the opponent's next
  live start** one of that player's live cards gets +1 heart00 requirement.
- Parser `_set_global_modifier_fields` kept the amount and the 「1枚」 scope but
  dropped the timing phrase, so dispatch modified the opponent's live zone
  immediately. A live card set after the debut escaped the penalty entirely.
- Fix: corpus now carries `timing_condition: "opponent_live_start"` on exactly
  these two abilities; dispatch parks a `PendingOpponentLiveStartHeartMod`,
  and `GameState::apply_pending_live_start_heart_mods` resolves 「1枚」 against
  the live zone at that player's next live start, before any live-start ability
  is scanned.
- Pinned in `modify_required_hearts_global_test.rs` and
  `rina_debut_opponent_live_card_heart_increase_test.rs`: nothing at debut,
  exactly one card at live start, and a card set after the debut is the one hit.

### Q295 / Q304 / Q305 / Q319 — a cost changed by 常時 is what later abilities see (FIXED 2026-11-24)

- **Q295** — `LL-bp2-001-R＋`'s printed 20 is reduced to 10 by its own hand-size aura;
  Chisato's `cost_limit: 10` was compared to the PRINTED cost, so her −2 never applied
  (11-card hand cost 10, not 8). `calculate_play_cost_reduction` now prices each later
  aura against the cost as it stands when that aura is applied.
- **Q305** — `LL-bp7-001-R＋`'s play-time 「コストは10になる」 was applied after reductions
  and `get_cost_modifier()` (set + additive) also re-added the 10 as a constant increase
  (cost 18). `compute_play_cost` applies the set override first; new
  `get_cost_modifier_additive` reads only the additive half.
- **Q304 / Q319** — baton watchers (宮下愛 ≥15, 矢澤にこ ≥15) read the PRINTED cost, so a
  partner set to 10 or reduced to 13 still looked like 15 and fired.
  `evaluate_baton_touch_condition` and `evaluate_location_condition` (`effective_cost_gate`)
  now read the effective cost when a modifier exists.

Pinned in `q295_q304_q305_q319_effective_cost_test.rs`, `baton_touch_nijigasaki_partner_cost_gate_energizes_and_draws_test.rs`
and `pb2_baton_by_cost_15_mus_activates_two_energy_pl_pb2_009_pp_test.rs`.
Also pinned this batch: Q324/Q325 (039's +10 depends only on success-zone μ's count),
Q322 (pb2-038's 常時 re-evaluated after a ライブ成功時 deploy), Q328 (11+2+2 = two distinct
costs), Q333 (recolour is a snapshot), Q334 (victory-phase hearts are not surplus),
Q296 (energy-phase placement is not a card effect), Q316 (double negation gains nothing).

### Final QA batch — Q287, Q300, Q301, Q311, Q315, Q317, Q318, Q323, Q326, Q327, Q342, Q344, Q347

A final parallel construction pass added 35 tests across 13 files, all with Q-id
doc comments, positive controls and strict choice drains. Engine fixes made:

- **Q318** — `ability/effects/reyell.rs::execute_modify_yell_count`: the parser emits
  `dynamic_count: these_waitroom_placed_count` with no `count`/operation; the old
  code read `count_or(0)` with a `subtract` default, so 月夜見海月's extra yell was
  always 0. Dynamic counts now resolve through the shared resolver and default to add.
- **Q326** — `core/game_state/modifiers.rs`: ことり's gained `play_baton_touch`
  ability now adds cost+1 to each waited μ's stage member; the baton price is 4, not 5.
- **Q342 / Q344** — `ability/effects/ability_ops.rs`: a gained 登場 fired through the
  起動 loses its automatic trigger afterwards (no second firing at its own timing),
  and a copied 登場 with a false baton-debut condition no longer fires.
- **Q301** — `core/game_state/mod.rs` gained `pending_success_replacement_return_to_hand`,
  set by `ability/effects/move/placement.rs` for cards revealed from hand (西木野真姫's
  登場) and by `handlers.rs`/`move/mod.rs` for hand/revealed sources; the success-zone
  replacement handler in `turn/actions/mod.rs` sends such a card back to hand concealed
  instead of to the waitroom. Live-phase replacements still use the waitroom, so the
  earlier Q256 tests keep their assertions.
- **Q311** — `turn/actions/mod.rs::find_gained_activation` now selects the first gained
  起動 whose own ターン1回 budget remains, instead of always the first copy.
- **Q306** — pinned as an observable limitation: a short mandatory select clamps to the
  available pool instead of refusing the 起動. An upfront validation was tried and
  reverted because it broke 26 legitimate clamp-based tests.

Q327 resolved in favour of the printed QA: the engine was LAST-wins because
`set_blade_type_modifier` inserted unconditionally. `execute_set_blade_type` now
keeps the FIRST live-start conversion for each stage member (all three
`set_blade_type` abilities are the same live-start family, so this is safe), and the
order tests were flipped to the printed colours: 凛→VIVID = 凛's, VIVID→凛 = VIVID's.

Q323 also fixed in the engine: `clear_state_change_window_deferred` now keeps the
transition window while the ability queue still has entries (previously only while a
choice was pending), and `process_pending_auto_abilities` closes it once the queue
drains. 絵里's watcher now sees PSYCHIC's wait at resolution; the test's manual re-arm
was removed. Q306 likewise now refuses the 起動 upfront via a narrow mandatory
multi-member-select check (count > 1 only — the earlier broad check broke 26 count-1
scenarios), so the hand cost is no longer paid for an impossible select.

Q300 cleanup FIXED: `execute_select_cards` filtered `gs.revealed_cards` IN PLACE
when the select carried a group/type filter, permanently dropping the four non-μ's
cards; the trailing 「公開した残りのカードを控え室に置く」 leg then found an empty
buffer and left them on the deck top. It now computes matching indices and passes
them as `Choice.filtered_indices`, leaving the buffer intact — the pattern the
looked_at path already used. All four Q300 tests pin the cleanup by asserting each
unselected card reaches the waitroom; the four-of-five negative still works. The
earlier parser experiment (folding the sweep onto the select via `discard_remaining`)
was reverted — it broke the negative branch, which has no select.

Q326 scope note RESOLVED: the +1 baton discount is a constant modifier on waited μ's
stage members, so it was applied even when the arriving member was not μ's — the
print says the +1 applies only when the waited member baton-touches a μ's member.
New `util::baton_grant_adjustment` subtracts the +1 at both price sites
(`game_setup.rs::stage_play_cost` / `double_baton_options`, and `phases.rs`'s
`replaced_member_cost_mod`) when the arriver does not match the grant's group.
A cost-9 Aqours arriver over the same waited ことり now pays the ordinary 9 − 4 = 5;
the μ's arriver still pays 4. Pinned in `q326_kotori_waited_baton_price_test.rs`.

Final verification: **4989 passed / 0 failed**. The five old Q256 tests that asserted
CROSSROADS goes to the waitroom in the hand-reveal scenario were corrected to assert
the Q301 outcome (hand, not waitroom) — a wrong-expectation fix, not a weakened test.
A transient build failure in `src/bin/*` was diagnosed from the full output as
`os error 1455` (paging file too small) from four concurrent cargo builds, not a source
defect; rebuilding with `-j 2` after clearing the temp target resolved it.

### Q306–Q308 — 渡辺曜's two-member 起動 (pinned 2026-11-24)

`PL!S-bp7-005-R＋` ab#2 selects 「このメンバーと…ほかの『Aqours』のメンバー1人」
then fires each member's 登場 ability. Three tests in
`rules/conditions/q306_q307_q308_yayoi_startup_test.rs`:

- Q306 — with no other Aqours member the stage prompt offers only ONE candidate,
  so the printed two-member select cannot be honoured. An upfront mandatory-select
  validation was attempted and REVERTED: it broke 26 unrelated tests whose
  fixtures legitimately clamp a select to a smaller pool. The test pins the
  observable one-candidate prompt instead; the engine still pays the hand cost.
- Q307 — an Aqours member with no 登場 ability (松浦果南 `PL!S-PR-015-PR`) is a legal pick.
- Q308 — 花丸's 登場 fires but its 「控え室から登場している場合」 condition is false
  when she was already on stage, so no look / no hand gain.

### Q288 / Q289 — trigger window IS exercisable (CLOSED 2026-11-24)

The earlier "blocked" conclusion came from a partial corpus scan: it looked for
`move_cards` with `card_type: member_card` and missed two real pairs.

- **Q288** — `PL!HS-bp8-021-L` みらくりえーしょん (ライブ開始時) deploys a same-cost
  みらくらぱーく！ member from hand. `PL!HS-bp5-003-P` is cost 2 **and prints a
  ライブ開始時 ability** (optional hand discard → heart01), so the newcomer's
  would-be trigger is observable. The test asserts exactly one hand pick (the
  deploy) and zero heart01 on the newcomer; a fired trigger adds a second hand
  prompt. A positive control fires that same ability on a member staged from the
  start and proves the harness sees it.
- **Q289** — `PL!-bp6-003-P` 南ことり (ライブ成功時) deploys a cost≤2 『μ's』
  member from under herself (`action: place_energy_under_member`, source
  `under_member` → `empty_area`). `PL!-bp6-016-N` is cost 2 **and prints a
  ライブ成功時 ability** (look top 3, reorder), so a fired trigger raises an
  extra look/order prompt. The test asserts only the under-member pick and an
  unchanged deck; a positive control and a decline edge pin the observable.

5 tests in `engine/tests/test_modules/rules/trigger_paths/q288_q289_same_timing_newcomer_test.rs`.
No engine change was needed — the trigger scan was already correct.

### Q291 — SELF CONTROL!! compared revealed COST, not revealed lives (FIXED 2026-11-24)

`PL!S-bp5-022-L` prints 「エールにより公開されている自分のライブカードの枚数が、
相手のライブカードの枚数より多い場合、このカードのスコアを＋１する」. The parsed
comparison has `card_type: live_card`, `operator: ">"`, `comparison_target: opponent`
and **no `location`**, so `get_count_for_condition` fell through to
`total_effective_cost(&revealed_cards)` — 0 for lives — on BOTH sides. The
condition was permanently `0 > 0`, so the score never fired. Measured trace:
`[CONDITION] source=… action=modify_score passed=false type=Some(ComparisonCondition) location=None`.
Fix: `card_count.rs::yell_revealed_live_count` counts owner-scoped yell-revealed
lives via `util::revealed_cards_of`, used for both the left condition count and
the `comparison_target: opponent` right count. Only two corpus conditions carry
`card_type: live_card` with no location; the other is a score-ladder clause with
no `comparison_target` and is untouched. Two tests in
`engine/tests/test_modules/rules/trigger_paths/q291_reveal_pool_not_live_zone_test.rs`
pin the move-away case and the tie control. Full suite: **4936 passed / 0 failed**.


The Q345 / Q346 row that used to live here is **CLOSED (2026-11-24)** — it was a
parser precedence bug, not a missing engine surface, and the engine surface it
needed (a cost WAIVER distinct from a payment) was built rather than worked
around. 百生吟子 `PL!HS-bp8-004-R＋` ab#1 prints:

> 【起動】【ターン1回】手札を1枚控え室に置く：これにより控え室に置いたカードが
> コスト13以下の『蓮ノ空』のメンバーカードの場合、ライブ終了時まで、このメンバーは、
> そのカードが持つ【登場】能力1つを得る。**その【登場】能力をコストを支払わずに
> 発動させる。**

The parse used to emit `[GainAbility, ModifyCost]` for those two steps. Root cause:
`_try_ability_activation` matched the verb as `を発動させ`, and this clause joins it
with に (「支払わずに発動させる」), so the effect pattern missed and the clause fell
through to the generic `action_062_modify_cost` rule (`'コストを' in t`). Fixes:

- **Parser** — the activation verb is matched without requiring を before it;
  「コストを支払わずに」 emits `skip_cost: true` and `source_card: "self_gained"`;
  `_set_action_074` records `ability_gain_trigger` so the engine can tell WHICH
  ability to copy.
- **Engine** — `AbilityQueueEntry::cost_waived` is a state of its own. The cost
  phase is over (so `pay_ability_cost`, the `effect_started` latch and use-limit
  recording all treat it as settled) but no payment happened (so a 「そうした場合」
  consequence still does not fire — that is Q343's answer for 大沢瑠璃乃).
  `copy_cost_card_ability` registers the cost card's printed ability on the GAINING
  member, and `fire_self_gained_ability` enqueues it, which is what makes the fired
  ability's 「このメンバー」 mean 吟子 (Q345) rather than the card in the discard.
- **Two incidental defects the tests exposed** — the 起動's own condition
  「これにより控え室に置いたカードがコスト13以下の…」 was summing the costs of every
  matching card in the waitroom (a second 『蓮ノ空』 member changed the verdict of a
  clause about one card); and 大沢瑠璃乃's 「これにより置いた枚数分」 was decoded as
  `previous_draw`, so a skipped cost still drew a card. Both are fixed in
  `_finalize_effect` / `_DRAWN_COUNT_RE` + `dynamic_count.rs`.

8 tests: `engine/tests/test_modules/rules/conditions/q345_q346_gained_debut_ability_without_cost_test.rs`.

### Q312 / Q313 / Q314 / Q331 — DUO cards are ONE name (all FIXED 2026-11-24)

The 2026.11.11 QA batch has four rulings about a card printing two names
(星空 凛&小泉花陽). Q312 needed no fix; the other three were real engine defects,
found and fixed in the same rules-first pass as Q283–Q347.

| ID | Defect (as found) | Site | Status |
|---|---|---|---|
| **Q312** | 「同じカード名」 could be read as the same *card number*. The ruling's own example selects `PL!S-bp3-021-L` 想いよひとつになれ when the success-zone unit is `PL!S-cl1-011-CL`. | `effects/look.rs` `same_name_from_success_zone` | **COVERED** — full `name_key` equality was already right; no test existed. `s_cl1_012_kiseki_hikaru_per_unit_same_name_test.rs::q312_a_same_name_live_with_a_different_card_number_is_selectable`. |
| **Q313** | 僕たちはひとつの光 `PL!-pb2-039-L` 「名前の異なる『μ's』のメンバー1人につき、このカードのスコアを＋１する」 computed the right +N and applied it to nobody. `[DISTINCT_MEMBER_NAMES] … units=1` followed by `Score add 1 (self) : 1 applied to []`. The effect's `card_type: member_card` is the per-unit COUNT predicate, but `execute_modify_score` used it to build the RECIPIENT pool — a live can never be in a stage-members pool. Only one effect in the 1093-corpus has `self_target + per_unit + card_type: member_card`, so the fix is narrow: a self-targeted score now takes the activating card as its sole recipient and skips the count filter's `matches`. | `effects/score.rs` `execute_modify_score` | **FIXED (2026-11-24)** — 5 tests in `rules/conditions/q313_duo_counts_once_for_distinct_name_score_test.rs`: lone DUO staged / revealed → +1, two singles → +2, DUO+single → +2, non-μ's ignored. |
| **Q314** | 西木野真姫 `PL!-PR-022-PR` 「２人ともいる場合」 parses as a compound AND of two character-scoped `location_condition`s. `card_matches_characters` matches any constituent of a multi-name card, so ONE DUO card (凛＋花陽) satisfied both children and wrongly reactivated her. | `condition/compound.rs` `evaluate_compound_condition` | **FIXED (2026-11-24)** — a compound AND whose children are all character-scoped location conditions now requires a system of distinct representatives (small backtracking matching, ≤3 children in the corpus). Greedy is not enough: DUO+RIN satisfies 凛 with either card but 花陽 only with the DUO. 2 tests in `self_wait_named_gate_draw_two_discard_one_reactivate_pl_pr_022_pr_test.rs`. |
| **Q331** | SUNNY DAY SONG `PL!-bp8-024-L` grants the selected member +1 blade per opponent member with a different name. The selected DUO resolved to the compound string `星空 凛&小泉花陽`, which excluded neither opponent half, so the DUO got **+2** instead of the printed +1. | `ability/util.rs` `resolve_excluded_names_with_selection` | **FIXED (2026-11-24)** — the `"selected"` source now uses one canonical constituent of a multi-name card (`get_card_names().first()`); single-name cards unchanged. 1 test in `rules/conditions/q331_duo_is_one_name_for_name_exclusion_test.rs`. |

Full suite: **4922 passed / 2 pre-existing `bot_solver_tests` failures** (WIP solver work,
present at the baseline). `cards/test_inventory.py --check` and the parser validator are clean.

The two rows that used to live here (SOR, DRE) are **CLOSED in wave 12**:
their missing engine surface was built, not worked around. They were found
while working the `conditional_on_result` cluster in BP08 and verified by
reading the parsed tree (`cards/ability_extraction/show_ability.py <card_no>`).
A third (NPU) from the same audit was closed earlier — see the detail section.

The original evidence table is retained verbatim below, with updated status:

| ID | Defect (as originally found) | Where | Status | Where |
|---|---|---|---|---|
| **SOR** | `PL!N-bp8-026-L` Solitude Rain — the recolour clause is **not encoded at all**. Printed: 「ライブ終了時まで、そのメンバーが持つ{{heart_02}}と{{heart_05}}は、すべて{{heart_06}}になる」. The `conditional_on_result.primary_effect` is a bare `select` (source stage, count 1, `group_names: ["虹ヶ咲"]`) carrying `heart_colors` and `duration: live_end` — i.e. it picks the member and then does nothing. There is no wire action for "a chosen member's hearts of colour X become colour Y": `grep` finds no `set_heart_colors` / `transform_hearts` in `engine/src`, and the only recolour that exists is `set_blade_type`, which works on **blade** hearts of yell-revealed cards, not on a single member's base hearts. The follow-up condition (「これにより5つ以上のハートが{{heart_06}}になった場合」) is a `comparison_condition` that would also need "hearts that CHANGED colour this way" as a quantity. | `cards/ability_extraction/parser.py`; `engine/src/core/card/effect.rs` (new action); `engine/src/ability/effects/` (new evaluator) | **FIXED (2026-11-18)** — `_fix_bp8_solitude_rain_recolour` emits a `transform_heart_colors` leg (source colours + destination) in a plain `sequential`, plus a `changed_hearts_from_recolour` gate; `execute_transform_heart_colors` applies opposing additive heart modifiers (so live-end expiry reverts them) and records the amount actually moved. `moved_member_included_colours` is the companion intersection for DRE. 4 behavioural tests in `ver109_bp08_wave12_test.rs`: 6 changed hearts scores, 4 does not, the threshold reads current hearts, and unselected members / other colours are untouched. | `docs/BP08_STATUS.md` §2.1h |
| **DRE** | `PL!N-bp8-028-L` Dress Code — 「その含まれるハートの色1つにつき」 is encoded as `per_unit_type: "paid_energy"`, the `つ → paid_energy` wire alias that also hit Circle of Love (PUA) and アイシイ. The unit the clause names is "heart colours of the discarded card that are ALL present among the stage members' heart colours" — a set INTERSECTION — and no per-unit type expresses it. `per_unit_type: "heart_colors"` exists (one card uses it) but it counts the card's own colours, so it would over-count colours absent from the stage. Separately the "all included" test itself is a `location_condition` with `all: true`, which has no colour-inclusion semantics. | `cards/ability_extraction/parser.py`; `engine/src/ability/effects/` per-unit resolution | **FIXED (2026-11-18)** — `_fix_bp8_dress_code_intersection` emits the intersection unit; `moved_member_included_colours` returns `(all_included, included_count)` from the moved member's printed colours against the union of the stage's printed colours. The gate requires ALL colours, the reduction is one per included colour, and a colourless source closes the gate. 4 behavioural tests in `ver109_bp08_wave12_test.rs`. | `docs/BP08_STATUS.md` §2.1h |

**Deferral markers are banned.** On 2026-11-02 every `KNOWN GAP` /
`deliberately not asserted` / `harness-limited` comment under `engine/tests` was
re-examined (12 blocks, 6 files) and **not one was a real engine defect** — each was
a wrong fixture, a declined optional, or a wrong 付録 A premise. A `KNOWN GAP`
comment inside a green test is a to-do with no owner; a row in this table is a
to-do with one. `cards/test_inventory.py --check` now fails on those phrases
(`DEFERRAL_BASELINE.json` is empty and must stay that way), and
`engine/tests/WRITING_TESTS.md` §16 was rewritten — it used to *teach* the
characterization-test pattern that produced them.

---

## CLOSED — detailed write-ups (evidence preserved)

These are closed. They are kept verbatim because they carry the measurements
that would otherwise have to be re-derived: the corpus counts, the debug traces,
and — most importantly — the record of which "defects" turned out to be the
test's own fixture. Read them before re-opening anything.

| ID | Summary | Card / site | Status | Where |
|----|---------|-------------|--------|-------|
| **COL** | `location_condition` with several `heart_colors` meant "each colour exists among the matching cards" was evaluated as "one card matches ANY listed colour". `PL!S-bp7-022-L` 恋になりたいAQUARIUM prints 「heart02、heart04、heart05を持つ『Aqours』のメンバーカードがそれぞれある場合」; the corpus encoding had only `heart_colors: [heart02, heart04, heart05]`, so a two-of-three reveal passed. The old test revealed one member holding all three, which also satisfied the wrong reading. | `cards/ability_extraction/parser.py`; `engine/src/ability/condition/location.rs` | **FIXED (2026-11-18)** — new `ConditionCommon.all_heart_colors_present` wire flag, emitted by `_fix_collective_heart_color_presence` for 「それぞれある場合」. `evaluate_location_condition` now requires at least one group/type-filtered card per named colour; colours may come from different cards. This is separate from `require_all_heart_colors`, which remains a per-card select-filter AND. Four real live-success tests in `live_success_group_heart_gated_live_score_test.rs` pin split-colour success, two-of-three failure, the original all-in-one success, and the non-Aqours failure. | `docs/BP08_STATUS.md` §2.1k |
| **D10** | Value list 「10,20,30,40,50のいずれか」 narrowed to a scalar + `cost_total` | `PL!SP-bp1-003-*` 嵐千砂都 | **FIXED (2026-10-31)** — the parse artifact is gone: the ability now emits `values: [10,20,30,40,50]` with **no** `count` and **no** `cost_total` (verified against `cards/abilities.json`). `_infer_comparison_kind_type` derives the scalar only when `not has_values`, on both the 「合計」 branch and the `aggregate: total` branch, so a value list can never be narrowed by its first member again. The engine was already correct (`values` is checked before `evaluate_cost_total`) and `reveal_hand_cost_total_grants_score_resolution_test.rs` pins the ladder: 10 and 20 pass, 8 and 12 fail — the 12 case being the one that separates "exact set" from "10 or more". | §Open detail |
| **F2** | `sequential`: one concept, 37 producers. Highest regression risk; needs a golden diff before unifying | `parser.py` | **FIXED (2026-10-19)** — one assembly point: `make_sequential(result, legs, *, condition, extras)` is now the only place a `sequential` node is built (24 producers migrated; the parent-field policy is written there — structural fields + `extras`, and a parent `condition` owns the whole-sequence gate with duplicate leg gates dropped). Golden diff 0. The ordering invariant is checked, not assumed: `tests/test_rule_shadowing.py` instruments the real dispatch surface (1558 texts) and re-dispatches every multi-matched text with the tied rules rotated; on the one real overlap the raw rules disagree but the full pipeline equalizes them. The last deferred cleanup is closed: the build-time dedupe could not see `PL!SP-pb2-000-DUO` ab#1's duplicate parent+leg gate because `_try_per_unit` copies the wrapper condition into each leg AFTER the builder runs (to satisfy the per-unit contract). The policy is factored into `_dedupe_sequential_leg_conditions`, called by `make_sequential` AND by `_dedupe_sequential_leg_conditions_tree` over the finished tree in `_normalize_parsed_effect`; golden diff is exactly the two redundant leg gates (metadata aside), and the 'no baton touch → no draw' negative test pins that the parent gate alone gates the sequence | `PARSER_CONSOLIDATION_SWEEP.md` §F2 |
| **F3** | The reveal-and-take mechanic has four different output shapes | `parser.py` | **FIXED (2026-10-21, scope closed by decision)** — look_and_select family unified: one leg builder (`_build_reveal_leg`) + one filter extraction (`_extract_select_card_filters`); the reveal leg's private inline extraction (the A1 defect generator) is deleted; the two reveal-until sequentials share one rest-to-discard node (`_rest_to_discard_node`); an OR ability-filter pair now supersedes the single `ability_filter` (the engine ANDs them — util.rs — so PL!-bp6-002-P/R's 「か常時能力を持つ」 half was unreachable). Corpus diff: 0. The two items left from PARTIAL are **scope decisions, not defects**, and are closed as decisions: folding the two `until` sequentials into one builder was rejected (a different mechanic on one card each — a mode explosion for zero gameplay change, the big-bang the sweep warns against), and the flag-vs-node corpus migration (49 legs at once) is recorded as a future option with its own golden diff — no current defect depends on it | `PARSER_CONSOLIDATION_SWEEP.md` §F3 |
| **F5** | Cost comparison: one concept, four implementations, two operator vocabularies. Latent (divergent forms appear on 0 cards) | `parser.py` | **FIXED** — one `extract_cost_comparison` (value/operator/is_original/range) now backs `extract_cost_limit`, `extract_cost_limit_with_operator`, `extract_cost_range` and the inline regex; vocab unified (`>= <= > <`, bare `コストN` = `=`). Corpus diff: 2 nodes, both benign (`==`→`=`, both decode to `Eq`; one redundant operator on a score comparison) | `PARSER_CONSOLIDATION_SWEEP.md` §F5 |
| **F6** | Count extraction: two implementations that disagree (`_count_from_cards` default `1` for 人-counts). Latent | `parser.py` | **FIXED** — `_count_from_cards` delegates to `extract_count` (preserves the historical default when unstated); duplicate `(\d+)枚` regex removed, output-neutral (corpus diff 0) | `PARSER_CONSOLIDATION_SWEEP.md` §F6 |
| **G1** | `group_names` set at 25 `extract_all_groups` call sites; fold into the F1 one-place treatment | `parser.py` | **FIXED (2026-10-19)** — select-pool legs now have ONE source: `_enrich_card_pool_filters` reads the leg's **own** text (own-text-only, because a group in an ancestor's prose can be the CONDITION's scope, not the take's filter — measured first: own-text reading reproduces all 33 builder-set values and adds none on group-less legs). `_enrich_from_text`'s group extraction deleted; the hand-built `sel` in `_try_heart_select_reveal` now carries its take-clause text so the central passes can reach it (this restored 『μ's』 on `PL!-bp6-006-P` 西木野真姫). Corpus diff 2 nodes, both toward-better: `PL!-bp6-002-P/R`'s duplicated `["μ's","μ's"]` deduped (same filter, and the context pass dedupes deliberately), and sel's sibling-stamped `text` replaced by its own clause. Condition-scoped extractors keep their own calls — they are not pool filters | `PARSER_CONSOLIDATION_SWEEP.md` ¶Still open |
| **HBH** | `Card::has_blade_heart()` read `blade_heart.is_some()`, so an **empty** `blade_heart: {}` counted as a blade heart. Four parallel live printings (`PL!HS-bp2-022-L＋`, `PL!HS-bp2-024-L＋`, `PL!SP-bp2-025-SRL`, `PL!SP-bp2-026-SRL`) carried `{}` where their `-L` base twins carry `{"b_all": 1}`; card images confirm the printed ALLブレード. So the predicate was *accidentally* right for them, and a naive `is_some()`→non-empty change would have **broken** them (that is the trap this entry hid) | `cards/cards.json`; `core/card/data.rs:1418` | **FIXED (2026-10-19, data)** — the 4 entries are corrected to `{"b_all": 1}` (matching their twins), `cards.bin.z` regenerated, and `yell_all_blade_parallel_live_blocks_the_no_blade_heart_watcher` pins that a yell revealing one is *not* 「ブレードハートを持たない」. `has_blade_heart()`/`has_blade_heart_strict()` deliberately keep `is_some()`: on the corrected corpus `{}` never occurs, and a non-empty test would have inverted these 4. The "true for every live" claim was inaccurate — `special_heart.hearts` is non-empty only for the score/draw lives (Q112) | `PARSER_CONSOLIDATION_SWEEP.md` ¶New open item |
| **H1** | What satisfies 「『R3BIRTH』のメンバーが3人以上いる場合」 | `PL!N-bp7-024-N` | **NON-DEFECT (2026-10-20)** — the earlier audit looked for R3BIRTH in `series` and left the premise open; the discriminator is the **`unit` field**: all three fixtures carry `unit: "R3BIRTH"` and `card_matches_group_str`'s first arm is `card.unit == gn`. The group resolves and the count is a real count — the feared "vacuous satisfaction" (every sub-group-gated condition firing unconditionally) does not occur: the matcher requires a positive per-card match on unit/group/name/series/`set_card_identity`. Verified in-engine (`[COUNT_GROUP] … total=3` with the group filter active on the positive board; `[CONDITION] passed=false` on the 2-member board). `subunit_stage_count_gated_debut_heart_test.rs` now pins the fixtures' `unit` fields and the matcher's verdict on a matching (R3BIRTH) vs non-matching (Printemps filler) card | `EDGE_CASE_FINDINGS.md` handover #1 |
| **H2** | Q172 first half — possibly covered | `PL!-pb3-026-L` Oh,Love&Peace! | **COVERED (2026-10-20)** — the `#[ignore]`d test was a mis-specified observable (it read the performance snapshot while the comparator reads `p1_constant_total_score_bonus`); the engine was right and the test was removed rather than "fixed". Ability-gained hearts counting is proven on `kasumi_bp5_002_heart_greater_test.rs` (tie→no gain; `add_heart_modifier` flips it), and the blade-not-included half plus the tie control are pinned by `q172_heart_total_includes_ability_but_not_blade_test.rs` | `EDGE_CASE_FINDINGS.md` handover #2 |
| **H7** | The inequality scan (assert exact printed amounts, not inequalities) — how to finish it | test corpus | **FIXED (2026-10-19)** — every remaining site the handover listed is now an exact assertion: 愛♡スクリ～ム！ option 2 (1 blade per member, both stages), 渡辺曜&鬼塚夏美&大沢瑠璃乃 ab#2 (1 blade per discarded named card — both tests discard exactly one), Rise Up High! (score exactly +1, 1 blade), 渡辺曜's constant blade (1), 徒町小鈴 (TWO printed icons → exactly 2), and the layer-characterization fixture (1 heart03). The two false-positive classes the handover named (a `>` inside a negation; a scaling amount) were left alone as documented | `EDGE_CASE_FINDINGS.md` handover #7 |
| **H8** | Cost ≤9 bound: harness-blocked | `PL!-bp5-333-P＋` | **COVERED (2026-10-20)** — the blocker (accepting the options-less `pay_optional_cost:skip_optional_cost` gate) was resolved and the test landed as `erena_debut_cost_nine_or_less_opponent_wait_test.rs`: exact-bound fixtures `PL!-bp5-017-N` (cost 9) vs `PL!-bp5-005-AR` (cost 10), the offered candidate set excludes the cost-10 member, and the outcome pins cost-9 waited / cost-10 untouched. The generic mechanism is additionally bracketed by `live_start_draw_opponent_cost_nine_wait_test.rs` (Karin, cost-5 vs cost-15) | `EDGE_CASE_FINDINGS.md` handover #8 |
| **S15** | `PL!SP-sd1-001-SD` 澁谷かのん prints 登場「自分のエネルギー6枚につき、カードを1枚引く」, but the parse emitted `per_unit_type: "card"` with `per_unit_count: 6`, so `execute_draw` counted HAND cards and multiplied by 6. Measured with an empty hand: 0 draws at 5, 6, 7 and 12 energy. The same file's heart-fixture comments also wrote `(2+2)` / `(1+2)`, which misleadingly suggests heart03. | `cards/ability_extraction/parser.py`; `engine/src/ability/effects/deck.rs`; `engine/tests/test_modules/effects/draw/flat/kanon_sd1_debut_draw_per_six_energy_test.rs` | **FIXED (2026-11-18)** — parser now reads plain 「自分のエネルギーN枚につき」 as `per_unit_type: "energy"` with N as the group size; `execute_draw` divides the energy tally by that size for draw effects, giving `floor(energy / 6)`. Four deck-depletion tests pin 5→0, 6→1, 7→1, 12→2; generated abilities/bytecode regenerated. Ambiguous heart comments now name heart02/heart06 and printed totals. Full engine suite 4822 passed / 0 failed. | `docs/EDGE_CASE_FINDINGS.md` S15 |
| **T3** | Discarded `Result` from `try_*` APIs: mostly benign, one systematic risk | `engine/tests` | **FIXED (2026-10-19)** — every `let _ = game.try_*` site classified against the rule "a positive test asserts the Ok": **4 converted to `.expect(..)`** (two optional-cost DECLINES — the following assertions held whether or not the decline was honoured; two positive activations), and one test (`yoshi_no_other_aqours_no_target`) turned out to be **vacuous** — the card is CENTER-only, the test staged her at LEFT, activation was refused, and the only assertion was true regardless; rewritten to activate at center and pin the cost payment. The remainder are documented deliberate choices (smoke test; cost refusals asserted through observable state; an expected-refusal play whose neighbouring assertion pins the refusal) | `ENGINE_AUDIT_FINDINGS.md` §4.4 |
| **PEK** | `peek()` dangling-reference pattern is not made unrepresentable | engine | **FIXED (2026-10-20)** — `AbilityRef::with_ability(|a| …)` (the `with_peek` closure form the doc asked for) prefers the decoded cache and holds the fallback `Arc` inside its own frame, so the closure's borrow cannot outlive it and `&*ar.resolve()` is not expressible through it; `resolve_ability!` cross-references it, and `resolve()` now carries a ⚠ doc warning naming the exact dangling idiom (the "lint note" alternative — no clippy lint covers it). Tree swept: zero live `&*…resolve()` forms (the two §2.7 sites were already fixed). Pinned by `unit_tests/ability_store_ref_tests.rs` (with_ability == resolve on both arms) | `ENGINE_AUDIT_FINDINGS.md` §2.7, §5.6 |
| **PED** | Dead `GameState`/`AbilityQueueEntry` fields (`recently_moved_from_zone`, `trigger_type`/`player_id` strings, `entry_snapshot_last_energy_placed_by_player()`) need a reader audit before removal | engine | **FIXED (2026-10-20)** — reader audit done in the §1.2 order (serialised? iterated order-dependently? projected by display?): `entry_snapshot_last_energy_placed_by_player()` and its sibling `_by_effect()` had ZERO callers and were deleted. `recently_moved_from_zone` is projected by display (`GameStateModal.js:267/629` read the snapshot field), so it stays — its per-movement `String` allocation was already fixed by the compare-before-assign write pattern (EF6). `AbilityQueueEntry.trigger_type`/`player_id` are no longer `String` (typed `AbilityTrigger`/`PlayerId` with real readers: ability-id index, bot observation, debug JSON) — that part of the entry was stale | `ENGINE_AUDIT_FINDINGS.md` §5 |
| **PEP** | Perf gate lacks the two cheap preconditions (no commits since baseline; diff does not touch rules code) | CI | **FIXED (2026-10-20)** — `engine/perf_gate_check.py --baseline <ref>` checks both and exits non-zero with the remedy (conservative rules-path list: `ability/`, `core/game_state/`, `core/card/`, `turn/`, zones, match_runner/link/game_setup, cards data). Verified: `--baseline HEAD` → both PASS; `--baseline HEAD~1` → both FAIL with the landing commits and rules paths listed. Procedure note added to `PERF_ENGINE_COMBINED.md` §1 beside the `total_actions` gate | `ENGINE_AUDIT_FINDINGS.md` §5.5 |
| **PE01–PE20** | Parser↔engine representation comparison (zone lossiness, unknown-value policy, alias→Custom, round-trip fidelity, …). Untriaged into this ledger | pipeline | **TRIAGED (2026-10-20)** — the umbrella is closed by triage into five families (details and evidence limits stay in `PARSER_ENGINE_COMPARISON.md`): **(1) PE01/PE02 zone vocabulary** RESOLVED — `ZoneId` consolidation + `from_source_str` always-Unknown policy + `zone_vocabulary_conversion_test`, and PE19's corpus census found no source/destination vocabulary mismatch. **(2) PE03/PE08/PE10/PE11/PE12 test-oracle claims** RECORDED — PE12's tautological golden hash (`abilities_golden_hash_matches`, literal-vs-literal) is already gone from the tree; only the honest shape check remains, and the smoke/action-coverage limits are documented scope ("do not remove smoke tests"). **(3) PE04/PE05/PE06/PE07 wire path** RESOLVED/RECORDED — PE05's bytecode-vs-JSON oracle now compiles and passes (deep-compare test fixed 2026-10-20; caveat stands: `kind` is serde-skip and was deleted outright this session); PE19 census found no action-vocabulary mismatch, so PE04 is an accepted-input contract discrepancy, not a corpus failure. **(4) PE13 condition negation/gates** PARTIALLY RESOLVED — the double negation is gone (`condition/card.rs` documents "callers own negation"; single outer gate), the cited state fast-path lines have since changed; the per-unit `unit_count` criterion-folding remains a recorded source observation. **(5) PE14–PE20 source-review contract findings** RECORDED — standing observations from the assigned source passes (effect execution, normalization/tooling, wire models, parser entry, corpus ledger, lifecycle LC01–LC12); none demonstrates a current-card gameplay failure, and each requires a corpus-anchored failing test before any semantic change | `PARSER_ENGINE_COMPARISON.md` |
| **NEG** | One `negation` boolean carries **two different meanings**, and the engine implements only one of them. The parser sets it both for a negated *clause* (「…を持つカードが**ない**」 = ¬∃prop) and for a negated *property* (「…を**持たない**…が**ある**」 = ∃¬prop); a third shape (「…を持たない…が**0枚**」 = ¬∃¬prop) needs **both** bits and gets one. `check_card_property` implements only ¬∃prop, so every ∃¬prop card is evaluated with the opposite quantifier. Separately, its negated branch returns `property_cards.is_empty()` and never applies `filter.matches` / `check_original_blade_filter` / `check_original_heart_filter` / `check_heart_type_all_per_card`, so `card_type` / `group_names` / `cost_limit` are silently dropped — the positive path applies all four. **Measured, not inferred** (compiled condition + controlled `revealed_cards`, real fixtures): `PL!-bp6-001-P` 「ブレードハートを持たない『μ's』のメンバーカードがある場合」 returns **false** when a μ's blade-less member AND a μ's member WITH a blade heart are both revealed (must be true); `PL!N-bp5-005-AR` 「コスト15以上の…『虹ヶ咲』のメンバー」 never tests cost or group; `PL!S-bp3-019-L` 「ブレードハートを持たないカードが**0枚**」 returns **false** when every revealed card carries a blade heart (must be true) and **true** when one does not (must be false) — i.e. exactly inverted. The 3 「…を持つカードがない」 cards (`PL!SP-bp2-015/020/021-N`) are right by construction and stay right. `PL!SP-bp2-*`'s own tests do **not** reach this site (they are satisfied through the `yell_occurred` gate / `condition/state.rs`), which is why the inversion went unnoticed | `engine/src/ability/condition/location.rs` `check_card_property`; `parser.py` L5836-5862 (generic clause negation, incl. `"を持たない"`) + `_CARD_PROPERTY_PHRASES` L6619 | **FIXED (2026-10-30)** — `CardProperty::NoBladeHeart` added (wire `"no_blade_heart"`; local to `core/card/condition.rs` because `card_property` crosses the bytecode as an `ArcStr` decoded by `CardProperty::from_str`, so no codegen or schema change). Parser: ONE normalisation pass `_split_property_negation` in `_normalize_parsed_effect` rewrites `location_condition` nodes only — corpus diff is exactly 3 nodes, 2 dropping a spurious `negation` and 1 keeping it (`PL!S-bp3-019-L`). `check_card_property` is now one symmetric predicate: `matching` = `has_prop ∧ full CardFilter`, then `count`/`operator` when stated, then the clause negation. `route_location_condition` sends `NoBladeHeart` to the location path (the count path reads `negation` as property POLARITY, which would double-negate it). `evaluate_location_condition` returns the property verdict directly and re-states the `yell_trigger` gate it would otherwise skip. 15 tests in `card_property_negation_quantifier_test.rs` pin all four shapes on real fixtures, including the `PL!N-bp5-005-AR` cost-15 bound and the empty-reveal vacuity. **All six property predicates now share one vocabulary**: `condition/location.rs`, `util.rs::CardFilter`, `move/handlers.rs::SelectionFilter`, `move/source.rs`, `condition/appearance.rs`, and `condition/compound.rs::any_of_matches` (that last one has no corpus user — the parser never emits `any_of` — but its `_ =>` arm logs and returns `false`, which would turn a future `any_of: ["no_blade_heart"]` into a silent "nothing qualifies"; the arm is spelled out rather than left to the fallback) |
| **NEG-T** | ~~`miracle_wave_when_both_conditions_are_false_the_printed_score_stands` encodes NEG as the expected value~~ | `live_success_no_blade_heart_or_two_excess_hearts_scores_four_test.rs` | **NON-DEFECT (2026-10-30, retracted)** — this entry claimed the test's own fixture put seven copies of a blade-heart card into `revealed_cards`, so 「持たないカードが0枚」 would be satisfied and the score should be 4. **That reading was wrong.** With NEG fixed, the engine now evaluates branch A correctly (proved by the 15 `card_property_negation_quantifier_test` cases) and this test still passes asserting 7 — so the board really does reveal blade-less cards and 7 is the printed-consequence answer. Nothing to change; recorded here because the wrong conclusion was written down and acted on | same file |
| **AAR** | 「エリアすべてに…」 is silently dropped when the node also carries `all_members`. `PL!N-bp4-031-L` NEO SKY, NEO MAP! (ライブ開始時) prints 「自分のステージの**エリアすべてに**『虹ヶ咲』のメンバーがいて、かつそれらのコストの合計が20以上の場合、カードを3枚引き…」. The parse emits ONE node with BOTH markers (`all_areas: true` + `all_members: true`), and both evaluators consult `all_members` first and return, so the `all_areas` block below is unreachable and the clause degrades to "every member currently on the stage is 虹ヶ咲" — which two members with the third area EMPTY satisfy. **Measured on real card data** (compiled condition + controlled stage): two cost-15 虹ヶ咲 members (total 30, clearing the cost leg) with an empty third area → engine `true`, printed `false`. The cost leg is what kept it quiet: with fewer members the total usually falls under 20 on its own, so the missing area check never mattered. The two other cards carrying both markers (`PL!S-bp2-008-*`, `PL!HS-bp1-003-*`) are `appearance_condition`, a third evaluator that DOES gate on `filled_count == 3` before its group test — verified, left alone | `engine/src/ability/condition/group.rs::evaluate_group_condition`; `engine/src/ability/condition/location.rs::evaluate_location_condition` | **FIXED (2026-10-30)** — `group.rs`: the `all_areas` block moved ABOVE the `all_members` shortcut, so when both markers are present the area requirement is authoritative (its per-slot test already subsumes the group/type/exclude filters, so nothing is lost). `location.rs`: new `all_areas_occupied(condition) -> Option<bool>` (occupancy only; `None` = "not asked", `Some(false)` = asked and unmet — callers must not read `None` as failure) used BOTH as a guard on the `all_members` return and to replace the duplicated tail block, so the two call sites cannot drift. Occupancy and the group filter are kept deliberately separate: the printed clause is occupancy ∧ filter, and the helper is reused by a branch that does its own filtering. 4 tests pin it: empty third area → false; three 虹ヶ咲 (15+15+2=32) → true; μ's in one area → false; three 虹ヶ咲 but 2+2+2=6 → false | `stage_all_areas_pl_n_bp4_031_l_test.rs` |
| **PLT** | A **play-time optional cost reduction** is emitted as a passive 常時 aura, so the −2 is never paid for. 「このカードをプレイする際、…してもよい。そうしたとき、このカードのコストはN減る」 parses to `modify_cost` gated by a board-state `location_condition`, and the constant pass applied it whenever that state merely matched. For `PL!N-bp7-011` (ミア・テイラー) the gate is `locations: [discard, deck]` + `shuffle` + `all`, and `evaluate_multi_location_condition` reads that pair as a **union of zones to count in**, so member cards in the *deck* satisfied it — measured: `get_cost_modifier == −2` on an **empty discard**, and still −2 with members sitting in the discard. `PL!-pb2-012-P＋` (南 ことり) is the same shape with a plain `stage` + Printemps count, so it fired whenever two distinct Printemps members were merely *present*, never *waited* — and its own test asserted exactly that −2, i.e. the defect had been written down as the expected value. **The damage was narrower than it looked**: `compute_play_cost` never read `get_cost_modifier`, so the PLAY was charged the printed cost; what was wrong was the **displayed** cost and the **baton-replace** cost. | `engine/src/core/game_state/modifiers.rs` `recalculate_constant_cost_modifiers_with_ids`; `ability/util.rs` `calculate_play_cost_reduction` + `is_play_time_cost`; `turn/phases.rs` `play_time_cost_reduction_hook` | **FIXED (2026-10-31)** — two halves, both closed. **(1) The phantom.** `recalculate_constant_cost_modifiers_with_ids` skips any `modify_cost` whose own text carries 「プレイする際」/「プレイに際し」 (`is_play_time_cost`), because such a change belongs to the *act* of playing, not to the card's constant state; the phantom −2 is gone from both the displayed and the baton-replace cost, and the two previously-`#[ignore]`d assertions in `play_cost_shuffle_discount_pl_n_bp7_011_test.rs` now pass. `pb2_optional_two_distinct_printemps_wait_costs_two_less_pl_pb2_012_p_plus_test.rs` was rewritten: the tests that had encoded the phantom as the expected value now assert `0`, and because "the discount must not apply" becomes **vacuous** once nothing is ever applied, the discriminating cases moved onto the **gate** (`count: 2` + `distinct: card_name` + `『Printemps』` + `location: stage`), which the payment consumes and which is fully testable. `no_board_state_produces_a_phantom_discount` is the regression guard across five boards. **(2) The payment.** The reduction was not merely unreachable but *unearnable*; `turn/phases.rs` now charges for it before the cost is paid. `is_play_time_cost` became the ONE predicate read by BOTH halves, so they cannot disagree about which cards the mechanic owns. A module-scope `PlayTimeReduction` plan has one variant per payment shape: `ShuffleWaitroom` (「控え室のメンバーカードをすべて山札の下に」, `PL!N-bp7-011`) and `WaitStage` (「ステージの…メンバーを2人ウェイトに」, `PL!-pb2-012`). `WaitStage` is a SECOND prompt — `SelectCard` over `stage`, its pool de-duplicated by card name so 「名前の異なる」 is enforced by the OFFERED SET rather than by rejecting an illegal pair afterwards — because which member you wait is a real cost, not a detail the engine may pick. The answer rides in the new `play_time_cost_selection: Option<Vec<usize>>` (stage SLOT indices) and is consumed by `turn/actions/mod.rs` before the generic choice path, resuming `handle_play_member_to_stage`. `play_time_cost_reduction_accepted` is PEEKED rather than taken on the pause re-entry: taking it made the post-selection resume look like a decline. The offer is gated on the payment being AFFORDABLE, so a discount whose cost cannot be paid is never dangled. Detection is exact corpus-wide — only three play-time `modify_cost` effects exist (bp7-011 subtract/discard, pb2-012 subtract/stage, LL-bp7-001 `set` → the pre-existing alt-cost path) — and requires 「そうしたとき」 in the effect text, so a board-state-gated play-time reduction is never mistaken for a payment. `pb2_play_time_wait_payment_pl_pb2_012_test.rs` (10 tests) measures the ENERGY ACTUALLY PAID: 11 refused without the discount, 11 paid after two waits, 13 paid when declined, and the prompt offers only eligible slots. `PL!N-bp7-011` remains pinned green by `playing_the_card_charges_the_printed_thirteen`. | `play_cost_shuffle_discount_pl_n_bp7_011_test.rs`, `pb2_optional_two_distinct_printemps_wait_costs_two_less_pl_pb2_012_p_plus_test.rs`, `pb2_play_time_wait_payment_pl_pb2_012_test.rs` |

| **PUZ** | A 「…N枚につき」 clause that counts **yell-revealed cards** resolves to a zone the printed text never names, because the parser's counter normaliser picks the zone from `card_type` alone and the engine has no per-unit zone for reveals. `_normalize_wire_enums` rewrites the raw counter 「枚」 to `under_member` **whenever `card_type == "member_card"`** (`parser.py` L15452), without consulting the zone the clause actually names; and `per_unit_zone()` maps no string to `Zone::RevealedCards` — the enum variant exists (`core/types.rs:784`) but `zone_cards` returns `&[]` for it because reveals live on `GameState`, not `Player`. The zone actually consulted is `location.or(per_unit_type)` (`score.rs::per_unit_matching_count`), so a *correct* `location` silently masks a wrong label, but a **missing** `location` does not. Measured over the whole corpus (every `per_unit` node whose text contains 公開): four abilities share the identical phrase 「エールにより公開された自分のカードの中…N枚につき」 and land on **three different zones**, none of them revealed cards — `PL!-pb2-004-PP` ab#2 `card`→Hand, `PL!S-sd1-001-SD` `card`→Hand, `PL!-pb2-039-L` `member`→Stage, `PL!SP-pb2-008-PP` `under_member`→UnderMember. Severity is not uniform: `PL!SP-pb2-008-PP`'s cap (`max_repeats: 2`) is genuinely enforced, so it merely counts the wrong cards (under-member stacks instead of reveals) — which is why its test passed and why that test's own header comment (`live_success_per_under_member_live_total_score_cap_test.rs` L54-56) states the UnderMember zone as if it were intended. `PL!S-sd1-001-SD` counts live cards in the **hand** (capped at 3), usually over-granting. `PL!-pb2-004-PP` ab#2 is **completely dead**: `execute_perform_yell`'s per-unit branch sums `selection.moved_cards` and ignores `per_unit_type` entirely, and this effect has no `per_unit_source`, so nothing has moved and the count is 0 — 「1枚追加でエールを行う」 never fires. `PL!-pb2-039-L` is worse still: its text is a **union** (「自分のステージのメンバー**と**エールにより公開された…メンバー1人につき」) that the single-zone wire shape cannot express at all. Two sibling nodes are saved only by the masking rule and are correct today: `PL!-pb2-004-PP` ab#1 and `PL!S-bp3-016-N` both carry `location: success_live_zone` over a wrong `per_unit_type`, pinned by `pb2_mus_score_cards_per_blade_pl_pb2_004_pp_test.rs`. **Not a one-line fix**: `Player` carries no index, so filtering `gs.revealed_cards` by `revealed_card_meta.owner` needs plumbing, and `resolve_per_unit_count` takes `&Player` (7 call sites). Deliberately left OPEN for a design decision rather than patched mid-pass | `parser.py::_normalize_wire_enums`; `ability/util.rs::per_unit_zone`; `ability/effects/score.rs::per_unit_matching_count`; `ability/effects/reyell.rs::execute_perform_yell` | **FIXED (2026-10-31)** — option (b), contained to the three sites that need it. `util::revealed_cards_for_seat` is now the single owner-filtering policy for reveals (fail-open on an unrecorded owner, because fixtures and legacy paths fill `revealed_cards` directly, and dropping those would zero every count rather than fail loudly); `ConditionContext::revealed_cards_scoped_to` delegates to it instead of keeping its own copy. `util::revealed_cards_of(gs, target)` is the effect-side entry point. Each site branches on `per_unit_type == "revealed_cards"` BEFORE delegating to the zone machinery, because `per_unit_zone`'s `None` is read as "count 1" — falling through would be worse than the bug: `score.rs::per_unit_matching_count` (new `revealed: &[i16]` param, resolved by the caller because the per-card branch holds a MUTABLE borrow of the `GameState`), `resource.rs::calculate_gain_multiplier`, and `reyell.rs::execute_perform_yell`, whose per-unit branch now picks its pool from `per_unit_source` — `previous_moved_cards` sums the moved cards, anything else counts reveals (only two `perform_yell` per-unit nodes exist in the corpus, so the discriminator is exact). Parser: `_normalize_wire_enums` emits `revealed_cards` for a 「枚」 counter whose own clause text carries 「公開された」, and only then; corpus diff is exactly 3 nodes (`PL!-pb2-004-PP` ab#2, `PL!SP-pb2-008-PP`, `PL!S-sd1-001-SD`), with all 5 legitimate `under_member` nodes and both `location`-masked nodes untouched. Tests: 10 in `live_success_per_revealed_card_live_total_score_cap_test.rs` (renamed from `…per_under_member…`; fixtures moved off the under-member stacks onto the reveal buffer, plus `cards_stacked_under_a_member_are_not_counted` and `the_opponents_reveals_are_not_counted`), 7 in `pb2_revealed_score_cards_extra_yell_pl_pb2_004_pp_test.rs` (differential deck-shrink that never hard-codes the blade count), 6 in `yell_revealed_live_per_card_heart02_pl_s_sd1_001_test.rs` (including `lives_in_hand_are_not_counted`). Suite: 4519 pass, 0 failed, 0 ignored. **The two sub-items are ALSO fixed (2026-10-31)**, in the same pass. (i) `PL!-pb2-039-L`'s UNION clause: the wire gained `per_unit_type: stage_and_revealed_cards`, and `score.rs::per_unit_matching_count` counts the stage (minus `-1` placeholders) plus the reveal buffer as one pool, so the filter's `distinct: card_name` keeps one unit per name ACROSS both halves — which is what 「名前の異なる…1人につき」 asks for. The rule lives in `_normalize_wire_enums` AFTER the alias pass, deliberately: the raw 「人」 spelling is only rewritten to `member` by that pass, and checking first meant the rule never fired (measured: 0 nodes, then 1). Corpus diff: exactly 1 node. NOTE this card still does not score — it has a SEPARATE, already-documented defect where the `self_target` recipient list comes out empty (`pb2_live_success_plus_one_per_distinct_mus_member_pl_pb2_039_l_test.rs` records three measured candidate fixes, none committed). The count is now right; the recipient is still wrong. (ii) The missing `card_type`: 「…の中(に\|の)ライブカード」 is now extracted to `card_type: live_card` by a targeted regex, giving exactly 3 leaf nodes (`PL!-bp3-022-SECL` modify_score, `PL!S-cl1-012-CL` select, `PL!S-sd1-001-SD` gain_resource). A bare `"ライブカード" in per_text` would have been wrong — 12 of the 16 per-unit clauses containing that string have it inside the ZONE name 「成功ライブカード置き場」 — and the `clause.count("につき") == 1` guard keeps the rule off SEQUENCE WRAPPERS: `PL!-bp3-022-SECL`'s outer node carries both clauses, matches the regex, but its counter belongs to the FIRST clause, so stamping `live_card` there would have filtered stage MEMBERS by live-card and zeroed the reveal count (measured: it did, before the guard). 2 new tests in `yell_revealed_live_per_card_heart02_pl_s_sd1_001_test.rs` pin the qualifier (`a_revealed_member_card_is_not_counted`, `a_mixed_reveal_counts_only_the_live_cards`) | `live_success_per_revealed_card_live_total_score_cap_test.rs`, `pb2_revealed_score_cards_extra_yell_pl_pb2_004_pp_test.rs`, `yell_revealed_live_per_card_heart02_pl_s_sd1_001_test.rs` |

| **RVS** | A 公開 (reveal) had **two doors**, and the busiest one did neither job. Every reveal path except the yell pushed its cards through `push_revealed_card` and then hand-wrote its own `[[log_reveal_*]]` rule-log line (`look.rs` ×3 formats, `choice/mod.rs`, `choice/select_card.rs` ×2, `cost/handlers.rs`); the **yell** — the most common reveal in the game, fired once per live by both players — pushed with `source: None` and wrote **no log line at all** (`turn/phases.rs`). Consequences, both real: (1) *source* — `RevealedCardDisplay.source_card_id` / `source_card_name` are what the UI reads to say what caused a reveal, and for a yell they were always empty, even though the performed live is sitting right there in `live_card_zone` and is the thing that causes the yell; (2) *showing* — the rule log, which is where a reveal is made visible, had no entry, so a yell was invisible to anything reading the log while an ability reveal of one card was logged in full. A third, latent risk: with five hand-rolled log formats and nine call sites, a new reveal path could record without showing or show without a source, and nothing enforced either. `is_private` was hard-coded `false` at every site (correct — a 公開 is public — but not stated anywhere as a rule) | `engine/src/turn/phases.rs` yell loop; `engine/src/core/game_state/mod.rs::push_revealed_card` | **FIXED (2026-10-31)** — `GameState::reveal_cards(cards, source, owner, kind, note)` is now the single door for a 公開: it pushes every card with its meta **and** writes one canonical `[[log_reveal:type=…,source=…]]` line, so a reveal cannot be recorded without being shown nor shown without a source. The yell path now passes the performed live as `source` (captured from `performer.live_card_zone.cards` while that borrow is live) and the `re_yell` path goes through the same door with `RevealType::ReYell`. Three tests drive a REAL live performance with abilityless cards (`rules/phases/yell_reveal_source_and_log_test.rs`): `the_yell_reveal_is_attributed_to_the_performed_live` (source = the live, type = Yell, owner = the performer, `is_private == false`), `the_yell_reveal_appears_in_the_rule_log`, and `every_revealed_card_has_a_meta_entry` (the two arrays are read as parallel arrays, so a length mismatch would re-attribute every card after the gap). **Not converted, deliberately**: the other five call sites already carry a source and already log, so they are working; folding their bespoke formats into the one door is a follow-up that should ride a golden diff of the log text, not a mid-pass rewrite | this row |

| **DZ1** | `during_live` matched its zone names by raw string, so the `success_live_zone` spelling skipped the zone scan and the condition **passed vacuously**. `Zone::from_str` accepts both `success_live_zone` and `success_live_card_zone` (and `to_str` emits the SHORT one), but `condition/state.rs`'s `during_live` arm compared `z == "success_live_card_zone" \|\| z == "live_card_zone"`. With the short spelling the whole `if` was skipped and the arm fell through to `true` at the bottom — so a 「ライブ中」 condition naming the success zone was satisfied without reading a single card. Latent, not live: the four corpus nodes with `temporal: "during_live"` (`PL!N-pb1-007-*`, `PL!S-bp6-010-N`, `PL!N-pb1-038-L`, `PL!N-pb1-039-L`) all use the long spelling, so 0 victims | `engine/src/ability/condition/state.rs` `evaluate_temporal_condition`, `"during_live" \| "this_live"` arm | **FIXED (2026-11-02)** — both the gate and the per-zone card lookup now go through `Zone::from_str`, so the two spellings reach the same zone. The fall-through was closed at the same time: a `during_live` that NAMES a zone this arm cannot scan (anything but the two live zones) now returns `false` with a `[DURING_LIVE] named zone(s) … are not scannable` debug line instead of passing without reading anything. Zero behaviour change on the current corpus — and the empty-zone case still passes on the phase gate alone, which is correct: 「ライブ中」 with no zone constraint is just the phase |  |
| **DZ2** | 「好きな順番でデッキの下に置く」 never asked for the order when the cards came from the 控え室. `maybe_prompt_deck_order` was only called from `handlers.rs`'s `if zone_enum == Some(Zone::Hand)` guard, so a `source: "discard"` multi-pick fell through to the plain `move_cards` arm: the cards landed in selection order and no `SelectTarget { target: "order" }` was ever raised. `[ORDER_CHECK]` never printed for the move at all. Live on `PL!S-bp7-007-P` 国木田花丸 (3枚まで, `any_order`), `PL!S-bp7-019-L` 夏、終わらないで。, `PL!N-bp3-010-R` 三船栞子 and `PL!N-bp4-002-R` — the last two only looked right because the test's pick order happened to equal the intended placement order | `engine/src/ability/effects/move/handlers.rs` `handle_zone_selection` | **FIXED (2026-11-02)** — the guard is now `matches!(zone_enum, Some(Zone::Hand) \| Some(Zone::Discard))`. The hand path still sorts its indices high-to-low (it removes by index) and lets `maybe_prompt_deck_order` reverse the pool back; the 控え室 path keeps the order the player just saw. Pinned by `hanamaru_…::the_placed_cards_go_under_the_deck_in_the_chosen_order` (answers the order prompt with the SECOND candidate, so "honoured the choice" and "kept the selection order" produce different decks), `aqours_bottom_pl_s_bp7_019_l_test` and `dia_then_azuna_share_opponent_waitroom_and_honour_the_chosen_order` |  |
| **DZ3** | The deck-order prompt placed the cards on **top** of the deck whatever the destination was. `maybe_prompt_deck_order` and the looked-at finaliser both stamped `LookAndSelectStep::Finalize { destination: Zone::Deck }` — hardcoded — and `handle_order_selection` inserts at index 0 for `deck`. So 「好きな順番でデッキの**下**に置く」 asked the player for the sequence and then put the group on top, the exact opposite of the printed text. The prompt count was right, which is why no test noticed: they asserted membership (`deck.contains`), not position | `engine/src/ability/effects/move/mod.rs`, `effects/move/handlers.rs`, `ability/choice/target.rs` | **FIXED (2026-11-02)** — the `Finalize` step now carries the REAL destination, `handle_order_selection` accepts `deck`/`deck_top`/`deck_bottom`, and `LookAndSelectStep::Order` gained `to_bottom` so the continuation prompt cannot lose it (re-deriving it is impossible once the step has been replaced). Convention in both slots: the player names the group top-to-bottom, so `ordered[0]` sits closest to the existing deck — front-insert for the top, append in order for the bottom. `cl1_010_each_leg_takes_only_its_own_icon` now asserts the three picked lives occupy the LAST three deck slots, not merely that they are somewhere in it |  |
| **DM1** | Deferral markers (`KNOWN GAP`, `deliberately not asserted`, `harness-limited`) inside green tests. 12 blocks across 6 files, all presented as known engine defects | `engine/tests` | **NON-DEFECT (2026-11-02) — every one was the test's own fault.** Re-examined all 12: a メンバー staged where the condition asked for a `live_card`; a 『KALEIDOSCORE』 cost paid with a `CatChu!` card; `select_option(0)` on a `conditional_optional` prompt (which is **Skip**) followed by assertions about the consequences of declining; and two 付録 A errors (「BiBi is an Aqours unit」, 「みらくらぱーく！ is a μ's unit」 — BiBi is μ's, みらくらぱーく！ is 蓮ノ空). Rewritten as behavioural tests: kanon one-per-group (Pay + three per-group selections + the deck-bottom order), the μ's success-zone draw (a real live card, plus separate type-filter and group-filter negatives), the 付録 A group vocabulary (20 unit names + 5 group names + both spellings of みらくらぱーく！/Edel Note), niko's mass activation (2 activated → draw 2; Pay-then-wake-nobody → draw 0), hanamaru's 「好きな順番で」 order prompt. `cards/test_inventory.py --check` now fails on those phrases in any comment (`DEFERRAL_BASELINE.json` = `{}`), and `WRITING_TESTS.md` §16 — which taught the pattern — was rewritten | `engine/tests/WRITING_TESTS.md` §16; `cards/test_inventory.py` |

| **PUA** | The `per_unit_type` wire alias maps the bare counter 「つ」 to **`paid_energy`**, so 「余剰ハートの{heart02}2つにつき」 counted the energy paid for the ability's cost instead of surplus hearts. The same ability's printed cap 「この能力ではスコアは＋3までしか増えない」 had also landed on the surplus-**loss** leg, because the cap is parsed from whichever leg's sub-text carries the trailing sentence — and the loss leg is last. Measured on `PL!N-bp8-029-L`: with 6 surplus heart02 and no energy paid, the score delta was **0** (counter read 0) and `max_repeats: 3` sat on the `gain_resource` node where `capped_units` never sees it. | `cards/ability_extraction/parser.py` `_WIRE_ENUM_ALIASES`; `engine/src/ability/effects/score.rs` | **FIXED (2026-11-12)** — `_fix_surplus_heart_per_unit` retypes any `paid_energy` counter whose per-clause names 余剰ハート to `surplus_heart`; `_fix_score_increase_cap` moves `max_repeats` onto the `modify_score` leg; `surplus_heart_count_for` reads `PerformanceSnapshot::surplus_hearts` (the per-colour source `count_surplus_heart` already used) so the score is computed before the loss zeroes the counters. Pinned by 5 tests in `ver109_bp08_test.rs` §21 (1-per-2, cap at 3, all surplus lost afterwards, other colours ignored, no surplus → no score). | `docs/BP08_STATUS.md` §2.1b |
| **CNS** | A 常時 printed as 「コスト＋2し、heart01 とブレードを得る」 lives entirely inside a **nested `sequential`**, and neither constant pass descended into it: `recalculate_constants` and `recalculate_constant_cost_modifiers_with_ids` each only inspected root-level effects. `PL!-bp8-009-P` 矢澤にこ therefore had **no aura at all** — cost modifier 0, blade 0, heart 0 with five distinct-cost cards stacked under her. The same card also read 「コストの異なる」 as a plain card tally, so three cards sharing one cost counted as three units. | `engine/src/core/game_state/modifiers.rs`; `engine/src/ability/util/hearts.rs` | **FIXED (2026-11-12)** — both passes share `collect_constant_sequential_leaves` and walk nested wrappers; `constant_per_unit_units` gained a `distinct_cost` branch backed by `distinct_cost_units` (distinct **effective** costs, host-scoped, members only). Pinned by 5 tests in `ver109_bp08_test.rs` §23. | `docs/BP08_STATUS.md` §2.1b |
| **CKP** | `_per_unit_count_type` assigned `per_unit_type: "cost"` for 「コスト5につき」 and then ran a bare-keyword fallback that overwrote it with `"member"` because the same clause contains 「メンバー」. `PL!HS-bp8-002-P` 村野さやか's aura counted stage members instead of dividing her own cost by 5 — measured: 0 blades at cost 11 with an empty board, 1 blade with any number of stage members. | `cards/ability_extraction/parser.py` `_per_unit_count_type`; `engine/src/ability/util/hearts.rs` | **FIXED (2026-11-12)** — the explicit `コストNにつき` branch now owns the field and the keyword loop is a fallback that only runs when no explicit pattern matched; `constant_per_unit_units` takes `host_cost` from `constant_host_cost` (base + modifier, floored, set-overrides honoured). Pinned by 4 tests in `ver109_bp08_test.rs` §19. | `docs/BP08_STATUS.md` §2.1b |
| **ANW** | Three separate drops on `PL!HS-bp8-020-L` アイシイ. (1) The anaphora 「これによりウェイトにしたメンバーは、次のターンのアクティブフェイズにアクティブしない」 was materialised as a **second `change_state`** (count 1) followed by the restriction — so the engine waited and locked a *third* member that the cost never touched, while the two members the cost actually waited stayed free. (2) The 「『DOLLCHESTRA』のメンバー1人のコストを＋5」 leg carried no `target` (the clause prints no 「自分の」), and `_insert_implicit_single_member_cost_pick` requires `target == "self"`, so the +5 applied to **every** DOLLCHESTRA member on stage. (3) The wait cost 「メンバー2人をウェイトにしてもよい」 was treated as a ceiling (`candidates.len() <= count`), so **one** active member could pay a printed exact count of two. | `cards/ability_extraction/parser.py`; `engine/src/ability/effects/restriction.rs`; `engine/src/ability/cost/handlers.rs` | **FIXED (2026-11-12)** — `_fix_cost_waited_delayed_restriction` collapses the wrapper to one `restriction` with `anaphora: "cost_waited"`, which `execute_restriction` keys on `last_cost_waited_members` (ahead of `changed_state_members`, which is now empty); `_fix_single_member_cost_pick_without_target` fills the implied target and re-runs the pick insertion; both payment paths reject an under-count for exact costs and resolve an unpayable optional cost as a DECLINE rather than running the effect for free. 7 tests in `ver109_bp08_test.rs` §24. | `docs/BP08_STATUS.md` §2.1b |
| **MHS** | The superlative in 「自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを持つメンバーは…を得る」 was dropped entirely: the encoding was `all: true` + `target: "both"`, which `handle_both_targets` executes once per side over **every** matching member. `PL!N-bp8-031-L` Eutopia granted 「常時 ライブの合計スコア＋１」 to the whole board. | `cards/ability_extraction/parser.py` `_check_ability_gain_from_text`; `engine/src/ability/effects/ability_ops.rs`, `effects/target.rs`, `condition/comparison.rs` | **FIXED (2026-11-12)** — the parser emits `picker: "most_hearts"` (the effect's existing free-form picker field — no new wire type, no decoder regeneration); `ConditionContext::most_hearts_recipients` returns the unique member with strictly more hearts than every other member across both stages; `handle_both_targets` returns early for that picker so the combined search space is not executed twice. 4 tests in `ver109_bp08_test.rs` §20, including the tie case and the one-member scope. | `docs/BP08_STATUS.md` §2.1b |

| **MVF** | A 「それらの中に…がある場合」 clause that filters the just-milled cards by a **property** and a **cost bound** reached an evaluator that implements neither. `PL!N-bp8-030-L` Stay prints 「自分のデッキの上からカードを5枚控え室に置く。それらの中にコスト9以上のブレードハートを持たない『虹ヶ咲』のメンバーカードがある場合、このカードのスコアを＋１する」. Three separate drops: (1) the condition was a `comparison_condition` — a cost **total** over a zone, not an existence test over the moved set — with **no** `source: preceding_moved`; (2) `route_location_condition` sent every `NoBladeHeart` condition to `evaluate_location_condition`, which has no moved-source path at all, so it returned false unconditionally; (3) `resolve_moved_cards_source` recognised only `CardProperty::HasBladeHeart` and ignored `cost_limit`, so even on the count path 「ブレードハートを持たない」 and 「コスト9以上」 rejected nothing. Measured: a qualifying cost-9 虹ヶ咲 member with no blade heart among the five scored **0**; the same board with a cost-2 member also scored 0 (right answer, wrong reason). | `cards/ability_extraction/parser.py` `_walk_propagate_sequential_links`; `engine/src/ability/condition/mod.rs` `route_location_condition`; `condition/movement.rs` `resolve_moved_cards_source`; `condition/card_count.rs` `get_group_card_count` | **FIXED (2026-11-12)** — the link pass converts this shape to `card_count_condition` (count 1, `>=`) over `preceding_moved` and normalises `has_blade_heart` + `negation` to `no_blade_heart`; the routing exception is scoped to non-moved sources; the moved-set filter applies `NoBladeHeart` and the cost bound; the `group_condition` moved branch now counts through `matching_card_ids` so it cannot drift the same way. 5 tests in `ver109_bp08_test.rs` §25, including the 「sixth card」 case that separates "moved set" from "zone scan". | `docs/BP08_STATUS.md` §2.1b |
| **BHI** | A **blade-heart icon** in a counting clause lost its filter entirely, in two places at once. `PL!-bp8-022-L` Hello,星を数えて prints 「エールにより公開された自分のカードの中に{{blade_heart05.png\|b_heart05}}を持つカードが5枚以上ある場合、このカードのスコアを＋１する」. The parser recognised the blade-heart icon only for the **orange** heart (`if "{{blade_heart08.png" in text`), so `b_heart05` fell through: `_enrich_card_count_condition` emitted `heart_source: "blade"` (from `_infer_heart_source` seeing ブレードハート… except it did not even see that — the icon carries no ブレードハート text) and **no** `heart_colors` at all, i.e. a bare 「5枚以上」 over the whole reveal buffer. The second drop would have undone the first: `_fix_leaked_condition_heart_colors` strips `heart_colors` from any condition whose text lacks `{{heart_`, and its exemption named `{{blade_heart08.png` alone. The engine had a matching hole — the revealed-cards blade branch required the colour to be **Orange**, and everything else fell into `count_filtered`, whose `card_matches_heart_colors` reads `base_heart`, not `blade_heart`; `b_heart05` parses to `Heart05`, so even a correct filter would have counted printed BASE heart05 cards. Measured on the pre-fix build: **five revealed cards with no blue blade heart at all scored ＋１** (`left: 1, right: 0`). | `cards/ability_extraction/parser.py` `_enrich_card_count_condition` + `_fix_leaked_condition_heart_colors`; `engine/src/ability/condition/card_count.rs` (revealed-cards branch); `engine/src/ability/util.rs` `card_holds_blade_heart_color` | **FIXED (2026-11-12)** — the icon rule is general (`re.search(r"\{\{blade_heart0(\d)\.png\|b_heart0(\d)\}\}を持つ")`, still narrow to the 「…を持つ」 shape so `set_blade_type` lists cannot reach it), the stripper exempts any blade-heart icon, and the engine branch now handles every blade colour through one predicate. `card_has_orange_blade_heart` is a thin wrapper over it, so the printed and granted cases cannot drift. 5 tests in `ver109_bp08_test.rs` §26. **Not** a defect on `PL!N-bp8-010-P` — that card's encoding was already correct and only lacked coverage (see §26's 4 三船栞子 tests, which pass before and after). | `docs/BP08_STATUS.md` §2.1b |
| **NPU** | `PL!N-bp8-025-L` 虹色Passions！ — 「自分のステージにいるエネルギーカードが下にある『虹ヶ咲』のメンバー1人につき、カードを1枚引く」. The UNIT is a **member that holds an energy card under it** — not a member, and not an energy card. It parsed as `per_unit_type: "member"` **plus** `card_type: "energy_card"`, and both halves were wrong in opposite directions: `member` counts every staged member and ignores the stack, while `card_type` is read by the draw path as a filter on the cards **being drawn**, so the effect would have drawn only energy cards. A second, independent drop surfaced only once the unit existed: `group_names` never reached the multiplier, so a Liella! member with an energy under it still drew a card (measured `left: 1, right: 0`). | `cards/ability_extraction/parser.py` `_fix_member_with_energy_under_per_unit`; `engine/src/ability/util.rs` `calculate_per_unit_multiplier`; `engine/src/ability/effects/deck.rs` call site | **FIXED (2026-11-12)** — new `per_unit_type: "member_with_energy_under"` walks `stage.under_cards` by stage slot and admits a slot only when something under it `is_energy()`; the parser retypes the clause and **drops** the `card_type` (it was the unit's filter, never the drawn card's); the multiplier now takes `card_db` and `group_names`, and applies the group to this unit only — the bare `member` arm is left alone because 29 other cards rely on their group being filtered elsewhere. 6 tests in `ver109_bp08_test.rs` §28, including the empty-stack and member-card-under cases that separate "has something under it" from "holds an ENERGY card". | `docs/BP08_STATUS.md` §2.1b |
| **OSO** | The whole optional offer 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」 was **absent** from two ver.1.09 BP08 ability groups. `PL!-bp8-002-P / -R` 絢瀬絵里 and `PL!-bp8-005-P / -P＋ / -R＋ / -SEC` 星空 凛 ab#0 encoded only the consequence, so the opponent wait / heart03 live recovery plus hand discard fired for free and the self-card never reached the deck bottom. `extract_card_abilities.py --validate-only`, `refresh.py --check` and `pipeline_report.py` were all clean while the printed clause was missing — a known-action vocabulary check cannot see a dropped branch. | `cards/ability_extraction/parser.py` structural rules; `cards/abilities.json`; `engine/src/ability/abilities_gen.rs`; `engine/tests/test_modules/rules/ver109_bp08_test.rs` §§38–39 | **FIXED (2026-11-13)** — new narrow `_try_self_to_deck_bottom_optional` matches `_SELF_TO_DECK_BOTTOM_OFFER_RE`, splits the offer with `_split_optional_offer`, and emits `conditional_on_optional` where the optional leg is `move_cards { source: discard, destination: deck_bottom, self_cost: true }` and `_on_accept` repeats that paid move before the parsed consequence. Registered before `_try_discard_hand_recover_self_optional` in `_STRUCTURAL_EFFECT_RULES`. Corpus diff is exactly the two ability groups / six prints. Six tests pin pay, decline, the 4-heart bound, the heart03 filter, and the mandatory hand discard; full suite 4722 passed. | `docs/BP08_STATUS.md` §2.1e |
| **OZC** | Optional costs sourced from the 控え室 had **two** engine holes. `gate_optional_stage_cost` admitted only `Zone::Stage`, so `PL!-bp8-014-N` 星空 凛's 「控え室の…メンバーカード2枚を好きな順番でデッキの下に置いてもよい：カードを1枚引く」 never offered pay/skip. Once the gate was widened, the accept path still ran only stage and energy moves: answering “pay” left both members in the waitroom while the gated draw fired. Older Q164 / Rina tests concealed the shape by assuming the printed optional cost was forced. | `engine/src/ability/cost/handlers.rs`; `engine/tests/test_modules/rules/ver109_bp08_test.rs` §41; Q164 and Rina parser-e2e tests | **FIXED (2026-11-13)** — `gate_optional_zone_cost` now accepts `Zone::Stage` and `Zone::Discard`, counts candidates through `cost.filter_subset()`, and traces `[OPT_ZONE_COST_GATE] zone=Discard count=2 matching=2 source=discard dest=Some("deck_bottom")`. `handle_optional_cost_payment` gained `from_discard` and calls `accept_optional_move_cost`, so acceptance moves the cards and raises the existing `order` prompt for 「好きな順番で」. Four §41 tests pin gate, pay, decline and the bladeless μ's filter. Six legacy forced-payment tests were rewritten as strict gate+order chains; unexpected prompts now panic. Four drain loops were removed and the baseline regenerated to 289 files / 649 sites. Full suite 4722 passed; all freshness/ratchet gates clean. | `docs/BP08_STATUS.md` §2.1e; DZ2 and DZ3 above |
| **DCV** | Mandatory costs sourced from the 控え室 were **not validated up front**. `validate_leaf_cost_for` whitelisted `Hand`, `Stage`, `Waitroom` and `Energy` but omitted `Discard`, so `try_activate_ability` returned `Ok(())` for an unpayable exact discard cost and the refusal happened later inside the resolver, invisible to callers. A legacy `LL-bp3-001-R+` joint-cost test asserted that silent success as its expected value. | `engine/src/ability/cost/handlers.rs`; `engine/tests/test_modules/effects/conditional/joint/joint_six_discard_mixed_name_cost_test.rs` | **FIXED (2026-11-15)** — `Zone::Discard` added to the validated source whitelist, with permanent `[COST_VALIDATE]` tracing. The legacy test now calls `try_activate_ability(...).expect_err(...)` and asserts the error names `discard` and `need 6`. Full suite 4753 passed. | `docs/BP08_STATUS.md` §2.1f |
| **W10L** | All four remaining 蓮ノ空 lives had printed clauses that were **absent or mis-encoded**, not merely untested. 017-L lost its whole 「このカードを手札に戻し、手札を1枚控え室に置く」 first half; 018-L's エール公開 card AREA move became `position_change` over `revealed_cards` (an evaluator that ignores `location`, so any position change scored); 021-L's optional return was missing, its deploy was `hand → hand`, the same-cost bound had no wire field and 「登場能力は発動しない」 had no representation; 022-L ab#0's opponent draw became a meaningless `comparison_condition`. All vocabulary/freshness gates were clean. | `cards/ability_extraction/parser.py`; `engine/src/core/card/effect.rs`; `engine/src/ability/effects/move/mod.rs`; `engine/src/ability/condition/movement.rs`; `ver109_bp08_test.rs` §§50–53 | **FIXED (2026-11-15)** — four narrow handlers anchored to the printed clauses, registered narrowest-first; new `suppress_debut_ability` `Option<bool>` wire field plus a `fire_debut_side_effects` branch; new `evaluate_revealed_card_moved` combining the four reveal buffers and requiring an own `effect_only` cross-zone `MovementEvent` in the current batch. Regeneration changed **exactly 4 of 1093** ability records; `EffectFilter: 161 fields` and every key recognised by the decoder. 14 behavioural tests pin the positive and negative paths. | `docs/BP08_STATUS.md` §2.1f |
| **CMC** | A choice-delayed move never upgraded its 「…したとき」 flag. `execute_move_cards` records `last_move_moved_any = Some(false)` when it raises a selection prompt (its `taken` list is still empty); the commit happens later in `execute_selected_cards_from_zone`, which never updated the flag. 017-L's hand→控え室 move really moved a card, yet the payoff `sequential` still saw `Some(false)` and `gate_sequential_consequence` skipped its `ModifyScore` leg. Measured trace: `[SEQUENCE] … action=modify_score skipped: preceding move moved no cards` immediately after `[MOVE_COMMITTED] … from hand to the waiting room`. | `engine/src/ability/effects/move/handlers.rs`; `engine/src/ability/compound/consequence.rs`; `ver109_bp08_test.rs` §50 | **FIXED (2026-11-15)** — the choice-commit path upgrades `carried.last_move_moved_any` to `Some(true)` (with `[MOVE_CHOICE_COMMIT]` tracing) only when cards actually moved; rejections and further prompts keep their existing no-move verdict. Shared fix, not a card special case. Full suite 4753 passed with the score payoff asserted at exactly +1. | `docs/BP08_STATUS.md` §2.1f |
| **W11P** | Six of the last twelve unpinned BP08 print groups were **mis-encoded while every freshness gate was clean**. 瑠璃乃 ab#1's 「その差」 was the success-pile difference instead of the hand shortfall; 花陽 017-N's fused `look_action` moved the five **looked-at** cards to the deck bottom (leaving the select an empty pool) instead of the revealed cost card; せつ菜 007-P's 「自分のステージにいる」 became a `location` that overrode the printed `member_with_energy_under` unit; 姫芽 006-P's 「以下から1つを選ぶ」 merged both options into one `look_and_select` with a stray `heart_colors`; 璃奈 009-P ab#1 collapsed two legs into one and left the optional deck-bottom cost with **no `count`** (so accepting it milled 0 cards and the 「これにより…」 gate could never open); SUNNY DAY SONG's 「そのメンバーと名前の異なる」 was `distinct: card_name`, which deduped the **opponent** and left the blades on the opponent's side. | `cards/ability_extraction/parser.py`; `ver109_bp08_wave11_test.rs` | **FIXED (2026-11-17)** — six narrow handlers anchored to the exact printed clauses (`_fix_bp8_hand_shortfall_blades`, `_fix_bp8_reveal_to_bottom_then_look`, `_fix_bp8_energy_under_gain_not_location`, `_fix_bp8_hime_two_options`, `_fix_bp8_rina_live_start_two_legs`, `_fix_bp8_sunny_day_different_name`), each reusing an existing wire shape. Regeneration changed **exactly 6 of 1093** ability records (13 print numbers, all art/rarity variants). 19 behavioural tests, including both directions of every printed bound. | `docs/BP08_STATUS.md` §2.1g |
| **W11R** | A **self-referential reveal cost** was unpayable and was charged too late. 「このカードを手札から公開する」 encodes as `ActionType::Reveal` + `self_cost: true` with no explicit `count`; the reveal-cost handler only ran the generic hand filter (type/group/cost), found no candidate for the printed clause, and aborted the whole ability with `No cards to reveal`. Even with that fixed, hand activation had already moved the card to the 控え室 before cost resolution, because the deferral predicate `cost_has_hand_self_move` only recognised `MoveCards`. | `engine/src/ability/cost/handlers.rs`; `engine/src/turn/actions/mod.rs`; `PL!N-bp8-008-P` | **FIXED (2026-11-17)** — the reveal handler resolves `gs.current_ability_source_card_id()` when `self_cost` is set and forces `count = 1`; `cost_has_hand_self_move` became `cost_has_hand_self_action` and covers `ActionType::Reveal`. Test `emma_bp8_008_start_reveals_self_and_waits_a_cost_two_opponent` asserts the card reaches the deck bottom **and** the cost≤2 opponent member is waited. | `docs/BP08_STATUS.md` §2.1g |
| **W11E** | Two shared resolution gaps behind the same clause family. (a) An **optional deck-bottom cost** was offered but never executed: `gate_optional_zone_cost` accepted `Stage` and `Discard` only, so 「デッキの一番下のカードを控え室に置いてもよい」 asked, then moved nothing — and with no `count` on the parsed cost the move was a zero-card no-op even when routed. (b) **`member_with_energy_under` was draw-only**: the gain-resource path had no multiplier arm, so the heart count fell through to a plain stage tally, and no recipient filter, so the single heart landed on whichever group member was first on stage. | `engine/src/ability/cost/handlers.rs`; `engine/src/ability/effects/resource.rs`; `PL!N-bp8-009-P` ab#1, `PL!N-bp8-007-P` | **FIXED (2026-11-17)** — `Zone::DeckBottom` added to the optional-cost gate with `[OPT_ZONE_COST_GATE]` tracing, and the parser stamps `cost["count"] = 1`; the gain path gained the `member_with_energy_under` multiplier arm plus a stage-slot/`under_cards` recipient filter. Pinned by `rina_bp8_009_live_start_moves_the_live_card_then_a_discard_live` (+ negative control) and both `setsuna_bp8_007_*` tests. | `docs/BP08_STATUS.md` §2.1g |
| **W11S** | 「そのメンバーと名前の異なる」 had no resolvable source, and a **moved** selection still received resources. `exclude_by_name_source` understood only `preceding_moved` and `activating_card`; SUNNY DAY SONG's comparison target is the member chosen earlier in the same ability, so the field was absent and the blades went to the opponent's members. Separately, a raw `select` stayed the heart-recipient set even after a prior step moved those cards to the deck, so 朝香果林's 「そのハートを1つ得る」 was granted to a deck card instead of the activating member. | `engine/src/ability/util.rs`; `engine/src/ability/effects/resource.rs`; `PL!-bp8-024-L`, `PL!N-bp8-004-P` | **FIXED (2026-11-17)** — new `resolve_excluded_names_with_selection` adds the `"selected"` source (`resolve_excluded_names` stays as a wrapper for the three callers without a selection); the recipient guard now rejects a selection containing a card in `selection.moved_cards` that is no longer in the stage / live-card / success zones. A plain select never records `moved_cards`, so 三船栞子's live-card pick remains a valid recipient — verified by the pre-existing Mifune test. | `docs/BP08_STATUS.md` §2.1g |
| **SOR** | Solitude Rain's recolour clause was absent: the `conditional_on_result` primary was a bare `select`, with no wire action for "this member's heart02/heart05 all become heart06" and no counter for "5+ hearts changed". | `PL!N-bp8-026-L`; `parser.py`; `ability/effects/heart.rs` | **FIXED (2026-11-18)** — new `transform_heart_colors` action + decoder, `execute_transform_heart_colors`, `changed_hearts_from_recolour`; plain `sequential` so a suspended select does not drop the primary. 4 behavioural tests (§2.1h). | `docs/BP08_STATUS.md` §2.1h |
| **DRE** | Dress Code's heart-colour intersection was `per_unit_type: "paid_energy"` plus an `all: true` location condition — neither has colour semantics. | `PL!N-bp8-028-L`; `parser.py`; `ability/util.rs` | **FIXED (2026-11-18)** — `moved_member_included_colours` returns `(all_included, included_count)` over printed heart-colour sets; empty source closes the gate. 4 behavioural tests (§2.1h). | `docs/BP08_STATUS.md` §2.1h |

---

## CLOSED

`FIXED` means the parse/engine matches the printed text and a behavioural test
pins it; the write-up (if any) is in the named doc or the fixing commit.

| ID | Summary | Closure | Where |
|----|---------|---------|-------|
| D1 | 松浦果南 inverted restriction target | **FIXED** — parse `target: "self"`; Q274/Q275 Rust tests (re-verified 2026-10-19) | `forced_self_wait_excludes_immune_q275_test.rs` |
| D2 | 「すべて」 became a hard `count: 3` | **FIXED** — followup carries `all: true`, no stray `count` | git history |
| D3 | OR of two payment options as a mandatory sequence | **FIXED 2026-10-02** | `engine/.../pb2_kidou_additional_cost_..._test.rs` |
| D4 | Effect inherits its condition's area/characters | **FIXED** — no `position`/`characters` on the effect node | git history |
| D5 | Two card-property filters OR-ed into one node | **NON-DEFECT** — the single node is behaviourally two branches: `card_matches_heart_colors` uses `base_heart` for members / `need_heart` for lives, and `heart_count_for_threshold` uses `max(base, need)`; lives carry no `base_heart`, so the claimed cross-source pass is impossible. Pinned per branch (take + below-threshold) | `d5_diamond_heart04_two_branches_pl_s_pb1_013_n_test.rs` |
| D6 | `代わりに` alternative loses `card_property` | **FIXED** — carries `card_property: "has_score_icon"` | git history |
| D8 | Activation-cost reduction emitted as an effect step | **NON-DEFECT (representation)** — the engine deliberately reads the per-unit `modify_cost` node from the effect at cost time (`resolver.rs:1528`), and the leftover node is inert (`execute_modify_cost` reads `value`, absent → 0, `effects/cost.rs:103`). Reduction pinned by `strict_pb1007_*` | `strict_engine_bug_expected_fail_test.rs` |
| D7 | OR branches 2/3 lose zone/owner/card type | **FIXED** — all branches carry `location`/`target`/`card_type` | git history |
| D9 | Duplicated cost reduction | **FIXED** — single `cost_reduction_per_group` on cost | git history |
| D11 | left/right side string position | **NON-DEFECT (2026-10-17)** — every consumer splits on `,` | git history |
| D12 | SUNNY DAY SONG leaked duration | **FIXED 2026-10-17** | `test_d12_*` |
| D13 | Sayaka cap only on heart leg, not cost leg | **FIXED 2026-10-15** | `energy_and_member_under_test.rs` |
| D14 | cost-copy applies to every matching stage member | **FIXED 2026-10-15 (engine)** | `hard_tier_cards_cost_copy_..._test.rs` |
| D15 | conditional 常時 self-reductions paid unconditionally / double-counted | **FIXED 2026-10-16 (engine)** | `conditional_self_reduction_payment_test.rs` |
| D16 | success-zone cost INCREASE charged when deploying | **FIXED 2026-10-16 (engine)** | `success_zone_stage_cost_deploy_energy_test.rs` |
| D17 | 「1人」 cost boost hits the whole group | **FIXED 2026-10-17** | `test_d17_*`; `..._live_start_optional_unit_discard_draw_unit_cost_gain_test.rs` |
| D18 | 「グループ名が異なる」 read as card-name distinct | **FIXED 2026-10-17 (latent)** | `test_d18_*`; `mia_bp5_011_group_distinct_live_two_to_hand_test.rs` |
| D19 | 「AとBを加える」 split stamped `max` falsely | **FIXED 2026-10-17** | `test_d19_typed_card_split_inherits_parent_max_flag` |
| D20 | opponent-member wait by own effect not a state-change trigger | **FIXED 2026-10-19** | `opponent_effect_wait_places_bibi_under_self_pl_pb2_011_test.rs` |
| D21 | group-qualified own-effect cause read as a filter on the clause | **FIXED 2026-10-19** | `pb2_activate_bibi_or_two_energy_pl_pb2_015_p_plus_test.rs` |
| H4 | Declining the optional フォーメーションチェンジ destroyed the stage / was not offered | **FIXED (verified 2026-10-19)** — both faults were already repaired in the engine (empty answer on a skippable `position|destination` routed to the decline branch; `handle_general_skip` clears `carried.formation_plan`; `finalize_formation_change` no longer drops unassigned members), and the parse carries `optional: true` on all five cards. This entry stayed OPEN only because the docs were stale. **Decline coverage now exists for all five cards** (Jellyfish, 澁谷かのん, 嵐千砂都, Chance Day, 松浦果南), each asserting the board is byte-identical and `cards_moved_this_turn` is empty — and 果南's also pins that no blade is granted when nothing moved | `live_start_subunit_threshold_formation_test.rs`, `position_change_multi_test.rs`, `group_only_debut_formation_move_subunit_gain_blades_test.rs` |
| D22 | `PL!N-bp3-011-P/R` ミア・テイラー's three-gate blade gain was unconditional (both legs fired for every member, even with none on stage) | **FIXED 2026-10-19** — the gates parse as `comparison_condition` + `reference_card: previous_selected` + `comparison_target: self` (`hearts`/`cost`/`blade`); the engine evaluates them against the chosen card (`ComparisonType::Hearts/Blade` added — an unknown comparison_type silently decoded as `Score`, which is how this hid); sequential legs now receive the selection; the third leg's two alternatives are one `or_condition`; the gain is self-targeted; 「「X」以外」 now emits `exclude_characters` (the select had NO candidate). Four fixture-pinned tests assert the printed 1/1/0/0 | `mia_debut_three_gates_shared_heart_cost_blade_test.rs`, `parser_issues_e2e_part3_test.rs` |
| D23 | `PL!HS-pb1-005` 徒町小鈴 — the elliptical `選んだ数以下の場合` branch lost `comparison_type`/`location`/`card_type`, so a revealed **non-member** (ライブ) satisfied `cost(0) <= N` and wrongly granted 2 blades, violating the printed 「(公開したカードがメンバーカード以外の場合、何も起こらない。)」. First behavioural coverage of `select_number` | **FIXED (2026-10-19)** — new `_selected_number_condition` emits `{comparison_type: cost, location: revealed_cards, card_type: member_card, operator: <=/>=, no count}` (the compound `…で、かつ…` form stays with `_try_compound`); the engine's `cost`+`revealed_cards` path now falls back to `moved_cards` when a preceding branch already moved the card to hand (so the same card's cost is still read), and the existing revealed-cards guard (`comparison.rs:278`) fails the non-member case. 4 tests: ≥N→hand, <N→stays+2 blades, ==N→both, non-member→nothing | `kosuzu_select_number_reveal_pl_hs_pb1_005_test.rs` |
| A1 | 「heart04を2つ以上持つ」 count dropped | **FIXED (parser)** | git history |
| A2 | 「スコア6以上のライブカード」 filter dropped | **FIXED (parser)** | git history |
| B1 | A1's only test passed for the wrong reason | **FIXED** | git history |
| C1 | `PL!N-bp4-028-L` never pinned 5 distinct names | **FIXED** — engine already correct | git history |
| C2 | `PL!-pb2-038-L` non-stackable tested in one zone | **FIXED** — engine already correct | git history |
| C3 | `PL!S-bp3-008-R` bound never staged at 6 | **FIXED** — engine already correct | git history |
| AD1 | Formation-change area capacity | **MISDIAGNOSED** — enforced by `planned_zones`, already tested | git history |
| AD2 | `exclude_self: true` on 5 whole-stage formation changes | **FIXED (parser)** | git history |
| F1 | `exclude_self`: nine extraction sites, 5/7 disagreed | **FIXED** — one answer | `PARSER_CONSOLIDATION_SWEEP.md` §Done |
| F4 | Filter enrichment opt-in per builder | **FIXED** — one central enrichment walk | `PARSER_CONSOLIDATION_SWEEP.md` §Done |
| H3 | `PL!-bp4-018-N` `<=`→`<` rewrite | **COVERED — do not redo** | `EDGE_CASE_FINDINGS.md` handover #3 |
| H5 | `PL!S-bp7-003-P` inverted restriction target | **= D1, FIXED** (duplicate ID, collapsed) | see D1 |
| H6 | 13 phantom card entries (byte-exact `card_no` duplicates) | **DATA — recorded, not changed** | `EDGE_CASE_FINDINGS.md` handover #6 |
| EF4 | `available_areas` rebuilt per action | **FIXED** — one `Arc` per hand card | `ENGINE_AUDIT_FINDINGS.md` header |
| EF5 | build "does not compile" | **FIXED** (re-verified 2026-10-05) | `ENGINE_AUDIT_FINDINGS.md` header |
| EF6 | `recently_moved_from_zone` allocates per movement | **FIXED** — writers compare before assigning | `ENGINE_AUDIT_FINDINGS.md` header |
| ET1 | inverted guard, test cannot fail | **FIXED** — `drain_choices_strict` | `ENGINE_AUDIT_FINDINGS.md` header |
| ET2 | assertion restates a precondition | **FIXED** | `ENGINE_AUDIT_FINDINGS.md` header |

---

## Closed detail

### OSO — the optional self-to-deck-bottom offer was dropped (FIXED 2026-11-13)

`PL!-bp8-002-P / -R` 絢瀬絵里 and `PL!-bp8-005-P / -P＋ / -R＋ / -SEC`
星空 凛 ab#0 print 「このカードをデッキの一番下に置いてもよい。そうしたとき、…」.
The pre-wave-9 parse retained only the 「そうしたとき」 consequence: no
`conditional_on_optional`, no discard→deck-bottom `self_cost` leg, and no
pay/skip choice. The 4-heart opponent wait and the heart03 live recovery plus
hand discard therefore executed for free. This is the same class of failure as
wave 4: 1093 abilities validated, all five freshness gates agreed, and the
pipeline dashboard reported 0 semantic issues while a whole printed branch was
absent.

`cards/ability_extraction/parser.py` now registers a narrow structural handler
before `_try_discard_hand_recover_self_optional`:

```python
_SELF_TO_DECK_BOTTOM_OFFER_RE = re.compile(r"このカードをデッキの(?:一番)?下に置いてもよい")

# handler shape: split the offer from the consequence, then gate the consequence
# behind the paid self-card move.
move_opt = {
    "action": "move_cards",
    "source": "discard",
    "destination": "deck_bottom",
    "self_cost": True,
    "optional": True,
    "text": opt_text,
}
return make_conditional_on_optional(
    text, move_opt, _on_accept(move_opt, parse_effect(cons_text))
)
```

The move reuses the discard `self_cost` path from `PL!-bp8-006-P / -R` and
`PL!N-bp8-002-P / -R`; no new engine action was introduced. Regenerating
`cards/abilities.json` changed exactly the two BP08 ability groups (six prints).
`ver109_bp08_test.rs` §§38–39 pin acceptance, decline, the four-heart bound,
the heart03 live filter and the non-optional hand discard. Full suite: 4722
passed.

### OZC — a discard-sourced optional cost did not ask, then did not move (FIXED 2026-11-13)

`PL!-bp8-014-N` 星空 凛 prints 「控え室にあるブレードハートを持たない『μ's』の
メンバーカード2枚を好きな順番でデッキの下に置いてもよい：カードを1枚引く」.
The first hole was the gate: `gate_optional_stage_cost` matched only
`Zone::Stage`, so this discard-sourced cost never produced a
`pay_optional_cost:skip_optional_cost` choice. Widening the gate exposed the
second hole: `handle_optional_cost_payment` handled stage and energy moves but
not `from_discard`, so answering “pay” left both members in the 控え室 while
the gated draw still resolved. The measured fix trace is:

```text
[OPT_ZONE_COST_GATE] zone=Discard count=2 matching=2 source=discard dest=Some("deck_bottom")
[CHOICE] target=pay_optional_cost:skip_optional_cost
[SELECTION_RESULT] available=2 matching=[0, 1] requested=2 all=false outcome=Ok(Exact([0, 1]))
[ORDER_CHECK] source=discard destination=deck_bottom placement=Some(AnyOrder) taken_len=2
[CHOICE] target=order
```

`engine/src/ability/cost/handlers.rs` now uses `gate_optional_zone_cost` for
`Zone::Stage` and `Zone::Discard`, counts candidates with `cost.filter_subset()`,
and routes `from_discard` to `accept_optional_move_cost`; the DZ2/DZ3 order path
supplies the 「好きな順番で」 prompt. Four §41 tests pin the gate, the actual
two-card move and draw, decline, and the bladeless μ's filter. Six legacy Q164 /
Rina tests that asserted forced payment were rewritten into strict prompt
chains: with exactly two eligible discard cards the engine auto-picks them and
asks only for `order`; any unexpected prompt now panics. Four drain loops
disappeared, so `--update-drain-loop-baseline` re-recorded 289 files / 649
sites. Full suite: 4722 passed; `refresh.py --check`,
`test_inventory.py --check --check-json` and `pipeline_report.py` clean.

### DCV — an unpayable discard cost passed upfront validation (FIXED 2026-11-15)

`validate_leaf_cost_for` only checked source zones it could count cheaply:

```rust
if !matches!(
    Zone::from_str(source),
    Some(Zone::Hand | Zone::Stage | Zone::Waitroom | Zone::Discard | Zone::Energy)
) { ... return Ok(()); }
```

Before wave 10 `Zone::Discard` was not in that list. An exact six-card
discard cost returned `Ok(())` from `try_activate_ability` and was refused
later, inside the ability queue — so a caller could not tell "accepted" from
"will fail". The legacy `LL-bp3-001-R+` joint-cost test had encoded that
silent success as its expected value. Adding the zone and permanent
`[COST_VALIDATE]` tracing surfaced the real refusal; the test now asserts it:

```rust
let err = game
    .try_activate_ability(joint)
    .expect_err("the exact six-card discard cost is unpayable");
assert!(err.contains("discard") && err.contains("need 6"), ...);
```

### W10L — four 蓮ノ空 lives with dropped printed branches (FIXED 2026-11-15)

The four cards were listed as "parser-blocked" in §3.3 after wave 8. Each
measurement held, but two status claims were overstated and mattered for the
fix: 017-L's live→hand plus hand→控え室 shape already existed on
`PL!N-bp7-030-L` (Cheer Mode), and 022-L ab#0's opponent draw already existed
on `PL!SP-bp5-027-L`. So no new engine *action* was needed for those legs.
`PL!S-bp3-006-P` supplied `cost_reference: "previous_moved_card"` with
`cost_offset` / `cost_limit_operator`, and `PL!S-bp7-007-P` supplied
`destination: "empty_area"`.

Four narrow handlers were registered in `parser.py`. The two that needed new
engine surface are:

```python
return make_conditional_on_optional(
    text, return_move, on_accept, suppress_debut_ability=True
)
```

021-L's suppression is a property of the WHOLE ability, not of one leg: the
deploy happens inside a nested `conditional_action`, so
`fire_debut_side_effects` reads `suppress_debut_ability` off the queue entry's
top-level effect before enqueuing the placed member's own 登場 abilities.
Appearance tracking, `debut_count_this_turn` and the "when an ally debuts"
cascade are preserved.

```python
return {
    "type": "movement_condition",
    "text": text,
    "trigger_event": {
        "type": "area_move", "tense": "past",
        "self_effect_only": True, "watches_area_move": True,
    },
    "movement": "moves",
    "target": "self",
    "location": "revealed_cards",
}
```

018-L's condition is registered at the FRONT of `_CONDITION_DISPATCH_ORDER` so
the generic `position_change` rule cannot swallow it. The new
`evaluate_revealed_card_moved` unions `initial_yell_revealed_cards`,
`re_yell_revealed_cards`, `revealed_cards` and the acting player's cheer
reveals, then requires a `MovementEvent` that is `effect_only`, changes zone,
is in the current batch and has `cause_player_id == player.id`. Negative tests
pin all four exclusions (never revealed, opponent-caused, same-zone move,
second trigger this turn).

Regeneration changed exactly **4 of 1093** ability records — corpus diff
measured record-by-record against `HEAD`. `effect_decoder_gen.rs` gained
`suppress_debut_ability` (`EffectFilter: 161 fields`) and validation reported
"Every ability/effect/condition key is recognised by the Rust decoder."

### CMC — the choice-delayed move left the 「そうしたとき」 flag false (FIXED 2026-11-15)

`PL!HS-bp8-017-L` prints a live→hand return, then a hand→控え室 discard, then
「そうしたとき」 a score and required-heart payoff. The first move auto-picks;
the second must ask which hand card to discard. `prompt_card_selection` sets a
pending choice and returns `Ok(None)`, so `execute_move_cards` reaches:

```rust
self.carried.last_move_moved_any = Some(!moved_cards.is_empty());
```

with an **empty** `moved_cards` — recording `Some(false)` at prompt time. The
card is actually moved later in `execute_selected_cards_from_zone`, which never
touched the flag. The measured filtered trace after the parser fix:

```text
[SELECTION_RESULT] available=3 matching=[0, 1, 2] requested=1 ... outcome=Ok(Prompt)
[SEQUENCE] ... step=2 action=move_cards result=ok pending=true
[MOVE_COMMITTED] p1: 高坂 穂乃果 [PL!-sd1-010-SD] (id=8513) from hand to the waiting room
[SEQUENCE] ... action=sequential steps=2 ... actions=[ModifyScore, ModifyRequiredHearts]
[SEQUENCE] ... action=modify_score skipped: preceding move moved no cards
[MOD_REQ_HEARTS] op=increase value=2 colors=["heart00"] ... candidates=[11412]
```

`ModifyRequiredHearts` still ran, proving the payoff `sequential` was reached
and only its score leg was wrongly gated. The fix is at the commit site, so it
covers every choice-delayed move rather than special-casing this card:

```rust
// Only ever upgrade false->true: every early-return above is either a
// rejection or another pending prompt, and those must keep the "no
// move" verdict they already have.
if !moved.is_empty() {
    self.carried.last_move_moved_any = Some(true);
    log::debug!("[MOVE_CHOICE_COMMIT] moved={} cards ...", moved.len());
}
```

Three new test helpers initially used `while ...has_pending_choice()` and the
drain-loop ratchet correctly failed with 3 sites against a baseline of 0.
They were rewritten as strict `loop { let Some(choice) = ... else break }`
chains with per-type arms, loud fallbacks and a `saw_hand_discard` assertion.
`DRAIN_LOOP_BASELINE.json` was NOT regenerated: it stays at 289 files / 649
sites with `ver109_bp08_test.rs` at zero. Full suite: 4753 passed.

### W11 — six wrong BP08 encodings and five shared resolution gaps (FIXED 2026-11-17)

The last sixteen BP08 print groups were audited against `cards/cards.json`. Twelve
are now pinned; six of those had a **wrong encoding** while `refresh.py --check`,
`pipeline_report.py` and the parser validator were all clean — the same pattern
as waves 4, 9 and 10, and the reason §3 of `BP08_STATUS.md` refuses to treat a
clean dashboard as proof.

Two measured traces were the decisive evidence.

**The deck-bottom cost moved nothing.** `PL!N-bp8-009-P` ab#1 printed a cost the
parser had given no `count`. `execute_move_cards` reads an absent count as zero:

```text
[DECK_BOTTOM_MOVE] count=0 source="deck_bottom" dest="discard" optional=Some(false)
[PRECEDING_MOVED] ... actual=0 ... -> false
```

so the 「これにより控え室に置いたカードがライブカードの場合」 gate could never
open, no matter how the player answered. The handler now stamps `count: 1`, and
`gate_optional_zone_cost` accepts `Zone::DeckBottom` so the accepted gate really
mills the bottom card.

**The self-reveal cost aborted the ability.** `PL!N-bp8-008-P` prints
「このカードを手札から公開する」. The reveal-cost handler filtered the hand by
type/group/cost and ignored `self_cost`, so the candidate list was empty:

```text
[ABILITY_RESOLUTION] card=Some(17642) ability=0 error=No cards to reveal
```

Fixing that alone was not enough: hand activation had already discarded the card
to the 控え室, because `cost_has_hand_self_move` only recognised `MoveCards`. The
predicate is now `cost_has_hand_self_action` and also covers `ActionType::Reveal`;
the reveal handler resolves the activating card directly.

**The energy-under heart landed on the wrong member.** `PL!N-bp8-007-P` counts
「エネルギーカードが下にある『虹ヶ咲』のメンバー1人につき」. The parser emitted
`per_unit_type: member_with_energy_under` **plus** `location: stage`, and
`calculate_gain_multiplier` prefers `location`, so the count became "every staged
member". With only the count fixed, the measured heart still landed on the first
staged member (`[1,0,0]` where the fixture expected `[0,1,0]`): the gain path had
no `member_with_energy_under` arm and never filtered recipients. Both halves now
use the printed unit.

**A moved selection kept receiving resources.** `PL!N-bp8-004-P` ab#1 reveals a
member and puts it on the deck top, then grants 「そのハートを1つ得る」. The
revealed card stayed in `selected_for_current`, so the heart was applied to a card
that was already in the deck. The guard keys on `selection.moved_cards`, not on
zone presence, because 三船栞子's live-card pick is removed from the live zone
into selection limbo *without* being moved — a zone test misclassified it, and
the pre-existing Mifune test caught that regression immediately.

**SUNNY DAY SONG had no comparison target.** 「そのメンバーと名前の異なる」 was
encoded as `distinct: card_name`, which deduped the **opponent's** members and
left the blades on the opponent's side. `exclude_by_name_source` gained a
`"selected"` source resolved from the resolver's current selection; the effect
node now also carries `target_from_selection: true`.

Corpus diff after regeneration: **exactly six ability records** (13 print
numbers) out of 1093. `DRAIN_LOOP_BASELINE.json` was not touched — every new
prompt chain is a strict `loop { if !has_pending_choice() { break } … }` dispatch
with a loud `panic!` fallback, and the file contributes zero drain loops. Full
suite: **4772 passed, 0 failed**; coverage is now 72 covered / 4 uncovered / 24
vanilla.

Two failures in the first run were **fixtures, not behaviour**, and are recorded
here so they are not mistaken for engine defects: the looked-at prompt is already
filtered, so the answer is option `0` rather than the card's absolute index in
`looked_at_cards`; and `TestGame::new_id` falls back to the shared template id
once one card number's copy pool is exhausted, which made eight opponent hand
cards share a single id and turned a "discard 2" into a discard of 8.

### SOR / DRE — the last two OPEN rows, closed by building the missing engine surface (FIXED 2026-11-18)

Both rows stayed OPEN for several waves deliberately: their printed text
needed mechanics that did not exist, so a behavioural test written at that time
would only have pinned a wrong encoding. Wave 12 built the mechanics first.

* **SOR** (`PL!N-bp8-026-L`, printed 「そのメンバーが持つheart02とheart05は、
  すべてheart06になる。これにより5つ以上のハートがheart06になった場合…」):
  the old tree had `conditional_on_result` with a bare `select` as
  `primary_effect` — it picked a member and did nothing. A `sequential` is
  required because the select can suspend for a choice and the compound form
  drops its primary on resume. The new `transform_heart_colors` action carries
  `heart_colors: ["heart02","heart05"]`, `heart_color: "heart06"` and
  `duration: live_end`. Its evaluator subtracts each source colour's current
  count and adds the sum to the destination as additive heart modifiers, which
  preserves the existing live-end expiry, and records
  `gs.mods.last_recolour_changed_count`. The score gate uses
  `changed_hearts_from_recolour` so hearts that were **already** heart06 do not
  count toward the printed "5 or more became heart06". The four tests pin 6 vs
  4 changed hearts, the use of current (not printed-base) hearts, and that
  unselected members and other colours are untouched.
* **DRE** (`PL!N-bp8-028-L`, printed 「そのメンバーが持つハートの色が…すべて
  含まれる場合、その含まれるハートの色1つにつき…」): the old encoding reused
  the `つ → paid_energy` alias and an `all: true` location condition, so it
  counted paid energy and had no colour-inclusion semantics. The new
  `moved_member_included_colours` computes the intersection of the moved
  member's printed heart colours with the union of the target stage's printed
  heart colours, returning both the all-included verdict and the per-colour
  count. An empty source set is false (no vacuous inclusion). The four tests
  cover three colours, one colour, a partial overlap and a colourless member.

Wave 12 also added EN/JA describe templates for `transform_heart_colors`: the
describe-parity gate caught the new action falling back to the raw Japanese
node text in both languages. Corpus diff against `HEAD`: exactly 4 of 1093 ability
records (5 print numbers, all art/rarity variants of the four final groups).

### Hardening cleanup (2026-11-20) — no live defect, recorded so it is not re-reported

An audit of the card engine found three latent risks, none reachable from the current
1093-ability corpus. They are fixed here as contained cleanup, **not** as defects:

- **Unknown card ids fail closed on heart-colour filters.** `card_matches_heart_colors` and
  `card_matches_all_heart_colors` used `is_none_or`, so an id absent from the DB (the `-1`
  empty-slot sentinel or a stale id) satisfied any 「heartNNを持つ」 predicate. Both now
  return `false` with a `log::debug!` verdict; an empty colour list remains a no-op. Four
  unit tests in `engine/tests/unit_tests/ability_heart_filter_tests.rs` pin both unknowns
  and a real-card positive/negative control on `PL!S-sd1-001-SD`.
- **One owner for `operation` defaults.** `effect.operation_or(default)` centralises the
  eight former `operation_any().unwrap_or("…")` sites. The defaults were already
  domain-appropriate (`add` for score/cost, `decrease` for hearts/limits, `increase` for
  activation/success-hearts, `subtract` for yell count); the risk was copy drift, not a
  wrong default. Behaviour is unchanged.
- **Dead heart-colour picker removed.** `handle_heart_color_selection` mapped a numeric
  answer through a hardcoded 7-colour table (off-by-one: option 0 `heart01` recorded
  `heart00`). Its only dispatch, `SelectTarget { target: "heart_color" }`, has no
  constructor and no card encoding — the live path is `Choice::SelectHeartColor` →
  `handle_heart_selection`, which parses the option string. Removed the handler and arm;
  the `selected_heart_color:` fallback stays because `conditional_on.rs` writes it live.

A claimed fourth issue — divergent distinct-name counters — was **rejected**: the flagged
`count_filtered` branch needs a condition carrying both `distinct` and `heart_colors`,
and zero of the 1093 abilities have that combination. The joint-aware Q278/Q279 counter
is used correctly on every real distinct-name effect.

### Refactoring pass (2026-11-20) — one live name-key defect, one dead API, one rejected claim

- **Full-width `＆` name keys were not folded on the blob path.** The parser folds `＆` to
  `&` in `name_key()` / `needle_key()`, and 31 cards in the corpus print `＆`, but
  `CardDatabase::normalize_name` only stripped whitespace. The compact blob has no
  `name_key` column, so runtime-derived keys kept `＆` and a DUO card such as
  `PL!SP-pb2-000-DUO` (嵐 千砂都＆鬼塚夏美) was one unsplittable part: no filter for
  〜鬼塚夏美 could select it. `normalize_name` now applies the same two rules as the
  parser, and `CardFilter::check_exclude_names` compares the canonical key through the
  allocation-free `eq_canonical_name` instead of the raw display name. Two tests pin it:
  a live-start name-filtered cost selects the DUO card by its 鬼塚夏美 half, and a
  canonical `嵐千砂都&鬼塚夏美` needle excludes it.
- **Dead `AbilityQueue::promote_entry` removed.** It had zero call sites; the live
  promotion path is `promote_entry_by_abs`. The stale comment about the removed twin and
  the malformed indentation on `set_current_entry` were cleaned with it.
- **Claimed condition-filter-builder divergence rejected.** `card_matches_count_filters`
  and `matching_card_ids` are on disjoint condition variants (State vs Count/Group), and
  all 21 corpus abilities that set `cost_limit` also set `cost_limit_operator`, so the
  `.or(operator)` fallback is never exercised. No behavioural change was warranted.

Two further duplication claims from the same survey were **rejected** after a corpus check:

- **Heart-count helpers:** no card has both `base_heart` and `need_heart` (mechanical
  check: 0 of 2872), so base-else-need, `max(base, need)` and base-OR-need coincide for
  every real card. The base-only and need-only helpers are scoped to printed
  「元々持つハート」 / 「必要ハート」 clauses (e.g. `PL!-pb2-006-PP`, `PL!-bp5-009-P`),
  not interchangeable duplicates.
- **Per-unit counters:** zero per-unit nodes in `abilities.json` set `counted_by`,
  `characters` or `unit`. The apparent divergence is clause-scoped (draw-only `energy`,
  filtered `discard`, score and constant wrappers), not two implementations of one rule.
- **Repeated choice-clear sequences:** rejected. `QueueState::WaitingForChoice` is the
  single owner of a presented prompt, and `clear_choice_state` deliberately preserves a
  newer `awaiting.choice` when `sub_choice_created` is set
  (`engine/src/ability/choice/mod.rs:467-474`); the flag resets on every answer. No
  reachable double-clear or stale prompt was found.

### Nuance sweep (2026-11-22) — five test-quality gaps FIXED

A read-only sweep of the remaining edge-case notes found **no new engine defect**. The stale
`#[ignore]` / UNRESOLVED / harness-blocked notes were re-labelled in
`docs/EDGE_CASE_FINDINGS.md`: Q172, Q182, Erena コスト9以下 and the Jellyfish decline path are
all covered by active tests. Five test-quality gaps were then tightened:

- `center_constant_blade_bonus_test.rs` now asserts `== 2` for `PL!SP-bp4-003-R` instead of
  `>= 2`; the duplicate `center_constant_two_blades_test.rs` still covers the off-centre zero.
- `success_score_comparison_pl_bp4_018_n_test.rs` now asserts `== 2` for `PL!-bp4-018-N` in
  the positive branch, matching the sibling that already pinned the exact value.
- `combined_stage_count_constant_heart_test.rs` now asserts exactly one `heart02` and one
  `heart04` for `PL!S-PR-042-PR`, instead of `> 0`.
- `position_change_multi_test.rs::kanono_formation_change_can_be_declined` now asserts the
  preceding mandatory 「カードを1枚引く」 consumed the deck top and left it in hand after the
  decline.
- `discard_live_recovery_score_energy_cost_q214_test.rs` now asserts the mandatory
  「手札を1枚控え室に置く」 cost card left hand and reached the waitroom after declining the
  optional energy payment.

### STL — the settle loop spun on a decided game (FIXED 2026-11-22)

**Found by:** grepping a green suite log for `ERROR`. `settle_single_player_state`
logged `infinite-loop guard hit after 500 iters, phase=LiveVictoryDetermination`
**4 times per full-suite run** — in `characterization::seed_reproduces_game_test`
and `game_link_tests::loopback_full_match_stays_in_lockstep`. A green suite was
hiding it because the guard only logs.

**Root cause.** `advance_phase`'s `LiveVictoryDetermination` arm opens with

```rust
if game_state.game_result != Ongoing || game_state.game_ended { return; }
```

That early return is *deliberate* — the result screen keeps showing "Live
Result" — and it makes the phase a stable terminal state. But
`settle_single_player_state` decided whether to keep looping from only two
conditions: `has_pending_choice()` and `is_automatic_phase()`. It never asked
whether the game was over, so a decided game in that phase re-entered the arm
500 times. The two sibling helpers both have the check the loop was missing:
`settle_auto` breaks on `game_result != Ongoing`, and `auto_advance_one` returns
early on it. Three functions documented as equivalent, one of them diverging.

**Why it was harmless and still wrong.** The 500 re-entries had no side effects —
the arm returns before touching anything — so game trajectories were unchanged.
It was pure waste plus an ERROR per call, and it hid the fact that the loop had
no stall detection at all.

**Fix.** The loop now stops when an advance moves neither the phase nor the turn
while the game is over (using the codebase's own ended predicate,
`game_ended || game_result != Ongoing`, the same one `reject_if_ended` uses), and
the function returns `bool` — `true` = settled, `false` = the guard tripped — so
the invariant is assertable instead of only loggable. Existing callers ignore the
return value and are unaffected. Guard hits went **4 → 0**.

**Tests.** `engine/tests/test_modules/rules/phases/settle_termination_test.rs`
pins three things: a decided game in the live-result phase settles and consumes
no turn; a result recorded *without* `game_ended` also settles (both halves of
the ended predicate); and a live game still settles to a phase that needs input,
so the fix was not bought by stopping early in general.

**Not changed.** `settle_auto` and `auto_advance_one` check only `game_result`,
not `game_ended`. That is safe today because every site that raises `game_ended`
(`concede`, `concede_both`, `resolve_loop_protocol`, the three victory checks in
`turn/actions/mod.rs`, and the `u8::MAX` rollover) sets a non-`Ongoing` result in
the same breath. Recorded here so a future site that sets the flag alone does not
silently reintroduce the spin.

### Corpus-wide negative sweep (2026-11-22) — six checks, one defect, five negatives

Run after STL to look for the *next* missing part. Every check below is
reproducible from the corpus and the rules text; each closed without a defect.
Recorded so the same ground is not re-hunted.

1. **Wire keys the engine never reads.** Collected every key under `effect` and
   `cost` across all 1093 abilities in `cards/abilities.json` (233 distinct) and
   grepped `engine/src` for each. **0 unreferenced.** The engine has no dead wire
   surface.
2. **Enumerated values the engine never handles.** Same walk over the
   discriminator keys (`action`, `per_unit_type`, `resource`, `duration`,
   `target`, `operator`, `movement`, `card_type`, `picker`, `mode`, `unit`,
   `source`, `destination`, `sign`). Six values looked unreferenced; all six are
   **false positives**:
   - `type: "zone_change" | "area_move" | "temporal_count" | "drawn_cards"` are
     nested sub-descriptors, not condition types. `show_ability.py PL!N-bp1-006-P`
     shows `{"type": "temporal_count"}` sitting inside
     `condition.trigger_event` under a `temporal_condition`; the engine reads the
     sibling fields (`count`, `location`, `group_names`), so the `type` string is
     decorative. That the parser can emit a wrong `type` there and nothing
     notices is the already-recorded "no semantic gate" debt (§3.4), not a
     separate defect.
   - `operator: "in"` (one card, `PL!N-bp3-026-L` サイコーハート) is real and
     fully tested: `parser_issues_e2e_part3_test.rs` pins no-cards → 0,
     score-1 only → +1, score-5 only → +1, both → +2, score-2 → 0.
   - `mode: "equals"` is a `dynamic_count` sub-field read alongside `reference`.
3. **Unimplemented surface.** No `todo!` or `unimplemented!` anywhere in
   `engine/src`; `effects/dispatch.rs` matches `ActionType` exhaustively, so an
   unknown action cannot fall through to a silent no-op.
4. **Rules 10.5.3 / 10.5.4 (under-card recycling).** Rule 4.5.5.4.2 and 10.5.4
   require energy cards left under a departed member to go to the **energy deck**,
   not the discard. `Player::remove_member_from_stage_with_recycling`
   (`core/player.rs:323`) does exactly that — member under-cards → waitroom,
   energy under-cards → `energy_deck`. Note that
   `drain_under_cards_to_energy_zone` sends them to the **energy zone** instead,
   but that helper serves the *effect* 「下にあるエネルギーカードを…」, which is a
   different move; the rule-process path is correct.
5. **Keyword `ターン3回` (rule 11.4).** Exactly one card prints it
   (`PL!-PR-023-PR` 絢瀬絵里, `use_limit: 3`). `use_limit_gate` and
   `ability_has_remaining_uses` both compare against the raw `use_limit`, so the
   budget is generic over N — no 1-or-2 special case to fall through.
6. **Printed 「〜してもよい」 with no optionality in the encoding** — the bug class
   wave 9 found. Of 1093 abilities, 12 print an optional and carry no
   `optional` key; widening the marker set to `conditional_on_optional`,
   `allow_skip`, `pay_optional_cost`, `may_decline` and `skip` leaves **one**,
   `PL!-pb2-016-P＋` 東條 希, whose 「同じ選択肢を2回以上選んでもよい」 is a
   repeat-choice permission rather than an optional cost — and it has a dedicated
   test. No silent mandatory-isation remains.

Also checked and clean: `is_null` abilities (2, both genuinely textless), and
abilities with printed text but no encoded action (0).

### Parser semantic gate (FIXED 2026-11-24)

The remaining §3.4 debt was that wire-contract tests prove emitted NAMES are
executable but cannot see a well-named, impossible SHAPE — the class behind D10
(`values` narrowed by a scalar), Q313 (`self_target + per_unit + member_card`),
the empty-select and dead-leg defects, and others that passed every freshness
gate while the card did nothing. `cards/semantic_invariants.py` now checks nine
cross-field invariants on every effect/cost/condition node in `abilities.json`
(values+count, live_total+set, empty sequential/compound, orphaned
conditional legs, zero-count reveal/move, cost_limit without operator). It runs
as the seventh `refresh.py --check` gate, a CI step, and self-tests that each
rule fires on a synthetic violation — a gate that cannot fail is worthless.
`SEMANTIC_BASELINE.json` must stay empty; a violation is a parser bug, not a
documented gap. Current corpus: 0 violations across 1093 abilities.

### UWG — an unrun guard: the Python wire-contract tests had no gate (FIXED 2026-11-22)

**Found by:** following §3.4's "the bytecode decoder silently falls back" debt to
its guard, and asking whether anything *runs* that guard.

`decode_effect_field`'s `"action"` arm logs `unknown action string` and then
**leaves `*action` at `ActionType::default()`** — so an action string the Rust
decoder cannot read does not fail, it executes the effect as whatever the default
action happens to do, with another action's fields. That is the silent-fallback
shape §3.4 describes.

The encoder side is guarded properly. `compile_abilities.py`'s
`ACTION_TO_VARIANT_TAG` doc records that every name in it must be
`ActionType::from_str`-acceptable, five legacy spellings (`draw`, `look`,
`reveal_effect`, `double_baton_touch`, `set_card_identity_all_regions`) were
deleted rather than aliased for exactly this reason, and
`test_ability_compiler.py::test_action_table_entries_are_all_executable_or_documented`
enforces it by deriving the executable set from `enums.rs`. There is also
`test_no_corpus_name_is_unclassified` for the names cards actually use.

**The defect was that neither test ever ran.** `engine-tests.yml` invokes only
`cargo test`, and `refresh.py --check` did not include the Python tests, so all
six modules (51 tests) were dead weight — green by absence. This is the same rot
the workflow's own comments describe for the `json_path_test` oracle ("the oracle
had silently rotted into a compile error ... because the one gate that would
compile it was not run anywhere"). It recurred one layer over.

**Fix.** `refresh.py --check` gains a sixth gate, `wire contract`, which runs
every `cards/ability_extraction/tests/test_*.py` through `_runner.py` (no pytest;
a module yielding zero tests is already a hard failure there). `engine-tests.yml`
gains a matching step so CI runs them too, and `cards/refresh.py` is added to the
workflow's path triggers so editing the gate itself re-runs it. All 51 tests
passed on first wiring — the contract was intact, it was simply unverified.

### DZM — the `drain_zero_may_decline` bucket was 61 rows and 37 of them were done (AUDIT FIXED, BUCKET CLOSED 2026-11-22)

`cards/test_inventory.py` flags a file that drains a prompt with `[0]` **and**
asserts an absence while naming a card whose `select_cards` is `optional`. On a
skippable prompt `[0]` is ambiguous — it is "take" on an optional-cost prompt and
something else on a `looked_at` selection — so a test that intends to take can
silently decline and still pass, because its only assertion is an absence.

The maintainers had already measured the yield as low and said so in
`SMELL_DOCS`. This pass confirmed it and fixed the *signal*, not the tests:

- 3 of the flagged files were read. All three already resolve the ambiguity —
  `look_count_from_total_live_score_test.rs` asserts `pending_choice_type ==
  "SelectCard"` before answering, and
  `paid_energy_look_five_fetches_group_member_test.rs` declines with an **empty**
  selection (`select_indices(&[])`) and then asserts the positive consequence
  (the card lands in the waitroom, the waitroom count is 6). The flagged `[0]`
  in both is a trailing cleanup drain.
- The bucket was therefore reporting 61 "problems" of which most were finished —
  a bucket that size where most rows are done is a bucket nobody works.

**Change.** Rows now carry a `detail` bucket. `prompt stated — resolved` means the
file calls a helper that names the prompt (`pending_choice_type`,
`assert_select_card`, `pending_choice_summary`, …) or uses
`drain_choices_strict`, which names the prompt kinds it accepts and panics on
anything else — strictly stronger than the remedy being asked for.
`prompt NOT stated — review` is the real work list and sorts first. Split at the
time of the change: **61 rows, 24 review, 37 resolved** (from 61/0 before the
split); split today: **61 rows, 0 review, 61 resolved** — see the closing note
below.

`drain_choices_strict` was missing from the first version of the helper list and
one file was reclassified by adding it — worth noting because the project's own
`AGENTS.md` makes that the required pattern, so any future prompt-stating
construct belongs in `PROMPT_STATING_HELPERS`.

**Closed 2026-11-22: 24 review → 0.** The 24 remaining rows were worked one by
one; the bucket is now **61 rows, 0 review, 61 resolved**. What the pass turned
up, in order of how much it mattered:

- **The two prompts of a same-unit pair cost are not the same prompt.** In
  `live_start_same_group_pair_cost_heart01_test.rs` and the hanano
  `discard_two_from_unit…` file the first prompt is the *optional cost itself*
  (`allow_skip = true`, count 2 — the pair is offered whole) and the re-prompt is
  the *committed second card* (`allow_skip = false`, count 1). `payment.rs:246`
  says so in a comment: `false, // Rule 9.4.2.3: no bail-out once committed`.
  Two of the assertions I first wrote had these backwards and the suite caught
  it; the fixtures were right and the comment in the test was wrong.
- **A `match` with two identical arms distinguishes nothing.**
  `live_success_revealed_cards_extra_yells_test.rs` had
  `SelectCard => select_indices(&[])` and `_ => select_indices(&[])` — a dead
  match that looked like a decision. It now names the one kind it will answer.
- **`format!("{:?}", choice).starts_with("SelectAutoAbility")`** was the prompt
  discriminator in the BiBi-cost file. Debug formatting is not a contract; it
  now matches on `pending_choice_type()` with an explicit panic arm.
- **19 blind drain loops disappeared outright.** Four files dropped to zero
  drain sites in the ratchet (288 files / 648 sites → **284 / 629**), which is
  the mechanical confirmation that the loops were replaced rather than annotated.

The detector is a regression tripwire from here: a new `prompt NOT stated —
review` row means a new test drains `[0]` against an absence assertion without
naming the prompt it answers.

### DRN — the drain-loop ratchet counted the correct sites too (FIXED 2026-11-22)

`DRAIN_LOOP_RE` matched `while …has_pending_choice()` — every such loop. Classifying all 629
sites by body shape:

| shape | count | verdict |
|---|---:|---|
| blind: answers a fixed index, never names the prompt | 353 | the hazard |
| dispatches on `Choice` + loud fallback | 115 | already correct |
| asserts the kind, then answers | 80 | already correct |
| dispatches on `Choice`, silent fallback | 76 | correct-ish, no tripwire |
| delegates to `drain_choices_strict` | 5 | already correct |

So 276 of 629 were doing what the ratchet asks for. The number had sat between 649 and 653 for
months and could never reach zero, which meant the ratchet could never become a ban — the same
reason the `drain_zero_may_decline` bucket went unworked before DZM split it.

**Change.** `count_drain_loops()` now brace-matches each body (`drain_loop_body`) and counts it
only when the body has no `match` / `Choice::` dispatch, no `pending_choice_type`, no `assert*`
and no strict helper. Line comments are stripped first, because a well-documented blind loop
would otherwise score as named. Backlog re-based to **345 sites in 154 files**.

**The helper that makes the migration semantics-preserving.** `drain_choices()` was not usable:
it *declines* skippable prompts, and 285 of the 353 blind loops answer `[0]`, which *takes*.
Swapping them would have turned "pay the optional cost" into "decline it" across 285 tests while
making the metric look better. `drain_choices_taking(&[kinds…])` answers through `answer_choice`
— so "first option" is right for every variant — names the kinds it expects, and panics on
anything else.

**A latent bug this exposed.** For `SelectTarget { target: "position|destination" }` the correct
answer is `select_generated(0)`, not `select_indices(&[0])`. Blind loops that reached a position
prompt were selecting the wrong thing and passing, because their only assertion was an absence —
DZM's failure mode one layer down. `drain_choices_taking` removes the class, not just the
instance.

**The docs were the source.** `engine/tests/WRITING_TESTS.md` showed
`while has_pending_choice() { select_indices(&[0]) }` as the *correct* pattern in four places,
including the quick recipe every new test starts from. Narrowing the detector without fixing
them would have refilled the baseline from new tests, so all four were rewritten to name kinds,
with a table choosing between the four drains by intent.

Pinned by `engine/tests/test_modules/harness/drain_helpers_test.rs` (3 tests). Suite: 4856
passed / 0 failed. Remaining work at the time was the 345 blind sites themselves, tiered:
the 76 silent fallbacks first (add a panic arm, no behaviour change — **done, see
DRN-1**), then the blind loops starting with the 108 files that also assert an absence.
(**Burn-down completed 2026-12-12**: baseline 345 → 0 in `0a26d38c`; the ratchet
remains as a guard. The generic `drain_choices()` idiom itself — 508 sites at the
2026-12-12 tech-debt sweep — is tracked separately in `docs/TECH_DEBT.md` T1.)

### DRN-1 — the 98 silent fallbacks: 76 were dead (FIXED 2026-11-22)

The tier the DRN note called "correct-ish, no tripwire": a loop that dispatches on `Choice` but
whose catch-all *answers* instead of stopping. `_ => select_indices(&[0])` reads like a fallback
and is really an admission — the arm does not know what prompt it is answering.

**Method.** Rather than read 98 sites and guess, each answering fallback arm was replaced with
`panic!` and the whole suite run once. A dead arm cannot fire, so the run *is* the measurement.
Result: **76 of 98 arms never fired** — they are now `_ => panic!("unreachable: …")`, i.e. 76
silent answers became tripwires with zero behaviour change. 22 fired; each was probed once more
for its `pending_choice_type()` and given a named arm with its original body preserved.

The 22 live ones, by kind: `SelectTarget` 12, `SelectCard` 9, `SelectPosition` 1. Four needed
more than a rename:

| site | what the catch-all was really doing |
|---|---|
| `discard_group_look_four_or_recover_live_test` | the *hand* discard cost (`zone: "hand"`, `count: 1`) sat outside a guard written for `revealed_cards` |
| `live_start_convert_selected_member_heart_color_test` | declining an optional `pay_optional_cost` prompt raised by a **different** member's live-start ability |
| `debut_choose_low_blade_…_position_change_test` | the mode picker is `SelectTarget { target: "choice" }`, answered by option index `opt - 1` |
| `zero_tested_action_types_test::natsumi_sunshine_…` | a guarded `SelectCard if paid < 8` arm falls through once the eighth payment lands; the fallback declined and broke |

Two of these were answering a prompt the test's author almost certainly did not have in mind —
the hand-cost arm and the other member's optional cost. Neither was a wrong *answer*, but both
were invisible. That is the whole argument for the tier: the cost of the change is a `panic!`,
and the yield is knowing which 22 sites were guessing.

The 345 blind sites were untouched by this tier; the later burn-down took the
baseline to zero (`0a26d38c`, 2026-12-12).

### D10 — a value list narrowed by a scalar (FIXED 2026-10-31)
`PL!SP-bp1-003-*` 嵐千砂都: 「コストの合計が、**10、20、30、40、50のいずれか**の場合」 used to
parse to `values: [10,20,30,40,50]` **and** `count: 10, cost_total: 10` — the list correct, the
scalar derived from its first member narrowing it. `_infer_comparison_kind_type` now derives the
scalar only when `not has_values` (both the 「合計」 branch and the `aggregate: total` branch), and
the compiled ability carries `values` alone. The engine never depended on the scalar for this
shape — `comparison.rs:135-170` keys on `values` and returns first — so 10/20 passed and 8/12
failed while the artifact was live; `reveal_hand_cost_total_grants_score_resolution_test.rs` pins
all four, including the 12 case that separates "exact set" from "10 or more".

### QA batch Q349–Q353 — baton price, same-cost deploy, empty-zone yell, standing recolour (2026-12-12)

Official batch scraped by `cards/scrape_qa.py` (`qa_data.json` 347 → 363; Q348 arrived in the
same scrape but is outside the named Q349–Q363 queue). Triage: `docs/QA_TRIAGE_Q349_Q363.md`.
27 new tests; three engine defects fixed end-to-end:

- **Q350 (FIXED)** — `turn/phases.rs`: the play-time wait-payment waited the two Printemps
  members but never recalculated constants, and baton grants register only for already-waited
  members during the constant pass. The just-waited ことり therefore carried no grant entry
  when the price was computed and the stacked play charged 11 (13−2−4) instead of the
  ruling's 6 (13−2−(4+1)). The payment arm now recalculates constants after waiting
  (`[Q350]` debug line). Both legs were already correct in isolation (7 and 8).
  Residual (pre-existing, not closed here): action GENERATION still prices this play
  without the not-yet-made payment (advertised 9, affordability gate at 9), so a real
  UI/bot at 6 energy is not offered the play it could pay for. The payment-only leg has
  priced this way since the payment step landed; closing generation pricing (price the
  best case when the source is a payable payment member) is separate work.
- **Q351 (FIXED)** — `ability/effects/move/source.rs` + `selection.rs`: a
  `cost_reference: previous_moved_card` deploy priced candidates at PRINTED cost, and the
  cost operator was dropped (`"="` read as `"<="`) for hand sources. 姫芽 at live hand cost
  18 was offered as the 20-cost redeploy Miracreation forbids. Candidates on
  `cost_reference` steps now price at effective cost under the effect's own operator, with a
  constants refresh before the snapshot (sequential steps do not recalculate between
  themselves). The operator-aware comparison is load-bearing: the first full-suite run
  caught the retrieve-cheaper shape (`emma_008_*`, 6 tests) that a hardcoded equality
  broke; `<` now prices correctly there too.
- **Q353 (FIXED)** — standing heart recolour for CONSTANT-derived hearts.
  `execute_transform_heart_colors` snapshot-recolours what the member has now; Q353 adds
  that source hearts gained afterwards through constant abilities (Setsuna's per-energy
  heart02, incl. energy moved under her by a later ライブ開始時) convert too, while Q333's
  one-shot gains keep their colour. Implementation: `GameModifiers::heart_recolour_conversions`
  records each source's constant bonus at conversion; the constant-heart apply step shifts
  only the delta above it — NEGATIVE below the snapshot level too, or dest hearts would
  phantom-count a vanished constant; the gain_heart expiry arm unwinds shifts with the
  snapshot, guarded to recolour-shaped item sets so an unrelated heart06 gain expiring
  mid-live cannot revert a standing conversion (`[Q353]` debug lines). A member with zero
  source hearts at resolution still registers (zero-amount dest marker item carries its
  expiry). The 5+ score gate stays the resolution-time snapshot count.

Q349 (two waited ことり grants never stack: 11−(4+1)=6, advertised and paid) and Q352
(refresh-emptied live zone ends the performance before the yell, rule 8.3.10) needed no
engine change — pinned as printed, each with isolation/distractor/decline legs.
Full suite after the Emma operator fix and the review edges (below-snapshot
unshift, moved==0 registration, mixed grantor state, P2-seat skip):
**5926 passed / 0 failed**.

### QA batch Q354–Q358 — surplus snapshot, yell-refresh timing, mutual cover, redebut lock, per-card watcher (2026-12-12)

19 new tests; two engine defects fixed end-to-end (full suite **5950 passed / 0 failed**):

- **Q355 (FIXED)** — `core/game_state/abilities/event_bus.rs`: `dispatch_deck_refreshed`
  enqueued only `WatchEvent::DeckRefreshed` autos. 花帆's watcher is a discard→deck
  ZoneChange placement, so a refresh outside the yell path (draw step / check timing)
  never fired it — the mid-yell path worked only because the yell code batches refreshed
  ids into `recently_moved_cards` itself. Dispatch now seeds the moved batch from the
  owner's deck (a refresh runs on an empty deck, so at refresh time the deck
  IS the batch) and enqueues discard→deck placement watchers, guarded (any-overlap
  with the live batch) so the yell path's own batch does not double-fire (Q339 stays
  green); entries carry the seeded deck as their moved snapshot, so a simultaneous
  other-seat refresh cannot clobber resolution. Pre-yell refreshes now grant in time and raise the
  yell; mid-yell grants still resolve after the count is fixed (Q355's ruling).
- **Q358 (FIXED)** — `core/game_state/abilities/trigger.rs::trigger_instance_count`:
  an `each_time` watcher whose condition names a concrete source zone now counts
  matching moved cards (type + group + heart colours) instead of returning the
  batch-pattern singleton. Chika's watcher enqueues once per failed Aqours live, so
  all three may go under her. The boundary is the condition's source: `preceding_moved`
  shapes keep the once-per-batch semantics (Q241 瑠璃乃 batch-discard = one event;
  the first full run caught exactly that regression in `q241_*`/`hs_pb1_003_*` and the
  narrowing fixed all three families). (The shared counting loop now also
  group-filters `preceding_moved` counts; the Q241 family's conditions carry no
  group filter, so it is inert there.)

Q354 (surplus snapshot frozen across Setsuna's live-success gain; allocation spends
heart02 on the colourless need, so surplus = total − 3), Q356 (two 小鈴 cover each
other through the baton window; resolution-time condition recheck carries it) and
Q357 (Izumi's redebut already tracks deployment) needed no engine change — pinned
as printed with isolation/distractor legs.

### QA batch Q359–Q363 — constituent name choice, tie-max look, purged reveals, fixed take (2026-12-12)

16 new tests; two engine changes (full suite **5966 passed / 0 failed**).
Q349–Q363
are now all pinned (Q348 arrived in the scrape but stays outside the named queue):

- **Q359 (REDESIGNED)** — name choice is constituent-level end to end.
  `util::qualifying_constituent_names`/`expand_constituent_candidates`: a constituent
  qualifies for a group when a single-name print of that character matches the
  group; deck distinct-by-card-name selects expand their pool to one entry per
  qualifying constituent (deduplicated by constituent, first instance as
  representative) — the composite name is never offered. The deck-select answer
  handler records the chosen constituent (`Selection::chosen_names`, occurrence-
  indexed over duplicate pool positions), threaded through `ConditionContext` into
  both name-match sites (`comparison.rs` previous_selected, `location.rs`
  zone-count-by-selected-name). Choosing 渡辺曜 now matches a milled LL card, and
  the LL representative pick cannot match a milled 鬼塚夏美 — the intersection-only
  shortcut this replaces would have granted that. Pool remains deck-derived
  (constituents of group-matching deck cards), preserving the certified idx591
  option counts for single-name decks.
- **Q362 (FIXED)** — `compound/sequential.rs`: removed the cycle134 take-count
  scaling for single-node per-unit LookAndSelect. The look scales (2 per other
  Guilty Kiss member); the take stays at the printed 1 — official ruling with 2
  others is look 4, take 1. Corpus scan: Yoshiko's shape was the scaling block's
  only reachable case (the idx462 two-step shape was already untouched). The
  cycle134 Yoshiko leg and the pb2-042 sailors leg (blind first-N take picks)
  were updated to take-by-identity under take=1.

Q360 (tie max colour: printed-base max, never summed), Q361 (purged revealed
cards leave the pool via `purge_revealed_snapshot`, the same primitive effect
moves use) and Q363 (leg independence at the 11/14 boundaries; ≥2-member gate
does not scale) needed no engine change — pinned as printed.
