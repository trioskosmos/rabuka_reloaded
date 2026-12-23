# Engine strategy: Rust vs C, and the big-picture plan

Written 2026-12-23. Status: **proposal** — nothing here has been actioned.
Numbers are point-in-time measurements from the working tree on that date;
re-measure before relying on them.

## 1. The question

`engine_c_wip/` is approaching parity with the Rust engine. The C port exists
for targets Rust cannot reach (no LLVM backend: SH-4/SH-2, 65816, 6502, Z80,
HuC6280, …; tiny RAM; no allocator). Should the Rust engine be abandoned once
C is equal?

**Answer: no — not while Rust is the oracle.** Make Rust the specification and
development platform, make C a deployment artifact, and shrink the surface the
two must duplicate.

## 2. Why Rust can't simply be dropped

1. **It is the oracle.** The C tooling is mostly parity machinery against Rust
   (`corpus_diff.py`, `corpus_drift_check.py`, `ab_diff.sh`, census/audit
   probes, `gen_from_rs.py`). Without a reference, C drift is undetectable.
2. **The test suite is Rust.** ~6,095 behavioural tests, the soft-guard
   ratchet, the coverage inventory. C has ~550 test files. Parity on today's
   corpus is not a regression net for tomorrow's changes.
3. **The tooling is Rust.** 22 binaries: `sim_bench`, `bot_arena`, PPO/value
   training, `collect_data`, `regret_miner`, `turn_tree`, web server, PGO.

## 3. Where each language wins

| Rust wins | C wins |
|---|---|
| Evolving the engine: exhaustive `match` flags every site when an enum grows (C loses this as soon as a `default:` exists) | Any CPU with any C compiler — the reason the port exists |
| Memory safety through choice routing / `current_effect` / zone moves (in C these are silent heap corruption) | Tiny RAM, no allocator, fixed layouts (see `engine_c_wip/docs/RAM_AUDIT_*.md`) |
| Fearless parallelism for arena / ML collection | No rustc ICEs (10 `rustc-ice-*.txt` in `engine/`), fast builds |
| Modern targets (desktop, WASM, Android/iOS, 3DS) | |
| Fast prototyping of mechanics, parser changes, bots | |

If a single engine is ever required, the sane form is the **inverse**: keep the
Rust test suite, benches and ML tooling, and drive the C core through FFI.
That keeps the safety net and the tools while the engine exists once. It costs
memory safety in the core, so only do it if parity maintenance proves
expensive — which §5.2 will measure.

## 4. Observations (2026-12-23)

| Observation | Measurement |
|---|---|
| Churn | 519 commits in 30 days (~17/day), multiple concurrent agent sessions |
| Untracked noise | 1,248 untracked entries in `git status` |
| `engine_c_wip/` root | 1,437 loose files, incl. 1,329 `.ccwrap_*.o`, a `-O2.exe` (flag became output name), ~20 measurement dirs (`choicemeas_*`, `zzalias_*`, `zzlogs`, …), `patch_tp_fix{,2,3,4}.py` |
| `engine/` root | 79 loose files: arena failures, batch JSONs, CSVs, 10 rustc ICE dumps |
| Monocrate | One `Cargo.toml`: lib + 22 bins + bots + ML; full build = lib + harness + ~28 serial ThinLTO links |
| Target sprawl | 3DS, DS, GBA, Jaguar, Genesis, Dreamcast, CD-i, Android, web — across two engines |
| Process cost | `AGENTS.md` is a long list of incident-driven rules |
| Source size | Rust `engine/src` 7.9 MB; C `engine_c_wip/src`+`include` 6.1 MB |

## 5. Recommendations (priority order)

### 5.1 Make the ability data the real source of truth
Both engines should become thin interpreters of one closed, typed ability IR.
Every rule living in handler code instead of data is a rule written twice. See
§6 for why this is not already true and what it would take. Track:
string-valued IR fields → 0; string-literal dispatches in handlers → 0.

### 5.2 Turn parity into a standing differential oracle
Replace the per-bug probes (`patch_tp_fix*.py`, census one-offs) with one
harness: same seed + decks through both engines, diff normalized state after
every action. Gate CI on a fixed game count; every divergence becomes a test.

### 5.3 Split the Rust monocrate into a workspace
`engine-core` (lib), `engine-tools` (bench/arena/replay), `engine-ml`
(PPO/value/collect), platform bins. Test builds stop linking 22 release bins;
the ML/engine boundary is also where an FFI swap would go.

### 5.4 Cut the target matrix
Pick e.g. one "C-only" proof target (Dreamcast or Genesis) plus the real
player-facing targets (3DS, web). Park the rest until 5.1/5.2 make ports cheap.

### 5.5 Hygiene
Build outputs and measurement runs go to `%TEMP%` or a gitignored `out/` — the
`ccwrap` wrapper must not write into the source tree. Archive/delete `zz*`,
`choicemeas_*`, arena failures. Keep `git status` near-empty.

### 5.6 Isolate concurrent sessions
One worktree/branch per agent session, merged through the full gate. "The tree
moved under me" stops being a failure mode instead of an `AGENTS.md` rule.

### 5.7 Convert prose rules into tooling
A capture wrapper script (the `Start-Process` recipe), an alias that refuses
`cargo check`, the wrong-card detector as a CI check. Each mechanized rule is
one fewer thing an agent can get wrong.

**Sequencing:** 5.5 + 5.6 (cheap, reduce noise) → 5.3 (iteration speed) → 5.2
(oracle) → 5.1 (long-term direction). 5.4 is a decision, make it now.

## 6. Why the ability data is not already the source of truth

The pipeline *looks* data-driven — `cards.json` → parser → `abilities.json` →
`compile_abilities.py` → "bytecode" → both engines — and card-specific hacks are
nearly absent (one `card_no` literal in engine ability code,
`effects/move/placement.rs:321`). The parser does its job. But the data carries
*descriptions*, and the *meaning* still lives in hand-written handlers in each
language.

### 6.1 The "bytecode" is a serialized parse tree, not an instruction set
`ability/vm.rs` decodes tags `NULL/FALSE/TRUE/I64/F64/STR/ARRAY/OBJECT/
OBJECT_VARIANT` — binary JSON. `ABILITY_PIPELINE.md` says so explicitly: *"This
is serialization of the JSON tree, not a typed instruction VM."* It decodes
back into the same `AbilityEffect` / `Condition` structs the JSON produced. It
encodes **what the card says** (`location = "revealed_cards"`,
`aggregate = "total"`), not **what to do**.

### 6.2 It was built to solve a different problem
`engine/PORTS.md` frames the bytecode as a RAM fix: JSON-inflated ~4 MB →
~40 KB of card data. That goal was met. Sharing semantics between engines was
never its job, so it kept the existing struct shapes.

### 6.3 The vocabulary is open-ended and string-typed
- `Condition` decodes **97 fields, 45 of them `ArcStr`/`String`**
  (`ConditionLocals` in `condition_decoder_gen.rs`).
- **685** string-literal dispatches (`== Some("…")`, `"…" =>`) in Rust
  `engine/src/ability` (excluding generated files).
- **2,461** `strcmp`/`strstr`/`strncmp` sites in C `engine_c_wip/src/ability`.

Each distinct string value is a semantic contract that exists only in handler
code — once in Rust, once in C — and nothing validates the set at compile time.

### 6.4 Meaning is combinatorial across flags
Handlers interpret *combinations* of descriptive flags, e.g. in
`condition/card_count.rs`: `unit == "types"` × `heart_source == "blade"` ×
`aggregate == "total"` × `group_reference == "different_group_names"` ×
`location == "revealed_cards"`. That is why the handlers are large
(`card_count.rs` 100 KB, `movement.rs` 81 KB, `location.rs` 75 KB; C
`condition.c` 375 KB, `choice.c` 493 KB). The parser emits flags, not
composable primitives (select set → filter → project → count → compare).

### 6.5 The gap-fixing process grows the vocabulary
`AGENTS.md` prescribes: *add the parser pattern, regenerate, add the engine
evaluation branch if missing.* Each fix is correct locally but adds a new
flag/value plus a new branch — in both engines. Nothing in the loop pushes
toward fewer, more general primitives.

### 6.6 The C port was a transliteration
C reached parity by mirroring Rust's handlers (cf. `gen_from_rs.py`: *"When
card.rs is updated, the corresponding C implementations in card.c must be
updated manually"*). Faithful copying was the fastest route to parity, so it
inherited the descriptive-flag design instead of replacing it.

### 6.7 Part of the engine is irreducibly code
Choice pause/resume, trigger queues, timing windows, modifiers, zone moves
(`modifiers.rs` 174 KB, `choice.c` 493 KB) are rules-engine machinery, not card
data. Even a perfect IR leaves this to be written per language. 5.1 shrinks the
duplicated surface; it does not eliminate it.

### 6.8 What it would take
1. **Close the vocabulary.** Turn every string-valued IR field into an enum
   defined in one schema; `compile_abilities.py` rejects unknown values; Rust
   and C enum tables and decoders are generated from that schema (Rust
   decoders already are; extend to C).
2. **Lower flags to primitives in the compiler.** `compile_abilities.py`
   rewrites descriptive combinations into a small set of composable ops, so
   each engine implements each op once instead of each flag combination.
3. **Migrate incrementally behind the oracle (5.2).** One condition family at
   a time; the differential harness + Rust suite prove no behaviour change.
4. **Metrics:** string IR fields (45 → 0), string dispatches (685 / 2,461 → 0),
   handler bytes per family.

### 6.9 "Generate both decoders from one schema" vs today

**Today the Rust source is the schema, and only Rust gets generated code.**

```text
condition.rs / effect.rs  (hand-written Rust types; 45 Condition fields are ArcStr)
   |  regex-parsed by cards/generate_{condition,effect}_decoder.py
   v
condition_decoder_gen.rs / effect_decoder_gen.rs   (Rust only)

engine_c_wip/src/ability/vm.c   (HAND-WRITTEN C decoder)
   strcmp(key, "unit") ... -> cond_add_str(c, "unit", value)
   -> Condition = generic bag: CondField { char *key; CondValue v; } fields[]
   handlers: get_str(c, "unit") then strcmp(value, "types")
```

Consequences:
- **Rust**: the field set is typed, but ~half the values are free strings, so
  `unit == "typse"` compiles and silently never matches.
- **C**: has *no typed Condition at all*. Field names and values are both
  runtime strings; a field Rust renames simply reads as absent in C.
- **Accessor logic is duplicated by hand.** e.g. Rust `Condition::get_unit()`
  falls back to `sub_checks.unit`; C must re-implement that fallback in
  `get_str` call sites, and nothing checks it did.
- **Nobody validates values.** `compile_abilities.py` serializes whatever the
  parser emitted; the set of legal strings is defined implicitly by whichever
  handler branches exist, separately in each language.
- **Wire format is self-describing** (interned key strings + tagged values),
  so both decoders match fields by *name*, and the C runtime carries the key
  strings in RAM.

**Proposed: a neutral schema is the root; everything else is generated.**

```text
cards/schema/ability_ir.(yaml|toml)
   variants, fields, field types, and CLOSED enums:
     Unit = { cards, types, members, ... }
     HeartSource = { heart, blade }
   |
   +--> compile_abilities.py validator   (unknown value -> build error)
   +--> Rust: enums + structs + decoder  (replaces condition.rs/effect.rs as hand-written source)
   +--> C:    enums + structs + decoder  (replaces vm.c key/value bag)
   +--> wire format: numeric field ids + enum ordinals (no strings at runtime)
```

Handlers then read `match c.unit { Unit::Types => … }` in Rust (exhaustive) and
`switch (c->unit) { case RB_UNIT_TYPES: … }` in C (`-Wswitch-enum`, no
`default:`). Accessor fallbacks like `get_unit` → `sub_checks.unit` are
normalized away in the compiler so no accessor holds logic.

| | Today | Proposed |
|---|---|---|
| Source of truth for IR shape | Hand-written Rust types | Neutral schema file |
| Rust decoder | Generated (from Rust source) | Generated (from schema) |
| C decoder | Hand-written `vm.c` | Generated (from schema) |
| C condition representation | Runtime key/value bag | Typed struct |
| Enum-like values | Free strings, both languages | Closed enums, both languages |
| Unknown value | Silently no-ops at runtime | Build error in the compiler |
| Field rename / new value | Edit Rust, regen Rust, hand-port C, hope | Edit schema; both engines fail to compile until handled |
| Runtime strings in C | Keys + values | None (smaller RAM, no `strcmp`) |

**What this does not do:** it does not share *handler* logic — each engine
still implements each case. It makes the contract shared and checked by the
compiler; §6.8 step 2 (lowering to primitives) is what shrinks the handlers.

### 6.10 Worked example: PL!SP-pb2-049-L ニュートラル

Picked at random (seed 20261223) from the 286 `unique_abilities` whose
condition carries a string-valued field.
Text: 「ライブ成功時 自分のエネルギーが11枚以上ある場合、このカードのスコアを＋１する。」

**Before — `abilities.json`:**
```json
"condition": { "type": "card_count_condition", "count": 11, "operator": ">=",
               "target": "self", "location": "energy_zone" },
"action": "modify_score", "value": 1, "operation": "add", "self_target": true
```

**Before — Rust:** decodes to the catch-all `Condition::Location` with
`target: "self"`, `location: "energy_zone"` as `ArcStr`.
`evaluate_location_condition` (`condition/location.rs:751`) walks ~12 guards
— check_self, `all_members`, multi-location, `target == "both"/"either"`,
`temporal == "this_turn" && location == "deck"`, heart-type, heart-colours,
`card_property`, baton touch, aggregate, ability filter, distinct names, excess
heart, `comparison_target` — before counting via
`zone_cards(player, "energy_zone")`, which calls `ZoneId::from_str` at runtime.
`ZoneId` has both `Energy` and `EnergyZone` variants; `zone_cards` maps both.

**Before — C:** `vm.c` does `strcmp(key, "location")` →
`cond_add_str(c, "location", "energy_zone")`. Handlers do
`get_str(c, "target")` + `strcmp(t, "opponent")`, then
`count_in_zone(g, pl, "energy_zone")` — a 12-way `strcmp` chain
(`condition.c:205`). The spelling pair appears as `strcmp` disjunctions at
`condition.c` 215/262/303/5624/6089, and the file documents that its two
resolvers `zone_ids()` and `zone_kind()` accept *different* alias sets — "one
of the three differences that made the earlier attempts at this count regress".

**After — schema (single source):**
```yaml
enums:
  Zone:   [hand, stage, deck, discard, energy, energy_deck, live, success_live, ...]
  ZoneAliases: { energy_zone: energy, waitroom: discard, success_zone: success_live, ... }  # compiler-only
  Player: [self, opponent, both, either]
  Op:     [ge, gt, le, lt, eq, ne]
conditions:
  CardCount: { player: Player, zone: Zone, op: Op, count: u8, filter: CardFilter? }
effects:
  AddScore:  { target: ScoreTarget, amount: i8 }
```

**After — wire:** `[COND_CARD_COUNT][player=self][zone=energy][op=ge][11][filter=none]`
— 6 bytes, no strings. `compile_abilities.py` resolves `energy_zone → energy`
once; an unknown zone string is a build error.

**After — generated types:**
```rust
pub enum Condition {
    CardCount { player: Player, zone: Zone, op: Op, count: u8, filter: Option<Box<CardFilter>> },
    // ...
}
```
```c
typedef struct { uint8_t player, zone, op, count; const RbCardFilter *filter; } RbCondCardCount;
```

**After — hand-written handlers (the only per-language part):**
```rust
Condition::CardCount { player, zone, op, count, filter } =>
    op.compare(self.count_cards(*player, *zone, filter.as_deref()), *count),
```
```c
case RB_COND_CARD_COUNT: {
    const RbCondCardCount *k = &c->u.card_count;
    return rb_op_compare(k->op, rb_count_cards(g, actor, k->player, k->zone, k->filter), k->count);
}
```
`count_cards` is an exhaustive `match zone` / `switch (zone)` with one
`Energy` arm — no alias pairs, no `strcmp`, no unknown-zone fallthrough.

**Where the ~12 guards go:** they exist because `Location` is a catch-all
with dozens of optional flags. In the schema each flag combination becomes its
own variant or a `CardFilter` field, chosen by the compiler, so the plain
`CardCount` handler has none of them. The guards encode real card fixes
(`FINDINGS.md` NEG, AAR, Q153, …) — moving them is the bulk of the work and
must be gated by the differential oracle (§5.2).

**Lowering (§6.8 step 2)** adds nothing for this card — it already is a
primitive: `Compare(ge, Count(Cards(self, energy)), 11)`. The win is on
clauses where `unit`/`heart_source`/`aggregate`/`group_reference` combine.

### 6.11 Honest accounting: what the schema does and does not save

The semantics ("count the energy zone, compare ≥ 11") must be written in each
engine regardless. A schema does not remove that.

| Duplicated today | Schema + generated decoders | Lowering to primitives | One engine (C core + FFI, or Rust→C/GCC backend) |
|---|---|---|---|
| Decoder (`vm.c` ~150 KB hand-written) | **Removed** (generated) | — | Removed |
| String plumbing: alias pairs, `strcmp` chains, divergent spelling sets | **Removed** | — | Removed |
| Handler semantics (bulk of the ~3.1 MB C `ability/`) | **Unchanged** — still written twice | Shrinks only if N flag-combinations collapse to M ≪ N primitives | **Written once** |
| Parity bug class "C reads a field/value Rust renamed" | **Removed** (compile error) | — | Gone |

So the schema is mainly a **correctness and RAM** measure with a modest
code saving (decoder + string plumbing, an estimated small fraction of the
total — not measured). Only two things cut the *semantic* code written twice:

1. **Lowering**, and only to the extent the vocabulary really is
   combinatorial — unmeasured; would need a census of flag combinations per
   handler before committing.
2. **Not having two engines.** Options to evaluate before accepting permanent
   duplication:
   - C core, with the Rust tests/benches/ML driving it over FFI (§3).
   - Compile the Rust engine for the exotic targets instead of porting it:
     `rustc_codegen_gcc` (GCC backend — GCC covers SH-2/SH-4 and m68k, which
     LLVM does not) or `mrustc` (Rust → C, older language version). Neither
     covers 6502/65816/Z80, and maturity on these targets is unverified — a
     time-boxed spike, not a plan.

---

## 7. Progress 2026-12-23 (later same day)

What changed since §4 was written:

- **§5.5 hygiene — done for `engine_c_wip/`.** Removed 1 329 stray
  `.ccwrap_*.o` wrapper objects, 25 debug `.exe` probes, `.orig` backups and
  sweep logs from the workspace root. `tools/ccwrap` now writes its temp
  objects to `%TEMP%`; test binaries and the shared engine image live in
  `/tmp/rb_test_cache` (never the OneDrive-synced tree).
- **Test sweep — tiered and ~4-5x faster.** `tools/run_all_parallel.sh` now
  builds the engine once as `rabuka.dll` + import lib, caches test binaries
  across engine edits, uses a rolling 6-worker pool and bash builtins instead
  of Cygwin forks. Tiers (see `engine_c_wip/TESTING.md`): default gate = 232
  suites (no soak, `coverage_gate` last) ≈ 1 m 40 s; `--all` adds the two
  full-match soak suites; `--only-soak` / `--only <pat>` for targeted runs.
- **Parity state.** All 234 suites green in the gate run (232 PASSED, 0 RED;
  soak suites green separately). The five long-standing reds (Ginko ×3,
  jidou life/state) were fixed by translating Rust's target-seat move
  resolution, batch clearing after each resolved ability, and the state-change
  dispatch prefilter. One intermittent under parallel load remains:
  `parity_search_reorder` vacuity control (passes 5/5 standalone) — treat as a
  nondeterminism bug to reproduce.
- **RAM.** `sizeof(GameState)` **860 728 B** host (pin), down from 1 111 192 B
  at the start of the audit: ledger ring and rule log heap-on-demand, F3-F8
  field shrinkers, queue depth 16 -> 12, and the dead per-entry
  `RbChoice pending_choice` copy removed (-43 584 B; `RbQueueEntry` 4 448 ->
  816 B). Compile-time knobs: `-DRB_COMPACT_STATE` (60 x 128 rule log) and
  `-DRB_FREED_EFFECT_RING=N` (0 = no ledger). See
  `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md` addenda 2-3. Profile knobs are
  exercised end-to-end by `engine_c_wip/tools/profile_smoke.sh` (temp-tree
  compact build; `harness_self`, `parity_char2`, `parity_small_clusters`
  pass). Remaining C work is tracked in the latest bullet below and in
  `engine_c_wip/LOWRAM_PROFILE.md`.
- **RAM (C) continued.** `sizeof(GameState)` is now **57 208 B** host, down
  from 1 111 192 B at the start of the audit (**-94.9%**). The latest steps are
  `Ability` 120 -> 64 B, capacities sized from measured `[MEM_PEAK]`
  high-water marks (`RB_MEM_STATS=1` over the full gate + soak): temp effects
  32, invalidations 16, gained-ability slots 16 x 4, activated-card list 64,
  one member-contribution seat per snapshot (`RbLiveSnapshot` 688 -> 544), and
  the shared zone bound `RB_MAX_ZONE` 512 -> 128 (largest measured bag: 55,
  deck starts at 60; `RbBag` 1 028 -> 260), the sparse modifier tables at 64
  slots (peak 6/12) and the modifier trace ring at 32 (peak 14), plus splitting
  the cold per-live detail out of the snapshot ring (member-contribution mirror
  to one per-seat buffer; need-heart entries to a first-occurrence union, since
  the restore deduped them anyway). `RbLiveSnapshot` 544 -> 130 B. An earlier
  `RB_MAX_ZONE=128` crash in `parity_reveal_extra` was a stack escape in
  `look.c` (`sel_override` parked into `resume_eff`), fixed by making the
  override persistent; the broader `resume_eff` ownership cleanup is separate
  work.
  `snapshots` is no longer a fixed ring: it is a heap-grown vector like
  Rust's `Vec` (start 16, doubling; `RB_SNAPSHOT_CAP_MAX` bounds it in a
  profile), so history is not dropped. `prohibition[64]` measured FULL but
  only 3 DISTINCT strings, so appends now dedupe
  (`rb_prohibition_add`/`rb_prohibition_effect_add`) and both tables are
  `[16][64]`: `GameState` 63 352 -> 57 208 B. See
  `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md` addendum 4.
- **Still open from §5, split by engine:**
  - **Rust:** 5.1 (schema/IR as the source of truth), 5.2 (**v1 running**:
    contract `docs/PARITY_HARNESS_DESIGN.md`, differ
    `tools/parity_harness.py`, dump modes `engine/src/bin/parity_dump.rs` and
    `engine_c_wip/tools/parity_dump.c`; first cross-engine script diffed 8
    records identical. Remaining: script corpus + CI gate), 5.3 (split the
    monocrate into a workspace), 5.4 (target matrix decision), 5.7 (mechanize
    the prose rules).
  - **C:** snapshot storage redesign, `RbMods` field-level diet, bag /
    zone-entry capacity measured against `RB_MAX_ZONE`, compact-state profile
    coverage. The host C gate is 234/234 green after the RAM changes.
  - **Process:** 5.6 (one worktree per agent) is still not enforced.
