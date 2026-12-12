# QA triage — Q349–Q363 (2026.12.11 batch)

Source: <https://llofficial-cardgame.com/question/searchresults/>
Scraped via `cards/scrape_qa.py` (JSON endpoint `/manage/rule-qa/list`).

- `cards/qa_data.json`: **347 → 363** entries (16 new, all dated `2026.12.11`).
  Q348 arrived in the same scrape; the named queue for this pass is Q349–Q363.
- Raw new batch preserved in `cards/_new_qa.json`.

## Status

| Q | Scenario to pin | Status |
|---|---|---|
| Q349 | Two waited bp8-003 ことり baton into an 11-cost μ's member: price 6, grant does not stack (advertised + actually paid) | **Pinned** — `q349_kotori_grant_does_not_stack_test.rs` (5 tests, no engine change) |
| Q350 | pb2-012 play-time wait payment × bp8-003 granted baton reduction stack: 13−2−5=6 | **Pinned, engine fixed** — `q350_baton_grant_and_wait_payment_stack_test.rs`; `phases.rs` recalculates constants after the payment wait |
| Q351 | Miracreation same-cost deploy reads the candidate's LIVE hand cost (姫芽 18≠20 with another Miracula staged; 20=20 alone) | **Pinned, engine fixed** — `q351_miracreation_same_cost_uses_live_hand_cost_test.rs`; effective-cost + operator-aware `cost_reference` pricing in `move/source.rs`/`selection.rs` |
| Q352 | Rina live-start refresh empties the live zone → no yell (8.3.10), no snapshot | **Pinned** — `q352_rina_refresh_empty_zone_no_yell_test.rs` (+ refill control, non-live/score-3 distractors, decline) |
| Q353 | Solitude Rain recolour converts constant-gained heart02, incl. later constant increases (Q333 one-shot contrast) | **Pinned, engine fixed** — `q353_solitude_rain_constant_hearts_recolour_test.rs`; standing conversion in `heart.rs`/`game_modifiers.rs`/`modifiers.rs`/expiry |
| Q354 | Circle of Love surplus snapshot frozen at performance end vs Setsuna live-success heart gain | **Pinned** — `q354_circle_surplus_snapshot_frozen_test.rs` (surplus 3/5/2/0 legs, Setsuna-first ordering; no engine change) |
| Q355 | Kaho auto triggers on refresh DURING yell but resolves after (no yell-count effect) | **Pinned, engine fixed** — `q355_yell_refresh_blades_resolve_after_yell_test.rs`; `event_bus.rs` DeckRefreshed dispatch now also enqueues discard→deck placement watchers (pre-yell refreshes grant in time; yell-path double-fire guarded) |
| Q356 | Two Suzu treat each other as other DOLLCHESTRA — no auto discard on third member's baton | **Pinned** — `q356_two_kosuzu_mutual_dollchestra_test.rs` (no engine change; resolution-time condition recheck carries the ruling) |
| Q357 | Redebuted-via-Izumi member counts as debuted this turn — cannot baton same turn | **Pinned** — `q357_izumi_redebut_baton_block_test.rs` (no engine change; redebut already tracks deployment) |
| Q358 | Failed live's 3 Aqours lives may all go under Chika | **Pinned, engine fixed** — `q358_chika_three_failed_lives_under_test.rs`; `trigger.rs` per-card multiplicity for concrete-zone `each_time` (Q241 `preceding_moved` batch shapes unchanged) |
| Q359 | Kanan name pick: 9 single Aqours names only; multi-name card containing the pick still matches | Pending (Batch C) |
| Q360 | Dia max-heart tie: look equals the single max colour count, never the sum | Pending (Batch C) |
| Q361 | You live-success counts only cards STILL revealed by the yell | Pending (Batch C) |
| Q362 | Yoshiko debut with 2 other Guilty Kiss: look 4, take 1 | Pending (Batch C) |
| Q363 | Braveheart Coaster two-leg totals (hands ≥12 / energies ≥15), Q scenario = energy leg only | Pending (Batch C) |

Engine fixes from Batch A are recorded in `docs/FINDINGS.md`
("QA batch Q349–Q353"). Note the inventory coverage % counts related-card
mentions, not rulings pinned — use this table as the pinned-ruling record.
