# Parity harness design (ENGINE_STRATEGY §5.2)

Status: design + working normalizer/differ, 2026-12-23. The two engine dump
modes are the remaining implementation step.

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
  an engine rejects an action (`"action"` carries the reason) -- a rejection
  itself must match.
- `action`: the canonical action text that was applied.
- `state`: the normalized object below.

### State fields (whitelist)

```
turn                       int
phase                      string (stable enum name, e.g. "performance")
active, first_attacker, second_attacker   int seat or -1
winner                     int (-1 none)

p.<seat>.stage             [{"card": card_no|null, "wait": bool,
                             "under": [card_no, ...]}]  (RB_STAGE_SIZE slots)
p.<seat>.hand, deck, discard, energy, energy_deck, live, success
                           [card_no, ...]  ORDER PRESERVED (deck order matters)
p.<seat>.hearts            {"heart00": n, ...} only non-zero, sorted
p.<seat>.score, life       int

mods.orientation           {"card_no": "active"|"wait"} only non-zero, sorted
mods.blade | heart | need_heart | score | cost
                           {"card_no[:heartNN]": {"set": n, "add": n}},
                           only non-zero entries, sorted
mods.total_score_bonus     [p1, p2]

queue.n_entries            int
queue.state                string
queue.pending              null or {"kind": string, "zone": string,
                             "count": n, "allow_skip": bool,
                             "options": [string, ...]}
snapshots                  [{"player": seat, "turn": n, "success": bool,
                             "total_score": n, "surplus_hearts": n,
                             "note_icons": n}] in push order
```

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
# start state comes from --seed / --deck1 / --deck2
play <hand_card_no> <stage_area>       # 0..2
answer <index>[,<index>...]            # answer the open choice
skip                                  # decline the open choice
activate <card_no> <ability_idx>
pass                                  # no more actions this phase
end_turn
```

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
3. Rust dump mode: the same script through the engine's action API, emit the
   same whitelist.
4. Seed the script corpus from the existing parity suite fixtures, then gate CI.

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
