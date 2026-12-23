# Test Audit Plan — behavior-first suite

> **Status: living maintenance document.** The policy and naming rules are
> canonical; dated campaign history and the live backlog are retained in the
> marked sections below. Regenerate inventory reports with
> `python cards/test_inventory.py`.

How the suite is organized (`engine/tests/test_modules/`) and what remains
to be audited. The re-sort (2026-09-17) moved ~510 files; this doc tracks
the audit work that the sort enables.

_Policy sections only. The backlog, work-tracking history and campaign
ledgers moved to [TEST_AUDIT_BACKLOG.md](TEST_AUDIT_BACKLOG.md) on
2026-12-12 (P11) — update the backlog there, policy here._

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
| Q163 | `activate_wait_other_group_member_then_draw_one_test.rs` | empty own stage and multiple opponent targets |
| Q160 | `third_debut_this_turn_draws_until_hand_five_test.rs`, `third_debut_draws_and_second_debut_live_start_score_test.rs` | member leaves before/after the triggering debut |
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
| Q116 | `live_start_total_blade_threshold_live_score_q116_test.rs` | reduced yell count below the blade threshold |
| Q101 | `special_blade_heart_rules_test.rs` | refresh and exhausted-source termination |
| Q95 | `fuyumari_test.rs` | same-name decoy versus exact card instance |
| Q90 | `multi_name_card_name_and_slot_rulings_q62_q65_q105_q207_q208_test.rs` | joint-card name in live-card selection |
| Q88 | `legal_action_parity_test.rs`, `zero_tested_action_types_test.rs` | illegal free actions outside abilities |
| Q89 | `multiname_metadata_and_stage_slots_q207_q208_test.rs` | group metadata and unit-field invariants |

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
4. Regen + verify: `cargo test --tests` (engine/),
   `python cards/test_inventory.py` + `--check` (root).

## Verification commands

- `cargo test --tests` from `engine/` - the gate: every test root, not one
  (`--test run_all` is no longer the suite; the extracted roots hold most
  modules). Historical figure: 5091 passed / 0 failed at 2026-12-07 ~22:00,
  before the X11 test-root split.
- Use `cargo test` for Rust verification; do not run separate build,
  check, or Clippy loops. Capture complete output to a file and read it.
- `python cards/test_inventory.py` then `--check` from repo root;
  `--families` refreshes `docs/ABILITY_FAMILIES.md`.
- `python cards/test_inventory.py --update-softguard-baseline` only when a
  guarded site is genuinely legitimate (count may only go down otherwise).
- The certified-ability registry gate was retired 2026-12-14 (D42):
  149/192 entries stood invalidated and every engine batch churned
  more pins, while the inventory's per-ability behavioural coverage
  (1141/1142 driven + asserted) superseded it. See "Certification
  flow" below.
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
3. **Certified-ability registry** — RETIRED 2026-12-14 (D42). The
   registry (`engine/tests/CERTIFIED_ABILITIES.json`, 192 entries keyed
   on IR hash + engine-branch hashes) decayed past usefulness: 149/192
   entries stood invalidated (91 corpus regroupings predating the
   measurement + per-batch engine-hash churn), so `--check` was
   permanently red and recertification meant 149 human re-reviews that
   the next engine batch would immediately start invalidating again.
   The inventory's per-ability behavioural coverage (driven +
   asserted, 1141/1142) now carries the review queue instead. The
   four-point checklist (`clause_trace`, `real_phase`, `boundary`,
   `distractor`) survives as the standard a NEW behavioural pin should
   meet; it is no longer hash-gated.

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

