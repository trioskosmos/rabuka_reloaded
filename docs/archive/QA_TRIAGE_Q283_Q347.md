# QA triage — Q283–Q347 (2026.11.11 batch)

Source: <https://llofficial-cardgame.com/question/searchresults/>
Scraped via `cards/scrape_qa.py` (JSON endpoint `/manage/rule-qa/list`).

- `cards/qa_data.json`: **282 → 347** entries (65 new, all dated `2026.11.11`).
- Raw new batch preserved in `cards/_new_qa.json`.
- **None of the 65 are referenced by Q-id in any test or src file** (`max Q in tests` was Q282).

## ⚠ The coverage number will lie

`cards/test_inventory.py::build_qa_coverage` marks a ruling "covered" if its **Q-id appears**
*or* **any related card number appears** anywhere in `engine/src` + `engine/tests`.
58 of these 65 have at least one related card already mentioned somewhere, so the report will
jump to ~99% covered while almost none of the *rulings* are actually pinned.
The 7 that will correctly show as uncovered are exactly the pure-general ones (Q283–Q289).

Treat the QA % as a "has anyone touched this card" signal, not "is this ruling tested".

## Tiers

| Tier | Meaning | Count |
|---|---|---|
| **G** | General rule — engine-wide, survives card rotation. Belongs in `engine/tests/test_modules/rules/`. Highest value. | 30 |
| **F** | Mechanic family — one shared code path, several cards exercise it. | 14 |
| **C** | Card-specific — only this card's printed text. Lowest value, cheapest to write. | 21 |

## Verified engine gap

**Q284 — `[橙ハート]` can pay `[橙]` or `[無]` required hearts.**
Current code drops orange entirely: `HeartColor::Orange.index() == 8` sits outside the `[u8; 8]`
heart pool, and `engine/src/turn/live/cheer.rs:124` guards `if idx < 8`, so an orange heart
contributes nothing to any bucket — including the colourless (heart0) bucket that Q284 says it
*does* satisfy. `engine/src/core/card/data.rs:96` documents that guard as intentional, citing
rules 2.1.1.4 / 8.3.16.1.1 (which Q285/Q286 confirm). **Q284 contradicts it.**
Needs a rules decision before a test can be written — either the guard is wrong, or Q284 is
about a narrower case than it reads. This is the one item that may require engine work.

Everything else in the batch has a plausible existing handler (`count_distinct_cost` exists for
Q328, DUO base-number matching exists for Q331/Q313/Q314, the `idx < 8` orange *blade-heart*
grant path exists for Q327). Those need boundary pins, not new machinery.

---

## Full worklist

Status key: **P** = behaviour already pinned in `rules/ver109_bp08_test.rs` (add a Q-id comment) ·
**H** = generic handler exists, needs a boundary/negative test · **GAP** = verified engine gap ·
**N** = no handler found, needs investigation first.

| Q | Tier | Family | Scenario to pin | Status |
|---|---|---|---|---|
| Q283 | G | orange heart | `[橙ハート]` = orange heart icon, printed as a stacked blade-heart; same heart as orange | H |
| Q284 | G | orange heart | orange heart pays `[橙]` **and** `[無]` requirements | **GAP** |
| Q285 | G | orange heart | `[ALL]` / wildcard can never be treated as orange | H |
| Q286 | G | orange heart | "choose any heart colour" cannot pick orange | H |
| Q287 | G | trigger queue | one pending live-start ability emptying the live-card zone does not stop the others resolving | H |
| Q288 | G | trigger timing | member appearing via a live-start ability does NOT trigger its own live-start | H |
| Q289 | G | trigger timing | member appearing via a live-success ability does NOT trigger its own live-success | H |
| Q290 | C | HS-sd1-006 | 登場 condition met with any of 瑠璃乃/吟子/小鈴 + all energy active | H |
| Q291 | C | SELF CONTROL!! | opponent still scores +1 after the first player moves their live card out | H |
| Q292 | G | "resolved" defn | ability that fired but did nothing still counts as 解決 (observers trigger) | H |
| Q293 | G | negation | disabled ability does not trigger "解決するたび" observers | H |
| Q294 | G | センター | 【センター】 abilities never trigger outside the centre area | H |
| Q295 | F | cost modification | 嵐千砂都 −3 stacks on a hand-size cost; 11-card hand → cost 8 | H |
| Q296 | C | SP-bp5-004 | energy placed during the energy phase does not trigger the 自動 | H |
| Q297 | F | unit exclusion | cost-2 スリーズブーケ does NOT satisfy "cost ≥4 non-スリーズブーケ" | H |
| Q298 | F | unit exclusion | a member of a *different* unit DOES satisfy it | H |
| Q299 | F | unit exclusion | a member with **no** unit DOES satisfy it | H |
| Q300 | C | bp6-006 | all-revealed-match either clause → take a μ's card + 3 blades | H |
| Q301 | C | sd1-006 | revealed live card returns to hand, success-zone placement still legal | H |
| Q302 | F | group vs unit | all-『Aqours』 live cards satisfy it regardless of unit (Guilty Kiss ok) | H |
| Q303 | F | group vs unit | 『Saint Snow』 is NOT 『Aqours』 → no ALL hearts | H |
| Q304 | F | cost modification | 常時-fixed cost 10 is treated as cost 10 by other abilities | H |
| Q305 | F | cost modification | 嵐千砂都 reduction applies to a printed-11 LL-bp7-001 → 8 | H |
| Q306 | C | S-bp7-005 | no other 『Aqours』 member → cannot activate | H |
| Q307 | C | S-bp7-005 | selecting an 『Aqours』 member with no 登場 ability is legal | H |
| Q308 | G | condition semantics | "appeared" is satisfied but "appeared from the waiting room" is not | H |
| Q309 | C | N-bp7-011 | empty discard still allows the −2 | H |
| Q310 | G | sequencing | play-cost processing completes before the baton-touch discard; no deck-bottom return | H |
| Q311 | F | turn-1 per instance | N copies of the same 【起動】【ターン1回】 = N uses | H |
| Q312 | G | name identity | same card **name**, different card number, is selectable | H |
| Q313 | G | DUO semantics | DUO card counts once for a count condition → score 10 | H |
| Q314 | G | DUO semantics | DUO card is not "凛 *and* 花陽" for a "another member" condition | H |
| Q315 | G | cost at trigger | already-waited at trigger time → the wait cost cannot be paid | H |
| Q316 | G | negation | negating an already-negated ability does not satisfy "if negated" | H |
| Q317 | F | extra-cheer chain | two copies of the same 自動 chain: 2nd counts cards revealed by the 1st | H |
| Q318 | F | extra-cheer chain | two different additional-cheer abilities, either order, both legal | H |
| Q319 | G | static cost | 常時-made cost 13 is visible to another card's ability | H |
| Q320 | C | pb2-012 | may wait the baton-touch source as part of playing | H |
| Q321 | G | all-or-nothing cost | one unpayable part → the whole activation is illegal | H |
| Q322 | G | 常時 re-eval | 常時 score is re-checked at score comparison, after live-success effects | H |
| Q323 | G | yell window | no extra cheer after the cheer step ended | H |
| Q324 | C | pb2-039 | all members waited → +10 reveal | H |
| Q325 | C | pb2-039 | no member holds a blade → +10 reveal | H |
| Q326 | G | static cost | a WAITED baton source still gets the −5 | H |
| Q327 | F | blade colour conv. | two live-start conversions resolve in the player's order; last one wins | H |
| Q328 | F | distinct-cost count | 11+2+2 cost under-cards count as **2** (distinct cost values) | H |
| Q329 | G | "up to N" | activating and choosing 0 is legal | P |
| Q330 | C | bp8-021 | yell-revealed + live-zone cards are discarded *before* the 自動 fires | P |
| Q331 | G | DUO semantics | DUO counts as one of its two names → always 1 blade | H |
| Q332 | C | N-bp8-009 | refresh during cost payment → do as much as possible | H |
| Q333 | G | layering | colour change is a snapshot; hearts gained later keep their own colour | H |
| Q334 | G | phase scoping | hearts gained during win/lose judgment never become surplus | H |
| Q335 | G | leave-play window | baton touch DOES open the "no other DOLLCHESTRA" window → leaves play | P |
| Q336 | G | leave-play window | rule-based placement into the same area never opens the window → stays | P |
| Q337 | C | S-bp2-006 | may select it; it then leaves play on its own 自動 | P |
| Q338 | G | trigger ordering | baton touch and effect-placement both queue 登場 + 自動; player picks order | P |
| Q339 | G | trigger source | 自動 triggers on refresh | P |
| Q340 | G | partial resolution | hand ≤5 → no discard, nothing happens | P |
| Q341 | G | cost definition | 登場-ability cost = everything before the "：" | H |
| Q342 | G | gained abilities | 起動 may gain+fire a 登場/ライブ開始時 ability; it cannot then also fire at its own timing | H |
| Q343 | C | HS-bp8-004 | discard-from-hand impossible → no draw | H |
| Q344 | C | HS-bp8-004 | baton source wasn't 徒町小鈴 → gained 登場 ability does not fire | H |
| Q345 | F | gained abilities | gained 登場 ability fires **without** paying its cost | H |
| Q346 | C | HS-bp8-004 | pb1-020's hand-discard is not a cost, so it is optional | H |
| Q347 | F | 起動 lock | HS-bp8-007 locks only cost ≤4 members' own 起動; a gained one on a cost >4 member still fires | H |

---

## Status after the rules pass

The tiers below are the original triage. This section records what is now
actually pinned, with the file that pins it, so the table above is not mistaken
for a progress tracker.

### Pinned (test files, all green)

| Q | File |
|---|---|
| Q283–Q286 | `engine/tests/test_modules/rules/conditions/q283_q284_q285_q286_orange_heart_rulings_test.rs` |
| Q287 | `engine/tests/test_modules/rules/trigger_paths/q287_live_zone_emptied_other_live_starts_test.rs` (2, with intact-zone control) |
| Q288, Q289 | `engine/tests/test_modules/rules/trigger_paths/q288_q289_same_timing_newcomer_test.rs` (5, with positive controls) |
| Q291 | `engine/tests/test_modules/rules/trigger_paths/q291_reveal_pool_not_live_zone_test.rs` (2) |
| Q295, Q304, Q305, Q319 | `engine/tests/test_modules/rules/conditions/q295_q304_q305_q319_effective_cost_test.rs` + the two baton test files (engine fixes recorded in FINDINGS) |
| Q296, Q316 | `engine/tests/test_modules/rules/conditions/q296_q316_watcher_edge_tests.rs` (2) |
| Q306–Q308 | `engine/tests/test_modules/rules/conditions/q306_q307_q308_yayoi_startup_test.rs` (3) |
| Q309, Q310 | Q-id comments on `play_cost_shuffle_discount_pl_n_bp7_011_test.rs` and `shuffle_waitroom_members_optional_play_discount_test.rs` |
| Q320, Q321 | Q-id comments on `pb2_play_time_wait_payment_pl_pb2_012_test.rs` and `ver109_bp08_test.rs::start_ability_is_rejected_without_a_hand_card_to_discard` |
| Q322, Q328, Q333, Q334 | `pb2_two_mus_members_live_or_success_zone_score_pl_pb2_038_l_test.rs`, `ver109_bp08_test.rs`, `ver109_bp08_wave12_test.rs` |
| Q324, Q325 | `pb2_yell_plus_ten_when_two_mus_success_pl_pb2_039_l_test.rs` (2 new board cases) |
| Q290 | `engine/tests/test_modules/rules/conditions/q290_hime_debut_tutor_test.rs` |
| Q292–Q294 | `engine/tests/test_modules/jidou/ability_watch/q292_q293_q294_resolution_watcher_edge_cases_test.rs` |
| Q297–Q299 | `engine/tests/test_modules/rules/conditions/q297_q298_q299_unit_exclusion_test.rs` |
| Q302–Q303 | `engine/tests/test_modules/rules/conditions/q302_q303_group_vs_unit_test.rs` |
| Q312 | `engine/tests/test_modules/effects/deck_order/s_cl1_012_kiseki_hikaru_per_unit_same_name_test.rs::q312_a_same_name_live_with_a_different_card_number_is_selectable` |
| Q313 | `engine/tests/test_modules/rules/conditions/q313_duo_counts_once_for_distinct_name_score_test.rs` (5) |
| Q314 | `engine/tests/test_modules/effects/state/wait_activation/self_wait_named_gate_draw_two_discard_one_reactivate_pl_pr_022_pr_test.rs` (2) |
| Q331 | `engine/tests/test_modules/rules/conditions/q331_duo_is_one_name_for_name_exclusion_test.rs` |
| Q339 | `engine/tests/test_modules/rules/trigger_paths/q339_refresh_triggers_waitroom_to_deck_auto_test.rs` |
| Q340 | `engine/tests/test_modules/jidou/debut/q340_discard_until_six_edge_cases_pl_hs_bp8_003_r_test.rs` |
| Q341, Q343 | `engine/tests/test_modules/rules/conditions/q341_q343_cost_is_before_the_colon_test.rs` |
| Q345, Q346 | `engine/tests/test_modules/rules/conditions/q345_q346_gained_debut_ability_without_cost_test.rs` |

### Engine changes this pass produced

Seven of the rulings were not test problems — the engine was wrong.

1. **Q284 — orange hearts were dropped from every bucket.** `cheer.rs` guards
   `idx < 8`, and `HeartColor::Orange.index() == 8`, so an orange heart never
   reached the requirement pool even though rule 2.11.3 counts total icons.
   Fixed in `cheer.rs` (fold into `owned_hearts` + `total[0]`, deliberately NOT
   into the blade-heart colour array) and `scoring.rs` (fold into `pool[0]`).
2. **Q339 — a refresh produced no movement event.** `reveal_yell_cards` called
   `player.refresh()` directly, so 花帆's 「控え室にあるカードがデッキに置かれた
   とき」 watcher never saw it. `LivePerformanceData` now carries `refreshed_ids`
   and `phases.rs` publishes them as one movement batch before the 8.3.13 scan.
   Fixing this also exposed a second defect: the `location_condition` encoding of
   that clause (`locations: [discard, deck]`, no count) fell through to a
   `discard ∪ deck` COUNT, which is ≥1 for any real deck — the clause read as
   permanently true. `evaluate_multi_location_condition` now treats the two-zone
   `location: A` + `locations: [A, B]` shape as a PLACEMENT test.
3. **Q303 — 『Saint Snow』 counted as 『Aqours』.** `card_series_matches_group`
   answers "Aqours" from the `ラブライブ！サンシャイン!!` series line, which every
   Saint Snow card carries. Membership stays as it is (a Saint Snow card IS an
   Aqours-series card); the fix is that 「〜のみ」 is EXCLUSIVE, so
   `evaluate_all_members_condition` now also requires
   `!card_has_group_outside(…)`. A sub-unit (『Guilty Kiss』, Q302) is a
   refinement and is not "outside", which is what keeps Q302 green.
4. **Q345 / Q346 — the gained 登場 ability was never fired.** `_try_ability_activation`
   matched the verb as `を発動させ`; this clause joins it with に
   (「支払わずに発動させる」), so the clause fell through to the generic
   `modify_cost` rule. The verb now matches either way and emits
   `skip_cost: true` + `source_card: "self_gained"`. On the engine side a waived
   cost is its own queue-entry state (`cost_waived`), settled but NOT paid, so
   Q345's self-wait and hand discard are skipped while a 「そうした場合」
   consequence still does not fire (Q343). Two incidental defects fell out of the
   tests: the 起動's cost-limit condition summed a whole waitroom's costs, and
   大沢瑠璃乃's 「これにより置いた枚数分」 was decoded as `previous_draw`.

### Engine fixes from the DUO/name-identity cluster (2026-11-24)

Five more engine defects were fixed when the DUO rulings were pinned:

5. **Q313 — a self-targeted per-unit score applied to nobody.** 039 computes +N
   from μ's member names correctly (`[DISTINCT_MEMBER_NAMES] … units=1`) but the
   effect's `card_type: member_card` — the COUNT predicate — was also used to
   build the RECIPIENT pool, so a LIVE could never receive the score. A
   self-target now uses the activating card alone and skips the count filter.
6. **Q314 — one DUO card satisfied both halves of 「凛と花陽がいる」.** A compound
   AND of character-scoped location conditions now requires DIFFERENT cards for
   each named member, via a small distinct-representative matching (greedy is
   wrong: the DUO can cover 凛 while the separate RIN is needed for it).
7. **Q331 — a selected DUO excluded neither of its names.** `resolve_excluded_names`
   used the compound `星空 凛&小泉花陽` string, so both opponent halves were
   "different" and SUNNY DAY SONG granted +2 instead of +1. One canonical
   constituent is now used for the whole comparison. Q312 needed no fix — the
   full `name_key` equality already selected the differently-numbered same-name
   print; it now has a test.

### Engine fix from the trigger cluster (2026-11-24)

8. **Q291 — SELF CONTROL!! compared revealed cost, not revealed live count.**
   Its `comparison_condition` has `card_type: live_card` and no `location`, so
   the location-empty fallback summed the revealed cards' COSTS (0 for lives)
   on both sides: `0 > 0` forever. `yell_revealed_live_count` now counts the
   owner-scoped yell reveal buffer for both the left side and the
   `comparison_target: opponent` right side. The move-away case and the tie
   control are pinned in `q291_reveal_pool_not_live_zone_test.rs`.
   Q288/Q289 needed no engine change — the earlier "no exercisable pair"
   conclusion was wrong, and the corrected pair has 5 tests with positive
   controls.

### Still open (honest status after the audit, 2026-11-25)

The earlier "None" claim was disproven by a read-only audit against
`cards/qa_data.json`. Current, evidence-backed status:

| Ruling | Status | Evidence |
|---|---|---|
| Q327 | FIXED | Was pinned to the OPPOSITE of `qa_data.json:406`. Engine is last-wins again; `q327_live_start_blade_colour_order_test.rs` now asserts Rin→VIVID ⇒ Blue, VIVID→Rin ⇒ Yellow. |
| Q329 | HARD | `honoka_bp8_010_two_at_most_allows_zero` pins the zero-selection boundary; added the `/// Q329` doc comment. |
| Q335 | HARD | `q335_q336_kosuzu_leave_play_window_test.rs` drives the baton touch; required two real fixes: the parser decoded 「このメンバーを控え室に置く」 as `source: hand`, and the baton-touch handler now processes state-based 自動 in the old-gone/new-not-landed window. |
| Q337 | HARD | `q337_yoshiko_deploys_kosuzu_who_then_leaves_play_on_her_own` — selectable from waitroom, then her own 自動 moves her back. Same parser fix. |
| Q330 | HARD | `q330_q332_success_zone_trigger_test.rs` walks a real live/victory transition and asserts, while 奇跡's look-4 prompt is open, BOTH halves: the other live-zone card and the yell-revealed cards are already in the waiting room and the live zone is empty. Engine fix moved resolution-zone yell cards to waitroom before the auto fires. |
| Q332 | FIXED + PINNED | Deck-bottom COST moves now allow an empty deck (Rule 10.2.1) and refresh immediately after the cost commits. `q332_refresh_during_live_start_cost_skips_the_waitroom_leg` pins leg 1 running and leg 2 skipped. |
| Q338 | PINNED | `q338_sayaka_deploys_hime_both_autos_pending_player_orders_them` — さやか's 起動 deploys 姫芽; both 姫芽's 登場 and 小鈴's 自動 appear in the simultaneous-auto prompt; resolving 姫芽 first lets her tutor while 小鈴 is staged. |
| Q336 | HARD | `q336_non_baton_occupied_deploy_keeps_kosuzu_on_stage` checks the generated action offers a non-baton play into 綴理's occupied slot at FULL cost, executes it (rule 10.5.1 sends 綴理 to waitroom after the arriver lands), and asserts 小鈴 stays on stage — no transient "no other DOLLCHESTRA" window. Engine fix added the non-baton occupied-area play path. |
| Q287 | PARTIAL | `q287_live_zone_emptied_other_live_starts_test.rs` drives the real live-start scan and resolves the ordering prompt, but still models the emptied live zone by clearing it manually rather than through a game action. |
| Q341 | HARD | `q341_the_colon_decides_what_is_a_cost` now drives the 起動 behaviorally: 桂城 泉's pre-colon self-wait + hand discard are waived when the gained 登場 fires, while the post-colon look-5 optional take is still offered. No longer a structural `ability.cost.text` assertion. |
| Q313 | HARD | `q313_printed_total_is_ten` asserts the printed total 10. |

The `TEST_INVENTORY.json` `qa_rulings.covered = 347/347` figure counts incidental
card-number mentions and is NOT proof of behavioural coverage.

---

## Recommended order

1. **Q284** — resolve the rules conflict first; it is the only item that may need engine code.
2. **Tier G** (30) — one file each under `engine/tests/test_modules/rules/`, or batch the
   trigger-timing ones (Q287–Q289, Q292–Q294) into one `general_procedure_qa_rulings_test.rs`
   extension, matching how Q139/Q138/Q37 are already handled.
3. **Tier F** (14) — one test per family, driving every card in the family through the same
   assertion. Cheapest coverage per line.
4. **Tier C** (21) — one small file per card under the topical `per_card/` module.
5. **Tier P** (11 already pinned in `ver109_bp08_test.rs`) — add a `/// Qnnn —` doc comment so
   the coverage tool credits them by Q-id rather than by incidental card mention.

Afterwards regenerate with `python cards/test_inventory.py` and check that the QA section moved
for the *right* reason (Q-id hits, not card-number hits).
