# Parity harness design (ENGINE_STRATEGY §5.2)

Status (updated 2026-12-24): contract, differ, both engine dump modes, and
**9 corpus scripts** (`01_ceremony_pass` .. `09_activate` in `tools/parity/scripts/`)
exist. All 9 diff **identical** on both engines today (including `03_live_turn`
and the `b_all`/`all` heart dialect fixed 2026-12-24). CI workflow
`.github/workflows/parity-tests.yml` has a green Actions run (51339172641) and
currently lists **scripts 01–08** (`09_activate` not yet listed in the workflow).
Whitelist v2 is implemented in BOTH dump modes (per-seat score, per-live results,
success-live count, live heart pool, stage hearts/blades); `answer`, `skip`,
`set_live`, `confirm_live`, `skip_live` and `activate` exist on both sides.

Roadmap note (2026-12-24): the canonical forward plan is
**[C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md)** (Part 2 grows this oracle into
trace-replay fuzzing with prompt/orientation/standby whitelist fields — OR-1..OR-5).
This file remains the **protocol/JSON/CLI contract specification**; §9–§10 below
are a dated log, not the current work order.

Goal: replace the per-bug probes (`patch_tp_fix*.py`, one-off censuses) with a
standing differential oracle -- the same seed, decks and action script through
both engines, with normalized state diffed after every action. Every
divergence becomes a test.

## 1. Why a shared normal form

The Rust engine is the oracle and the C port is the deployment artifact. Raw
state dumps cannot be compared directly:

- ids can differ by load order -> use `card_no` strings for card identity;
- hash maps have no iteration order -> sort by key;
- pointers, capacities and allocator addresses differ -> omit them;
- the two engines carry different debug/derived fields -> whitelist.

So each engine emits a **canonical JSON object per action**, and the driver
(`tools/parity_harness.py`) diffs those objects. The driver never interprets
engine internals: if a field is in the whitelist below, both engines must
produce it identically.

## 2. Dump file format

JSON Lines, one object per record:

```json
{"seq": 0,  "kind": "setup",  "action": "setup",              "state": { ... }}
{"seq": 1,  "kind": "state",  "action": "play PL!N-sd2-009-SD 1", "state": { ... }}
{"seq": 2,  "kind": "state",  "action": "answer 1",            "state": { ... }}
```

- `seq`: 0-based, identical in both files.
- `kind`: `setup` for the initial deal, `state` after each action, `error` when
  an engine rejects an action (the `action` field keeps the script line; the
  engine's reason goes to stderr) -- a rejection itself must match.
- `action`: the canonical action text that was applied.
- `state`: the normalized object below.

### State fields (whitelist, v2 -- what both dump modes emit today)

```
turn                       int
phase                      string: the Rust Phase variant name
                           ("RockPaperScissors", "MulliganFirstAttacker",
                           "Main", ...; "Done" when the game is over)
active                     int seat the engine considers active for the
                           current phase (derived from the phase, as Rust's
                           active_player() does)
first, second              int seat
winner                     int (-1 ongoing, -2 draw, else the winning seat)

p.<seat>.stage             [{"card": card_no|null, "under": [card_no, ...],
                            "blade": int, "hearts": [8 ints]}]
                           (3 slots; heart order is heart00..heart06 then
                           the wildcard bucket, see the caveat below)
p.<seat>.hand, deck, discard, energy, energy_deck, live, success
                           [card_no, ...]  ORDER PRESERVED (deck order matters)

p.<seat>.score             int: the seat's LAST performance snapshot
                           total_score (0 before the first performance)
p.<seat>.success_count     int: cards in the success live zone
p.<seat>.live_hearts       [8 ints]: the seat's last snapshot total hearts
p.<seat>.lives             [{"card": card_no, "passed": bool, "score": int,
                            "required": [8 ints], "filled": [8 ints]}]
                           per-live results from the seat's last snapshot

queue.pending              bool (a choice is open)
```

The v2 fields were chosen because they are the ones that decide a game (item 3
of ENGINE_STRATEGY §8.3). Both engines emit them from existing public state:
Rust's `performance_snapshots` / `mods`, C's snapshot ring / `mods`.

Heart-bucket caveat: the 8-bucket space is `heart00..heart06` then index 7.
Rust's index 7 is `HeartColor::All`; the C's bucket 7 is `RB_HEART_ALL`, which
its string table also maps `b_all` onto. A card carrying a `b_all` heart
modifier can therefore appear in different buckets on the two sides; that is a
real representation difference to fix in C, not a harness detail.

Measured root (2026-12-23): the shared card blob ALREADY distinguishes them --
Rust's blob decoder maps index 7 to `HeartColor::BAll` and 10 to
`HeartColor::All` (`engine/src/core/card_binary.rs:380-394`), and
`cards/compile_cards.py` encodes exactly those indices. The defect is C-side:
`core/card.c:114` stores the RAW blob index into `Card.heart_color[]`, while
its consumers mix dialects (e.g. `ability/util.c:339` compares against
`RB_HEART_ALL` = 7, so `b_all` matches and `all` = 10 does not). The fix is a
normalization at the decode boundary (`b_all` -> 0, `all` -> 7, matching
`HeartColor::index()`) plus an audit of every `heart_color[]` reader -- one
dedicated unit, not a one-line patch.

FIXED (2026-12-24): the C keeps the raw blob value as its single card-heart
representation (so no information is lost) and every BUCKET consumer narrows
through `rb_heart_color_index()`, now the exact `HeartColor::index()`.
`rb_parse_heart_color` maps `all` to All and `orange`/`heart08` to Orange
instead of aliasing them onto BAll/heart06, and the identity readers compare
raw values. The C side is fully green: gate 232/232 plus both soak suites.

Deliberately **not** dumped: pointers, `cap_*`, allocator sizes, `rule_log`,
trace rings, timings, file paths, locale-specific description variants.

### Normalization rules

1. Card identity is `card_no`; unknown ids become `"#<id>"` so a mismatch is
   still visible rather than silently equal.
2. Maps are emitted with sorted keys; lists keep engine order. Modifier-map
   keys carry the instance id (`<card_no>#<card id>`, and
   `<card_no>:heartNN#<card id>` for per-colour maps) because card copies share
   a `card_no` and a JSON object cannot hold duplicate keys.
3. Only documented non-default entries appear in maps (`set == 0 && add == 0`
   is omitted).
4. Integers are decimal; booleans are `true`/`false`; no floats.
5. Missing field vs explicit default: both sides must emit the field with its
   default so an omission is a diff.

## 3. Action protocol

A script is one action per line, `#` comments:

```
# start state comes from --deck1 / --deck2 (deck order is the deal order)
rps <p1> <p2>                         # rock|paper|scissors, forced ceremony
attacker first|second                 # who opens
mulligan skip                         # the REAL SkipMulligan action
play <hand_card_no> <stage_area>       # 0..2
activate <card_no> [<ability_index>]   # use an offered activation ability
set_live <hand_card_no>               # live-set window: select that live
confirm_live                          # confirm the current live set
skip_live                             # skip the current live set
answer <i> [<j> ...]                  # answer the open choice
skip                                  # decline the open choice
pass                                  # no more actions this phase
end_turn
```

`answer` maps to each engine's own resume API: for a SelectCard prompt the
tokens are indices (`resume_with_choice_indices` in C,
`TurnEngine::resume_with_choice(indices)` in Rust); for every other prompt the
first token is the option index (`rb_resume_with_choice` /
`resume_with_choice(option)`). `activate` selects from the engine's OWN offer
list (`rb_setup_ability_candidates` in C, the UseAbility rows of
`generate_possible_actions` in Rust), so it sends the payload the engine would
have offered; the optional index disambiguates a card with several abilities.

`mulligan skip` is deliberately the `SkipMulligan` action and NOT
"confirm with an empty selection": BOTH engines' confirmation shuffles the
deck even when it replaces zero cards (Rust `phases.rs:1412`, C
`game_setup.c:660`), and the two engines do not share an RNG, so a confirm
would diverge on deck order at the next record. The action generator offers
only Confirm, so both dump tools construct the Skip action directly.

Both engines must accept exactly the same script: an action accepted by one
and rejected by the other is reported as an `error` record divergence, which
is a harness success (it found a difference), not a harness failure.

## 4. CLI contract

```
# Rust (new bin engine/src/bin/parity_dump.rs)
cargo run --bin parity_dump -- --seed 11 --deck1 deck1.txt --deck2 deck2.txt \
    --script actions.txt --out rust.jsonl

# C (built by `make parity-dump` in engine_c_wip/)
./rb_engine_parity_dump --seed 11 --deck1 deck1.txt --deck2 deck2.txt \
    --script actions.txt --out c.jsonl

# driver
python tools/parity_harness.py --diff rust.jsonl c.jsonl
```

The driver exits 0 when the dumps are identical, 1 on a divergence, 2 on a
malformed dump. CI gate: a fixed script corpus (one file per interesting
mechanic) must exit 0 against the pinned Rust build.

## 5. Implementation order

1. **Done**: this contract + `tools/parity_harness.py` (normalizer, recursive
   differ, `--selftest`).
2. **Done (v1)**: C dump mode, `engine_c_wip/tools/parity_dump.c`
   (`make parity-dump`). Takes `--deck1/--deck2 FILE` (both engines read the
   same deck text), `--seed`, `--script`, `--out`. Supported actions: `play`,
   `activate`, `answer`, `skip`, `pass`, `end_turn` (plus the live-set rows).
3. **Done (v1)**: Rust dump mode, `engine/src/bin/parity_dump.rs`. Same
   script language and the same v1 whitelist as the C tool; setup is
   `build_two_decks` (no shuffle) + `setup_game`, actions go through
   `generate_possible_actions` / `execute_action`, and every record is a
   SETTLED state (`settle_single_player_state`).
4. **Corpus started**: `tools/parity/` holds the first decks/scripts and
   `run_parity.ps1`, which runs one script through both engines and diffs.
   Remaining: grow the corpus from the parity fixtures and gate CI.

First cross-engine result (2026-12-23): a 60-member mirror deck with explicit
energy, script `rps rock scissors` / `attacker first` / `mulligan skip` x2 /
`play PL!-sd1-010-SD 1` / `play PL!-sd1-010-SD 0` / `pass` produced **8 records
identical** (`py -3 tools/parity_harness.py --diff rust.jsonl c.jsonl`).

## 6. Setup-path decision (2026-12-23)

The dump modes **cannot use the test shims**. Rust's `TestGame` lives under
`engine/tests/helpers/` and is not reachable from a `src/bin` target, so a Rust
dump bin cannot reproduce the C `TestGame` setup by calling the same helper --
and two different setups would make every later diff meaningless.

Decision: both engines start from the **production setup path**:

- seed the RNG from `--seed`;
- load the two named deck lists and initialise through the normal game setup;
- any mulligan prompt is answered by the script, like every other choice;
- the C's auto-skip of open choices must be disabled in dump mode, so every
  prompt is answered by the script and a missing answer is an `error` record
  (a divergence), not a silent skip.

The first script corpus should be single-turn fixtures with no choices (pure
play/pass), then add one choice family at a time. This keeps the first C and
Rust dump modes small enough to compare by hand while the format settles.

## 7. Determinism decision: the two engines do not share an RNG

Writing the Rust dump bin exposed a second comparability problem. The C uses
its own `rb_seed`/`rb_rand` stream; Rust uses the `rand` crate. A numeric
`--seed` therefore does **not** produce the same deal, mulligan or RPS outcome
in the two engines, so diffing "same seed" dumps would report a divergence on
every record and prove nothing.

Decision:

- **Deck order is an input, not a shuffle.** Both dump modes take the deck
  text and keep its order; neither shuffles in dump mode.
- **The pre-game ceremony is forced, not random.** Both modes set the RPS
  result, first/second attacker and mulligan decisions from the script (or a
  fixed default: p1 first attacker, no mulligan), so no RNG is consumed
  before the first comparable state.
- **The script addresses the engines' common action list**, not each engine's
  internal call: an action line names a semantic action (`play <card_no>
  <area>`, `answer <option>`, `skip`, `pass`, `end_turn`) and each dump mode
  maps it onto its own API. The dump records the action text that was actually
  applied, so a mapping difference is visible as an `error` record.
- Once these hold, later records can introduce RNG-dependent actions, but the
  RNG stream itself would have to be shared or recorded to stay comparable.

The C dump already emits the action text it applied; the Rust bin must do the
same and must not shuffle.

**Practical route that avoids a shared RNG entirely**: run the Rust dump first
with its normal shuffle, read the deck order out of its normalized setup
record, and feed that exact order to the C dump as explicit deck files (the
driver can rewrite them between the two runs). The post-setup states are then
comparable even though the shuffle algorithms differ, and the seed only has to
be recorded, not shared.

## 9. Next steps, in order (2026-12-23, updated)

1. One green run of `parity-tests.yml` on Actions; then make it a required
   check. OPEN -- the workflow also triggers only on `main` while the repo's
   branch is `master`; that is fixed in the same change.
2. Whitelist v2 in **both** dump modes, emitted with defaults so an omission
   is a diff: per-seat score, per-live result (success/fail, required vs
   provided hearts), success-live count, stage hearts/blades after modifiers.
   `winner` is already in v1. DONE 2026-12-23.
3. Rust mapping for `answer <index>`. DONE -- and the premise was wrong: the
   C dump did NOT have `answer` either (tools/parity_dump.c supported only
   rps/attacker/mulligan/play/pass/end_turn), so it was implemented in both.
4. Corpus, one mechanic per script: a full turn through performance and live;
   then one script per choice family (select card, stage position, payment,
   optional cost); then one auto-ability trigger chain. PARTIAL --
   `03_live_turn` (a whole live turn), `04_select_card`,
   `05_stage_position`, `06_optional_cost`, `07_payment` (the four choice
   families) and `08_auto_chain` (a live-start auto answered with `answer`)
   are identical on both engines and gated.
5. Every divergence becomes a test on the wrong side (Rust is the oracle) and
   its script stays in the corpus. IN PROGRESS -- see section 10.

## 10. Divergences the oracle has found (2026-12-23)

Fixed (C side, Rust is the oracle):

1. **Live-set window handover stored the wrong field.** C
   `rb_handle_live_card_confirmation` / `_skip` set `g->active` but left
   `g->phase` in the first window; Rust stores
   `Phase::LiveCardSetSecondAttacker` (`phases.rs:1563`). The next
   `rb_advance_phase` therefore ran the FIRST window's branch again
   (`engine_c_wip/src/turn/phase.c:436-448`).
2. **Double live-zone refill.** That repeated branch refilled the second
   attacker's live zone a second time (the confirmation already draws the
   replacements, `phases.rs:1549-1558`). Measured by the dump: p2 hand 8 vs 7,
   deck 31 vs 32. The refill now runs only on the first handover, where the
   next attacker has placed nothing yet.
3. **Allocator skipped the total-bucket borrow when `need[0] == 0`.** Rust
   runs its surplus-composition phase for any total deficit
   (`scoring.rs:481-502`); C gated it on `need[0] > 0`. Measured on
   PL!-sd1-019-SD: Rust `filled [0,1,0,2,0,0,0,0]`, C `[0,1,0,1,0,0,0,0]`.
4. **An answered optional hand-cost was paid by the wrong seat.** In
   `06_optional_cost` (PL!SP-bp1-005-R) the hand-cost answer path read the
   stale `queue.actor` -- seat 1 while the ability host was owned by seat 0 --
   so the OPPONENT paid the cost and the gated look ran for them. The
   documented order is the prompt entry's player_id, then
   `owner_of_card(activating_card)` (`abilities.rs:2900-2914`,
   `rb_resolve_master_id`); the inline debut path has no entry, and the
   select-card answer path never applied the fallback. Fixed in
   `choice.c` (scoped to the hand-cost payment; the field is corrected because
   the deferred effect resolves `target: self` through it). `06_optional_cost`
   is now identical on both engines and gated.

5. **Waitroom order after a live.** At `03_live_turn` seq 11 the two engines
   held the same two cards in `p[0].discard` in opposite order (Rust
   `[live, member]`, C `[member, live]`). Rust moves failed lives to the
   waitroom in `check_live_success` (`scoring.rs:890-893`) and drains the
   revealed pool AFTER it (`:907-909`); C drained revealed first
   (`live.c:938-942`) and moved lives at `:1044-1049`, or in batch mode
   returned at `:951` before that and let victory determination move them.
   Fixed in `live.c`: a failed performance now moves its live cards to the
   waitroom before the drain, in every mode; the moved cards are published as
   a movement batch so watchers still see them (phases.rs:1198-1203); readers
   that walked `P->live` (the batch pre-score snapshot and the LiveSuccess
   score revert) walk the pushed snapshot's lives instead; per-live `passed`
   verdicts are no longer zeroed when the overall performance fails (Rust
   keeps each live's own verdict); and the live's score line is recorded even
   when it fails (Rust keeps `LiveCardResult.score` while `passed` is the
   verdict), because `populate_live_verdicts` keeps the stored line for a
   live that already left the zone. `03_live_turn` is now identical (12
   records) and gated.

6. **Auto-ability chain script (08_auto_chain) found two more.** The script
   plays PL!-bp3-012-N (cost 2, ライブ開始時) on turn 1, then opens a live
   window; both engines raise the auto-ability prompt at the live-set
   handover, and `answer 0` resolves it. The Rust corpus has direct ordering
   coverage for this mechanism (`reyell_order_and_combinations_test.rs` and
   `..._both_orders_test.rs` build the `SelectAutoAbility` ordering prompt,
   `choice_player_id_routing_test.rs` pins its seat, plus `rule_9_5_3`), so
   this is a well-trodden but fragile area, not a C-only invention.
   - `pass` while a choice is pending: Rust forwards the action's empty
     answer, which a non-skippable prompt REJECTS (`actions/mod.rs:209-213`
     plus the robustness guard at `:855-905`), leaving the prompt open. C
     substituted option 0 and thereby answered and dropped the prompt. FIXED
     in `game_setup.c`: an action with no card id and no indices is now the
     empty answer (`rb_resume_with_choice(g, -1)`), matching Rust.
   - `p[0].live_hearts[1]` was Rust 1 / C 0 after the answer. Root cause traced
     with the RB_LIVE_TRACE probes: the performance had NO live card, so
     `rb_perform_live` took the empty-live-zone early return, which pushed a
     ZEROED snapshot. Rust's caller still runs `build_snapshot` for that
     performer (`phases.rs:621-632`), so its snapshot carries the stage heart
     pool. FIXED in `live.c`: the empty-live snapshot now stores the same pool
     formula as the main path (stage + granted hearts; no yell happened).
     `08_auto_chain` is now identical (11 records) and gated.

Open divergences: none currently recorded by a gated script. Known
non-faithful areas that still have no script: the `b_all` vs `all` heart
bucket (section 2) and the two above.



Also measured while growing the corpus (not harness divergences):

- `parity_card_score` and `match_soak` are RED on this checkout at HEAD
  (`git checkout` baseline, no oracle changes): card_score fails two cost
  comparison assertions, match_soak fails its fixed-seed stage_wait regression
  case. The bundle's "234 PASSED, 0 RED" does not describe this tree today.
- `parity_card_score` is not reproducible standalone: the same binary that
  failed under `make t` passed 50/51 later runs. That is the same flake class
  TESTING.md already records for `parity_search_reorder`.

Until 2-4 exist, C changes in the choice/queue code (the remaining
`RbChoice`/`RbQueueEntry` RAM redesigns, `look.c` ownership) are guarded only
by the ported C suites.
