# Test Audit Plan — behavior-first suite

> **Status: living maintenance document.** The policy and naming rules are
> canonical; dated campaign history and the live backlog are retained in the
> marked sections below. Regenerate inventory reports with
> `python cards/test_inventory.py`.

How the suite is organized (`engine/tests/test_modules/`) and what remains
to be audited. The re-sort (2026-09-17) moved ~510 files; this doc tracks
the audit work that the sort enables.

## Core principle: the ability is the identity

**The ability a card has is what is important and must be described —
everywhere: file names, test names, helper names, comments, and audit
notes. Card names and card-print IDs are secondary and often not
important at all.** Many different cards carry the exact same ability;
what the test verifies is the ability's behavior (its trigger, cost,
condition, effect, and edge branches), not the card it happens to ride
on. Consequences:

- Name files/tests after the behavior ("optional discard two, split-group
  recovery"), never after a card ("ginko_test", "batch5").
- Use card-print IDs only as disambiguators when two copies of the same
  ability need telling apart, or to pin a printed ruling (Q number) to
  its card — never as the headline of a name.
- When a card has several abilities, name each test after the ability it
  exercises; the card ID is data inside the test, not the identity.
- A wrong card number staged inside a test IS still a bug (it must drive
  the ability it claims), but fix it by correcting the number or asserting
  identity — never by renaming the file to the card.

## QA test naming and index

QA-specific files use the ruling ID and behavior, never the card print ID as the headline: `q<NNN>_<behavior>_<kind>_test.rs`. Card IDs remain fixture data inside the test body. Use suffixes such as `_positive`, `_negative`, `_boundary`, `_ordering`, `_refresh`, `_same_instance`, and `_no_replay`.

| QA | Coverage | Remaining edge focus |
|---|---|---|
| Q180 | `nico_cannot_activate_test.rs` | restriction expiry and unrelated baton paths |
| Q165 | `joint_six_discard_mixed_name_cost_test.rs` | mixed-name combinations and duplicate instances |
| Q163 | `activate_wait_other_group_draw_test.rs` | empty own stage and multiple opponent targets |
| Q160 | `miyashita_ai_test.rs` | member leaves before/after the triggering debut |
| Q141 | `energy_and_member_under_test.rs` | under-energy when owner leaves by effect |
| Q140 | `energy_and_member_under_test.rs` | stage-to-hand and stage-to-discard parity |
| Q134 | `baton_touch_test.rs` | already-deployed occupant restriction |
| Q126 | `position_change_only_places_energy_test.rs` | stage-to-waitroom and effect-caused movement |
| Q122 | `debut_top3_reorder_and_discard_activation_test.rs` | refresh timing versus same-turn discard |
| Q120 | `revealed_live_hand_threshold_draw_test.rs` | exact draw delta and duplicate live identity |
| Q131 | `chosen_player_look_two_reorder_discard_test.rs` | P2-first suppresses P1 LiveStart when P1 has no live card |
| Q145 | `q145_empty_waitroom_optional_self_wait_test.rs` | mandatory μ's member when a waitroom candidate exists |
| Q135 | `phase_machine_rules_test.rs` | multiple waited members through the real Active→Energy transition |
| Q111 | `wien_yell_count_test.rs` | blade changes after the LiveStart snapshot |
| Q116 | `dream_with_you_test.rs` | reduced yell count below the blade threshold |
| Q101 | `special_blade_heart_rules_test.rs` | refresh and exhausted-source termination |
| Q95 | `fuyumari_test.rs` | same-name decoy versus exact card instance |
| Q90 | `ll_bp1_001_test.rs` | joint-card name in live-card selection |
| Q88 | `action_coverage_test.rs` | illegal free actions outside abilities |
| Q89 | `multiname_card_test.rs` | group metadata and unit-field invariants |

When a QA test is added or moved, update this table in the same change. The full current queue and known gaps remain below.


- `rules/` — game-wide mechanics, proven once, not per card:
  `trigger_paths`, `phases`, `zones`, `targeting`, `scoring`,
  `conditions`, `baton`.
- `effects/` — non-jidou abilities by **effect shape** (trigger ignored):
  `look_select/{reveal_to_hand,reorder_top,pin_top,split_top_bottom,bottom_inspect,niche_filters}`,
  `recover/to_hand`, `deck_order/restore`, `deploy`, `mill`,
  `draw/{flat,until_count,chains}`, `gain/{blades,hearts}`, `score`,
  `state`, `position`, `cost_mod`, `choice`, `conditional`,
  `ability_mod`, `restriction`, `energy/{place,under_member}`, `compound`.
- `jidou/` — auto abilities by **trigger sensor** (effect usually trivial):
  `yell`, `movement`, `leaves_stage`, `energy_watch`, `state_watch`,
  `debut_watch`, `discard_watch`, `ability_watch`, `title_once`.
- `characterization/` — parser/corpus pins, known-reduced behavior.
  `integration/` (playthroughs), `support/` (helpers) unchanged.
- Official QA rulings live WITH the behavior they rule on (Q number stays
  in the filename). There is no `qa/` folder.

Sorting rules that were applied (keep applying them):

1. Group-name slots (μ's/Aqours/Liella!/…) are trivial filters — one
   parametrized flow per family, not one file per group.
2. Split folders only where a slot changes engine behavior: cost-prefix
   interaction (decline → skip vs. remainder still routed), niche filters
   (`or_card_types`, heart-count thresholds, ability-presence, `negation`,
   `per_group`, `exclude_self`), durations.
3. Jidou sorts by sensor, not effect. Every sensor family needs
   fire **and** no-fire pairs, plus the causation scope
   (self-caused vs opponent-caused, the （対戦相手のカードの効果でも発動する。) rider).
4. Whole files move; only split a file when its sections test different
   shapes AND you are actively auditing that family.

## How to audit a family

Work in value order — shared engine paths first, card variants last:

1. **Shared cost/skip/indexing semantics** (protects hundreds of cards):
   bundled optional-cost skip (rest-self + discard skips the whole effect —
   pinned for the cost-9 family), filtered-relative indices
   (positions WITHIN filtered_indices, cf. Umi/bp4 joint), remainder
   routing on decline vs. skip, `as_long_as` on/off transitions,
   `use_limit` enforcement, sequential step interactions.
2. **Vacuous tests, on contact.** Tests that cannot fail (drain loops with
   weak asserts, offer-only tests) claim false coverage. Fix when met
   while auditing; never as a standalone campaign. `TEST_QUALITY.md`
   rows are pointers, not a todo list.
3. **Per-shape branch matrices**, riskiest shapes first (niche filters,
   jidou sensor no-fire cases). Procedure per family:
   - Open the family folder. List its cards via `TEST_INVENTORY.md`.
   - For each card, check the branch checklist for that shape:
   - look `reveal_to_hand`: eligible/take, eligible/decline, no-eligible
     auto-skip, cost paid/declined, remainder routing asserted by identity.
   - look `reorder_top`: partial/full/skip selection, deck-refresh edges.
   - jidou sensors: positive fire, negative (wrong content / wrong cause /
     wrong phase), use-limit (`［ターン1回］`), scope rider.
   - optional costs (`てもよい`): both branches, and whether decline skips
     the whole effect or only the pick (differs per shape — pin it).
3. Add missing branch tests **in place** (shared helper + thin per-card
   wrappers, cf. `effects/look_select/reveal_to_hand/cost9_group_search.rs`).
4. Regen + verify: `cargo test --test run_all` (engine/),
   `python cards/test_inventory.py` + `--check` (root).

## Known gaps (found during the sort — fix first)

- [x] Cost-9 search family branch matrix (all five siblings now pin
      take / decline-pick / no-eligible / decline-cost). Killed one
      vacuous test (`eli_bp5_skip_both_costs_still_looks` never looked).
- [x] QA rulings dissolved into behavior families (Q number in filename).
- [x] Toubatsu wrong-card staging (bp2-011 vs pb2-011 are DIFFERENT cards:
      debut-only vs auto+live-start). Auto tests now stage `pb2-011-R`;
      all 3 choice options pinned. See AGENTS.md failure points.
- [ ] Confusable-number sweep (TOP PRIORITY): walk every `similar_cards`
      row in `TEST_QUALITY.md` (~31). For each file, verify the staged
      card's identity against `cards/cards.json` and confirm the test
      drives the card its header claims. Fix the number or assert identity.
      NOTE: a pool-flakiness theory for bp2/pb2 was investigated and
      DISPROVEN — the confusion was static wrong numbers in test source,
      not nondeterministic lookup. Do not chase pool nondeterminism
      without a 3-run probe first (AGENTS.md).

- [ ] Cost-9 search family: DONE (see above) — remaining: 蓮ノ空
      sibling lives in `izumi_bp5_test.rs`; unify into the family helper
      when touched.
- [ ] `TEST_QUALITY.md` review prompts: `no_assert` (kaho pin_top tests
      assert inside a helper — fine, but make it explicit),
      `pendency_only` (22), `similar_cards` (31 confusable bp2/pb2 stagings).
- [x] `look_select/recruit_stage/` stood up: Proof bp6-029 remainder
      routing extracted from the integration parser file; Kanata bp7-018
      negation search moved out of `compound/` (and renamed — "recruit"
      was a misnomer).
- [ ] Thin shapes with no dedicated folder yet (votes exist, no top):
      `live_watch` sensors (pb2-006 dual-sensor covered from `movement/`,
      folder on second card), opponent-deck target-player flows.
- [ ] Whole-file impurities (kept deliberately; split when auditing):
      [x] `effects/score/chika_test.rs` → split into
      `score/chika_bp3_001_wait_self_activation_live_total_score_test.rs` (8
      tests), `cost_mod/chika_bp5_001_no_ability_member_cost_reduction_test.rs`
      (4), `rules/baton/chika_bp5_001_no_ability_baton_touch_draw_test.rs` (4).
      Names lead with behavior; print IDs only disambiguate twin abilities.
      [ ] `effects/choice/ll_bp7_001_triple_member_test.rs`,
      `effects/recover/to_hand/ren_test.rs` (blades half — note its header
      says 葉月恋 but stages a Ren card; identity-check before trusting),
      `effects/recover/to_hand/kotori_bp5_003_test.rs`,
      `effects/ability_mod/s_pb1_019_live_test.rs`,
      `effects/state/cards_6_thru_13_test.rs` (multi-card sweep),
      `jidou/movement/bp7_auto_gap_test.rs` (multi-sensor sweep),
      `effects/gain/blades/b7_constant_ability_test.rs` (multi-constant),
      `effects/cost_mod/himeno_test.rs` (look + cost + restriction),
      `effects/score/link_to_future_test.rs`,
      `effects/gain/hearts/constant_edge_case_test.rs`.

## Work tracking

The active queue at the end of this document is the source of current
assignments. Record each completed ability contract, evidence, test result,
and remaining branch gap there. Do not equate static inventory references
with execution coverage or mark a whole sweep complete after a subset.
Verify each integrated wave with `cargo test --test run_all` and inventory
checks. Commit only when explicitly requested by the user.

Inventory slimming is complete: default `--check` excludes
`TEST_INVENTORY.json`; `--check --check-json` also verifies JSON.

## Sweep-found issues ledger (inspect + fix; 2026-09-17)

Found while re-homing 66 batch files. Each entry: the flagged claim, and
how to verify before touching anything. **Verification gate — read first:**
before editing any flagged test, (a) read the card's actual entry in
`cards/cards.json` (name, cost, ALL abilities), (b) re-read the test body.
A flagged "mismatch" may actually be: a multi-ability card whose file tests
a different ability than the header's (fine if the file is named for the
tested one), a deliberate characterization pin, or a stale comment with
correct code. Confirm the test is ACTUALLY wrong before fixing; fix
end-to-end (assertion + name + placement), classify test bug vs engine bug
vs parser gap, and state which in the commit message. Grep the card print
across the whole test tree, not just the flagged file — the same wrong
assumption often repeats.

1. **Trigger mislabels** (name/header says X, card fires Y):
   - HS-bp6-013: old name said debut; test fires LiveStart. Verify against
     cards.json which trigger is printed, rename to match reality
     (current: `low_blade_opponent_wait_pl_hs_bp6_013_r_test.rs`).
   - SP-PR-018: fires LiveSuccess and asserts energy count only (old name
     said wait-state placement). Current:
     `seven_liella_reveals_pl_sp_pr_018_pr_test.rs` — verify the count-only
     assertion against the printed rider (placed energy, not waited state).
2. **Effect mislabels:**
   - HS-bp6-030: draw+discard, not mill (verified cards.json:81987; renamed
     `draw_discard_pl_hs_bp6_030_l_test.rs`). DONE.
   - PL!-pb1-007-R activation cost is discard-three, not mill (renamed
     `lilywhite_gated_live_pl_pb1_007_r_test.rs`; verify the cost clause in
     cards.json and that both tests pay the full three-card cost).
   - Batch43's "score six" staged a score-9 live; renamed to score9 —
     verify the assertion exercises the >=-threshold boundary, and add the
     boundary-equal case if missing.
3. **Character mislabels** (name ≠ staged card):
   - PL!HS-bp2-008-R is 徒町小鈴 (Kosuzu), NOT 北条そふぃ — old batch9
     test names said Sofiya. Renamed to behavior names; sweep the suite for
     other wrong-character names by checking every staged print's name in
     cards.json against its test name.
   - PL!S-bp6-001-R is 高海千歌, not "Shion" — same treatment.
   - Batch46's header referenced PL!HS-bp6-009-R without any test staging
     it — check whether bp6-009 has coverage elsewhere
     (TEST_INVENTORY.md ground truth); if not, it is a coverage gap.
   - RESOLVED — ren_test.rs identity: cards.json confirms
     PL!SP-bp5-005-R＋ IS 葉月 恋 (given name Ren). The file name "ren" was
     a legitimate short form, NOT a mismatch — the earlier ledger claim
     was wrong (multi-ability card, both abilities tested correctly).
     Remaining work there is only behavior-led renaming per the naming
     principle; the tests themselves assert correctly (Q221 scope, Q233
     decline branch both present and correct).
4. **Tests that never fire the claimed ability (vacuous):**
   - PL!-bp6-016-N: RESOLVED (commit b8b77cc5). The printed LiveSuccess
      look-3/reorder was parsed with a count-1 move (only one card returned,
      no prompt) — engine bug, fixed end-to-end: parser marks the unqualified
      それらを…デッキの上に置く return `all:true`, move_cards treats
      looked_at as order-eligible when all, and the order choice now
      accumulates a full permutation. New file
      `nozomi_bp6_016_live_success_look_three_reorder_test.rs` asserts all
      six top orders + unchanged-order with exact deck suffix preservation;
      old debut-only test renamed to
      `live_success_reorder_does_not_trigger_on_debut` (negative).
    - WWD delayed lock: RESOLVED — verified `PL!SP-bp7-027-L`
       (What a Wonderful Dream!!) in cards.json:93798–93825. Added
       `live_success_placed_energy_skips_next_active_phase_wwd_pl_sp_bp7_027_l`
       in `live_success_waited_pl_sp_bp7_027_l_test.rs`, preserving the
       existing immediate-placement test. The new test resolves the real
       LiveSuccess ability, pins the placed energy's identity, advances via
       Pass through turn rollover and Active→Energy, and asserts it remains
       waited while the one-phase lock expires. Commit classification:
       test coverage gap (not engine bug/parser gap); no engine changes.
       Verification: WWD 5/5, full run_all 3311/3311, Clippy and cargo check
       successful (existing warnings), scoped rustfmt check clean.
   - Hanamaru identity assertion contained `|| true` — RESOLVED
      (commit fc740bc0): `double_heart04_member_pl_s_bp5_007_r_test.rs`
      now asserts the fetched hand card IS the Dia heart04×2 print.
   - Karin second trigger: LEDGER PREMISE DISPROVEN — cards.json probe
      shows NO 朝香果林 card carries two ライブスタート時 triggers (the
      two-jidou card in `jidou_combo_edge_test.rs` is 葉月恋
      PL!SP-bp7-005-R＋, whose `|| true` was fixed in fc740bc0). The
      actual named-look gap was fixed instead (commit ef39f042):
      `pl_n_pb1_016_r` now asserts revealed-to-hand identity AND waitroom
      remainder, not merely "left the deck".
5. **Weak/missing branches (add tests; never weaken existing):**
   - Bounded drains that never assert termination: add a final
     `assert!(!game.has_pending_choice())` on touch.
   - Negatives testing unpayable-cost auto-skip instead of voluntary
     decline (bp2-005-R, pb2-007-R): add the true decline branch.
   - Threshold tests asserting only above-threshold: add exact-boundary
     and below cases per printed inclusivity.
   - Deficit score return checks active count, not energy-deck origin —
     pin the deck the returned energy comes from.
   - Transform tests inspect the modifier map only; assert calculated
     hearts (and expiry where printed).
6. **Batch55 header listed six prints with no tests** — look each up in
   TEST_INVENTORY.md; treat uncovered ones as coverage gaps to fill.
7. **Multi-ability caution for ALL fixes above**: several flagged cards
   have 2-3 abilities; a test may legitimately target a different ability
   than the file header claimed. That is a header/name bug, not a test
   bug — rename, do not rewrite the test body. Only rewrite behavior when
   the assertion contradicts the PRINTED text of the exercised ability.

## Placement confidence

~130 files were placed by plurality vote at <50% confidence (filler-card
and multi-ability noise). They are in the right neighborhood but should
be re-verified when their family is audited — the per-file vote breakdown
is in the sort working notes, and `TEST_INVENTORY.md` shows per-ability
covering files as ground truth.

## Large naming and placement sweep (2026-09-17) — ongoing

The `untested_*` and `qa_new_tests*` extraction waves are complete, but
legacy naming cleanup is NOT complete. The targeted 12 `l0_gap_*` files,
`batch_nico_bp4_hanayo_test.rs`, `upper_batch_on_yell_test.rs`, and
`bp5_333_erena_edge_test2.rs` have now been replaced by 29 behavior-led
files, preserving their 48 tests. Names were chosen after reading the test
bodies and exercised printed abilities; unrelated effect shapes were split
and misplaced constant gains moved out of energy-placement/reveal folders.
Test names describe the assertions actually present, not stronger coverage
implied by former card-led names. This is naming/placement cleanup only:
weak assertions, member cards staged in live zones, and missing negative
assertions remain follow-up work, not verified ability contracts.
Inventory was regenerated and `--check` passed. The pre-edit suite had four
failures in `mari_bp2_test`; post-edit verification is currently blocked by
concurrent engine changes causing E0502 in `core/game_state/modifiers.rs`.
No engine or parser code was changed by this naming wave.

The ability is the identity; omit card names and IDs from names unless
they distinguish a meaningful rule variant. A filename change alone is
not evidence that an ability has been verified.

Post-sweep state (2026-09-17, ~15:30): suite green 3355/0. Coverage gaps
closed the same day: idx 328/559/743 (batch 1), 747/777/783 (Ginko +
required-hearts; 783 also fixed a real parser gap — distinct-count
location conditions over 「メンバー」 now carry `card_type=member_card`),
811/825/870/927 (formation, mill/blades, reorder, reveal). Coverage of
idx 915 remains unverified; do not mark it closed from an assignment alone.
Regenerated
`abilities.json`/bytecode fixed the Private Wars blade-limit and Ginko
failures (stale artifacts, no code change needed for those two).

## Verification commands

- `cargo test --test run_all` from `engine/` (5091 passed / 0 failed at
  2026-12-07 ~22:00).
- Use `cargo test` for Rust verification; do not run separate build,
  check, or Clippy loops. Capture complete output to a file and read it.
- `python cards/test_inventory.py` then `--check` from repo root;
  `--families` refreshes `docs/ABILITY_FAMILIES.md`.
- `python cards/test_inventory.py --update-softguard-baseline` only when a
  guarded site is genuinely legitimate (count may only go down otherwise).
- `python cards/certify_abilities.py --check` — the certified-ability
  registry gate; exits 1 when any entry's IR hash or engine-branch hash
  no longer matches (see "Certification flow" below).
- `cd engine && cargo run --bin bot_arena -- --games 8 --seed 1` — the
  bot-vs-bot arena; every decision now runs the card-conservation
  invariant on both sides of the action, so a zone move that forgets its
  source or a drain that pushes twice aborts the game with the offending
  card id and its locations.

## Certification flow (2026-12-07)

Inventory coverage answers "does a test touch this ability". Certification
answers "has this ability been reviewed end to end and pinned", and it
decays — a review goes stale silently when the corpus or the engine moves.
Three layers now stand between the printed card text and the suite:

1. **Clause linter** (`cards/ability_extraction/clause_linter.py`, wired as a
   hard gate in `extract_card_abilities.py`). Printed Japanese phrases must
   produce the IR fields they imply — 「から…に置かれた」 needs both
   `source` and `destination`, 「このカードの必要ハート」 needs
   `self_target`, 「ターン1回」 needs `use_limit`, etc. Every found parser
   drop adds one linter rule; the rule set never shrinks.
2. **Card conservation invariant** (`engine/src/core/game_state/conservation.rs`,
   enforced by `bot_arena` after every action on both sides of it). Every
   card is in exactly one physical zone at all times; transient reveal
   buffers are counted only while a zone is short. A duplicated or vanished
   card aborts the game naming the card, the decision, and its locations.
   First catch: 「公開して手札に加える」 (PL!SP-bp1-005-R) — see FINDINGS.md.
3. **Certified-ability registry** (`engine/tests/CERTIFIED_ABILITIES.json`,
   maintained by `cards/certify_abilities.py`). One entry per reviewed
   ability, each carrying:
   - `ir_hash` — sha256 of the ability's parsed record in
     `cards/abilities.json`; touching THIS ability's corpus entry
     invalidates it, unrelated corpus edits do not,
   - `engine` — sha256 of each engine file the dispatch arm lives in;
     an engine-side change to the consuming branch invalidates it too,
   - `checks` — the four-point checklist: `clause_trace` (no clause
     dropped between print and IR), `real_phase` (the pin drives real
     phases, not hand-pushed state), `boundary` (a threshold/limit case on
     both sides), `distractor` (a same-zone/same-name look-alike pinned
     NOT to trigger),
   - `pinned_by` — the test files that pin the review; they must exist.
   `--check` exits 1 on any invalidation; `test_inventory.py` reports
   certified vs driven as the review queue. Certification is a ratchet:
   entries are added after a deliberate review (every fixed defect is one),
   never auto-generated, and only removed by `--drop` when the ability
   itself is re-grouped away.

## Failure recipes: seeded replay + minimizer (2026-12-07)

When the arena's conservation gate aborts a game, `bot_arena` writes
`arena_failure_g{N}.json` next to the working directory: the base seed, the
game index, both deck lists, and every chosen action in order, each carrying
the engine-RNG checkpoint (`rng::checkpoint()`) captured at the top of its
decision. Because the engine RNG is global and consumed by settles, triggers
and bot search between decisions, the action list alone does not pin a game —
the checkpoints do. `--replay PATH` rebuilds the exact deal (`build_templates`
on the caller's own `Arc<CardDatabase>` — building on a temporary clone
discards the per-copy registrations via `Arc::make_mut`), restores each
checkpoint, byte-matches every recorded action against a fresh
`generate_possible_actions`, executes, settles, and runs the conservation
check on both sides of every step. Verdicts: **reproduced** (same break, same
step), **diverged** (recorded action no longer legal — upstream behaviour
moved and the recipe is stale), **clean** (the recorded break no longer
occurs). A greedy one-pass minimizer then tries removing each action and
keeps any removal whose shorter sequence still breaks (`*.min.json`,
`breaks_after`).

Recipe fidelity rule: the recipe must carry everything execution needs.
`stage_area_index` is `#[serde(skip)]` on `ActionParameters` — serde drops it
on BOTH serialize and deserialize, and the headless arena resolves the lane
exclusively through it (`stage_area_from_parameters`). A plain serialization
therefore produces recipes whose baton-touch plays replay into the first
empty lane instead of the recorded one ("Cannot baton touch - no member in
target area"). Both the recorder (DecisionAudit history) and the replay
(re-hydration from the JSON after deserialization) now handle the field
explicitly, and the replay strips it before the legality byte-match, since
freshly generated actions never serialize it. Lesson: any field that
execution consumes must survive the recipe round trip — a `#[serde(skip)]`
field is invisible to both ends of serde, not just one.

## Gate additions and the real-deck sweep (2026-12-08)

Four cheap gates now run without a human deciding to run them:

1. **CI wiring.** `coverage.yml` gained two steps after the parser round-trip:
   `python cards/ability_extraction/tests/test_clause_linter.py` and
   `python cards/certify_abilities.py --check` (with both files added to the
   `push`/`pull_request` path filters). `engine-tests.yml` gained
   `cargo run --locked --bin bot_arena -- --games 8 --seed 1 --jobs 4` right
   after the suite — a seeded conservation smoke, cheap enough for every PR.
2. **Phase-boundary hygiene.** `core/game_state/hygiene.rs` is the second half
   of the conservation idea: `conservation.rs` says every card is in exactly one
   zone, hygiene says a transient flag must not outlive the live that set it.
   `phase_boundary_leaks()` names the offender (`pending_performance`,
   `pending_reyell_rebuild`, `yell_occurred`, `re_yell_occurred`,
   `revealed_cards`, `revealed_card_meta`, `yell_count_modifiers`,
   `cheer_check_base`, `mods.heart_color_multiplier`, `mods.orange_blade_grant`)
   and `advance_phase` enforces it at the END of the `LiveVictoryDetermination`
   rollover arm. Placement matters: it must run AFTER `check_expired_effects()`,
   which is what clears LiveEnd-scoped state — before it, a passing test failed
   because `heart_color_multiplier` was still set.
3. **Residual qualifier scan.** `clause_linter.py` already checked printed
   clause → IR. `lint_residual_keywords` is the reverse direction: 11 high-risk
   qualifiers (`以外`, `のみ`, `それぞれ`, `異なる`, `代わり`, `一番上`, `一番下`,
   `倍`, `同じ`, `このカードの`, `相手の`) that must leave a trace somewhere in the
   serialized ability. 53 reviewed-benign pairs live in
   `residual_keyword_baseline.json`; only NEW pairs fail, so the gate can be hard
   from day one. Wired into `extract_card_abilities.py`, so the normal parser run
   checks both directions.
4. **Real-deck coverage sweep.** `tools/rare_deck_arena.py` reads the worklist
   cards out of `docs/TRIGGER_GAP_WORKLIST.md`, scans the 36 500 real decks in
   `tools/decklog/decks.jsonl`, and greedily picks EXISTING decks that between
   them contain the most worklist cards — 12 decks cover 85 of 170. It never
   invents a list or tops one up; the batch it emits is plain `bot_arena --batch`
   input. This is the cheap way to reach rare cards: real decks already contain
   the combinations, and the conservation oracle does the finding.

The sweep paid for itself immediately — it found two independent defects in the
same clause family (both in `docs/FINDINGS.md`, both fixed): a `preceding_moved`
condition that ignored `target` and fired on the opponent's card, and a
`preceding_moved` condition that accepted a card which never entered the
destination zone. Neither was reachable from a hand-written test: the first needs
a Q213 live-card eviction during a live, the second needs a live success while a
「控え室に置かれるたび」 watcher is on stage.

Lesson for the next sweep: when a conservation failure says **`expected 1,
found 2`**, that is a genuine duplication — a card inserted into a zone without
being removed from its source — not an oracle blind spot. Blind spots always show
`expected 1, found 0` (the oracle cannot see a transient buffer). Triage the
former by tracing the card id through the replay log; triage the latter by
teaching `accounted_card_multiset` the buffer.

## Active work queue (after the naming sweep; 2026-09-17)

1. **Confusable-number sweep (TOP PRIORITY)**: 27 `similar_cards` rows in
   `engine/tests/TEST_QUALITY.md`. For each row, verify the staged card's
   identity against `cards/cards.json` and confirm the test drives the
   ability its name/header claims; fix the number or assert the staged
   card's identity. The ability is the identity — a wrong staged print is
   fixed by correcting data, never by renaming to the card.
   Identity inspection complete across the 27 rows: no wrong confusable
   print found. Focused runs: A 103, B 62, C 53, D 26 passed; A/B overlap
   on the 28-test under-member module, so these are not unique-test totals.
   Correct print identity does not establish branch or trigger coverage.
    Verified follow-ups: under-member zero/one-material gameplay and exact
    bonuses (28-test module passed); real opponent-caused movement no-fire
    (6-test module passed); movement blade expiry through victory (3 passed).
    Gained-total-score recipient/source baton controls passed (2 tests),
    and LiveEnd expiry with/without a set live passed (2 tests). The no-live
    expiry case was also rerun with `--exact` (1 passed). Full suite:
    3359 passed / 0 failed (granted_ability_full_suite.log); inventory
    regenerated and `--check` clean from repo root.
    Source-leaving regression repaired end-to-end: the invalid same-turn
    baton setup was replaced with Yoshiko PL!S-bp3-006-R＋'s printed
    activation (wait self + hand discard → remove another Aqours member),
    which legally removes the declined-gain source; score drops 1→0 with
    exact stage/waitroom/orientation assertions
    (`declined_discard_total_score_is_lost_when_yoshiko_activation_discards_source`).
    Granted-ability bookkeeping now tracks the recipient: `gained_abilities`
    (and synthetic registration) bind to the actual waited cost member, and
    the baton controls assert the recipient owns the entry while the source
    does not.
    Soft-guard ratchet resolved without baseline changes: the two
    conditional guards in `arise_gated_activate_blade_or_wait_private_wars_test.rs`
    and the EdelNote payment guard were replaced with strict
    `drain_choices_strict` completions. The EdelNote negative branch
    (`low_cost_edelnote_or_costly_wrong_group_cannot_enable_choice_743`) now
    pays the printed pay-or-skip gate explicitly (printed colon structure
    offers payment before the cost-9 condition gates the branches) and then
    asserts the branches stay locked and energy is spent. Debug trace
    confirmed the prompt origin (`[PAY_SKIP_GATE]` → cost.rs optional-energy
    gate); engine behavior matched the print, so the fix was test-side.
    Choice family 92/92 green; final full suite 3359/0
    (final_full_suite.log); inventory `--check` clean from repo root.
    Still open: member incorrectly set as live in `cards_6_thru_13_test.rs`,
    and revealed-score-icon negative branch. RESOLVED: Special Color
    current-center condition — a real engine defect. The `has_moved`
    temporal condition ignored the parsed `position` filter
    (abilities.json:16298/16309 `position: "center"`): when the center slot
    emptied (member moved OUT of center), the fallback scanned the whole
    stage and scored anyway. Fixed in
    `condition::state::evaluate_temporal_condition` (HasMoved arm): a
    positioned subject now requires the CURRENT occupant of that slot to
    match the group filter AND have moved; an empty positioned slot returns
    false; unpositioned conditions (Dancing stars Q255, bp5-014/017,
    LL-bp5-001) keep the prior whole-stage/activating-card behavior.
    Scan bounds: only three parsed prints carry positioned `has_moved`
    (Special Color center, 桜小路きな子 bp4-017 left_side, 鬼塚夏美 bp4-020
    right_side). Tests: positive now uses a legal out-and-back-into-center
    sequence; new negative
    `special_color_no_score_when_moved_liella_left_center` pins 0 score
    after leaving center. Family 5/5, Q255 family 1/1, full suite 3360/0
    (special_color_final.log, q255_after_position_fix.log,
    position_fix_full_suite.log).
2. **Opponent optional live discard → otherwise gain total score**:
   `s_pb1_002_riko_edge_test.rs` already asserted choice shape and score;
   its `pendency_only` report was not proof of an assertion-free test.
   Added exact discarded-card destination and hand preservation assertions
   (accepted-discard test passed). Replaced the mislabeled decline setup,
   which offered no eligible live, with an actual voluntary decline.
    This exposed a real engine refresh defect: synthetic Constant ability
    registration did not refresh the live-total accumulator after choices.
    Fixed at `execute_gain_ability`, after temporary-effect registration,
    using the shared constant-trigger matcher. Debug trace confirms +1;
    original three branches passed without test-side recalculation.
    Expanded matrix: interleaved member/live filtered choice, true decline,
    no-live, empty hand all pass. Source-leaving regression completed: the
    invalid same-turn baton setup (legal area lock, verified by debug trace)
    was replaced with Yoshiko's printed removal; see follow-ups above.
3. **Whole-file impurities and naming sweep** (keep bodies):
   Wave 2 completed: nine originals (`ll_bp7_001_triple_member_test.rs`,
   `kotori_bp5_003_test.rs`, `s_pb1_019_live_test.rs`,
   `cards_6_thru_13_test.rs`, `bp7_auto_gap_test.rs`,
   `b7_constant_ability_test.rs`, `himeno_test.rs`,
   `link_to_future_test.rs`, `constant_edge_case_test.rs`) became 37
   behavior-led test files plus two support modules. Independent comparison
   against HEAD preserved all 119 tests exactly once and all 22 helpers;
   body-token changes were verified helper-call renames only.
   Wave 3 added `_test` suffixes to 23 files; the subsequent full suite
   passed 3368 tests with no failures. Suffix completion does not imply
   all filenames or test functions are behavior-led.
   Wave 4 is in progress across compound, state, jidou, gain/cost and
   smaller effect families. Its checkpoint could not compile because of
   concurrent `engine/src/ability/move_cards` module extraction errors;
   no engine changes are part of this naming sweep. Completed gain/cost
   batch: 25 originals became 27 files (145 tests); parent recover/position
   batch: nine files (31 tests). Independent comparison found every test
   and helper exactly once. Parent bodies match modulo `ruby_id` renamed
   to `fixed_center_id`; gain/cost has two tests and one helper differing
   from 5088ce4d, all already identical in pre-rename commit 643f9e10.
   Remaining batch preservation, full-suite and regenerated inventory
   checks remain pending.
4. **Parametrize twin abilities**: 3+ per-card files for one shape →
   shared helper + thin wrappers (cost9_group_search pattern).
5. **Weak branches from the ledger** (§5 above): drain termination,
   true voluntary-decline branches, exact-boundary thresholds,
   energy-deck origin, calculated hearts.
6. **`live_watch` sensor folder**: needs a second card to stand up.
7. **mod.rs de-branding**: point at generator + exclusion list.
8. **Placement-confidence re-verification** (~130 files) while auditing
   each family — inventory shows per-ability coverage as ground truth.
9. **New sweeps to keep coming**: after the above, (a) verify every
   `characterization/` pin still matches printed text on touch, (b) add
   no-fire jidou sensor pairs where a sensor family lacks negatives,
   (c) rerun `test_inventory.py --families` and audit any family whose
   per-ability file count diverges wildly from siblings, (d) after every
   parser change regenerate artifacts FIRST (stale artifacts caused two
    false failures today) and rerun the failing filter before diagnosing.

## Completed thin-coverage campaign (2026-09-22)

The nine-card thin-coverage march is closed. It covered Natsumi debut,
Wien mandatory-cost refusal, Riko blade expiry, Natsumi yell, Setsuna's
baton-arrival watcher, Kinako payment, Izumi cost/limit edges, Mia's
Natsumi mirror, and Shioriko's optional discard/reactivation. The campaign
also closed HAPPY PARTY TRAIN stacking, empty-deck, own-stage, and
performance-reduction gaps.

The durable rules from that campaign are now part of this document's audit
method: verify the actual card identity and printed text, test both fire and
no-fire paths, distinguish voluntary decline from cost refusal, assert exact
threshold boundaries, and regenerate artifacts before investigating failures.
The detailed card-by-card report was consolidated here; its original history
remains in Git history.

## Trigger-path gap triage — the last 71 (2026-12-10)

**Status: active strategy.** `docs/TRIGGER_GAP_WORKLIST.md` is generated and
informational; this section is the human decision record. As of cycle 54
(commit `a4f5ff16`) `TRIGGER_PATH_BASELINE.json` contains **71** gaps, the
full suite is green, and rank order alone is no longer the cheapest way to
shrink the ratchet.

### Why rank order is misleading here

The scanner (`cards/test_inventory.py`) credits a trigger only when a driver
appears in a direct test body or one level of local helpers. Fodder coverage
(`covered` via card-number substring) is much cheaper than real dispatch, so
several high-rank entries are scanner near-misses or broad-fixture artifacts
rather than untested engine behavior.

Audited distribution:

| Trigger | Gaps |
|---|---:|
| ライブ開始時 | 22 |
| 登場 | 16 |
| 常時 | 11 |
| 自動 | 11 |
| ライブ成功時 | 7 |
| 起動 | 3 |
| ライブ開始時 + 登場 | 1 |

By action: `sequential` 15, `gain_resource` 12, `move_cards` 11,
`modify_score` 7, `change_state` 6, `modify_cost` 4, `draw_card` 4, `choice` 3.

### Priority passes (these overlap; do not sum the counts)

1. **Real-walk near-misses**: `532, 577, 780, 781, 861, 945, 1075`.
   Covering tests already walk live phases. Prefer adding a named phase
   window (`Phase::FirstAttackerPerformance` for ライブ開始時,
   `Phase::LiveVictoryDetermination` + `pass()` for ライブ成功時) to the
   direct, card-reachable test. Use `@covers ... trigger=...` only when the
   true driver is hidden behind a cross-module helper.
2. **Synthetic-only live gaps**: `522, 614, 787, 986`.
   Replace direct `trigger_auto_ability` / printed-trigger calls with a real
   live phase walk.
3. **Live-score family**: `718, 778, 781, 861, 945, 1039, 1075`.
   Share one named-phase walk helper. Assert the frozen snapshot delta
   (`score - base_score`), never the transient `get_score_modifier()`.
4. **High-direct-test fodder artifacts** (10+ direct tests; 13 entries):
   `488, 347, 533, 577, 136, 142, 151, 333, 495, 216, 718, 778, 1075`.
   Add one focused real-driver test per ability; do not patch the broad
   shared-fixture files.
5. **Multi-print families**: `PL!HS-bp6-006` (idx `74/75/76`) and
   `PL!HS-bp5-021` (idx `780/781`) share one fixture each.
6. Resume strict rank order only after the above passes.

### Guardrails

- Do not globally broaden `TRIGGER_PATH_RE` to accept bare `pass()`;
  that would credit a live window without proving dispatch.
- `advance_to_phase(Phase::LiveVictoryDetermination)` stops at phase entry;
  resolution happens on the next `game.pass()`.
- Live-success score modifiers are reverted after snapshot finalization;
  assert `performance_snapshots[].lives[].score - base_score`.
- A real yell reveals deck cards during performance; plant deterministic
  markers after entering `FirstAttackerPerformance`.

First batch chosen from pass 1: `780/781/861/1075`, because their existing
tests already contain the clearest direct real-walk evidence.

**Cycle 55 result (2026-12-10):** all four were closed by naming the phase
windows the tests already walked, without adding tests or changing engine code.
`PL!HS-bp5-021` live-start and Q38 Eutopia now step through
`Phase::LiveCardSetFirstAttacker` → `Phase::FirstAttackerPerformance`;
Butterfly Wing additionally names `Phase::LiveVictoryDetermination` and passes
once so ライブ成功時 resolves. Baseline **71 → 67**; full suite **5315/0**;
inventory and certification gates green (68/68).

**Cycle 56 result (2026-12-10):** the rest of pass 1 closed. MY舞☆TONIGHT's
shared live helpers now name `LiveCardSetFirstAttacker` and
`FirstAttackerPerformance`; Tiny Stars' `tiny_stars_basic` drives its LiveStart
through a real set-live walk while the existing LiveSuccess `@covers` stays
intact; 未熟DREAMER gained two real LiveVictoryDetermination tests pinning the
refresh flag and snapshot delta. Baseline **67 → 64**; full suite **5317/0**;
inventory and certification gates green (68/68).

**Cycle 57 result (2026-12-10):** pass 2 (synthetic-only live gaps) closed.
Wondermates and ときめき分類学 now drive ライブ開始時 through real set-live
walks; 夏生 added a named center live-start test; 徒町小鈴 gained both a real
live-start and a real 15-energy debut test, so its dual trigger is fully
scanner-visible. Baseline **64 → 60**; full suite **5320/0**; inventory and
certification gates green (68/68).

**Cycle 58 result (2026-12-10):** the remaining `modify_score` live gaps
closed. AURORA FLOWER's shared helpers now name the live-start window;
友情ノーチェンジ gained two real walks pinning the 1-vs-2 live-card-zone bound;
常夏☆サンシャイン gained two real LiveVictoryDetermination payment tests.
Important variation: this optional-payment LiveSuccess keeps its score
modifier after resolution, so the observable is `get_score_modifier(live)`,
not the frozen snapshot delta. Baseline **60 → 57**; full suite **5324/0**;
inventory and certification gates green (68/68).

**Cycle 113 result (2026-12-10):** idx 1019 (`PL!SP-PR-024` 平安名
すみれ 自動 yell watcher heart06) closed with a new real-yell test
(Q112 idiom: Liella! score-live reveal grants heart06 during the
live; non-Liella pool grants nothing). Baseline **1 → 0** — the
trigger-path ratchet is now empty. Full suite **5422/0** at the
pre-fix run plus this test (5424/0 final); inventory clean;
certification **68/68**. Dial pairing:
`sumire_pr024_yell_heart06_count` registered. Note: the Kagayaiteru
dial's dose compiles left `cards/build/abilities_strings.bin`
mutated (not in the runner's restore list), producing 8 silent
decode fallbacks and 140 failures on the next suite run; regenerated
bytecode from the clean abilities.json (manifest reverted) and
cleared the gate target's engine build cache — green again. Kagayaiteru
dial measured: sign-reversed (sets higher with restriction ON).

**Cycle 114 result (2026-12-11):** Anniversary2026 QA begins (135
abilities, idx order). idx 35 (`PL!-bp5-001-R＋` Honoka ライブ成功時:
optional discard-1, look total-score+2, take 1) gained four real
winning-live walks (pay score1→look3 / score2→look4, decline,
unpayable empty hand) asserting observable zones by card identity;
parser_e2e Issue 8 already pinned the parse. Test-bug fixes en route
(engine untouched): ability-free live fixtures (a live with its own
ライブ成功時 steals the prompt chain), distinct-prototype deck seeds
(same-prototype copies alias past the physical-copy pool), shield
card absorbing the Draw-phase draw under `advance_to_phase`, yell
reveal (6 = stage blades) consuming the top seeds so look targets sit
below them. Suite 5462/0; inventory regenerated llcg-WIP-free;
certification 69 entries (idx35 added after read-only review
CONFIRM); `--check` invalidations at run time were 9 pre-existing
entries against UNCOMMITTED concurrent-session edits to
trigger_scan/resolution/tracking/reyell — committed HEAD unaffected.

**Cycle 115 result (2026-12-11):** Anniversary2026 idx 36–39
(Kotori bp5-003 ab#0/#1, Umi bp5-004 ab#0/#1). idx36 gained a new
distinct-name constant test (≥3 distinct names own stage → +1
heart03; 3-bodies/2-names, opponent-stage, and revoke-on-drop
distractors). idx37 generation offer pinned (final_cost 2 at EE,
withheld at E) atop exact-count branch separation. idx38 gained the
exact cost-10/cost-11 eligibility edge atop Q228 discount pins.
idx39 gained a REAL yell walk (advance_to_phase draws the deck top
during traversal — seeds re-seated immediately before the
performance pass) plus a mixed-reveal (3 non-blade + 1 blade)
synthetic pin. All failures en route were test bugs (fixture
staging/draw timing); engine untouched. Suite 5472/0; inventory
regenerated llcg-WIP-free; certification 73/1097 (36–39 added after
read-only batch review CONFIRM; the 9 pre-existing `--check`
invalidations remain uncommitted-concurrent-session artefacts).

**Cycle 116 result (2026-12-12):** Anniversary2026 idx 63–68
(Kaho bp5-001 ab#0/#1, Sayaka bp5-002 ab#0/#1, Rurino bp5-003
ab#0/#1). New real-path tests: Kaho debut mill-4 exact ids
(live→+2 blades, no-live→0); Sayaka distinct-cost constant both
legs on printed costs + revoke; Sayaka EE debut-from-waitroom
(positive + no-eligible generation pin); Rurino decline discard;
Rurino REAL baton-triggered position change (synthetic Q238 file
retained for targeting breadth). ENGINE FIX (generation parity):
debut-from-waitroom activations were offered, charged, and
fizzled with no eligible target — game_setup now withholds the
offer without an eligible waitroom member + empty area (narrow
MoveCards/empty_area/discard-source gate; corpus audit shows no
wrongful withholding; group-filtered siblings Shiori/Izumi keep
permissive offers — documented latent gap). The Izumi bp6-016
edge test that pinned charge-and-fizzle was updated to the parity
semantics (test bug relative to the fix). Suite 5481/0; inventory
llcg-WIP-free; certification 79/1097 (63–68 added after read-only
batch review CERTIFY; per-card live_end expiry for 63/68 rests on
the generic temporary-effect path, pinned elsewhere).

**Cycle 117 result (2026-12-12):** Anniversary2026 idx 69, 101–106
(Izumi bp5-008; Ayumu bp5-001; Ai bp5-005; Setsuna bp5-007 ab#0/#1;
Lanzhu bp5-012 ab#0/#1). Two ENGINE FIXES from discriminating
fixtures: (1) place-energy-under costs had no validation arm — an
empty energy zone activated for free (draw+heart01); mandatory
arm added in cost/handlers.rs (all six corpus place-under costs
mandatory), Ranju+Emma lenient tests updated to refusal. (2)
Bare unit=types revealed conditions (Ayumu tier-2 elliptical
「6種類以上」) counted CARDS not colours — engine bare-types now
counts distinct blade colours incl BAll, and the parser appends
"b_all" to heart_colors for icon_all type enumerations (regen
golden diff = exactly that one entry). New/strengthened tests:
Izumi sequential-cost look (option-count pins), Ayumu REAL yell
tiers (3-colour, 6-colour, 6-cards/5-colours red→green, 5+b_all),
Ai baton boundaries (cost10 pass/cost9 fail/wrong-group/non-baton),
Setsuna equal-nonzero 1=1 + idx104 exact surplus pair, Lanzhu
score-less-than negative + direct WAIT-pool assertion. Suite
5497/0; inventory llcg-WIP-free; certification 86/1097 (69,101–106
added after read-only batch review; reviewer-flagged residuals
accepted: idx101 opponent-reveal scope + expiry via generic
paths, idx102 P2-side watcher scoping).

**Cycle 118 result (2026-12-12):** Anniversary2026 idx 135–139
(Chika bp5-001 ab#0/#1, Riko bp5-002, You bp5-005, Seira bp5-111).
New tests: Chika ability-member-pays-full + discounted baton net;
Riko blade==3 / off-center (center-mate fixture must not be a
second Riko copy) / modified-blade-waits-on-printed; You REAL
LiveStart walk (debuted-this-turn x multi-recipient x heart04
mapping, Saint-Snow exclusion pinned to Q303 series membership,
decline). ENGINE FIX (generation parity #2): self-move
position-change offers to group-filtered areas were charged and
fizzled with no eligible destination — game_setup gate (runtime
hit: idx139 only; target_member=select shapes excluded).
Suite 5508/0; inventory llcg-WIP-free; certification 91/1097
(135–139 after read-only batch review; accepted residuals:
idx136 cost-1 floor unreachable in corpus, idx138 live_end expiry
via generic path).

**Cycle 119 result (2026-12-12):** Anniversary2026 idx 171–178
(Kanon bp5-001 ab#3, Keke bp5-002, Chisato bp5-003 ab#0/#1, Sumire
bp5-004, Ren bp5-005 ab#0/#1, Mao bp5-111). Two ENGINE FIXES:
(1) choice_condition costs validated as a SET — neither-branch-
payable activations refused, single-branch options filtered at
prompt (shared predicate handlers+resolver; Kanon neither/single
branch tests). (2) Deck-source mill costs validated against the
deck+waitroom refresh pool (Hazuki empty-pool refused; Q104/Q234
tests updated from Ok-but-fizzled to refusal, refresh-continue
arm still green). New pins: Keke blade-heart polarity distractor,
Chisato baton/Q219 + cost9/cost13/non-Liella negatives +
off-center LiveStart negative, Mao idx178 herself (7/8/9),
Hazuki use_limit. Suite 5519/0; inventory llcg-WIP-free;
certification 99/1097 (171–178 after read-only batch review;
accepted residuals: idx175 opponent-energy real-card arm stays
synthetic, idx176/177 live_end expiry via generic path).

**Cycle 120 result (2026-12-12):** Anniversary2026 idx 198–203
(Eli bp5-002, Rin bp5-005, Maki bp5-006, Nozomi bp5-007, Hanayo
bp5-008, Nico bp5-009). ENGINE/PARSER FIX: 「アクティブ状態で置く」
had no STATE_CHANGE pattern — Rin's placed energy counted as
waited; patterns added (regen golden diff = the one state_change
field), active-count pins + empty-energy-deck branch added, and
the exactly-6 fixture replaced (bp4-019's effective score is 11
via its own constant). New tests: Eli non-μ's cost15 distractor
(option-count), Hanayo success-score constant (plain fixtures,
revoke), Nico exactly-3 heart06 boundary + member distractor,
Nozomi higher-cost negative. Suite 5533/0; inventory
llcg-WIP-free; certification 105/1097 (198–203 after read-only
batch review; accepted residuals: idx200 opponent-zone distractor,
idx201 discard identity, idx203 use_limit/second-activation).

**Cycle 121 result (2026-12-12):** Anniversary2026 idx 212–216
(Ginko bp5-004, Kozue bp5-005, Himeno bp5-006, Seras bp5-007
ab#0/#1). ENGINE FIX: set_from_reference modify_cost now derives
its delta from CURRENT effective cost (absolute-set semantics) —
re-firing stacked +12 (28) instead of re-deriving 16; the Kozue
second-copy test that should have caught this was vacuous (no
second payable hand card + blind drain declined the gate) and is
now a real pin (cost 16 held; followup heart re-evaluates on
resulting state — transition-vs-state question documented in-test).
New pins: Ginko printed-cost bound via live-lowered member (no
cost-3 member exists in corpus), Kozue group legs both sides,
Himeno filtered-indices pin made unconditional, Seras member-in-
waitroom distractor + same-series DOLLCHESTRA peer. Suite
5547 passed / 2 failed — both failures are the concurrent
session's untracked llcg bridge WIP tests (prompt card_id
selection, disjoint files), not this cycle's changes; inventory
llcg-WIP-free; certification 110/1097 (212–216 after read-only
batch review).

**Cycle 122 result (2026-12-12):** Anniversary2026 idx 219–224
(Kasumi bp5-002, Shizuku bp5-003, Karin bp5-004, Kanata bp5-006
ab#0/#1, Emma bp5-008). Tests only (no engine/parser changes):
new Kasumi more-hearts constant file (tie/opponent-more/revoke,
effective-hearts modifier pin, alone vacuous-truth pinned as
observed); Shizuku multi-live pick priced by chosen + member
excluded; Karin debut-window positive + decline (LiveStart half
already pinned); Emma waited-energy-as-cost (Q215 legality now
behaviorally selected), exactly-1-wait partial flip, turn-1 use
limit. Suite 5564 passed / 1 failed — the failure is the
concurrent session's untracked llcg bridge WIP
(wait_up_to_group_score prompt, disjoint files; this batch
touched no engine code). Inventory llcg-WIP-free; certification
116/1097 (219–224 after read-only batch review; accepted
residuals: idx222 effect-activation test stays direct-call,
idx220 opponent-waitroom distractor via edges file only).

**Cycle 123 result (2026-12-12):** Anniversary2026 idx 225–227,
233–235 (plus the idx226 fix landing). ENGINE FIX (double
negation): negated comparison conditions were flipped TWICE —
inside evaluate_comparison_condition and again in
evaluate_condition's post-dispatch guard — so a negated surplus
check behaved as its positive form. Internal flip removed (post-
dispatch is now the sole negation; audit of early-return routes
shows each already relies on that single flip). PARSER FIX
(prescribed by the parser's own NOTE): negated no-number surplus
conditions now emit count:1/operator:>= (regen diff = those two
fields on idx226 only). Shioriko real-walk surplus 0/1/2 deltas
now exact; surplus snapshot must be read AFTER the determination
pass (asserting before passed vacuously at 0). New tests: Kanan
debut discard-up-to-2 recover-count arms. Suite 5580/0 (llcg
WIP green this run too); inventory llcg-WIP-free; certification
122/1097 (225–227, 233–235 added; 219 re-stamped for the
comparison.rs change; 226 added with both fixes noted).

**Cycle 124 result (2026-12-12):** Anniversary2026 idx 237–239,
250–252 (Mari bp5-008, Ruby bp5-009, You bp5-014, Kinako SP-bp5-006,
Mei SP-bp5-007, Shiki SP-bp5-008). ENGINE FIX: look-and-select
per-group caps were validated per answer-batch only, so answering
one card per prompt walked past 「各グループ名につき1枚ずつ」 —
cumulative per-series tally now carried across re-prompts
(validation seeded at both re-prompt sites; Mei second-Aqours
blocked across prompts). Tests: Mari opponent-surplus constant
(snapshot-staged, revoke), Ruby upgraded to real debuts + whiff
branch (paid, no Saint Snow, no blades) + decoy, Kinako mill-3
swap/empty moves, Mei per-group + decline, Shiki cost-leg
(exact-9 and below-bound Liella, option-count pins). Suite
5597/0; inventory llcg-WIP-free; certification 128/1097
(237–239, 250–252 after read-only batch review).

**Cycle 125 result (2026-12-12):** Anniversary2026 idx 253–257
(Natsumi SP-bp5-009, Wien SP-bp5-010, Fuyuri SP-bp5-011 ab#0/#1/#2).
Tests only additions: Natsumi repeat upper bound now asserted
(no sixth prompt; the pre-existing test was vacuous there joining
the earlier weak-pin pattern), Fuyuri unprinted-colour reads in
all slots, new Wien both-centres debut file (opponent prompt
first per trace; combined with prior wien_bp5_test ownership
arms). Suite 5600/0; inventory llcg-WIP-free; certification
133/1097 (253–257 after read-only batch review).

**Cycle 126 result (2026-12-12):** Anniversary2026 idx 293–296
(Wonder zone, SUNNY DAY SONG, A song for You!, 乙姫心で恋宮殿).
ENGINE FIX (idx293): per-unit-heart required-heart counting summed
heart03 over the WHOLE stage, ignoring the printed centre-μ's
restriction — three Honoka copies read -3 where the centre member
alone gives -1 (the pre-existing cap fixture pinned the bug).
Counting now honours the effect's position slot and condition
group; fodder fixture rewritten (side copies still -1; centre
h03x1 floors to 0 with heart03-rich sides present; printed -3 cap
unreachable from printed hearts — max μ's heart03 is 3). PARSER
FIX (idx294): the shared-subject clause 「自分と相手はカードを1枚
引き、手札を1枚控え室に置く」 stamped target=both only on the draw
leg, so only the opponent discarded; discard leg now both +
multiple_targets (regen golden diff = that leg + draw-leg text
normalisation). New exact per-player draw/discard identity deltas;
duo-as-one-name tier pin; five stale Sunny tests updated to answer
both discard prompts (Q211 strengthened to select joint by slot);
idx296 3-eligible -> -3/effective-0 pin. Suite 5603/0; inventory
llcg-WIP-free; certification 137/1097 (293–296 after read-only
batch review, 293 refused-then-fixed).

**Cycle 127 result (2026-12-12):** Anniversary2026 idx 297–301
(Tsubasa bp5-111 ab#0/#1, Anju bp5-222, Erenna bp5-333 ab#0/#1).
ENGINE FIXES (idx298): (1) handle_both_targets spawn restore —
opponent spawn leaked into later effects, making the recovery
followup read the opponent's empty waitroom and reject every pick;
(2) combined-pool activation budget: both-target member activation
is ONE choice — forced skippable self prompt when opponent also
has a waited member, carried spent-flag makes the opponent half
no-op after a self pick, skip drops only the re-apply; (3)
result-condition binds to the changed card incl. the resumed
prompt path (primary stripped on save); (4) generation gate
withholds activate-member offers with no waited target (corpus
hits idx298/305 only). Picker for prompted opponent half traced
to the activator (p1). New tests: Anju debut look-3 file; Tsubasa
own/chosen-live/both-boards/prompted-own/prompted-opp/no-target
boards. Suite 5616 passed / 2 failed — both failures are the
concurrent session's llcg bridge WIP (grant_hearts prompt picks,
disjoint files). Inventory llcg-WIP-free; certification
142/1097 (297–301; 298 certified only after the reviewer-refused
prompted-path fixes landed and were pinned).

**Cycle 128 result (2026-12-12):** Anniversary2026 idx 390, 391,
462, 541, 542 (Rurino N debut draw, Birdcage, Kasumi N recovery,
Seira/Ria area-move autos). ENGINE FIX: apply_selected_position_change
(choice/position.rs) swapped members without recording
PositionChangeEvents or movement events, so area-move watchers on a
member moved by ANOTHER card's choice-driven position change (idx542
Ria via Dia's debut) never fired. Now records both evidence lists
before the movement trigger scan, mirroring the executor swap path.
New Ria test (Dia debut swap -> +2 energy exactly; blade-branch
no-move negative) — note drain_auto_ability_choices DECLINES autos
and must not be used to settle a positive auto. Suite 5620/0;
inventory llcg-WIP-free; certification 147/1097 (390/391/462/541 on
existing thorough files, 542 new).

**Cycle 129 result (2026-12-12):** Anniversary2026 idx 605, 606,
672, 673 (Mao activation, Yuna optional payment, Bring the LOVE!
ab#0/#1). Test-hardening only (existing dedicated files): Mao
chosen-card identity (option-0 = first candidate) + insufficient
energy (<2 zone cards) refusal; Yuna identity pin + active-0
gate-not-offered branch; BTL ab#0 side-member exclusivity on the
centre grant; BTL ab#1 gained a REAL winning-live walk (synthetic
force_live_success section retained for filter breadth) — sole
eligible candidate auto-recovers without a prompt, traced
CardMoved Discard->Hand. Suite 5624/0; inventory llcg-WIP-free;
certification 151/1097, pack 87/135.

**Cycle 138 result (2026-12-12):** PBLS02 QA batch idx1050-1053
certified — PBLS02 queue complete (587-610, 988, 1034-1053). Parser
gaps fixed end-to-end (semantic regen diff limited to
301/1050/1052/1053; 301 is a value-only correction masked by
max=true, behaviour-identical): _restore_distinct_names_condition
rewrites the degraded distinct-names leg to same-unit+distinct
group condition (engine scores same-unit buckets by distinct
printed names when distinct is set); stage-member activation
clauses now synthesize the preceding select step +
previous_selected (was source_card=None, fired nobody);
per-unit-heart modify_required_hearts value now reads the explicit
decrement numeral (default 1) instead of counting clause icons
(1052 read −10 for 5 hearts; 301's value corrected under its max
mask). Engine: empty-location hand_count/energy conditions route
through get_count_for_condition's both-sum arms (Braveheart legs
read a flat 0 through the zone switch). Behavioural tests: Hop
Step trio draw/recover (distinct/same-name/no-trio); Braveheart
both-sum legs (exact 12/15, each leg alone, 11/14 misses, stage
gate); Travel DNA bottom-and-reduce (−5/−2 per-heart, decline,
mixed-stage gate); Sailors wait-2 cost + score + activate Debut
(Yoshiko look, Mari condition true/false, costed Debut pays its
cost, skip/decline). Suite 5858/0; inventory regenerated
(1142/1142 referenced); registry entries 1050-1053 [OK] (--check
mass invalidation pre-existing).

**Cycle 137 result (2026-12-12):** PBLS02 QA batch idx1045-1049
certified. Test-only batch (no engine/parser change; all five
diag-verified working as printed). Behavioural tests: You
pay-discard look5 take Aqours-no-blade-heart member (BH-Aqours and
mu's group decoys both excluded, only match offered; skip-take and
decline-cost negatives); Yoshiko yell watcher (live-in-reveals ->
heart05x2, no-live negative, turn-1 limit); Ruby draw-then-bottom
(drawn card among bottom options pins order); Wake up Challenger
activate-all-cost≤4 (cost5/cost7 stay, opponent untouched); Heroes
two independent legs each isolated both ways (Aqours-live draw,
≥2 bladeless Aqours score). Suite 5829/0; inventory regenerated;
registry entries 1045-1049 [OK] (--check mass invalidation
pre-existing). Remaining PBLS02 queue: idx1050-1053.

**Cycle 136 result (2026-12-12):** PBLS02 QA batch idx1039-1044
certified. ENGINE BUGS fixed end-to-end (no parser/IR change):
(a) pay_cost_move_cards pins spawn_context.target to the COST's
target — the selection-answer handler fell back to the ENTRY
(payoff) effect's target, so Mari pb2-026's waitroom cost picks
were validated against the opponent's empty waitroom and silently
rejected while the payoff still fired (diag: deck 40->43 after fix);
(b) prompted standard-zone moves now dedupe candidates by printed
name when distinct is set (mirrors hand-cost path) — 1041's
名前の異なる cost previously let a same-name pair satisfy the pick.
Behavioural tests: optional-discard look family 1039/1040/1042/1044
(pay/skip-take/decline-cost, group-only offering, heart04-need
filter both ways); Mari debut (distinct dedupe options==3, shuffled
pick-order bottom segment, original-blade <=2 boundary, decline);
Kanan activation E1->heart04x2 (exact payment, turn-1, no-energy).
Suite 5814/0; inventory regenerated; registry entries 1039-1044
[OK] (--check mass invalidation pre-existing). Remaining PBLS02
queue: idx1045-1053.

**Cycle 135 result (2026-12-12):** PBLS02 QA batch idx988 + 1034-1038
certified. Parser gap fixed end-to-end (idx1035 only in semantic
regen diff): _restore_chosen_heart_gain post-pass restores the
dropped 「選んだハートを1つ得る」leg after conditional heart-choice
selects (bare select converted hearts instead of gaining one;
guard scans all steps for an existing heart gain, precedents
untouched). Debug-only engine change: permanent [CARD_COUNT_VERDICT]
(final passed, after same-name overwrite) + [CARD_COUNT_MATCH]
property-gated lines in card_count.rs — added while tracing 988 and
kept as first-class diagnostics. Behavioural tests: Daisuki real
yell walk (accept discards all + re-yells with deck arithmetic,
decline, 3-blade-heart gate; lose-blade-hearts numeric supply rides
the shared reyell mechanics — same laxity as the certified reyell
suite); Chika debut opp-draw-2 + heart02x3; Riko mill-4 same-unit
choose-heart (02/04/05 picks, mixed-unit negative, no-override
assert); Kanan heart04>=10 constant (printed max 9 precondition
asserted, +1 gained-heart fixture, lapse); Kanan activation
discard-convert (Ok asserted, turn-1 refusal); You live-zone
CYaRon blades (mus/empty negatives). Suite 5795/0; inventory
regenerated; registry entries 988, 1034-1038 [OK] (--check mass
invalidation pre-existing). Remaining PBLS02 queue: idx1039-1053.

**Cycle 134 result (2026-12-12):** PBLS02 QA batch idx604-610 certified
(PBLS02 ingestion range complete: 587-610). Parser gaps fixed
end-to-end (semantic regen diff limited to 607/609): idx607 per-unit
look clause rebuilt as look_and_select (generic move_cards reading
never executed; per-unit fields incl. distinct/aggregate/state
copied onto look_action); idx609 heart+ability merged node split by
_split_gain_ability_heart into [gain_resource heart, gain_ability]
(the heart05 leg was silently dropped). Engine: resolve_per_unit_count
stage arm honours the host card for the exclude_self sentinel
(「ほかの…」counts; inert for None-host callers), resolve_look_count
passes the activating card as host, and the sequential pipeline
scales the SelectCards step of single-node per-unit LookAndSelect
(same units as the look; two-step idx462 shape untouched — pool
semantics recorded as the standing precedent). Behavioural tests:
Dia hand-cost constant (exact 5, 4-below, non-AZALEA decoy, on-stage
negative); Dia debut recover at heart04>=10 (member/mus decoys,
two-lives exactly-one); You both-place wait energy (alone/mus/
hand-held negatives); Yoshiko per-GK look 2N/take N/discard rest
(0-other and mus-decoy negatives); Hanamaru heart04>=5 wait energy
(4-below, non-AZALEA decoy); Mari choice draw vs heart05+gained-auto
(both branches + alone/mus negatives; gained surplus-loss firing
itself rides the shared surplus mechanics — registration pinned
here); Ruby recover-up-to-2 then opponent-up-to-2 (picker routing,
3-candidate cap, member/type decoys, decline independence). Suite
5779/0; inventory regenerated; registry entries 604-610 [OK]
(--check mass invalidation pre-existing). Remaining PBLS02 queue:
idx988, 1034-1053.

**Cycle 133 result (2026-12-12):** PBLS02 QA batch idx598-603 certified.
Parser gap fixed end-to-end (idx601 only in semantic regen diff):
targeted 「ライブカード置き場にあるカードがすべて『G』」 all_members clause,
and _canonicalize_dynamic_counts gains own_waited_side_blade_total
(base_reference = group; stale count dropped) with
opponent_waited_member_count narrowed to refs containing 相手 (idx93
unchanged). Engine: dynamic arm sums EFFECTIVE blades of own waited
side-slot (0/2) members matching the group. ENGINE BUG (idx600,
also fixes idx612 same shape): sequential per-unit DRAW counted every
staged member — parent group_names now propagates to per-unit
DrawCard steps only (post-inheritance per_unit; DrawCard-restricted
after review caught idx324 SUNNY DAY SONG + kosuzu condition-group
shape regressions), and deck draw counts group members excluding
self with state-filter parity, taking precedence over the
changed-state arm. Behavioural tests: Ruby/Chika debut opponent
draws 2/1 (deck-top identities); Chika per-CYaRon draw-then-discard
(1/0/2 others, μ's decoy, opponent-stage CYaRon!, empty-hand
outcome); Riko center constant (breaker live, active/non-Aqours
sides, center-slot + opponent-side exclusion, effective-modifier
total, vacuous empty zone per pb2-037); Riko debut wait-fewer-blades
(choice by identity, == boundary, own-stage untouched, printed-vs-
effective pin); Kanan distinct-name AZALEA energy (same-name,
non-AZALEA, opponent-stage negatives). Suite 5738/0; inventory
regenerated; registry entries 598-603 [OK] (--check mass
invalidation pre-existing).

**Cycle 132 result (2026-12-12):** PBLS02 QA batch idx592-597 certified.
Parser gaps fixed end-to-end: idx592 targeted stage-select +
look_and_select with new dynamic reference selected_member_max_heart
(largest single-colour printed heart count of the chosen member);
idx595 deck_top_or_bottom destination (previously missing — chosen
cards were discarded); idx596 revealed_cards source + all_members
(すべて) gate + empty_area redirect; same-phrase fix routes idx1104
(PL!SP-bp7-028-L ab#1) onto all_members. Review-driven fixes:
(B1/engine) deck_top_or_bottom multi-card batch places
direction-correctly — segment reads top-to-bottom in named order at
BOTH ends (reverse-insert at top, forward-append at bottom); first
Yoshiko bottom test had pinned the reversed segment, corrected, plus
reversed-pick and 7-hand cases. (M1/parser) revealed-source
dynamic_count no longer emitted when an explicit count exists
(idx596), two-candidate cap test added. (M3/engine)
selected_member_max_heart maxes over heart01-06 only (colorless/
wildcard never win; no corpus card carries them in base_heart —
defensive). Vacuous-universal on empty pools deliberately unchanged:
pb2-024/pb2-037 already pin vacuous-true for 「すべて」/「のみ」;
idx1104 breaker + vacuous pins added. Semantic regen diff vs
pre-batch HEAD limited to 592/595/596/1104. Behavioural tests: Dia
look 6-vs-1 by chosen member + μ's decoy excluded; You extra-yell
(+2 deck-top identities, Aqours live at any reveal position,
μ's-live/member negatives, turn-limit + turn-keyed re-arm) and
revealed>=10 draw (10/11 vs 9); Yoshiko top/bottom same-end
placement both orders; Hanamaru deploy/decline/breaker/
no-candidate/full-stage/two-candidate-cap; Mari OR legs isolated +
equal/more negatives on both legs + both-legs still +2. Suite
5704/0; inventory regenerated; registry entries 592-597 [OK]
(--check mass invalidation pre-existing). Known latents (review
minors, no corpus reachability today): batch detection keys on
looked_at_cards pool membership; _redirect_to_empty_area is
phrase-blind; 「置いてもよい」 variants of the top-or-bottom
destination pattern missing.

**Cycle 131 result (2026-12-12):** PBLS02 QA batch idx587-591 certified
(plus 590/591 from the same batch). Parser gaps fixed end-to-end: idx587
「このターン…バトンタッチして登場している」 baton phrase (narrowed with
the このターン guard so PL!SP-bp4-004-P keeps its appearance shape) ->
movement_condition; idx589 under-member source extraction + promotion
exemption for deck destinations; idx591 named-bottom-mill pattern (prior
in-cycle work). Engine: idx587 per-arrival baton records
(baton_touch_arrivals, recorded at all three play sites) + multi-member
gate in the movement evaluator (both mixed touch orders now withheld);
idx589 under-self deck resolver + deck-order eligibility, with
exactly-once moved counting (resolver must not pre-append
selection.moved_cards); idx591 deck select-only answer mapping;
discard remainder re-prompts now intersect the original matching set
(fix at source in stage_discard.rs; bp7-013 test loops corrected to
answer by option position and to answer the any-order prompt — test bug
latent under the old unfiltered remainder). Semantic regen diff limited
to idx587/589/591. Behavioural tests: duo double-baton (positive/order/
one-life + single/no/mixed-both-orders negatives), Chika auto accept/
decline/non-Aqours/hand-source, Chika LiveStart 2/1/0 with μ's-live and
Aqours-member decoys + blade counts, Riko 2/1/0 + turn-1 refusal, Kanan
match/mismatch/non-Aqours + distinct-name pool counts. Suite 5648/0;
inventory regenerated; registry entries 587-591 [OK] (--check mass
invalidation is pre-existing in the dirty tree: concurrent llcg WIP
engine hashes + corpus regroup from idx212 — new entries unaffected).

**Cycle 130 result (2026-12-12):** PBLS02 ingestion (プレミアム
ブースター ラブライブ！サンシャイン!! DUO, releases 2026-12-19):
114 prints / 91 bases / 45 new unique abilities (idx 587-610, 988,
1034-1053) scraped via cards/scrape_expansion.py (semantic check:
0 existing cards changed, 0 removed; regen semantic check: 0
existing ability semantics changed). Three linter-blocking parser
gaps fixed end-to-end before regen could pass: pb2-041
waitroom->deck-bottom conditional_on_result pattern + engine
previous_moved counting in required_hearts; pb2-011 relative
blade limit (new blade_limit_from_activating_member wire field,
appended last + decoder regen, resolver branch, targeted pattern);
pb2-040 both-players totals (pattern + engine both-sum hand/energy
counting) and same_unit_name conditions (new ConditionCommon field
+ decoder regen; group max-bucket and preceding_moved distinct-unit
evaluators; linter all_preceding_match extended to the comparison
shape). Baked cards blob recompiled (compile_cards.py) so every
PL! card resolves (parity test). Known remaining parser gap for
its QA turn: pb2-001-PP ab#1 under-member Aqours-live deck
rearrangement (missing-mechanics report). Suite 5627/0; inventory
llcg-WIP-free. PBLS02 abilities uncertified pending per-ability QA
in idx order.

**Cycles 99–112 result (2026-12-10):** batched close of idx 876
(EMOTION LiveStart token), 891 (Ayumu debut, new test), 929 (Kanata
LiveStart token), 939 (Ruby debut, new test), 946 (Aozora LiveStart,
new walk test), 951 (Deep Resonance synthetic→real walk), 952 (SUKI
token in setup), 960 (Landing real walks added; snapshot score
observable, inert-yell deck for the below-threshold case), 966 (Dia
debut, new test), 969 (Bouken token), 981 (Mari debut, new test),
1010 (Yoshiko debut, new test; optional-cost fodder), 1044 (Chisato
token), 1065 (Kinako token). Baseline **15 → 1** (only idx1019
Sumire yell watcher remains); suite **5422/0**; inventory clean;
certification **68/68**. Fourteen dials registered (selectors
verified unique, printed values match theory). Shiki dial measured:
conditional draw invisible (flat Mei-present 17→19→21 over clean
doses 1/2/4). Failures fixed en route were test bugs (group-string
codepoint, deck arithmetic, prompt-chain handling, transient-modifier
capture), classified in-file.

**Cycle 98 result (2026-12-10):** idx 843 (`PL!HS-sd1-004` 百生吟子
ab#1 常時 heart04 with a named character staged) closed with a new
direct constant test (each named character positive, alone/unrelated
negative). Dial pairing: `ginko_sd1004_named_heart04_count` registered.

**Cycle 97 result (2026-12-10):** idx 808 (`PL!HS-bp8-014` 安養寺姫芽
ab#1 自動 leaves-stage discard 2) closed by inlining the auto-scan
token in the existing real-baton-leave test. Dial pairing:
`hime_bp8014_leaves_discard_count` registered.

**Cycle 96 result (2026-12-10):** idx 793 (`PL!HS-bp6-019` 大沢瑠璃乃
自動 leaves-stage draw 2/discard 2) closed by inlining the auto-scan
token in the existing exact-cards baton-leave test. Dial pairing:
`rurino_bp6019_leaves_draw_count` registered.

**Cycle 95 result (2026-12-10):** idx 792 (`PL!HS-bp6-018` 村野さやか
自動 leaves-stage optional discard -> heart05+blade) closed by
inlining the auto-scan token in the existing accept/decline baton-
leave tests. Dial pairing: `sayaka_bp6018_leaves_blade_count`
registered.

**Cycle 94 result (2026-12-10):** idx 775 (`PL!HS-bp5-014` 安養寺姫芽
自動 area-move blade) closed by inlining auto-scan tokens in the
existing real-swap tests. Dial pairing:
`hime_bp5014_areamove_blade_count` registered.

**Cycle 93 result (2026-12-10):** idx 766 (`PL!HS-bp2-015` 藤島慈
自動 leaves-stage draw 2/discard 1) closed by inlining the auto-scan
token in the existing baton-leave test. Dial pairing:
`fujishima_bp2015_leaves_draw_count` registered.

**Cycle 92 result (2026-12-10):** idx 756 (`PL!HS-PR-035` 百生吟子
登場 opponent-bottom-3 + conditional wait) closed by converting
synthetic debut dispatch to a real `play_to_stage` debut (accept
path; prompt chain per round5 drain_ginko). Dial pairing:
`ginko_pr035_opponent_bottom_count` registered.

**Cycle 91 result (2026-12-10):** idx 754 (`PL!HS-PR-028` Echoes
Beyond ライブ成功時 conditional draw) closed by converting synthetic
dispatch to real winning-live walks (printed-heart providers satisfy
the need; blade-heart-free stage pins shut cases — manual heart
modifiers do not survive walk recalcs, documented in-file). Dial
pairing: `echoes_pr028_live_success_draw_count` registered.

**Cycle 90 result (2026-12-10):** idx 739 (`PL!-pb2-040` Love
marginal ライブ開始時 escalating need reduction) closed by replacing
both synthetic LiveStart fires with real advances into
FirstAttackerPerformance. Baseline **24 → 15 batched across cycles
90–98** (all edits in-tree at ratchet time; suite **5409/0** covering
all batch test files; inventory clean; certification 68/68). Dial
pairing: `lovemarginal_pb2040_first_step_value` registered. Wien dial
measured: credited while ahead (0.611→0.819, control flat).

**Cycle 89 result (2026-12-10):** idx 705 (`PL!-bp6-019` Music
S.T.A.R.T!! success-zone deploy discount) closed by adding the
`recalculate_constants` token after each success-zone seeding in the
existing real-deploy tests. Dial pairing:
`musicstart_bp6019_deploy_discount` registered.

**Cycle 88 result (2026-12-10):** idx 701 (`PL!-bp6-013` 園田海未
登場 recover μ's live at success score ≥6) closed by converting
synthetic debut dispatch to real `play_to_stage` debuts: score 9
recovers, exactly 6 recovers, 5 and empty do not. Dial pairing:
`umi_bp6013_success_score_threshold` registered.

**Cycle 87 result (2026-12-10):** idx 700 (`PL!-bp6-012` 南ことり
常時 heart03 with Printemps success card) closed by making the
table-driven case0 test pass literal card numbers (direct body now
drives the card; constants pass runs in the helper). Dial pairing:
`kotori_bp6012_success_printemps_heart_count` registered.

**Cycle 86 result (2026-12-10):** idx 698 (`PL!-bp5-024` Private
Wars ライブ開始時 choose activate+blade / wait 3+ blades) closed by
converting synthetic LiveStart dispatch to a real live walk
(phase advance → set live → LiveStart prompt; assertions at prompt
resolution). Dial pairing: `privatewars_bp5024_blade_count`
registered.

**Cycle 85 result (2026-12-10):** idx 674 (`LL-bp6-001` joint card
登場 look 6 take 2, rest waitroom) closed with a new real-debut test
file: seeded deck-top pool, identity-resolved picks (2nd/5th into
hand, other 4 to waitroom) plus a short-deck branch (3 looked, 2
taken). Baseline **29 → 24 batched across cycles 85–89** (all five
token/test edits were in-tree when the inventory ratchet ran; one
commit, one suite run covering all five test files). Full suite
**5404/0**; inventory clean; certification **68/68**. Dial pairing:
`joint_bp6001_debut_look_count` registered. Mei dial measured:
recoveries saturate at the printed bound, >3 picks never chosen.

**Cycle 84 result (2026-12-10):** idx 596 (`PL!SP-bp4-021` ウィーン・
マルガレーテ 常時 heart06 while ahead in energy) closed by adding the
`recalculate_constants` token to the existing real-debut setup helper
(>, ==, <, total-vs-active branches already pinned). Dial pairing:
`wien_bp4021_ahead_heart_count` registered. (Cycles 83–84 landed in
one commit: both token edits were in-tree when the inventory ratchet
ran, so the baseline update batched 31 → 29; the single suite run
below covers both test files.)

**Cycle 83 result (2026-12-10):** idx 593 (`PL!SP-bp4-007` 米女メイ
自動 area-move recover Liella! live score<=3) closed by inlining the
auto-scan token into the existing real-swap tests (positive + three
filter-isolating negatives already pinned; dispatch was hidden in an
imported support helper). Baseline **31 → 29 with cycle 84**; full
suite **5400/0**; inventory clean; certification **68/68**. Dial
pairing: `mei_bp4007_score_bound_recover` registered. Miyashita dial
measured: watcher fires (exact-match semantics), staging blind.

**Cycle 82 result (2026-12-10):** idx 573 (`PL!SP-bp1-008` 若菜四季
登場 draw 1 + 1 more with 米女メイ staged) closed by converting
synthetic `trigger_auto_ability` dispatch to real `play_to_stage`
debuts: no-Mei (single draw), own-Mei (double), opponent-Mei (single).
Baseline **32 → 31**; inventory clean; certification **68/68**. Suite
in the working tree: **5399 passed, 1 failed** — the failure is the
concurrent session's uncommitted `llcg_bridge` WIP unit test
(`prompt_discard_pays_cheapest_from_hand`, left `"h1"` vs right
`"h2"`); its files are untracked/unstaged and not part of this
commit, and all idx573 tests pass. Dial pairing:
`shiki_bp1008_mei_bonus_draw_count` registered. Rina mill dial
(attempt 2) measured: step 0→3 then plateau, decline falsified.

**Cycle 81 result (2026-12-10):** idx 533 (`PL!S-bp2-024` 常時
cannot_place in success live zone) closed via the existing real-live
Q125 walk (placement-time enforcement in `can_place_card_in_zone`),
pinned with `@covers … trigger=常時` and a success-zone negative
assertion. Baseline **33 → 32**; full suite **5390/0**; inventory
clean; certification **68/68**. Dial pairing:
`kagayaiteru_bp2024_cannot_place_toggle` registered.

**Cycle 80 result (2026-12-10):** idx 495 (`PL!N-pb1-005` 愛 自動
cost-10 arrival watcher) closed by adding the inline
`process_pending_auto_abilities` token to the existing real-arrival
tests (cost-2 no-fire / cost-10 fire, already pinned). Baseline
**34 → 33**; full suite **5390/0**; inventory clean; certification
**68/68**. Dial pairing: `miyashita_pb1005_cost_limit_draw` registered.

**Cycle 79 result (2026-12-10):** idx 468 (`PL!N-bp7-009` 璃奈 登場
mutual mill 7) closed by converting synthetic `trigger_auto_ability`
dispatch to real `play_to_stage` debuts — all four Q267 refresh-boundary
assertions preserved verbatim. Baseline **35 → 34** (pending gate run).
Dial pairing: `rina_bp7009_mutual_mill_count` registered.

**Cycle 78 result (2026-12-10):** idx 464 (`PL!N-bp7-002` かすみ 登場
recover with >=3 QU4RTZ staged) closed with real-debut branches: 2 peers
+ self = 3 fires (self counts), 1 peer + self = 2 no-fire, non-QU4RTZ
peers don't count. Baseline **36 → 35** (pending gate run). Dial pairing:
`kasumi_bp7002_qu4rtz_threshold` registered.

**Cycle 77 result (2026-12-10):** idx 462 (`PL!N-bp5-014` かすみ 起動
pay2+discard -> recover Niji live) closed with real `activate_ability`
branches: pay path (exact -2 energy), multi-live pick, wrong-group pool,
empty pool. (The turn-limit contract was already pinned by
`turn_limited_activation_offered_once_test.rs`.) Baseline **37 → 36**
(pending gate run). Dial pairing: `kasumi_bp5014_energy_cost` registered.

**Cycle 76 result (2026-12-10):** idx 337 (`PL!-pb1-017` 花陽 登場
self-wait draw/discard) closed by converting synthetic
`trigger_auto_ability` dispatch to real debuts (plain + Printemps
baton-touch via `play_to_stage_baton`): net-zero vs net+1 hand deltas
pinned. Baseline **38 → 37** (pending gate run). Dial pairing:
`hanayo_pb1017_self_wait_draw_count` registered.

**Cycle 75 result (2026-12-10):** idx 333 (`PL!-pb1-014` 凛 常時
self-cost -2 with lily-white in success zone) closed with token-inline
constant branches: condition met (-2 + compute 13), empty success zone,
non-lily-white success card, revocation, staged-copy owner-zone gate.
Baseline **39 → 38** (pending gate run). Dial pairing:
`rin_pb1014_self_discount_value` registered.

**Cycle 74 result (2026-12-10):** idx 321 (`PL!-pb1-003` ことり 登場
self-wait -> energy per Printemps) closed by converting synthetic
`trigger_auto_ability` dispatch to real `play_to_stage` debuts: decline,
pay (+3 with filler+peer+self all Printemps-unit), duplicate-instance
counting. Note the offer's generated actions are pay-first — numeric
`select_option(1)` silently declines this gate class. Baseline
**40 → 39** (pending gate run). Dial pairing:
`kotori_pb1003_self_wait_energy_per_printemps` registered. Eri dial
measured: pay-rate 43%→89%→97%→97% by heart-limit dose (partial
consequence-blind residue at limit 0).

**Cycle 73 result (2026-12-10):** idx 309 (`PL!-bp8-002` 絵里 自動
leaves-stage deck-bottom offer -> wait <=4-original-hearts opponent)
closed with a real baton-departure walk (pay boundary-4 / decline /
5-hearts no-target); the ver109 section already pinned identical
behaviour synthetically but lacked the 自動 scanner token in Eri's
bodies. Baseline **41 → 40** (pending gate run). Dial pairing:
`eri_bp8002_heart_limit` registered.

**Cycle 72 result (2026-12-10):** idx 216 (`PL!HS-bp5-007` セラス 常時
+2 blades with another Edel Note staged) closed with token-inline
constant branches: peer present, self-excluded alone, non-Edel-Note
peer, revocation on peer leaving. Prior coverage pinned only her
登場 recovery. Baseline **43 → 42** (pending gate run). Dial pairing:
`ceras_bp5007_peer_blade_count` registered.

**Cycle 71 result (2026-12-10):** idx 203 (`PL!-bp5-009` にこ 起動
discard-2 -> recover heart06>=3-need live) closed by converting raw
`execute_main_phase_action(UseAbility)` dispatch to the scanner-credited
`activate_ability` helper — identical engine paths, all five branch
assertions preserved (fire / below-threshold / Q209 cost-recycle /
empty pool / multi-eligible pick). Baseline **44 → 43**. Dial pairing:
`nico_bp5009_discard_cost` measured priced incidence decline
(0.500→0.472→0.361→0.153/game across doses 0/2/4/6; see
`docs/ABILITY_DIALS.md`).

**Cycle 70 result (2026-12-10):** idx 192 (`PL!-bp3-001` 穂乃果
ライブ開始時 activate-one) closed by converting bare-pass walks with
soft-guard prompt loops to named-phase arrival
(`FirstAttackerPerformance`) with explicit kind assertions — fire and
skip branches preserved, assertions strengthened (hand-delta pin).
Baseline **45 → 44** (pending gate run). Dial pairing:
`honoka_bp3001_activate_count` registered. Hanamaru dial measured:
pool valued at printed dose, widened to ≤4 still valued, saturated
by ≤6 (see `docs/ABILITY_DIALS.md`).

**Cycle 69 result (2026-12-10):** idx 165 (`PL!SP-bp4-005` 恋 常時
+3 blades at >=10 energy) closed with token-inline constant branches:
grant at 10, boundary 9, revocation below threshold, off-stage.
Baseline **46 → 45**. Dial pairing: `ren_bp4005_energy_threshold_blades`
registered (threshold-side sweep; action-based extractor required).

**Cycle 68 result (2026-12-10):** idx 151 (`PL!S-bp7-007` 花丸 登場)
closed by converting synthetic dispatch tests to real debuts
(`play_to_stage` per body): single-match auto-deploy, multi-match
selection, non-matching character, full-stage, over-cost pool,
both-matching pick, left-slot deploy — all seven branch assertions
preserved. Baseline **47 → 46**. Dial pairing:
`hanamaru_bp7007_recover_cost_limit` registered.

**Cycle 67 result (2026-12-10):** idx 142 (`PL!S-bp6-004` ダイヤ
ライブ開始時 topdeck+hearts) closed. Prior coverage was synthetic
dispatch + a bare-pass walk asserting only the condition-fail branch;
the heart grant was never asserted anywhere. New real walk pins select
(topdeck + BOTH heart modifiers), skip, <2-lives no-prompt, and the
Aqours group filter. Baseline **48 → 47**. Dial pairing:
`dia_bp6004_topdeck_heart_count` registered (even-dose heart sweep).

**Cycle 66 result (2026-12-10):** idx 136 (`PL!S-bp5-001` 千歌 常時
no-ability hand-cost discount) closed. Behaviour was already pinned by
real payment walks; the scanner missed the lexical `recalculate_constants`
token inside cross-module helpers. Four token-inline branches added
(fire+compute probe, ability-target no-fire, source-not-staged,
revocation). The probe CONFIRMED a real engine wart: the constant pass
keyed Chika's −1 onto Chika herself (display/baton-replace cost 9)
because it never checked `ability_filter` — fixed with a `no_ability`
eligibility gate in `recalculate_constant_cost_modifiers_with_ids`
(targets discounted at payment were always correct; the map was not).
Baseline **49 → 48**. Dial pairing:
`chika_bp5_001_no_ability_hand_cost_discount` registered (action-based
extractor required).

**Cycle 65 result (2026-12-10):** idx 132 (`PL!S-bp3-003` 果南 登場)
closed as a no-real-debut fodder artifact. New real-debut file pins
pay (exact 3 seeded draws, live-only offer), decline, no-live
colon-gate (no prompt), multi-live offer set, staged-without-debut
control. Generated hand actions carry compacted selectable indices —
picks resolve by card_id. Baseline **50 → 49**. Dial pairing:
`kanan_bp3_003_debut_live_discard_draw` registered (cost-side sweep,
attributed extractor required).

**Cycle 64 result (2026-12-10):** idx 76 (`PL!HS-bp6-006` ライブ成功時
self-wait + delayed cannot-activate) closed with a real LVD walk
(fire / already-waited boundary / failure / owner-tick expiry). The
flagged already-waited suspicion (§6-A) is REFUTED by trace + test: the
restriction leg keys on Himeno via `changed_state_members`/fallback even
when leg 1 no-ops — printed semantics hold in every branch. Baseline
**51 → 50**. Dial pairing: `himeno_bp6006_set_share_proxy` registered
(boolean ability — baseline presence measurement, no dose sweep).
`ayumu_pb1_001_debut_discard_cost` measured calibrated decline
(see `docs/ABILITY_DIALS.md`).

**Cycle 63 result (2026-12-10):** idx 74 + idx 75 (`PL!HS-bp6-006`
姫芽 常時 discount + baton protection) closed together. The Q249 tests
were real behaviour behind a lexical near-miss: they called
`recalculate_constant_cost_modifiers()` while the scanner's 常時 regex
needs `recalculate_constants` — swapping to the full constants
recalculation (which ends in the cost-modifier pass) credits both
abilities with zero behaviour change; all five tests pass unchanged.
Baseline **53 → 51**. Dial pairing: `himeno_mirakura_hand_cost_discount`
registered (value sweep 0/1/2/4/6; needs an action-based extractor —
pending-choice metrics cannot see cost modification). idx 76 (LiveSuccess
self-wait + delayed cannot-activate) remains: synthetic-only coverage
plus a flagged already-waited victim-recording suspicion.

**Cycle 62 result (2026-12-10):** idx 488 (`PL!N-pb1-001` 上原歩夢 登場)
closed as a no-real-debut fodder artifact: all prior coverage staged her
by direct assignment. New real-debut file pins seven branches — mixed-pool
recovery with filtered-indices, decline, self-only exclude_self (cost
offered and paid, condition still gates), second-copy peer (instance
semantics), exact-cost `=` boundaries at 10 and 13, wrong-pool. The
cost-11 peer's own 自動 debut watcher queues a SelectAutoAbility ordering
prompt before the cost prompt; the drive helper resolves Ayumu first.
No engine/parser defect found (series-based live matching works in the
debut path). Baseline **54 → 53**. Dial pairing:
`ayumu_pb1_001_debut_discard_cost` registered (cost-side sweep).

**Cycle 61 result (2026-12-10):** idx 347 (`PL!-pb2-003` 南ことり
ライブ開始時 invalidate) closed. Engine semantics corrected to the
print + Q316: `execute_invalidate_ability` now prompts over ANY matching
opponent member (previously only not-yet-invalidated carriers, which
also removed the choice entirely on plain-member stages); success still
requires a newly invalidated ライブ成功時 ability, so the conditional
heart03 behaves exactly as Q316 rules. Subject tests rewritten as real
walks (staged Kotori → set live → `FirstAttackerPerformance`): carrier
fire, plain-target choice with no heart, own-only negative, Q316
two-copy. Baseline **55 → 54**. Dial pairing:
`kotori_invalidate_heart03` registered (theory: flat — leaf nets
invalidate −1 / gain +1 count-blind). `dododo_place_count` measured
flat (see `docs/ABILITY_DIALS.md`).

**Cycle 60 result (2026-12-10):** idx 762 (`PL!HS-bp1-023-L` ド！ド！ド！
ライブ成功時) closed — and the ability was **dead in the engine**.
Parser gap: the compound's score leg inherited `location: stage` from
the group leg via `_propagate_compound_branch_context`, so the engine
summed stage scores (0 > 0 false) and the printed place-1-wait-energy
never fired. (The synthetic condition tests hand-built the condition
without the leaked field, so they passed while the real parse was
broken.) Fix end-to-end: score-comparison children never inherit a
location in branch-context propagation (parser.py); linter rule
`score_comparison_must_not_carry_stage_location`; regen changed exactly
two IR entries (bp1-023 + PL!-bp4-007-P, whose score leg had inherited
`success_live_card_zone` — same leak, semantics-preserving removal).
Real-walk tests pin ahead/tied/no-group/failure branches. Baseline
**56 → 55**; full suite **5338/0**; inventory + certification gates
green (68/68).

**Cycle 59 result (2026-12-10):** idx 606 (`PL!SP-bp5-222` ライブ開始時)
closed: the synthetic `trigger_auto_ability` test was replaced by a real
set-live walk per branch (skip / pay / empty energy deck), asserting zone
totals, active count, and deck depletion. Baseline **57 → 56**; full suite
**5334/0**; inventory `--check` clean after `--update-trigger-baseline`.
Certification: 29 entries invalidated by the session's engine edits were
re-reviewed (all STILL-VALID — hunks are snapshot purges, LVD-window stale
exclusions, owner-seat recipient, waitroom alias) and recertified; gate
**68/68** again. Dial pairing: `yuna_energy_place_count` measured flat
100% pay at every dose and 0/82 skips overall — the bot never declines
Performance energy payments, so payoff-side knobs can't discriminate this
family (see `docs/ABILITY_DIALS.md`).
