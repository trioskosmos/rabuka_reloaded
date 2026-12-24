# C test-corpus audit -- is the C port's test suite evidence of card behaviour?

> **ROLE (updated 2026-12-24):** audit of why a green C sweep is only partial
> evidence — kept for reference. **Owner decision 2026-12-24: the harness/verdict/
> `EXPECTED_GAP` remediation items below (fork `WIFSIGNALED` exit-status plumbing,
> `n_assert` in `verdicts/*.json`, `coverage_gate` assertion checks, mass
> `EXPECTED_GAP` burn-down, deleting `zzprobe_shioriko`) are explicitly DEFERRED and
> NOT wanted now.** Cross-engine verification is planned via differential trace
> replay in `docs/C_PORT_MASTER_PLAN.md` Part 2 (which compares real engine state
> directly and does not rely on these harness verdicts). Do not re-propose the
> deferred items as top-priority work.

Written 2026-12-23. Read-only audit of `engine_c_wip/tests` against the Rust oracle
(`engine/`) and the printed card texts. No test or engine file was edited.

STATUS: COMPLETE -- all 10 cluster audits are recorded below (2026-12-23).

## 1. What was asked

"Go examine if the C tests actually show things working as written on the cards or if
they are just bullshit. Go through every type of ability. Note the issues."

## 2. Method

- Read the port docs: `engine_c_wip/PORT_STATUS.md`, `TESTING.md`, `DESIGN_AUDIT.md`,
  `docs/RAM_AUDIT_2026-12-23.md`, plus `engine/tests/WRITING_TESTS.md` (the bar the Rust
  corpus is held to).
- Read the harness: `include/test_game.h`, `src/test_game.c`, the per-suite CHECK macros,
  fork/flat process models, `tools/verdict_runner.c`, `tests/test_coverage_gate.c`.
- Measured the corpus mechanically (see section 4).
- Split the 234 suites across ten independent audit agents, each given the same rubric:
  for every assigned suite, read the header + registry, deep-read case bodies, and
  classify each case as SOLID / PARTIAL / VACUOUS / GAP-PINNED / SUSPECT-FIXTURE, with
  file:line evidence, and note per ability action whether the exact number/target/zone
  is asserted.
- Spot-checked the highest-severity agent claims by hand before recording them
  (marked VERIFIED below).

## 3. Harness-level findings (lead, measured)

H1. **A passing parity suite can run zero tests and still pass.**
`test_parity_sequential.c:2867-2987`: the exit code is
`(n_tests_failed || n_tests_crashed || setup_bugs) ? 1 : 0`. An empty or broken case
registry exits 0. The suite count printed is not gated by anything.

H2. **The assertion counter is always 0 in the parent process of fork suites.**
`test_parity_sequential.c:2984` prints `assertions`, but assertions are counted in the
forked child (the log's per-case lines show 18, 20, 15... assertions). The parent never
aggregates them (unlike `test_ability_coverage_live_hearts.c`, which pipes child totals
back). Every `verdicts/*.json` in the corpus has `n_assert = 0` -- all 243 of them --
because the verdict runner only sees the parent summary. So the machine-readable corpus
cannot distinguish "500 assertions ran and passed" from "nothing ran".

H3. **The coverage gate does not gate coverage.** `test_coverage_gate.c` G1-G5 check
manifest-vs-glob, tally arithmetic, corpus-total reconciliation, one verdict per suite
and verdict counts. None of them can see an assertion-free suite. `PASSED` only means
"exit 0 and no result lines".

H4. **Gap-only cases are counted as passes.**
`test_parity_recover_live.c:2960-2963` increments `n_ok` for a child that exits
CHILD_GAPS_ONLY; its final exit is `n_failed` only (`:3165`). An `EXPECTED_GAP` is by
construction non-failing. Corpus-wide there are **153 EXPECTED_GAP call sites in 37
suites** and 90 GAP/ok+gaps lines in the current logs.

H5. **`make run-all-tests` has a real suite manifest** (Makefile): a suite name that does
not exist refuses loudly instead of reading as passing. Good -- but it protects the
suite NAME, not the assertions inside it.

H6. **Orphaned test files.** `tests/ported/ability_golden_test.c` and
`tests/ported/self_wait_discard_niji_live_recovery_test.c` are not compiled by any target
(`run-all-tests` globs `tests/test_*.c`). The golden test is also stale: it pins
`abilities.json` at 10 top-level keys while the current file has 7. Dead test code.

H7. **A probe suite is in the gate.** `tests/test_zzprobe_shioriko.c` says
"TEMPORARY PROBE (delete after diagnosis)" in its header, contains no assertions, and
is green.

H8. **Latent identity/copy-pool traps.** `test_id()` is the shared template id
(`src/test_game.c:168-171`) -- the same instance in two zones is a documented alias
trap. `test_new_id()` draws from a process-global monotonic pool that runs dry after
~1457 allocations and is never reset by 50 flat suites that use it
(`src/test_game.c:172-204`). No current log shows exhaustion except `harness_self`'s
deliberate probe, but a suite can silently reach the state where every identity
assertion becomes vacuously true.

H9. **`null_effect_guard` runs on an uninitialised template.**
`test_null_effect_guard.c:225` mallocs `GameState *tmpl` and `:251` memcpys it into every
forked child without initialising it. The case bodies set `sh->assertions = 1` and only
record results; the parent compares NULL-effect vs empty-effect outcomes. The oracle is
indeterminate state (UB), even if it happens to work.

## 4. Corpus metrics (lead, measured on the current tree)

- 234 suites; 231 PASSED, 3 FAILED, 9 stale INCONCLUSIVE probe verdicts.
  Current reds: `parity_search_reorder`, `parity_score_per_card2`,
  `parity_zones_position` (exit 127 -- a spawn failure, not an assertion).
- 2 789 registered cases were parsed statically; 20 have no assertion transitively
  (most are false positives: helpers record shared counters read by the parent, e.g.
  `null_effect_guard`). The only whole suite with no assertion at all is
  `zzprobe_shioriko`.
- 22 `CHECK(1, ...)`-style assertions in 13 suites; 259 `CHECK(x >= 0)` monotonic
  assertions in 82 suites; 406 `if (pending...)` soft guards in 62 suites; 332
  `while (pending...)` catch-all drains in 112 suites (many are bounded drains, not all
  are blind).
- Ability-card reach: **1142/1142 ability-bearing cards are named somewhere in C test
  code** (independently reproduced with the official tool's method, including
  `\xEF\xBC\x8B`-escaped card numbers). This is card-LEVEL reach, not behaviour: the
  official `tools/ability_coverage.py` header itself calls naming "necessary, not
  sufficient".
- Rust-corpus mapping: `tools/rust_corpus_coverage.py` reports 1298/1362 Rust test
  files "referenced" (95.3%), but its method counts every `.rs` under a cited
  DIRECTORY as referenced. Counting files individually named in C tests gives
  **885/1304 (68%)**; 419 Rust test files are never named at all.
- Caveat on reach metrics: a naive scan of quoted card-number literals undercounts,
  because prints carrying the fullwidth plus are written as `\xEF\xBC\x8B` escapes
  (`"PL!-pb2-010-P\xEF\xBC\x8B"`). The official base-number substring method is the
  correct one and gives 1142/1142; the earlier "29 cards missing" figure from a
  literal-only scan was an artifact and must not be quoted.
- Ability-text coverage is not evenly deep: the card-level census says every ability
  has SOME print named somewhere, but a card can be named as filler or in a setup
  fixture while its ability's multi-leg text is only tested on one leg (see the
  cluster audits: `s_pb2` 008/038, `live_hearts` T bonus leg, `dups` s3 curve).

## 5. Cluster audits (independent audit agents)

Each report below is the agent's own, recorded verbatim. Its evidence was spot-checked
by the lead where marked VERIFIED.

### 5.1 ability_coverage, first half (25 suites)

- **aqours_live_start**: 14 | SOLID | Five cards, each with exact-value arms: `a` asserts deck top `== same` and `deck.n+1` (l311-314); `b` asserts heart05 `==2` vs `==0` (l368-373); `d` asserts need_heart `-5` vs `0` and deck bottom `== pick` (l477-487); `e` asserts stage options `==2` and look count `==6/1` (l567-570). Every card has at least one negative/decline arm. Generic drains answer prompts without identity checks, but the post-assertions are exact.
- **baton**: 7 | SOLID | Table-driven: 5 cards, 2 negatives. Asserts blade `==2` on the arriver, `==0` on the replaced member and bystanders (l264-276). Gate semantics verified against abilities.json: rows 0-2 are `cost_limit 9 >=`, rows 3-4 are `cost_limit 11 <=`; positives use the exact boundary (cost 9/11), negatives 7/15. Best-controlled suite here.
- **bp8_extra**: 13 | MIXED | Strong bodies (b2 pay/decline/5-heart, b6 deck-4/discard-3, b7 score `==2/0`), but b1/b7/b8/b9 each carry exactly ONE CHECK (l271, l500, l532, l564), and b8/b9 register only the positive arm although their bodies support a control (`with_diff ? 1 : 0`) -- the negative is never run (l581-582).
- **bp8_mixed**: 9 | MIXED | Every case has only 1-2 CHECKs. hs013/hs001/mus007 have paired controls; hs004 (l256-257) and mus019 (l372-373) have none; mus008 (l407-410) never asserts the Aqours decoy stayed. `CHECK_EQ(discard.n >= 3, 1)` (l320) is a boolean proxy, not the exact mill count.
- **bp8_more**: 4 | SOLID | Smallest but strongest: u1 asserts energy `==2` of 4, deck bottom `== maki`, and three identity negatives (l273-288); gate-from-hand refuses with no parked prompt (l299-305); u2 asserts cost `+2`, both cards off the waitroom into the deck, `deck.n+2`, plus the blade-heart refusal control (l333-356).
- **bp8_static**: 8 | SOLID | Exact modifier curves with lapses: S1 cost 11->2, 20->4, 0->0 and live-start 16 vs 20 (draw/activate), S2 hand 5/7/8, S3 heart02 on self/ally/opp and 0 on mu's + heart01, S4 distinct vs same cost then cleared, S5 stay vs alone-leave. One stale comment: FILLER claimed cost 11 (l241), cards.json says cost 4 (harmless: S4 compares 4 vs 15).
- **cl1**: 7 | SOLID | Pins deck ORDER, not just membership: accept rotates top to `after[n-1]` and shifts old bottom to `after[8]` (l326-334); decline byte-identical deck (l302-311); s006 pay asserts blade `==2`, cost to deck bottom and NOT discard (l374-384); s007 pay/decline asserts `yell_from_bottom ==1/0` and the actual revealed set (l489-518).
- **cl1_more**: 3 | SOLID | Positive plus two controls (one-live, off-centre) on orientation `wait`; exact seat and card target. Thin (2 CHECKs each) but each assertion is a real state read, not a proxy.
- **constants**: 6 | SOLID | 6 rows, each with negative then positive on the same board: cost-13 member on the OPPONENT stage (blade 0->2), equal vs more energy (heart06 0->1), 9 vs 9+1 cross-side success score (heart01 0->1) plus a heart06 leak check.
- **constants2**: 7 | SOLID | Most thorough constant suite: sum-vs-count discriminator (nine score-0 lives), かぎり lapse, negated empty-zone gate with opponent-zone control, set-to-3 self-scoped and revoked, exactly-2 members with 3rd-member lapse, AZALEA heart04 9->10->9, exactly-7 energy with 6 and 8 controls.
- **debut_ports**: 12 | SOLID | Positions and counts are exact: opponent top/bottom placement with order-preserving segment checks and both pick options (l348-361), look-count scaling 2/4 with take fixed at 1 (Q362), under-card placement with a no-member control. Group-distinct branch of A is the only arm tested (name-distinct branch untested).
- **debut_simple**: 10 | SOLID | Mill rows seed 5 DISTINCT top cards and assert each is in the waitroom and not in the deck (l313-321); draw/opponent-draw rows assert exact counts on both seats; the two conditional rows run pass 0/1 with condition false/true. K_BLADE is a single CHECK_EQ (l324), exact but lonely.
- **deck_order_more**: 9 | SOLID | Filter discrimination is the point: ineligible card seeded FIRST in every source zone, and each positive asserts which card moved; each has a same-board negative. One position gap: W asserts the two members are somewhere in the deck (l334-335), not at the BOTTOM the card prints.
- **draw_discard**: 15 | PARTIAL | Good count deltas (deck -N, discard +N, hand unchanged; bottom variant pins the drawn card at deck bottom, l341-346), but ZERO negative arms and the discard pick is a generic "first N hand indices" (l235-255): discarding the newly drawn cards instead of the seeded fodder passes for every D_WAIT row. No prompt identity is ever asserted.
- **dups**: 8 | MIXED | s1 is solid (accept swaps both slots exactly, decline leaves both, l272-282). s2 (l324-327) has no decline arm and never asserts the second reveal stayed; s3 (l370-375) asserts exact hand/deck deltas and identity but exercises only hand=8 -> look 2, one point of the printed `10 - hand` curve.
- **final_hs**: 11 | SOLID | Paired arms everywhere: wait immunity with/without partner, sacrifice/redebut with/without partner, H2 score delta with three broken-clause controls, H3 heart01 `+2` for lower-cost same-unit vs 0 for other-group/higher-cost plus expiry (l429-437). H2's `q >= 1 || !qualifying` is a weak guard, but the exact modifier follows.
- **final_muse**: 15 | SOLID | M1 cross-checks the reference bonus field AND a downstream cost that only crosses 6 with it; M2/M3/M5 have exact deltas with one-gate-broken controls; M3 asserts energy `==2/0` per option; M4 checks exactly one choice for one lily white card. M2/M5 wrappers are single CHECK_EQ each, but their helpers add fixture/identity checks.
- **final_n**: 5 | SOLID | N2 asserts gained-ability count per member (`==1` winner, `==0` lower-heart, `==0` live, tie grants nobody) AND the routed p1/p2 constant total with both seats as winner (l360-386). N1 pairs the waitroom-appearance draw with a hand-play no-draw control. Odd fixture: the revived member is staged AND in the waitroom at once, and the event is pushed by hand (l263-271).
- **final_s**: 8 | MIXED | S1 and S3 are solid (S3 score `==1/0`, waited `==2/0`, pay gate seen). S2's four seat/keep combinations assert only deck/discard counts (l360-367): both looked cards are the same card id and the kept ORDER is never asserted, so the printed "好きな順番で" leg is untested.
- **hs_bp8**: 9 | MIXED | H1/H2 have useful controls and exact membership; H5 asserts need_heart `-3/0`. Weak spots: H3 sums heart modifiers over all 8 colours and asserts `==1` (l373-375) -- a wrong colour passes, and there is no no-fodder control; H1 uses soft `if (pending(...))` around the cost prompt with no CHECK (l283, l286).
- **hs_singles**: 2 | SOLID | One card, big/small pair: blade `==3/0` and deck `+2` in both, so the heart-total gate is isolated from the movement. Only 2 CHECKs per case, and no decline arm, but both are exact.
- **kidou_draw**: 3 | SOLID | Each row asserts BOTH cost halves and the effect by identity: waited orientation, fodder in discard and out of hand, the exact top card in hand, hand count unchanged, discard +1 (l258-270). `rc != 0` (l254) is weaker than `==1`.
- **kidou_paid**: 6 | SOLID | M has a real no-energy negative; N/O/P/Q assert cost paid (energy `==1` after paying 2 of 3, self waited) plus the filter-discriminated recovery (decoy seeded first), and P pins which looked card went to hand vs discard.
- **kidou_react**: 10 | SOLID | Six named-member modes covering none/one/both/three-unnamed/DUO/DUO+Rin with exact hand `==draws` and reactivation orientation; C pay/skip pins all 5 marked milled cards by identity plus the untouched top-5 on skip; the refresh watcher asserts hand `==2`, deck `-2`, discard `==1`.
- **kidou_recover**: 31 | SOLID | One shared body, 31 identity-pinned rows: self-cost vacates stage and lands in waitroom, exactly one recovery, target-filter card to hand, decoy (seeded first) stays, target leaves. The only soft spots are `rc != 0` (l358) and a generic index-0 prompt answer.

NOTABLE (ranked):
1. **hs_bp8.c:373-375** -- heart gain asserted only as the SUM over 8 colours `== 1`; a grant to any wrong colour passes.
2. **final_s.c:340-347** -- S2 reorder: both looked cards share one card id and kept order is never asserted; only counts. A misordered or swapped return passes.
3. **deck_order_more.c:334-335** -- W's two members are asserted in the deck by membership, not at the deck BOTTOM the card prints.
4. **draw_discard.c:235-255, 330-348** -- 15 rows, no negative arm; discard identity unpinned, so discarding drawn cards instead of the seeded fodder passes on every D_WAIT row.
5. **bp8_extra.c:581-582** -- b8/b9 register only the positive case; their built-in negative arms (`with_diff ? 1 : 0`, `most ? 3 : 0`) never run.
6. **bp8_mixed.c:407-410** -- mus008 does not assert the wrong-group decoy stayed; hs004 (l256-257) and mus019 (l372-373) have no control at all.
7. **dups.c:324-327** -- s2 reveal-take has no decline/negative arm and no assertion on the un-taken reveal card.
8. **hs_bp8.c:283, 286** -- soft `if (pending(...))` around the optional-cost prompt; a missing prompt is not itself a failure.
9. **bp8_static.c:241** -- stale fixture comment: FILLER `PL!-sd1-010-SD` is cost 4, not cost 11 (behaviour unaffected).
10. **final_n.c:263-271** -- the revived member occupies stage[2] and the waitroom simultaneously, and the appearance event is hand-pushed rather than produced by the revival chain.

Overall judgment: This half of the corpus is mostly genuine behavioural testing, not header-decorated smoke: the large shared-body suites (`kidou_recover` 31 rows, `draw_discard` 15, `aqours_live_start` 14, `final_muse` 15) all pin exact zone counts, exact modifier values, and identity-pinned fixtures, and several (`baton`, `constants2`, `deck_order_more`, `cl1`) are exemplary at pairing a positive with a one-gate-broken control on the same board. The recurring systemic weakness is prompt handling: nearly every suite uses a catch-all drain that answers SelectCard index 0 without checking which prompt it is, so prompt identity and choice routing are asserted only indirectly through the final state -- fine when the final state is exact, but it means a mis-routed pick can still leave a passing board. Secondary weaknesses are single-CHECK cases whose "control" exists only as an unregistered code path (`bp8_extra` b8/b9), membership-only assertions where the card prints an ORDER or POSITION (`final_s` S2, `deck_order_more` W), and one summed-heart assertion (`hs_bp8` H3). No EXPECTED_GAP/KNOWN GAP pins and no case that returns before asserting except setup-bug early exits were found, so nothing here is outright vacuous; the weakest cases are thin (1-2 checks), not empty.

### 5.2 ability_coverage, second half (25 suites)

Audit of 25 C coverage suites (every case body read, plus `test_game.h`). No `EXPECTED_GAP`, `KNOWN GAP`, `CHECK(1` or `CHECK(true` occurs in these 25 files (grep). Check densities are static source counts; shared scenario functions execute once per row.

live_hearts: 8 cases | MIXED | R/S/U are exact-value pairs (heart slot, wait orientation, discard identity) with controls (case_R_declined_no_heart03, case_U_two_sb_no_hearts). T only tests `cost<15` though the header quotes the `cost>=15 -> +heart03` clause; `NIJI_HI_COST` is defined at :216 and never used. U good: exact heart04=2, discard.n=0, deck +3.
live_mods: 14 cases | SOLID | Every case asserts an exact score-modifier number with a paired control (Z1 2-vs-1 success, Z2 35-vs-34 deck, Z5 5-vs-4 revealed). Weak spot: Z6's energy leg is never varied (energy always 15, :475-476, cases :532-534).
live_revealed: 13 cases | SOLID | Exact prompt shape (`n_filtered_indices==2` :329, `count==3` :447) plus deck-bottom order b,a (:461-464) and pay/decline pairs. Minor: disjunctive prompt checks at :397 and `taken >= 0` at :403.
live_start_blades: 12 rows | SOLID | Shared scenario runs each row twice: declined asserts blade 0 and energy unchanged; paid asserts exactly 2 blades and exactly 1 energy spent (:311-333). A non-firing engine fails the paid half.
look2_reorder: 7 registered | SOLID | Accept/decline pairs per row assert wait orientation, deck-top identity (`deck.cards[0]==a` :303), b discarded, a not (:305-308).
look_group: 16 cases | SOLID | Best suite of the set: prompt-shape asserts (`take_options==1` :326, cost skippable :323), exact deck delta (:332), identity of taken/discarded cards (:330-338), plus no-match control (:386-416).
look_select: 8 rows | PARTIAL | Exact zone counts (:317-336) but the retrieved card's identity is never asserted and reorder-only rows don't assert what stayed on top; `drain_look` answers looked_at index 0 blindly (:230-258).
look_take: 15 cases | MIXED | Every positive case stacks the eligible card at looked index 0 and the drain takes index 0 (:282/292, :334/342, :433/440), so an engine with no look filter would still pass; negative rows decline instead of asserting the offer is empty. No prompt-shape asserts (contrast look_group). case_F's deck count (:545) is the one exact structural pin.
misc: 15 registered | MIXED | s1 and s3 assert exact numbers/identities (:292-299, :465-470). s2 asserts only `is_waited(cheap)+is_waited(cheap2)==1` (:398) and the comment at :391-397 records that the C answer-index mapping mismatches `filtered_indices` - identity deliberately not pinned.
misc2: 11 registered | MIXED | s1 is excellent (draw only when the discarded card is a live, dirty-zone control, exact deltas :298-302). s2 asserts the self-cost paid and bystander untouched but never asserts the revived Aqours card reached hand (:365-367), so a no-op revive passes. s4 has exact filter/count/top assertions with a 10-card gate control (:517-553); scenario 2 is unreachable.
n_bp8: 10 cases | MIXED | Strong exact/identity cases (009 net +1 hand and fodder on bottom :316-319; 018 cost filter :502-505; 003 group filter :354-360). But 012, 023 and 014 are single-leg with no control (:248, :406, :438) and 012 only asserts hand+1/deck-1.
n_bp8_more: 18 cases | MIXED | Many exact pins with pairs (c1 pair/alone, c8 3-vs-2, c7 with/without, c12 niji/other, c15 both options). Registered positives omit available controls: c13 only with energy (:646), c16 only match (:792), c14 only Shizuku; c6 (:432-445) blindly takes heart option 0 then asserts heart01, so the chosen colour is never pinned.
n_singles: 6 cases | SOLID | Exact energy_active 2-vs-0 and energy.n (:263-266), heart01/04 1-vs-0 (:300-308), blade 3-vs-0 with deck+2 (:363-367). Controls are real cards through the same path.
pb2_more: 5 cases | MIXED | h1 pay/decline solid (blade 2 on centre, 0 on side, discard identity :268-275). h1 group deliberately omits the centre number for a documented Rust quirk (:277-287). h2_none's take-prompt check is `!pending || offered==0` (:350).
pr_more: 5 cases | MIXED | r1 asserts exact total-score +1 at 12 reveals and 0 at 11 with p2=0 (:266-270), but works around a documented C owner-scoping gap by pushing into the shared reveal pool (:251-255). r2 pins fetched card and cost.
recover: 5 cases | SOLID | Boundary pair score 6 taken / score 5 rejected with discard.n==2 exact (:262-285); joint7/1 cases assert the wanted zone and the other card staying (:321-324, :336-339, :355-358).
singles2: 6 cases | MIXED | c (mus live draws, other doesn't :267) and d (energy 11-vs-10 :289) are exact pairs. f_no (:337) is near-vacuous: mia is only added to the game when with_mia (:311), and no energy assert runs on the no branch. [LEAD VERIFIED: f_debut's else branch only asserts the never-added mia is not on stage.]
sp_singles: 10 cases | SOLID | Exact modifiers with controls: effect-only move heartbeat vs natural move (:282-298), centre/8 combination matrix (:337-347), baton deploy vs empty-area control (:379-401). The d_* cases are helper/data unit tests, not ability flows.
surplus_heart: 7 cases | SOLID | Exact draw/no-draw with drawn-card identity (:268-282), score 4-vs-2 with loss counter (:303-313), and floor/2 capped at 3 over 5/1/8 (:334-340).
s_pb2: 17 registered | MIXED | Many exact cases with pairs (008 hand fewer/equal, 005 10-vs-9, 014 yes/no, 023 yes/no, 038 both/none). Weak spots: 008 varies only the hand leg of an OR (:303-331); 038 runs only both-legs and neither-legs, so the two legs aren't separable (:743-744); 039 asserts +2 for two abilities in one case (:692).
s_pb2_more: 7 cases | SOLID | Each of p2/p3/p4 has a control and exact values: heart05=1 plus unchosen 0 (:266-269), turn-1 limit (:315-323), branch separation draw vs heart (:375-397).
s_pb2_more2: 4 cases | PARTIAL | s6/s8 are exact (wait filter :365-366; +2 recover, decoy stays, opp +1 :400-405). s1 and s4 are positive-only even though the functions support mismatch/no-mus controls (:410-411): s1 asserts aq taken and blade 3, which an always-take engine would pass.
wait_filters: 12 cases | SOLID | Six ability families each with positive+negative: named seat waited and out-of-filter seat not (`!is_waited(dear)` :301, :354, :402, :451, :500, :554), plus decline/no-eligible controls (:319-320, :513-515, :567-568).
wait_opponent: 3 rows | SOLID | Each row asserts the in-filter opponent waited AND the out-of-filter one not (:269-272), across cost / printed-blade / printed-heart filters.
watchers_more: 3 cases | SOLID | Paid case pins 6 outcomes (live to hand, left live zone, discard==1, +1 score on the other live, +2 need-heart, bounced live 0 :259-270); two gate controls assert no prompt and live stays (:243-246).

NOTABLE:
1. singles2:311,337 - `f_no` control cannot fail: the ミア is only added to the game in the positive branch, then asserted absent from stage; the no branch also never checks energy.
2. misc2:365-367 - `s2_self_cost_identity` never asserts the revive outcome (revived card in hand/stage), so a revive that does nothing passes.
3. look_take:282/392 (also 334/342, 433/440) - the eligible card is always at looked index 0 and the drain always takes index 0: the look filter is not distinguishable from "take first".
4. n_bp8_more:432,441,445 - `c6_007_one_host` takes heart option 0 blindly and then asserts the heart01 slot; which colour was chosen is never pinned (contrast c10's `heart_option` by name :543).
5. live_hearts:216,362-374 - the cost>=15 bonus heart03 leg of PL!N-PR-036-PR is untested; the high-cost fixture is defined and unused.
6. misc:391-399 - only `is_waited(cheap)+is_waited(cheap2)==1` is asserted; the comment records that the C answer mapping disagrees with `filtered_indices` and leaves it unpinned.
7. pr_more:251-255 - the reveal-owner scoping divergence is documented and worked around (shared pool) rather than asserted.
8. s_pb2:303,743-744 - multi-leg printed texts tested only at both-extremes or one leg (038 both/none; 008 hand only), so leg-swap/AND-vs-OR bugs survive.
9. n_bp8_more:646,792 and s_pb2_more2:410-411 - registered positives omit controls the scenario function already implements (no-energy, no-match, no-mus).
10. live_mods:458-476,532-534 - Z6's energy gate is never varied; only the hand gate gets an isolated-negative case.

Overall judgment: this half is substantially stronger than header-only coverage - almost every suite stages a real card, fires the real trigger path, and asserts an exact observable (zone count/identity, orientation, exact blade/heart/score number, seat), and 14 of 25 include at least one paired negative. There are no gap-pinned or "no crash" suites here, and identity is self-checked at runtime via `pin_id` in nearly all files. The systematic residue is (a) blind index-0 drains combined with assertions that don't pin which card was answered, (b) multi-leg card texts covered on one leg or only at both extremes, and (c) a few negative controls that cannot fail because the ineligible card was never put into the game. The worst single case is `singles2:337`; the worst suite-level pattern is `look_take`'s unfalsifiable filter legs.

### 5.3 Large card-parity suites (cce_gaps, mill_deck, per_card 1-3, state_per_card, small_clusters, bp7)

MEASURED = read in the body; INFERRED = from header/registry only.

- `test_parity_cce_gaps.c`: 68 cases | MIXED (majority SOLID) | 4 gap sites | worst: `d1:2030` `EXPECTED_GAP(!deck_has(tg, b3), "… the C's deck_mills_from_deck is known to take the BOTTOM count-right/end-wrong")` [measured] -- duplicates the strict CHECK at `:2015`, which stays red, so it notes rather than hides the divergence.
- `test_parity_mill_deck.c`: 60 cases | MIXED | 3 gap sites | worst: `mill/sayaka_top_five` fills the deck with ONE filler print (`:992-993`, `:1009-1010` asserts `deck_index_of(filler)==0`), so a wrong-end mill is invisible despite the header's promise (`:23-27`) that every mill fixture uses distinguishable prints; `q267_*` decks are also single-filler (`:1391-1399`). [LEAD VERIFIED the sayaka fixture.]
- `test_parity_per_card.c`: 21 cases | MIXED | 2 gap sites | worst: the header itself records 5 real engine divergences (`:84-148` FINDING 1-5, e.g. "葉月 恋's ab#0 grants a FLAT +3 blades… 0 copies must be +0") [measured `:873-876`, `:900-903`] -- honest reds, not hidden.
- `test_parity_per_card2.c`: 25 cases | MIXED (mostly SOLID) | 1 gap site | worst: `c2:1474-1477` captures `energy_after` after resolution and compares it to itself -- a tautological assertion; only `!pending` is real [measured]. [LEAD VERIFIED.]
- `test_parity_per_card3.c`: 21 cases | MIXED | 9 gap sites | worst: `b1-b4` `if (live < 0) { EXPECTED_GAP(0, "bN: P1 has no live card in hand"); return; }` (`:1040,:1099,:1115,:1126`) turns a fixture failure into a green gap; `c3/c4` `EXPECTED_GAP(0, "… the live card did not reach the success zone … Gap, not a pass.")` (`:1297,:1336`) hides the outcome whenever success is not reached. [LEAD VERIFIED the b1 shape.]
- `test_parity_state_per_card.c`: 82 cases | SOLID | 0 gaps | worst: generic `drain_first`/`drain_choices` (`:477-485`, `:511-519`) answer without prompt-identity checks; individual cases compensate with exact counts (e.g. `o_catchu_duplicate`: `CHECK_EQ(p1_energy_active, 5)` `:2610`) [measured].
- `test_parity_small_clusters.c`: 103 cases | SOLID | 0 gaps (`EXPECTED_HARNESS_GAP` is defined `:109` but never used) | worst: early fixture returns are silent passes, e.g. `a5:1771 if (bloom < 0) return;` with no failure recorded [measured]; otherwise mill identity is exact (`b1_assert_milled:1838-1850`).
- `test_parity_bp7.c`: 29 cases | SOLID/MIXED | 0 active gaps; 5 "KNOWN GAP" mentions are comments only (`:1736,:1843,:1852,:1857,:1903`) | worst: `b_ren_…_six:1585` negative `CHECK_EQ(six.zone_after, six.zone_before)` has no prompt control (unlike `:1570`), and `kanon_edge_drain_after_gate:1812-1829` is a catch-all that answers SelectTarget with index 0 (decline) without identity checks.

NOTABLE (ranked):
1. `test_parity_mill_deck.c:992-1010` -- sayaka mill can't detect wrong end: all-filler deck, `n_movements>0` and count only. Same in `q267` (`:1391-1399`). Header overclaims.
2. `test_parity_per_card3.c:1040,1099,1115,1126` -- fixture failure becomes `EXPECTED_GAP` + early return; the case reports green with zero behavioural assertions.
3. `test_parity_per_card3.c:1297,1336,1363,1790,1870` -- conditional gaps: if the live never succeeds or the walk never reaches the phase, the claim is never measured yet nothing fails.
4. `test_parity_cce_gaps.c:2030` -- `EXPECTED_GAP` repeats a strict check and explicitly names a real divergence ("count-right/end-wrong"); not hidden because `:2015` remains strict.
5. `test_parity_per_card2.c:1474-1477` -- tautological energy assertion (`energy_after` vs itself). [LEAD VERIFIED.]
6. `test_parity_per_card2.c:1082` -- `CHECK(1, "a12: the prompt carries NO filter…")` always passes; asserts nothing. [LEAD VERIFIED.]
7. `test_parity_per_card.c:84-148` + `:691` -- five documented engine findings; the `q46` heart half is unasserted on both sides: "it never checks the 2 ALL hearts".
8. `test_parity_bp7.c:1812-1829,1891` -- catch-all drain + weak `extra_prompts < 8` bound; strong bottom-order identity at `:1917-1922` compensates.
9. `test_parity_cce_gaps.c:972-976` -- `a4_empty_hand_skips` asserts `!pending` and no buff with no in-case control; a no-op engine passes it.
10. `test_parity_per_card3.c:701-723` -- PROBE `fprintf` debug lines left in `a1`, plus `if (!to_live_set(tg)) return;` walk aborts without assertions.

Ability-action exactness (cases read):
- mill deck->waitroom: exact card identities in `mill_deck:bp5_013:1081` and `small_clusters:b1:1845-1849`; count-only in sayaka/q267.
- waitroom->deck top: exact top and unchanged bottom, `mill_deck:sp_bp2_013:2075-2081`.
- waitroom->opponent deck bottom: membership + count exact, order gap, `mill_deck:gin_ko:3283-3298`.
- energy zone->energy deck: exact -1/+1/+1 + census, `bp7:a1:902-913`.
- energy under member: exact under=1 and active -1, wait count only `>=` band, `bp7:a2:1033-1046`.
- discard-cost selection: exact zone/count, `per_card2:a1:668-669`, `cce_gaps:a1:865-869`.
- cost scaling by successes: exact `want_count`, `cce_gaps:k:3441-3443`.
- use-limit refusal: exact `ok==0`, no prompt, no resource change, `per_card2:b4:1352-1357`.
- heart/need-heart grants: exact in `small_clusters:a5:1784-1792`; `cce_gaps:a1:878-882` asserts heart exact but blade only `>= 1`.
- score: exact snapshot, `per_card3:c2:1265-1269`.
- activation counts: exact, `state_per_card:o_catchu:2610`.

Overall judgment: this cluster is substantially better than its size suggests: identity pins, premises, paired positives and exact counts are the norm, and `state_per_card`/`small_clusters` are genuinely SOLID. The systematic weakness is escape hatches: early returns and `EXPECTED_GAP(0, …)` in `per_card3`, and single-filler mill fixtures in `mill_deck`, can turn an unmeasured or wrong-end outcome green. `bp7`'s remaining "KNOWN GAP" text is historical comment, not an active downgrade. No file edits made (read-only audit).

### 5.4 Recover / deploy / draw / deck-order suites

Per-suite verdicts:

`test_parity_recover_hand_a`: 23 cases | MIXED | gaps 0 | worst: H/7 `h_member_in_waitroom_ignored` (:1436-1437) asserts only `wait_has`/`!hand_has` after `h_baton_touch`, with no `stage_has(ginko)` control, so it passes if the baton touch never happened [inferred]. H/2 (:1327-1328), H/5 (:1386-1387) share this shape. Recover actions assert exact card id + zone; the A/B deploy-cost arms assert exact energy (e.g. `:606 energy_active==8`).

`test_parity_recover_live`: 65 cases | MIXED | 3 EXPECTED_GAP calls (2 record, 1 can never record) | worst: `a_mei_below_11` records the baton-touch zero-cost divergence at :765 `EXPECTED_GAP(0, "CONFIRMED ENGINE GAP ...")` and :777, and the runner (:2960-2963) tallies gap-only children as `ok`. `EXPECTED_GAP(1, ...)` at :1134 is a no-op by construction. Positive recover arms pin the exact card id and energy count. [LEAD VERIFIED the gap tally at :2960-2963.]

`test_parity_recover_q79`: 24 cases | SOLID | 1 gap | worst: G3 (:1633) `EXPECTED_GAP(wait_n == wait_before + 1, ...)` for waitroom-delta isolation; run_case (:2130) still prints `ok ... gaps`. Every other case pairs exact hand/wait/energy counts with a whole-board census; A/q79 explicitly neutralises the Rust hand-contains vacuity with a hand delta (:825-829).

`test_parity_recover_score_state_delta`: 21 cases | MIXED | 1 gap | worst: A18 (:1438) `EXPECTED_GAP(0, "A18 OUTCOME: the wait-suppression half cannot be translated ...")`, then (:1466) `CHECK(is_waited(&tg, m9), "A18 ENGINE GAP ...")` -- the test asserts the divergent C behaviour where Rust asserts `!is_waited`. Elsewhere it is very strong (operator four-way discrimination, offered-set indices, exact heart counts).

`test_parity_recover_to_hand`: 21 registry entries (19 tests + 2 probes) | MIXED | gaps 0 | worst: `test_q79_self_cost_vacates_center_and_recovers_live` (:461-475) stages ONE `test_id` alias into BOTH hand and waitroom, then asserts `CHECK(hand_has(&tg, live_card), "Live card should be recovered to hand")` -- already true before the ability runs [inferred, high confidence]. [LEAD VERIFIED at :455-476.] Also `probe_liella`/`probe_proteinbar` (:694, :715) are registered as cases (:829-830) with zero assertions. Header claims every fixture is identity-pinned, but the file has 47 `test_id` uses.

`test_parity_deploy_move_missing`: 22 cases | MIXED | gaps 0 | worst: soft answer guards at :85/:113 `if (test_has_pending_choice(&g)) test_resume_choice(&g, 0);`; `test_deploy_allow_occupied_stage` (:168-169) asserts the hand card was consumed and no waitroom fallback, but never asserts it reached the occupied slot. Deploy-to-stage cases otherwise pin exact slots and waitroom occupants.

`test_parity_deploy_multi`: 22 cases | MIXED | 2 EXPECTED_GAP calls, macro increments gaps unconditionally | worst: D12 (:1377, :1391) describes the "deploy still happened on SKIP with the wrong card" bug but only asserts the NAMED card stayed in hand and the named card is not on stage; a wrong-card deploy passes. The macro (:105-109) counts a gap even when its condition is true. D16/D19/D20 are intentionally red pins (e.g. :1666 `is_wait(yoshi)==1` after a comment saying the wait half is never applied).

`test_parity_deploy_recover`: 43 cases | SOLID | gaps 0 | worst: `a_shizuku_pay_2e_deploys_shizuku` (:424) asserts only `!hand_has(shizuku_hand)` ("it leaves hand") without asserting it reached the stage; a soft answer guard at :420. Budget/choice cases are strong (:535 `cost_total == 4`, :552 `n_filtered_indices == 3`, :568 re-prompt budget 2).

`test_parity_draw_flat`: 39 cases | SOLID | 0 EXPECTED_GAP; 6 Rust files NOT PORTED | worst: `df_drain` (:156-161) answers every prompt with skip (prompt-blind), and the optional-cost prompt shape is only checked inside `if (test_has_pending_choice)` (:819). Real unported draw coverage remains for `live_zone_count_gated`, `success_zone_group`, `surplus_heart01` (header :44-60) with no gap record. Draw counts are otherwise exact per case (e.g. :347-348 hand +1 / deck -1; :1380-1388 distinct-draw identity).

`test_parity_draw_delta`: 6 cases | SOLID | gaps 0 | worst: `drive()` (:238-249) answers prompts blindly, but exact hand/deck/discard and deck-ORDER assertions (:428-437) compensate. Header test counts are stale (claims 11 conditional `#[test]`; the Rust dir has 19).

`test_parity_draw_until_count`: 16 cases | SOLID | gaps 0 | worst: case 1 (:137-139) says its assertions "hold whether the cost is paid or declined", so it cannot detect an unpaid cost; the `RB_PROBE_DUC` branch (:140-165) returns before every assertion. All count/size cases assert exact hand and deck numbers.

`test_parity_deck_order`: 16 cases | SOLID | gaps 0 | worst: `test_corpus_reach` (:426-459) asserts decoded effect structure rather than gameplay (structural proxy); its behavioural counterpart is `test_producer_accepts_the_real_corpus_node` (:714). Ordering cases pin exact deck indices with distinct instances (:280-283, :302-303).

NOTABLE (ranked):
1. **EXPECTED_GAP is non-failing across the cluster.** recover_live runner :2954-2963 counts gap-only children as `ok`; q79 :2101, score_state :1627 and deploy_multi :1932 ignore gaps in the exit code. A real divergence recorded as a gap is reported as a pass. [measured]
2. **recover_to_hand q79_live is vacuous.** :467-475 adds the same template id to hand and waitroom, then asserts `hand_has` for "recovered". [measured code, LEAD VERIFIED]
3. **score_state A18 asserts the divergence.** :1438 gap, :1466 `CHECK(is_waited(&tg, m9), "A18 ENGINE GAP ...")` where Rust asserts `!is_waited`. [measured]
4. **recover_live a_mei_below_11 is GAP-PINNED.** :765/:777 hide baton-touch zero-cost and victim-to-waitroom failures; the case is still `ok+gaps`.
5. **deploy_multi D12 doesn't test the bug it names.** :1377/:1391 only pin the named card; a wrong-card deploy on SKIP passes. [inferred from assertions]
6. **recover_to_hand probes are registered as cases with no assertions.** `probe_liella` :694, `probe_proteinbar` :715, registry :829-830. [measured]
7. **recover_to_hand negatives without a control.** `test_debut_live_recovery_leaves_member_in_waitroom` :258 discards `play_to_stage`'s result; `test_only_two_5yncri5e...` :666 does the same; the following `!hand_has` assertions pass if the play failed. [inferred]
8. **deploy_recover shizuku_pay is identity-blind.** :424 checks departure from hand only, not stage arrival. [measured]
9. **draw_until_count case 1 is cost-insensitive.** :137-139 explicitly says the assertions hold under decline; only case 1b (:235 last_draw_count==5, :223 deck==5) pins the paid cost.
10. **Stale header cluster counts.** recover_hand_a :4 and recover_live :5 claim "40 .rs files" (actual 79 under to_hand); deploy_recover :3-4 claims 14 deploy / 13 per_card files (actual 17 / 22); draw_flat :4 claims 25 flat files (actual 38); score_state :26 claims one file with 20 tests (actual 11 + 9 across two files). Claims about which tests exist have drifted, even though the cases themselves are usually faithful. [measured]

Overall judgment: this cluster is high-effort and mostly honest: identity pins, prompt-shape controls and paired positives are common, and counts/targets/zones are usually asserted exactly. The systemic weakness is the gap mechanism (finding 1): across four suites it converts unexpressible-or-divergent Rust expectations into non-failing tallies, so a "green" run can coexist with known behavioural divergence. The remaining issues are local: one genuinely vacuous assertion in recover_to_hand, several uncontrolled negatives there and in recover_hand_a, and one deploy case that describes a bug it cannot detect. None of the 12 suites is wholesale vacuous; recover_q79, draw_delta and deck_order are the strongest.

### 5.5 Look / reveal / search / selection / queue suites

Registered cases counted from each `main()`/`run_all()`; ratings from header + registry + deep-read cases.

- test_parity_look_and_filter: 64 cases | MIXED | EXPECTED_GAP: 5 call sites (macro :137) | :523 SUSPECT-FIXTURE (PL!N-bp7-020-N is called the "no blade heart" eligible card but cards.json prints blade=2; hand_has(eligible) therefore does not test that filter), :604 GAP-PINNED (REAL divergence: prompt count != 1 on a no-eligible board, printed as GAP not failure), :911 GAP-PINNED (REAL: C stamps target_player_id where Rust asserts None), :1406 GAP-PINNED (REAL: or_card_types gate is not SelectTarget), :2020 GAP (unobservable group string). Deep-read 7: 4 SOLID (kanata take/own/skip, you two-copies), 1 PARTIAL (yumewazurai), 2 GAP-PINNED; look_at/select filters assert exact card identity, counts and zones where not gapped.
- test_parity_look_per_card: 49 cases | SOLID | EXPECTED_GAP: 0 call sites (macro defined at :193, never used) | deep-read 9 all SOLID: kaho pin_top 3/4/5 with exact deck order + opponent-untouched checks; suisui/fusion cost gates with exact boundary costs (4/9/10, 4/11) and positive controls; identity pinned byte-exactly, no vacuous negatives found.
- test_parity_look_reveal: 28 cases | SOLID | EXPECTED_GAP: 0 | deep-read 28: 26 SOLID, 2 PARTIAL -- :1035 CHECK(1, "decodes") after a real decode-failure branch (acceptable but a smell), :1116 soft `if (has_pending && SelectTarget)` gate in the Dia no-match case; reveal/select/look_and_select cases assert exact pool counts, order, filtered indices and destination identity.
- test_parity_reveal_extra: 39 cases | SOLID | EXPECTED_GAP: 0 | deep-read 20: 16 SOLID, 4 PARTIAL -- catch-all drains with no prompt identity (`drain_pick0`/`drain_skip`, e.g. :1267), `pick`/`skip` silently no-op when nothing is pending (:231-243), bp6-016 counts cards but never pins WHICH looked card went where (:1654-1663); cost/zone/identity assertions elsewhere are exact.
- test_parity_reveal_provenance: 5 cases | SOLID | EXPECTED_GAP: 0 | all 5 SOLID: first-match-only removal, cost-vs-peek gate, `seen` dedupe, first-seat `break`, take-drains-hand/deck/waitroom -- each with a control and exact counts; only nit `if (peeked < 0) return;` at :232 records no failure.
- test_parity_search_reorder: 68 cases | SOLID | EXPECTED_GAP: 3 call sites -- :1517, :1725, :2204, ALL unobservable-from-C (no UseAbility action branch; flat RbChoice has no option labels; action generator emits no ChoiceDecision) | deep-read 4 all SOLID: umi no-eligible (deck drained, pool consumed, exact remainder bag), umi take (exact hand bag + waitroom set), rin any-order (exact deck[0]/[1]), nozomi reorder (exact 5-card deck order); every negative has a prompt_guard.
- test_parity_under_member: 84 cases | MIXED | EXPECTED_GAP: 0 call sites (comment :80 only); KNOWN GAP x1 :2527 | 6 SOLID (kasumi recycle/position-change, mia cost, kotori place/skip), 1 PARTIAL (C_bytecode_carries_explicit_offset :1870-1914 asserts only that an effect decodes -- CHECK(1) :1909 -- and dumps fields; no offset value is asserted despite the name), 1 GAP-PINNED (H1 :2531-2554, live-success energy placement never happens in a real live; H2 proves the same effect works when fired directly).
- test_parity_blade_under: 47 cases | SOLID | EXPECTED_GAP: 0 | 12 deep-read all SOLID: explicit ANTI-VACUITY controls on every negative (A2/A3, D2/D3/D4, F1-F5), exact blade counts (1, 3, distinct=3 not raw 4), byte-exact identity pins; only H :2423 asserts a lower bound ("at least two blades") by design.
- test_parity_selected_cards_overflow: 5 cases | SOLID | EXPECTED_GAP: 0 | all 5 SOLID: canaries in the members after selected_cards[], exact clamp (64), full-hand width, repeated passes, narrow reveal unchanged; cosmetic stale naming -- test_capacity_is_eight now asserts 64, and :304's message still says "cid-437" though the fixture is resolved by card_no.
- test_parity_queue_resume: 31 cases | SOLID | EXPECTED_GAP: 0 | 29 SOLID, 2 PARTIAL -- baton-touch :843-876 asserts only `skips >= 0` + no pending choice, so a play that produced NO prompts passes (no `skips > 0` control); :682-701 asserts hand.n==1 without pinning which card. Queue FSM cases assert exact indices/states/player ids.
- test_parity_realcard_walkthrough: 8 cases | MIXED | EXPECTED_GAP: 0, but 2 documented KNOWN ENGINE GAPS pinned red in the header (:47-71) | 4 SOLID (U1, U2, D1, B1 -- B1 asserts 1 blade on all six members), 2 PARTIAL (B2 :658-661 monotonic score>0/blade>0 instead of exactly +1 and no non-Nijigasaki negative; B3 :734-739 monotonic deck shrinks), 2 GAP-PINNED (U3 :374-434 reveal flags lost/re-prompt count never decrements; D2 :512-541 use-after-free makes the paid draw a silent no-op).

NOTABLE (ranked):
1. `test_parity_realcard_walkthrough.c:512-541` (D2) -- pinned red: paying Dia's optional draw re-executes through a `*eff` copy of a stack-local clone; `queue.resume_eff` points at a dead frame, so the paid draw is a use-after-free that silently does nothing and the conditional hand->deck_top never runs. Documented, not fixed.
2. `test_parity_realcard_walkthrough.c:374-434` (U3) -- pinned red: the reveal prompt's `blind`/`is_reveal`/`target_player_id` flags are set on the choice but the resolver re-derives `is_reveal` from strings and ignores them; the re-prompt loses the flags and `count` stays 3->3->3, `revealed_cards` stays empty.
3. `test_parity_look_and_filter.c:604` -- `EXPECTED_GAP(prompts == 1, …)`: a real divergence (engine prompted where no card should qualify) is printed as `GAP` by the macro at :137-145 and never affects the exit code.
4. `test_parity_look_and_filter.c:911` -- target_player_id divergence (C stamps the resolving seat; Rust asserts None) downgraded to GAP.
5. `test_parity_look_and_filter.c:1406` -- or_card_types gate is not the SelectTarget prompt Rust expects; downgraded to GAP.
6. `test_parity_under_member.c:2526-2554` (H1) -- KNOWN GAP pinned: ライブ成功時 energy placement never happens during a real live, while H2 (:2559) proves the printed effect places waited energy when fired directly; the window bug is isolated but unfixed.
7. `test_parity_look_and_filter.c:523` -- fixture identity mismatch: the "eligible no-blade" card has blade=2, so the following `hand_has(eligible)` is not evidence that the no-blade filter works.
8. `test_parity_queue_resume.c:843-876` -- the baton-touch termination guard has no prompt-existence control: `skips >= 0` and "no pending choice" both hold if the play produced no prompts at all.
9. `test_parity_under_member.c:1870-1914` -- `CHECK(1, "the 起動 effect decodes")` at :1909 plus a stderr dump; the case name claims an explicit bytecode offset but no offset is asserted.
10. `test_parity_realcard_walkthrough.c:658-661` (B2) -- monotonic-only `score > 0` / `blade > 0` instead of exactly +1, and no negative control for a non-Nijigasaki member.

Honourable mentions: `test_parity_reveal_extra.c:29-33` header still claims `rb_record_card_appearance` starts with `(void)source;`, but `engine_c_wip/src/core/modifiers.c:721-743` uses `source` (the bp6-016 zone-gate cases are therefore valid; the comment is stale). `test_parity_look_reveal.c:1035` CHECK(1). `test_parity_look_and_filter.c` has 35 `if (pending` occurrences, nearly all immediately preceded by a hard `CHECK(pending…)`, so they are failure-safety guards rather than hidden skips.

Overall judgment: This cluster is unusually rigorous for a C port: 428 registered cases, exact card-identity pins, explicit controls against vacuous negatives, and per-test fork isolation in the large suites. No suite is VACUOUS. The real weakness is the `EXPECTED_GAP` sink in `test_parity_look_and_filter.c` (and, to a lesser extent, `KNOWN GAP` pinning in `realcard_walkthrough`/`under_member`): three genuine engine divergences and one oracle-fixture mismatch are recorded in a way that cannot fail the build. The strongest suites are `blade_under`, `look_per_card`, `reveal_provenance` and `selected_cards_overflow`; the ones needing follow-up are `look_and_filter` (turn gaps into tracked failures), `realcard_walkthrough` (U3/D2 engine defects) and `under_member` (H1 window bug, C_bytecode misnamed case).

### 5.6 Rules / conditions / state / movement / restriction suites

Counts are registered cases / run entries from each file's registry; `gap` = EXPECTED_GAP invocations (not header mentions).

```
rules:                     44 cases | SOLID  | 6 gaps | rules.c:966 valid_destinations computed then DISCARDED (choice.c:2280-2294), recorded as gap
rules_conditions:          14 cases | SOLID  | 0 gaps | rules_conditions.c:478 bare return is guarded by pin_id inside q38_board (453-454)
rules_conditions2:         14 cases | SOLID  | 0 gaps | fork-per-case harness, per-case assertion/failure counts, exact identity + controls
rules_extra:               16 cases | MIXED  | 16 gaps | rules_extra.c:341 `EXPECTED_GAP(!pending(...))` while the discard prompt is still live (no Concede action to dispatch)
rules_phases:              38 cases | MIXED  | 0 gaps (1 HARNESS_GAP) | rules_phases.c:1384 e5 is gap-only; :937/:940/:953 monotonic `>0` asserts
conditions:                2 scenarios | SOLID | 0 gaps | conditions.c:95 drain_auto_choices only answers SelectAutoAbility; score/blade cases carry controls
condition_and_effect:      53 cases | MIXED | 0 gaps (12 documented ENGINE GAPS as RED CHECKs) | header :36-69 lists 12 traced gaps; e.g. pr045 cost gate: positive r==1, negatives r==0 kept strict
conditional_gated:         45 entries (~40 bodies) | SOLID | 0 gaps | conditional_gated.c:1791/1838 soft `if (pending) pick` guards; duplicate registrations (C_fixture_identity and C_riko_blades run the same fn)
state_effects2:            19 cases | SOLID | 0 gaps | state_effects2.c:140 fixture identity is only `>=0` via fuzzy rb_find_card_by_no, never an exact card_no pin
state_family:              7 cases | MIXED  | 0 gaps ("OPEN GAP" as PASS) | state_family.c:644-645 a refused SET on live_total is asserted as expected; :471-474 delayed-restriction gap pinned green
zone_source:               67 cases | MIXED  | 3 KNOWN-GAP CHECKs | zone_source.c:1177-1180 case asserts only setup, DIAG admits the Rust twin's tautology; :1239-1246 pin buggy behaviour as passing
zones_position:            30 cases | SOLID | 0 gaps | every early return is preceded by a failing CHECK (e.g. :353, :389, :624)
zones_helpers:             15 cases | SOLID | 0 gaps | zones_helpers.c:455 CHECK(1) tombstone; header :19 claims "All 24 cases" but 15 exist
movement_moves:            10 cases | SOLID | 0 gaps | movement_moves.c:55 cites condition/state.rs, but watches_area_move now lives in condition/movement.rs:1505 (stale citation)
area_move:                 40 cases | MIXED  | 18 gaps | area_move.c:1395 real divergence (blade granted with no visible move) hidden as gap; :1401 `total_blade >= 2` monotonic-only
restriction:               31 cases | SOLID | 2 gaps | restriction.c:2163-2169 gap-probe emits no behavioural assertion; option-label gap is unobservable-from-C
restriction_invalidate:     6 cases | SOLID | 0 gaps | t1 pairs below-threshold with above-threshold and asserts ledger entry count (:791-797)
wait_activation:           67 cases | SOLID | 0 gaps | wait_activation.c:453 `a || b` is a disjunction, but :456 pins exactly one activated
```

NOTABLE (ranked):
1. `area_move.c:1395-1403` -- a real behavioural divergence ("engine keeps granting this blade ... even when no member visibly MOVED") sits inside EXPECTED_GAP, and the surviving assert is `total_blade >= 2`. A gap macro plus a monotonic assert is the weakest combination found in this cluster.
2. `rules.c:966-969` -- `EXPECTED_GAP(1, "... valid_destinations[] ... then discards it")`: the C engine computes the filtered destination list and throws it away. That is a real engine defect recorded as an unobservable detail.
3. `state_family.c:644-645` -- `CHECK_EQ(live_total_bonus, after_add, "OPEN GAP ... a SET on live_total is refused")`: a bug pinned as the expected value; fixing the engine would turn this case red.
4. `state_family.c:471-474` -- delayed-restriction keying gap asserted green with `== 1` on both members.
5. `zone_source.c:1177-1180` -- `umi_conditional_alternative_0_1_2` asserts only its own setup and a DIAG; no +0/+1/+2 branch is measured (self-admitted vacuity).
6. `rules_phases.c:1384-1390` -- `e5_first_attacker_seat_attribution` consists solely of an EXPECTED_HARNESS_GAP: registered as a passing case with zero behavioural assertion.
7. `rules_phases.c:937-953` -- `c1` asserts `n_yell_cards > 0`, `yell_hearts > 0`, `total_score > 0` (monotonic-only) around one exact relation; many wrong pipelines pass these.
8. `zone_source.c:1239-1246` -- KNOWN-GAP CHECKs pin "prompt does not offer", "energy unchanged", "energy deck not smaller" as passing. The file documents the Rust twin's fixture bug, but the assertions still enshrine buggy behaviour.
9. `conditional_gated.c:1791,1838` -- `if (pending(&tg)) pick(&tg, 1);` soft guards. Later controls (is_wait, deployed, energy charged) compensate, but a missing prompt is never itself a failure.
10. `zones_helpers.c:455` and header :19 -- `CHECK(1, ...)` tombstone plus a stale "All 24 cases" claim against 15 actual cases; the assertion-count sanity at :489 only prints when `failures == 0`.

Overall judgment: This is a strong cluster overall: no suite is vacuous, and every case deep-read has an exact observable outcome (zone membership, counts, orientation, energy delta, score) rather than prompt-count proxies; several suites (`rules_conditions2`, `restriction_invalidate`, `zones_helpers`, `movement_moves`, `wait_activation`) pair negatives with positives and pin card identity byte-exactly. The main weaknesses are systemic, not per-case: (a) the flat `RbChoice` exposes no option list, so 18 gaps in `area_move`, 6 in `rules` and 2 in `restriction` can only record what cannot be observed; (b) a handful of "gap" cases pin buggy behaviour as a pass (`state_family`, `zone_source`), which hides divergences rather than reporting them; (c) two registered cases measure only setup (`e5`, `umi_conditional_alternative_0_1_2`). `rules_extra` is the best of the batch: it re-opens every gap, asserts the absence by sweeping the real enum/function table with controls, and keeps genuinely wrong engine behaviour as failing CHECKs.

### 5.7 Heart / blade / score / cost / live suites

Method: read each suite's header + registry, deep-read 3-8 cases spanning different ability actions, grepped all 18 files for `EXPECTED_GAP`, `KNOWN GAP`, `CHECK(1/true`, `if (pending`, and monotonic (`>=`, `> 0`) asserts. Case counts come from the registries (`run(...)`, `suite[]`, `CASES[]`, or direct `main()` calls); classification of unread cases is inferred from the file structure. Measured claims are cited by `file:line`.

Per-suite lines:
- `test_parity_gain_delta.c`: 16 cases | SOLID | 0 gap macros (4 comment mentions, all arguing *against* filing one, :131-142) | worst: p2 corpus case only guards `CHECK(me_series[0] != 0)` :1166; cases short-circuit `if (got < 0) return;` :645 after helper failure.
- `test_parity_hearts_constants.c`: 20 cases | MIXED | 0 gaps | monotonic-only heart asserts: `CHECK(heart(&tg, kotori, H03) > 0` :498, `:678-688`, `:751`, `:1031`.
- `test_parity_hearts_live_start.c`: 29 cases | SOLID | 0 gaps | catch-all drain answering any prompt with index 0 :449-450 / :478-479; monotonic `CHECK(agg[H01] >= 3` :1774.
- `test_parity_required_hearts.c`: 69 cases | SOLID | 0 macros, 1 gap note :1895-1898 | `:1896` reads the offered area list from `description` because `RbChoice` has no option list (proxy, still asserted).
- `test_parity_need_heart_live_flow.c`: 4 cases | SOLID | 0 gaps | unit-level internal calls (`rb_mods_add_need_heart`, `rb_evaluate_success_zone_constant_abilities`) for 3 of 4 cases; only case 4 is end-to-end.
- `test_parity_blades2.c`: 28 cases | SOLID | 0 gaps | header defers 6 Rust files (:53-78); no case-level gap pin. `blade >= 1` :878 is immediately refined by `CHECK_EQ(...,1)` :881.
- `test_parity_blades_live_start.c`: 85 cases | MIXED | 0 gaps | monotonic `CHECK(blade(&tg, m) >= 2` :411 [LEAD VERIFIED]; same at :450, :464, :2424, :2484, :2518.
- `test_parity_live_total.c`: 44 cases | SOLID | 0 gaps | weak control `CHECK(rb_card_num_gained_abilities(...) > 0` :1266; otherwise exact totals with owner-side negatives.
- `test_parity_live_total2.c`: 37 cases | MIXED | 0 gaps | :626-653 is explicitly "MEASURED, not asserted as correct" (records 0, does not bless it) [LEAD VERIFIED]; :1034/:1040 split into `got >= 1` + `got <= 1` instead of `CHECK_EQ`.
- `test_parity_score_effects.c`: 13 cases | SOLID | 0 gaps | fixtures resolved with `rb_find_card_by_no`/`test_id` and no identity pin (:928-930, :975); assertions themselves are exact with paired negatives.
- `test_parity_score_per_card2.c`: 16 cases | SOLID | 0 gaps | monotonic `CHECK(s->live_score_detail[0] > 0` :986; rest pin exact modifiers, census and paired negatives.
- `test_parity_cost_and_effect.c`: 26 cases | MIXED | 0 gaps | catch-all drain `for (i<8 && pending) rb_resume_with_choice(0)` :812-813 with no prompt identity check, then `drain_accept`.
- `test_parity_cost_compound.c`: 13 cases | SOLID | 0 gaps | `test_id` template aliasing :176-177 (no `rb_card_no_eq` pin) but exact cost/zone outcomes.
- `test_parity_cost_discount.c`: 86 cases | SOLID | 0 gaps | final cost is not a field of `RbGeneratedArea`, so :1233-1236 asserts `arriving - replaced == 5` (structural proxy, documented).
- `test_parity_conc_cost_card.c`: 15 cases | SOLID | 0 gaps | synthetic hand-built `AbilityEffect`s, and assertions guarded by `if (tg.state.queue.has_pending)` :143-155 after a `CHECK(has_pending)` that already fails.
- `test_parity_card_score.c`: 24 cases | MIXED | 0 gaps | monotonic `CHECK(blade_total >= 10` :950, `CHECK(score_of(&tg, dream) >= 1` :1019, `:2032`.
- `test_parity_card_identity.c`: 15 cases | SOLID | 0 gaps | fallback identity pinned only by family prefix `strncmp(no, "PL!SP-bp2-006-", 13)` :208.
- `test_parity_group_names.c`: 10 cases | SOLID | 0 gaps | T8 :709-738 pins the empty group string as a universal match (true Rust parity); a permissive matcher is guarded by T2's nonsense control.

NOTABLE top-10 (severity-ranked):
1. `live_total2.c:626-653` `test_the_score_and_all_blade_clauses_produce_nothing_measurable_yet` -- asserts `total_bonus_p1 == 0` with the message "MEASURED, not asserted as correct". Passes if the score/all-blade clauses do nothing; Rust has the same limitation, so it is a corpus-wide GAP, not a C-only one. [LEAD VERIFIED.]
2. `blades_live_start.c:411` `a_center_constant_pl_sp_bp4_003` -- `CHECK(blade(&tg, m) >= 2)` pins a lower bound only; `>= 1`/`> 0` repeats at :450, :464, :2424, :2484, :2518. An over-grant (e.g. +3) passes. [LEAD VERIFIED.]
3. `hearts_constants.c:498` `test_three_distinct_names_constant_heart03` and :678-688, :751, :1031 -- `heart(...) > 0` only; exact colour amount not pinned in those cases.
4. `card_score.c:950` `test_dream_with_you_total_blade` -- `CHECK(blade_total >= 10` when the printed threshold is `>= 10`; monotonic rather than the exact granted amount. Also :1019, :2032.
5. `cost_discount.c:1229-1236` `c_gate_offers_discounted_baton_cost` -- Rust asserts `center.cost == 5`/`final_cost == 5`; C reconstructs the arithmetic from `c_price` minus printed+mod cost. A wrong generator field could still satisfy the proxy.
6. `cost_and_effect.c:812-813` (C2b) and `hearts_live_start.c:449-450`/`:478-479` -- drains accept whatever prompt appears (`rb_resume_with_choice(0)`) without checking prompt kind/target; a wrong prompt answered "0" is indistinguishable from the intended one.
7. `required_hearts.c:1892-1898` `i_position_change_swap_creates_countable_movement` -- option list read out of `description`; labelled EXPECTED_GAP in the message but actually asserted. This is an unobservable-from-C detail (flat struct), not a behavioural divergence.
8. `live_total2.c:1034-1040` `test_zettai_lover_heart4_member_gets_score_one_heart3_does_not` -- `got >= 1` and `got <= 1` are exact only jointly; a single `CHECK_EQ(got, 1)` would report a wrong value directly.
9. `card_identity.c:208` `test_card_id_lookup_determinism` -- fallback "stays inside the requested card number" is a 13-char prefix check; a different print of the same base would pass.
10. `gain_delta.c:1136-1172` `p2_n_bp7_024_n_fixture_group_membership_is_documented` -- a corpus/premise test (`strstr(series, PRINTED_GROUP) == NULL`), not an engine behaviour; the only guard is `me_series[0] != 0` :1166.

Overall judgment: This cluster is unusually strong parity work. Across all 18 files there are zero `EXPECTED_GAP`/`KNOWN GAP` macro invocations (only comments in `gain_delta` and `required_hearts`), so nothing here is gap-pinned, and in the sampled cases nothing was VACUOUS: suites repeatedly pair negatives with positives, pin card identity with `rb_card_no_eq`/`ident`, baseline a card census, and assert exact numbers/targets/zones (`required_hearts` even counts executor verdicts to prove a `need == 0` is not a dead ability; `group_names` computes each corpus-wide premise and reports vacuity explicitly). The recurring weaknesses are (a) monotonic assertions instead of exact values in `blades_live_start`, `hearts_constants` and `card_score`, (b) prompt drains that answer any prompt in `cost_and_effect` and `hearts_live_start`, and (c) one deliberately un-blessed measured case in `live_total2`. `need_heart_live_flow`, `required_hearts`, `group_names`, `card_identity` and `live_total2` are the strongest; `blades_live_start` is the weakest.

### 5.8 Audit / infrastructure suites

All 27 files carry zero `EXPECTED_GAP` / `KNOWN GAP` occurrences (grep). The only gap-style macro in the cluster is `OPEN()`, 2 uses, both in `test_audit_fields.c`. No suite silently downgrades a red assertion except those two.

- `audit_actions`: 10 | action-dispatch reachability + 3 behavioural pins | SOLID | summary lies if a case is ever red-pinned: `(green=%d red_pinned=%d)` hardcodes `0` (`test_audit_actions.c:962`) [LEAD VERIFIED]; message at :350 always prints 126 for `count_as_multiple` (`gaps[0][0]=='r' ? 126 : 129`)
- `audit_conditions`: 11 | condition-chain eval on real corpus cards | MIXED | fixture-missing checks silently vanish: `if (live_id >= 0) {` and `if (hs >= 0) {` (`test_audit_conditions.c:380`, `:389`) skip assertions with no failure; `assert_pair` itself is strong (:286 fails when both boards agree)
- `audit_fields`: 16 | decoder field audit over shipped bytecode | MIXED | two open rows printed but never failing: `OPEN("watches_ability_resolution", "FIXED (decode half measured here)"` (`:682`) and `OPEN("heart_colors", "FIXED halves (2026-12-16)"` (`:770`); a dead block does nothing: `(void)s; /* draw_card has no heart_color; do not assert */` (`:786`)
- `audit_triggers`: 11 | trigger/cost chain audit, per card | SOLID | only smell is a guarded follow-up block (`test_audit_triggers.c:1039`) after the prompt CHECK at :1036; paired positives are exact (`queued == 1 && used == 0`, `:476`)
- `audit_warnings`: 5 rows | regression guard for specific W fixes | MIXED | decline arm is soft-guarded: `if (test_has_pending_choice(&tg2)) {` (`test_audit_warnings.c:522`); row E itself is strong identity work (`bag_has` on f1/f2, `:494-498`)
- `audit_zones`: 35 | zone-model + card-record audit | MIXED | case named "roundtrip" only checks `rb_zone_id_as_str(z) != NULL` for all but one name (`test_audit_zones.c:313-314`; real roundtrip asserted only for `energy_zone`, `:320`); placement cases are census-conserving, not destination-identity
- `vm_decode`: 7 | decoder regression | SOLID | exact census `with_act == 17` (`test_vm_decode.c:74`); `with_effect > 500` (`:142`) is the only coarse bound
- `describe_golden`: 9 sections | rendering golden audit (reads artifact) | SOLID | reads `tests/fixtures/describe_golden.txt` rather than the engine; exactness is strong (`n_compared == 1143`, `:588`), but it shows rendering, not card behaviour
- `deck_builder`: 6 | deck-builder behaviour | SOLID | exact counts and per-copy modifier isolation (`test_deck_builder.c:53-66`); overflow/format/unknown error codes all pinned
- `harness_self`: 15 sections | infrastructure self-test | SOLID (for purpose) | two value-free `CHECK(1, ...)` after callability probes (`test_harness_self.c:1183`, `:1899`); ratchets are `<=` by design (N1/N2), with synthetic scanner fixtures as positives
- `match_runner`: 3 | match-runner behaviour test | PARTIAL | progress asserts are one-sided thresholds (`st.cards_left_hand >= 10`, `:225`; `max_stage > 0`, `:223`), meaningful only because the empty-board loop is the documented failure
- `match_soak`: 3 | crash/robustness + invariant soak | SOLID (for purpose) | can pass vacuously with zero matches: `CHECK(failed == 0, ...)` (`test_match_soak.c:761`) has no `matches > 0` companion, and `RB_SOAK_SEEDS=0` is accepted (`:709`)
- `multi_match_soak`: 1 | global-state lifecycle soak | SOLID | asserts 20/20 starts, terminal results and a played board (`test_multi_match_soak.c:138-157`); "played" is an OR (`stage > 0 || success+score > 0`, `:133`), which a score-only match satisfies
- `prototype_closure`: 5 | header/prototype contract | SOLID (for purpose) | `CHECK(1, "rb_rules_clear_turn_state(NULL) is a no-op, not a crash")` (`test_prototype_closure.c:294`) is crash-survival only; header-presence cases scan `include/rabuka.h` text by design
- `survey_probe`: 4 | card-behaviour probe for PL!HS-bp6-029-L | SOLID | strong controls: 20+ case pairs `prompts_a > 0` (`:370`) with a heart delta; <20 case asserts `prompts_c == 0`, unchanged hand and deck (`:444-453`)
- `ability_effects_crash`: 9 | crash/robustness regression | PARTIAL | five `CHECK(1, ...)` after the sweep (`test_ability_effects_crash.c:310,328,342,354,372`) pass if the function did nothing; the trace cases are the real assertions (`ct=member_card`, `self_tgt=true`, `:461-468`)
- `null_effect_guard`: 9 | crash/robustness, guard transparency | SUSPECT-FIXTURE | template is copied uninitialised into every child: `GameState *tmpl = malloc(...)` (`test_null_effect_guard.c:225`) with no init before `memcpy(g, tmpl, sizeof *g)` (`:251`) [LEAD VERIFIED]; child cases set `sh->assertions = 1` but assert no value; the parent's NULL-vs-empty comparison is the only oracle
- `p1_helpers`: 8 entry cases (23 helper bodies) | test-harness shim self-test | SOLID (for purpose) | exact zone/census asserts (`test_p1_helpers.c:63-89`); `CHECK` prints nothing on success (`:9-15`), so a silent zero-check run is indistinguishable from a green one except by the final line
- `ported_generated`: 11 | ported generated helper/behaviour tests | PARTIAL | loop can exit before the payoff assertion: `if (game.state.p1_live_won || game.state.p2_live_won) break;` (`test_ported_generated.c:99`); score assertion is inside `if (found)` (`:121`) after a CHECK, so it is skipped on failure
- `tp_activation_offer`: 2 | card-behaviour trigger-path (Sayaka activation) | SOLID | vacuity handled explicitly: `activations <= 5` evaluated only if `activations > 0`, else `CHECK(0, ... "GENERATOR gap")` (`test_tp_activation_offer.c:278-289`); multi-index resume is a documented limitation (`:244-247`)
- `tp_joint_card_live_start`: 16 | card-behaviour trigger-path, joint cards | MIXED | no identity pin anywhere (e.g. `joint = test_id(&game, "LL-bp1-001-R＋")`, `test_tp_joint_card_live_start.c:128`; file has no `assert_card_no`); skip case asserts only `!test_has_pending_choice` (`:198`), never that score stayed 0; exact payoffs are good (score+3 `:167`, blade 2 `:245`, per-colour hearts `:652-657`)
- `tp_turn_limited_activation`: 5 | card-behaviour trigger-path (Kasumi) | PARTIAL | `CHECK(activations <= 1, ...)` (`test_tp_turn_limited_activation.c:292`) passes at 0 activations; exact-cost case is strong (`energy_active == 2`, offer == 1, use recorded, `:308-315`)
- `tp_zone_change_gate`: 8 | card-behaviour trigger-path, zone gates | SOLID | positive asserts exact zone outcome: deck grows by 1 and live leaves waitroom (`test_tp_zone_change_gate.c:151-156`); negative asserts no prompt AND card stays in waitroom (`:179-182`)
- `mechanics`: 10 | card/rules behaviour | MIXED | `test_performance_snapshot` asserts monotonic facts only (`total_score > 0`, hearts > 0, `test_mechanics.c:190-191`); tie case asserts both seats get the tied live (`:239-242`) with no oracle citation in-file (inferred, unverified)
- `choice_renderer`: 8 sections | UI renderer behaviour | MIXED | palette assertion is a non-distinguishing disjunction: `CHECK(pal == 0 || pal == 2, ...)` (`test_choice_renderer.c:292`); header entry point cannot observe the palette (documented, `:272-277`); layout/identity are otherwise exact (`> [PL!N-bp3-014-N]`, `:253`)
- `log_drain`: 4 | log-buffer retention behaviour | SOLID | exact identities and heap-child survival per survivor (`test_log_drain.c:108-121,162-170`); no smells found
- `artifacts_consistent`: 1 suite (6 sections) | data-invariant audit (reads artifacts) | SOLID (for purpose) | reads `cards/build/abilities_strings.bin` and `generation_manifest.json` deliberately; cross-generation gate is the strongest anti-skew check, and "not recorded" is a failure, not a pass (`:main` section 6)

NOTABLE (ranked):
1. `test_null_effect_guard.c:225/251` -- uninitialised `GameState` template copied into every child; the suite's transparency oracle runs on indeterminate state (UB, though it likely works in practice). [LEAD VERIFIED.]
2. `test_audit_fields.c:682,770` -- `OPEN()` rows print "FIXED halves"/"FIXED (decode half)" yet do not fail; a regression in those rows keeps the suite green.
3. `test_tp_joint_card_live_start.c` -- no card-identity pin at all despite fullwidth-plus card numbers; `rb_find_card_by_no`'s lenient fallback could stage a different print (the file's own neighbours `tp_activation_offer`/`tp_turn_limited` both added `assert_card_no`).
4. `test_tp_joint_card_live_start.c:198` -- skip case proves only "no prompt": a bug that grants score without prompting would pass.
5. `test_audit_conditions.c:380,389` -- missing fixtures silently skip assertions inside a case that otherwise looks green.
6. `test_match_soak.c:761` + `:709` -- soak can pass with zero matches; no `matches > 0` guard.
7. `test_tp_turn_limited_activation.c:292` -- `activations <= 1` is satisfied by 0.
8. `test_ability_effects_crash.c:310,328,342,354,372` -- `CHECK(1)` cases would pass if the entry points silently no-op'd; defensible for a crash suite, not for behaviour.
9. `test_audit_zones.c:313-320` -- "roundtrip" case does not round-trip (only one of 29 names checked both ways).
10. `test_choice_renderer.c:292` -- `pal == 0 || pal == 2` cannot distinguish the palette values it claims to pin.

Overall judgment: This cluster is strong on purpose discipline: the `audit_*` suites are decoder/field/trigger/zone audits with explicit non-vacuity pairing, exact corpus counts and real identity pinning; the `tp_*` suites are genuine card-behaviour tests with exact numeric payoffs; `log_drain`, `deck_builder`, `mechanics` and the soak suites assert real engine outcomes. The cluster contains no `EXPECTED_GAP`-pinned holes (0 occurrences), only two `OPEN()` rows. The weak spots are fixture hygiene (`null_effect_guard`'s uninitialised template), soft fixture guards (`audit_conditions`), missing identity pins (`tp_joint`), and one-sided bounds that a zero-activity run satisfies (`tp_turn_limited`, `match_soak`).

### 5.9 Watcher / trigger / jidou / wave / integration / full-round suites

Audit of 24 C parity suites (read-only; cases counted from each `main()` registry; 3-5 case bodies deep-read per suite across different ability actions).

- `test_parity_jidou`: 35 cases | MIXED | EXPECTED_GAP 12 occ / **10 real uses** | `test_parity_jidou.c:727` `EXPECTED_GAP(energy >= 2, ...)` is the only assertion after fixture setup in `test_niji_partner_cost10_noblade_energizes_2`; same at :740-741.
- `test_parity_jidou_extra`: 27 cases | SOLID | 1 real use | `test_parity_jidou_extra.c:616` `EXPECTED_GAP(0, ...)` for `push_movement_event(-1,...)` the C shim cannot express; a hard `CHECK_EQ(blade, before)` follows.
- `test_parity_jidou_life`: 14 cases | SOLID | 0 | `test_parity_jidou_life.c:1262` `CHECK(1, msg)` diagnostic placeholder (documented, always passes).
- `test_parity_jidou_move_yell`: 88 cases | MIXED | 0 | `test_keke_turn1_blocks_a_second_area_move` answers the second prompt with `if (pending(...))` and no `CHECK`, so "turn limit blocks" passes identically if the second activation never happened.
- `test_parity_jidou_state`: 44 cases | SOLID | 0 | Sampled q177 (:633) and DIVE rescan (:1195) assert exact hand/blade numbers and prompt seats; `A_live_phase...` is an honest strict red against a real hand-resolver no-op.
- `test_parity_jidou_watch`: 58 cases | MIXED | 5 occ / **2 real** | `test_parity_jidou_watch.c:1885` `EXPECTED_GAP(choice_n_heart_options >= 3, ...)`; :1289 destination-list gap. Note :505-508: case name says "use_limit blocks second" but body asserts 2 grants -- faithful to the corrected Rust ターン2回 test, misleading name only.
- `test_parity_jidou_watch2`: 31 cases | SOLID | 0 | Best file sampled: `d6_swap_to_empty_area_leaves_her_unmoved` (:1619) carries a paired positive on the same board; `f2` (:2328) asserts both sides of the 5-heart02 threshold.
- `test_parity_jidou_watch_clusters`: 34 cases | MIXED | 7 occ / **4 real** | 3 gaps are registration-count reads (`:1136,:1199,:1219`) and 1 destination list (`:2793`); `:1729 CHECK(1, ...)` records that the behavioural half is not asserted.
- `test_parity_trigger_paths`: 39 cases | MIXED | 0 | `test_parity_trigger_paths.c:1983` `CHECK(!discard(mw) || deck(mw), ...)` passes if the relocated live vanished entirely.
- `test_parity_wave1a`: 21 cases | SOLID | 0 | `a5_cost_paid_branch_is_still_a_vacuous_comparison` (:1210) deliberately pins the currently-vacuous engine comparison, as the Rust twin does; `b1`/`c2`/`e1` have exact counts and controls.
- `test_parity_wave1b`: 32 cases | SOLID | 0 | `a1` (:936) asserts exact energy before/after and a measured `live_start_queued == 1`; `b2` exact -3; `c5` exact 0.
- `test_parity_wave1c`: 20 cases | SOLID | 0 | `b7` (:1626) includes a vacuity control before asserting the ability is withheld at success total 5.
- `test_parity_full_round`: 34 cases | SOLID | 0 | `A1` (:418) asserts prompt-count control, baton count 2, hand 3 and blade 0; `b7` pins net cost 5; `f12` has a disjunctive control but exact final score.
- `test_parity_full_round2`: 16 cases | SOLID | 0 | `n1` (:569) pins both prompt seats and every stage slot; `n6` proves the cost-9 card is excluded, not merely unchosen.
- `test_parity_full_round3`: 21 cases | SOLID | 0 | `b2` (:1007) uses a reference arm for the negative; `k1` (:1137) has a paired abilityless control.
- `test_parity_integration`: 32 cases | MIXED | 10 occ / **8 real** | `test_parity_integration.c:482-484` `EXPECTED_GAP` hides a real landing-area and heart06 divergence; `:316` hides the unported RPS/mulligan chain.
- `test_parity_integration_extra`: 47 cases | SOLID | 0 real (1 = macro definition) | `c_t5` (:1661) pairs option-B's empty live zone against a control; `b_t1` exact -3.
- `test_parity_integration_rounds`: 10 cases | MIXED | 6 occ / **2 real** | `:909`/`:1016` are the unobservable ChoiceOption list; `r9` (:1206) honestly leaves a known-red `CHECK(all_heart_of > 0)` with the missing each_time caller explained.
- `test_parity_int_gaps`: 15 cases | MIXED | 7 occ / **2 real** | `:893` downgrades the unreachable 3-option 自動 bullet (real); `:1246` documents a prompt offered over hand instead of stage (real). `a2` (:624) and `r4` (:1704) are exact.
- `test_parity_foreign_cause`: 6 cases | SOLID | 0 | Predicate asserted 1/0 in both seat directions plus a third-cause value; `:256` proves last-matching-wins with a wrong-scan discriminator.
- `test_parity_x_class`: 5 cases | SOLID | 0 | Synthetic-by-necessity readers each assert field-absent premise, positive control and a negative (:271, :327, :380); the two corpus cases (:429, :463) are decoder-contract checks, not gameplay.
- `test_parity_yell`: 15 cases | MIXED | 0 | `:980` and `:1014` (the two "order" cases) both assert only `CHECK(re_yell_happened(...))`, so they cannot tell dia-first from daisuki-first; the drain loop answers any prompt kind.
- `test_parity_auto_abilities`: 13 cases | PARTIAL | 0 | `test_parity_auto_abilities.c:601` `CHECK(queued >= 0, ...)` is vacuous; :760/:766 `CHECK(queued <= 1)` pass if the ability never queues.
- `test_parity_ability_watch`: 32 cases | SOLID | 0 | `rina_registers_one_copy_per_recalculation` (:1757) asserts eligibility premises plus exactly 1 across 5 rescans; `hazuki_copy_withdrawn...` (:1895) pins 1 then 0 through the zone-exit choke point.

NOTABLE (ranked):
1. `engine_c_wip/tests/test_parity_auto_abilities.c:601` -- `CHECK(queued >= 0)` after a discard-guard fixture; the guard ("must not queue while on stage") is never asserted, so it would pass on any implementation.
2. `engine_c_wip/tests/test_parity_auto_abilities.c:760,766` -- `CHECK(queued <= 1)` twice; a batch of 3 and an empty batch are indistinguishable from an engine that queues nothing. No positive `queued == 1`.
3. `engine_c_wip/tests/test_parity_jidou.c:727,740,741` -- `EXPECTED_GAP` is the sole assertion for the Niji partner cost-10/15 cases; a totally inert ability yields green output with gaps.
4. `engine_c_wip/tests/test_parity_integration.c:482-484` -- two `EXPECTED_GAP`s hide real behavioural divergences (可可's landing area and heart06 grant) behind a non-failing counter.
5. `engine_c_wip/tests/test_parity_integration.c:1561-1576` -- `test_kanan_cannot_mill_itself` asserts only negatives (holder stays, no rebirth); it has no prompt/use-count check, so it passes if activation no-ops.
6. `engine_c_wip/tests/test_parity_yell.c:980,1014` -- "dia first" and "daisuki first" assert the same boolean; ordering is not observed, and the drain loop is a catch-all.
7. `engine_c_wip/tests/test_parity_trigger_paths.c:1983` -- `CHECK(!discard || deck)` is satisfied when the card is in neither zone; a genuine relocation failure would slip through.
8. `engine_c_wip/tests/test_parity_jidou.c:561,593,596` -- real blade/wait observables downgraded to `EXPECTED_GAP`; the `CHECK(!pending)` beside them is the only hard assertion.
9. `engine_c_wip/tests/test_parity_jidou_watch_clusters.c:1729` -- `CHECK(1, ...)` records a knowingly unasserted behavioural half; the invalidation-state half is exact.
10. `engine_c_wip/tests/test_parity_jidou_watch.c:505-508` vs `:480` -- case name claims "use_limit blocks second" while the body asserts 2 grants; per the Rust combination test the card is ターン2回, so the body is right and the name is wrong.

Overall judgment: this cluster is unusually rigorous for a port corpus. Most suites pin card identity, stage/zone identity, exact counts, preconditions, and paired positive/negative controls; several also carry a whole-board census. No VACUOUS suite and no SUSPECT-FIXTURE case among those deep-read. The systemic weakness is the `EXPECTED_GAP` idiom in `test_parity_jidou.c` and `test_parity_integration.c`, which converts real, observable Rust assertions into non-failing counters (10 and 8 real uses respectively). The remaining local weaknesses are one-sided assertions in `test_parity_auto_abilities.c`, boolean-only order checks in `test_parity_yell.c`, and one disjunctive relocation check in `test_parity_trigger_paths.c`. All gap uses in the watch/wave/integration_rounds files inspected describe C-model limits (flat `RbChoice`, action-layer options) rather than silently dropped gameplay, with the `int_gaps.c:893/:1246` cases being the honest exceptions where a real engine divergence is explicitly recorded.

### 5.10 Misc parity suites

All 28 suites in the requested list were read (header + registry, two or more case bodies each, plus a whole-file smell grep).

- `test_parity_enums`: 7 cases | SOLID | 0 EXPECTED_GAP (2 inline known-gap CHECKs) | EffectCardType/EffectState `Other("")` collapse is pinned as the wrong value (test_parity_enums.c:473, :493) because the C enum has no string payload; exact corpus census 2663/2130/236 at :617-637.
- `test_parity_support`: 13 cases | MIXED | 1 EXPECTED_GAP | heart05 shim remap is recorded as a gap and never fails the run (test_parity_support.c:463; exit ignores `gaps` at :830); A/B/E/F otherwise assert exact zone/deck/orientation state.
- `test_parity_stats_pipeline`: 16 cases | SOLID | 0 | score deltas exact with paired zero controls (:425-435, :502-521); b_sd1_026 repeats one base card as SD/SRL (:440), redundant per AGENTS.md.
- `test_parity_t6_action_setup`: 5 cases | MIXED | 0 | fork runner drops child exit status (test_parity_t6_action_setup.c:662-665) and main returns the parent's always-0 `failures` (:697): a failing case exits 0 and is counted "ok". [LEAD VERIFIED at :640-697.]
- `test_parity_t7_condition_decoder`: 1 driver / 21 variants x ~9 shapes | SOLID | 0 | byte-exact consumed length + fallback counter + non-vacuity control key (:153-171).
- `test_parity_trace_text_utf8`: 5 cases | SOLID | 0 | truncation-to-127 is pinned as a known difference (test_parity_trace_text_utf8.c:167-170) rather than hidden; character-boundary property and corpus walk are exact.
- `test_parity_wire_token_bytes`: 6 cases | SOLID | 0 | assertions read engine data, not the local macros; wrong-spelling controls asserted inert (:120-121, :206-209).
- `test_parity_parser_e2e_extra`: 17 cases | MIXED | 1 EXPECTED_GAP | score_floor decode divergence is non-fatal (test_parity_parser_e2e_extra.c:1652); `CHECK(1)` reminder (:1395) and monotonic `score >= 0` (:1666).
- `test_parity_orphan_producers`: 5 cases | SOLID | 0 | negative controls precede positives; dead `high` fixture (:437-438) and an unpinned option pick (:410-416), but a hard CHECK follows (:420).
- `test_parity_dead_twins`: 11 cases | SOLID | 0 | case named `corpus_has_a_draw_icon_node` never walks the corpus (test_parity_dead_twins.c:158-179) despite its comment; it only round-trips index 3 and a zeroed card.
- `test_parity_characterization`: 8 cases | MIXED | 1 EXPECTED_GAP + 1 gaps-only path | ability-count mismatch non-fatal (test_parity_characterization.c:647) and decode fallbacks increment `gaps`, not failures (:488-493).
- `test_parity_characterization_extra`: 54 cases | SOLID | 0 | exact zone moves with negative arms (:421-519); one ignored `ident()` result (:426) but ident CHECKs internally.
- `test_parity_fx_fixers`: 3 cases | SOLID | 0 | each Rust leg asserted separately with controls (fx1 cause/group/moved-card legs; fx2 polarity + control; fx3 filters).
- `test_parity_fw_effects`: 6 cases | MIXED | 0 | same fork-exit blind spot (test_parity_fw_effects.c:594-596, main :630); heart trace label only asserted non-empty (:327). [LEAD VERIFIED the blind spot.]
- `test_parity_fw_cost_cardtype`: 5 cases | MIXED | 0 | fork-exit blind spot (:607-609); FW_CT "absent card_type" control is a proxy predicate, not a driven cost (:385-401). [LEAD VERIFIED the blind spot.]
- `test_parity_ability_mod`: 23 cases | SOLID | 0 | one tautology `strcmp(card_no_of(rina), card_no_of(rina))` (test_parity_ability_mod.c:217); elsewhere exact gain counts, cost limits, setup guards.
- `test_parity_ability_mod_extra`: 33 cases | SOLID | 0 | exact energy 10/9/8/7 with refusal leaving zones untouched (:193-309).
- `test_parity_abilitymod_conditional`: 11 cases | MIXED | 2 EXPECTED_GAP | D1/D2 record the Rust hand-delta assertions as gaps; only "prompt appears / queue drains" is asserted (test_parity_abilitymod_conditional.c:925, :963).
- `test_parity_choose_target_player`: 2 cases | SOLID | 0 | exact seat routing and hand/deck counts both ways (:133-141, :181-187).
- `test_parity_choice_routing`: 9 cases | SOLID | 0 | exact p1/p2 routing tokens with negative controls (:254-324); state is hand-built but the functions under test are pure routing.
- `test_parity_cluster_d`: 13 cases | SOLID | 0 | exact expected booleans with paired controls; fixtures scanned by predicate, not hard-coded (:44-76).
- `test_parity_cluster_e`: 6 cases | SOLID | 0 | exact event/position/count assertions incl. consume-once latch (:517-572).
- `test_parity_compound_per_card`: 47 cases | SOLID | 2 EXPECTED_GAP | option-name list unobservable from C (test_parity_compound_per_card.c:1336, :1410); `CHECK(1)` in the no-prompt refusal branch (:2488).
- `test_parity_executor_dispatch`: 23 cases | SOLID | 0 | per action: exact zone/count change plus prompt kind, zone, count, allow_skip (:213-310).
- `test_parity_resolver`: 11 cases | SOLID | 0 | the "KNOWN DIVERGENCE" case now passes because C was fixed (util.c:830-855), but header/comments still call it red (test_parity_resolver.c:360-370) -- stale report, hard CHECK is correct.
- `test_parity_q68_cannot_live`: 4 cases | SOLID | 0 | per-seat controls and per-turn fold measured through the real restriction node (:263-323).
- `test_parity_energy_position_delta`: 7 cases | MIXED | 2 EXPECTED_GAP | named option list unobservable (test_parity_energy_position_delta.c:737, :806); one monotonic `blade >= host_b + 4` (:756).
- `test_parity_energy_remainder`: 7 cases | MIXED | 0 gap macro, 3 red-by-design claims | header pins G1/G2/G3 red, yet today's log shows 7/7 pass; A2's "counter did not move" is acknowledged vacuous (header :102-104).

NOTABLE (ranked):
1. `test_parity_t6_action_setup.c:662-665` (+ `test_parity_fw_effects.c:594-596`, `test_parity_fw_cost_cardtype.c:607-609`): forked child exit codes are ignored, so assertion failures cannot fail these three suites. Measured in source; high severity. [LEAD VERIFIED all three.]
2. `test_parity_characterization.c:488-493`: decode fallbacks increment `gaps`, not `failures`; Rust's baseline is 0, so a real decoder divergence exits green.
3. `test_parity_support.c:463`: heart05 shim remap (a documented trap that corrupts other suites' reads) is a non-fatal EXPECTED_GAP.
4. `test_parity_characterization.c:647`: missing abilities on PL!N-sd2-010-SD2 are an EXPECTED_GAP, not a failure.
5. `test_parity_abilitymod_conditional.c:925, :963`: D1/D2 never assert the Rust-asserted hand delta or branch identity; only prompt appearance is checked.
6. `test_parity_parser_e2e_extra.c:1652`: score_floor value divergence non-fatal; :1666 asserts only `score >= 0`.
7. `test_parity_dead_twins.c:158-179`: the "corpus has a draw-icon node" claim is not measured by the body.
8. `test_parity_ability_mod.c:217`: tautological identity check (same expression both sides).
9. `test_parity_compound_per_card.c:2488`: unconditional `CHECK(1)` pass in the refusal branch; :1336/:1410 option-list gaps.
10. `test_parity_energy_remainder` header :78-111: claims three RED pins but the current log is all-green; A2's counter assertion is self-described as vacuous.

Overall judgment: This cluster is unusually strong for a ported corpus: most suites assert exact numbers, zones, seats and prompt identity, with paired positive/negative controls, and every suite passes today (logs: exit 0). The systematic weakness is not missing coverage but non-fatal reporting: EXPECTED_GAP (6 suites) and gap counters can absorb real divergences, and three fork-based suites cannot fail on a child assertion at all. Fixing the fork exit-status handling and promoting the 6 gap sites to hard checks would close essentially all of it.

## 6. Roll-up (lead)

Severity-ranked, deduplicated. [VERIFIED] = the lead re-read the cited code.

HIGH -- a green run can mean nothing:
1. [VERIFIED] Three fork suites cannot fail on assertion failures:
   `parity_t6_action_setup` (`:662-665`, main `:697`), `parity_fw_effects`
   (`:594-596`, `:630`), `parity_fw_cost_cardtype` (`:607-609`, `:640`). The parent
   classifies a child by `WIFSIGNALED` only and returns its own (always-empty)
   `failures` counter.
2. [VERIFIED] A parity suite passes with zero cases or zero assertions: exit code is
   `n_tests_failed || n_tests_crashed || setup_bugs`. `zzprobe_shioriko` (a
   "TEMPORARY PROBE", no assertions) is green today.
3. [VERIFIED] The machine verdict records `n_assert = 0` for all 243 verdicts, because
   the assertion counter lives in forked children and is never aggregated. The
   coverage gate (G1-G5) checks verdict accounting only, so no automated gate can
   distinguish a fully asserted suite from an empty one.
4. [VERIFIED] `EXPECTED_GAP` is non-failing by construction: 153 call sites in 37
   suites; `parity_recover_live` counts gap-only children as `ok` (`:2960-2963`,
   exit `:3165`). Real divergences recorded this way include
   `parity_area_move:1395` (blade granted with no visible move),
   `parity_rules:966` (computed destination list discarded),
   `parity_integration:482-484`, `parity_jidou:727`. `parity_per_card3:1040` etc.
   use `EXPECTED_GAP(0, ...)` + `return` as a conditional skip.
5. Engine defects pinned as expected values: `parity_state_family:644-645` (a SET on
   live_total is refused and asserted), `parity_zone_source:1239-1246`,
   `parity_recover_score_state_delta:1466` (`is_waited` asserted where Rust asserts
   `!is_waited`), `parity_realcard_walkthrough` D2/U3 (documented red).

MEDIUM -- assertions that cannot discriminate:
6. Tautologies / proxy-only asserts: `parity_per_card2:1082` (`CHECK(1)`),
   `:1474-1477` (`energy_after` vs itself), `parity_live_total2:626-653`
   ("MEASURED, not asserted as correct"), `parity_recover_to_hand:455-476`
   (`hand_has` true before the ability runs), `parity_auto_abilities:601,760,766`,
   `parity_yell:980,1014` (order cases assert one boolean), `parity_blades_live_start:411`
   (`>= 2` monotonic), `ability_coverage_hs_bp8:373-375` (sum over 8 colours).
7. Prompt handling is often blind: 332 `while (pending ...)` drains in 112 suites,
   many answering index 0 without checking prompt kind/target, so routing errors are
   visible only through final state.
8. Fixture hazards: `test_id()` is the shared template (no per-call instance);
   `test_new_id()`'s copy pool can run dry in the 50 flat suites that never reset it;
   `null_effect_guard` forks children from an uninitialised `GameState` template
   (`:225`, `:251`).

LOW -- drift:
9. Stale headers/comments: Rust cluster counts, `FILLER` cost 11 vs 4,
   "All 24 cases" vs 15, `parity_resolver` still calling a fixed case a "KNOWN
   DIVERGENCE", `parity_energy_remainder` claiming red pins that are green.
10. Dead/orphaned test code: `tests/ported/ability_golden_test.c` is uncompiled and
    pins 10 top-level JSON keys while the file has 7; `tests/ported/self_wait_...` is
    superseded by a case in `parity_recover_to_hand`.

POSITIVE -- what holds:
- Most of the 123 parity suites and 50 coverage suites stage real cards, fire the real
  trigger path and assert exact zone/identity/orientation/heart/blade/score numbers,
  frequently with a paired negative on the same board. The strongest clusters
  (`look_per_card`, `blade_under`, `reveal_provenance`, `selected_cards_overflow`,
  `rules_conditions2`, `wait_activation`, `state_per_card`, `small_clusters`,
  `draw_delta`, `deck_order`, `full_round2/3`, `jidou_watch2`) are genuinely good.
- No suite besides the probe was found to be wholesale vacuous.
- 1142/1142 ability-bearing cards are named in C test code.

## 7. Per-ability-type index

The audit was organised by suite, and each report above tags the ability actions it
exercised (draw_card, move_cards, gain_resource, change_state, look_at, select_cards,
pay_energy, modify_score, position_change, play_baton_touch, ...). The strongest and
weakest suites per action are summarised in the cluster reports; the notable per-action
holes are: blade/heart grants asserted as bounds or sums (5.7), mill end/order not
distinguishable on single-filler fixtures (5.3), multi-leg printed texts covered on one
leg (5.2, 5.7), and order-sensitive effects (deck order, re-yell order) asserted as
membership or a single boolean (5.2, 5.9).
