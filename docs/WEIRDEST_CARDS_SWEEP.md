# 20 weirdest cards - fault sweep

Ranked by structural oddity in `cards/abilities.json` (any-number chains,
under-member moves, dynamic counts, per-unit payoffs, deferred gates).
Each card gets: parsed-vs-printed check, focused engine test, bot check when
the card has a prompt the bot answers, and a fix if a fault is found.

Status: DONE = verified, FAULT = defect found and fixed, OPEN = not yet swept.

| # | Card | Oddity | Status |
|---|---|---|---|
| 1 | PL!N-bp3-025 Awakening Promise | any-number under-member recycle + per-unit hearts | DONE (earlier) |
| 2 | PL!SP-bp5-025 常夏☆サンシャイン | any-number pay_energy + per-unit score | FAULT - BOT-ANYNUM-CHAIN fixed |
| 3 | PL!S-bp3-003 松浦果南 | any-number hand discard + per-unit blades | DONE - 4 new tests |
| 4 | PL!-pb1-008 小泉花陽 | any-number wait + per-unit draws | DONE - engine covered, bot test added |
| 5 | PL!N-bp7-026 Just Believe!!! | any-number discard + dynamic select count | DONE - 9 existing tests |
| 6 | PL!N-sd2-027 決意の光 | any-number wait + per-unit score | FAULT - PER_UNIT-COST-WAITED fixed |
| 7 | PL!N-bp5-012 | place under member + dynamic under count | DONE - 18 existing tests |
| 8 | PL!-pb2-017 | place under + per-unit discard | DONE - 11 existing tests |
| 9 | PL!S-pb2-001 千歌 | under-member move + per-unit card | DONE - 7 tests (under failed live, blades per under) |
| 10 | PL!N-bp4-004 朝香果林 | dynamic select over opponent waited members | DONE - 5 new tests (both abilities, filters, max) |
| 11 | PL!HS-bp1-005 | any-number discard + dynamic previous moved | DONE - 5 existing tests (per-unit cost Q249) |
| 12 | PL!S-bp5-003 | any-number discard + dynamic previous moved | DONE - 7 existing tests (group filters, decline) |
| 13 | PL!HS-pb1-003 大沢瑠璃乃 | any-number discard + dynamic count +1 | DONE - 5 existing tests (k=2, k=0, discard events) |
| 14 | PL!N-bp7-005 宮下愛 | choice + place under | DONE - 5 existing tests |
| 15 | PL!S-pb2-002 桜坂しずく | any-number waitroom cost + per-unit energy | FAULT - COST-MIN-COUNT fixed |
| 16 | LL-bp2-001 渡辺曜&鬼塚夏美&大沢瑠璃乃 | any-number discard + per-unit discard | DONE - 8 existing tests (read in full) |
| 17 | LL-bp6-001 南ことり&黒澤ダイヤ&徒町小鈴 | any-number discard + per-unit discard | DONE - 3 existing tests (Q246 heart colours) |
| 18 | PL!HS-sd1-020 | any-number discard + per-unit blade | DONE - 5 existing tests |
| 19 | PL!N-bp8-027 秘密になれ僕らの夢 | choice + place under | DONE - had ZERO tests; 4 added |
| 20 | PL!-bp6-003 南ことり | optional under-member move | DONE - 20 existing tests |

All 20 rows are now closed: every card either has a dedicated behavioural
test file covering its oddity, or received new tests in this sweep.

## Faults found

- BOT-ANYNUM-CHAIN (PL!SP-bp5-025): the chooser priced any-number prompts one
  card at a time, so chain payoffs were invisible and the bot always answered
  "Done". Fixed in `choice_eval.rs`; baseline proven by stashing the fix.
- COST-MIN-COUNT (PL!S-pb2-002): `check_zone_cost_availability` required the
  full printed count of matching cards even for 「N枚まで」 (any_number/max)
  costs, so a legal 1-card payment was refused outright - the activation
  silently did nothing (no prompt, no move, no energy). Fixed: the minimum is
  1 for ceiling costs. Regression test `one_available_card_still_offers_the_payment`
  fails before the fix and passes after.
- PER_UNIT-COST-WAITED (PL!N-sd2-027): `modify_score`'s per-unit count used the
  legacy zone tally, which ignored `per_unit_source: this_cost_waited` - it
  counted EVERY member on stage (including non-『虹ヶ咲』 and already-waited
  ones). The draw path already had the arm; the score path now threads
  `last_cost_waited_members` in the same way it threads `last_energy`.
  `pl_n_sd2_027_p_non_niji_member_not_offered` and
  `pl_n_sd2_027_p_preexisting_wait_does_not_count` fail before, pass after.

## Gate

`cargo test --tests` after the last change (2026-12-19): **6,161 tests, 0
failed** across all 9 roots - 46 + 117 + 4026 + 218 + 549 + 299 + 0 + 766 + 140.
