# Parity harness design (ENGINE_STRATEGY §5.2)

Status (updated 2026-12-23, `2f0c49ad`): contract, differ, both engine dump
modes, a 2-script corpus (`tools/parity/scripts/01_ceremony_pass`,
`02_two_plays`), PowerShell + POSIX runners and a CI workflow
(`.github/workflows/parity-tests.yml`, not yet run on Actions) exist. The v1
whitelist sees zones, phase and turn only -- **not the live, score or
choices**, which is where games are decided. Growing it is item 3 of the
ordered work list in `docs/ENGINE_STRATEGY.md` §8.3; §9 below lists the steps.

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

### State fields (whitelist, v1 -- what both dump modes emit today)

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

p.<seat>.stage             [{"card": card_no|null, "under": [card_no, ...]}]
                           (3 slots)
p.<seat>.hand, deck, discard, energy, energy_deck, live, success
                           [card_no, ...]  ORDER PRESERVED (deck order matters)

queue.pending              bool (a choice is open)
```

Later versions add the modifier maps, hearts, scores, queue details and
snapshots; the v1 set was chosen so both engines can emit it from their public
state without a new serializer on either side.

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
mulligan skip                         # confirm with no selection
play <hand_card_no> <stage_area>       # 0..2
pass                                  # no more actions this phase
end_turn
```

`answer <index>` (answer an open choice by option index) exists in the C dump
but has no Rust mapping yet; `activate` is not implemented on either side.
Scripts used for cross-engine runs stay inside the common set above.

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
   `answer`, `skip`, `pass`, `end_turn`; `activate` is still an `error` record.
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

## 9. Next steps, in order (2026-12-23)

1. One green run of `parity-tests.yml` on Actions; then make it a required
   check.
2. Whitelist v2 in **both** dump modes, emitted with defaults so an omission
   is a diff: per-seat score, per-live result (success/fail, required vs
   provided hearts), success-live count, stage hearts/blades after modifiers.
   `winner` is already in v1.
3. Rust mapping for `answer <index>` (C has it), with the option order defined
   by the choice's canonical list so both engines index the same option.
4. Corpus, one mechanic per script: a full turn through performance and live;
   then one script per choice family (select card, stage position, payment,
   optional cost); then one auto-ability trigger chain.
5. Every divergence becomes a test on the wrong side (Rust is the oracle) and
   its script stays in the corpus.

Until 2-4 exist, C changes in the choice/queue code (the remaining
`RbChoice`/`RbQueueEntry` RAM redesigns, `look.c` ownership) are guarded only
by the ported C suites.
