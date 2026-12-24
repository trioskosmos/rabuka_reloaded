# Engine strategy: Rust vs C, and the big-picture plan

Written 2026-12-23. **ROLE (updated 2026-12-24): rationale and IR worked-example
annex.** The single canonical ordered path for the C port (low-RAM debug feature
gating, trace-replay parity, and full conversion considerations) now lives in
**[C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md)**. §8 below is kept as a dated
progress log — where its work order differs from `C_PORT_MASTER_PLAN.md`, the
master plan wins (notably: C test-harness verdict/`EXPECTED_GAP` remediation is
deferred per owner decision; low-RAM feature gating is now a first-class track).
§1–§6 remain the reasoning behind Rust-vs-C roles and §6.9–§6.11 the worked IR
example referenced by the master plan.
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
2. **The test suite is Rust.** ~6,500 behavioural tests (6,529 at `2f0c49ad`), the soft-guard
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
*Revised in §8.3* after 5.2 v1 and 5.5 landed: 5.6 → 5.2 grown into live and
choices → whole-image RAM measurement + 5.4 → 5.1 → 5.7/5.3.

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
- **RAM (C) continued.** `sizeof(GameState)` is now **48 696 B** host, down
  from 1 111 192 B at the start of the audit (**-95.6%**). The latest steps are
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
- **Still open from §5, split by engine** (snapshot of mid-day; superseded by
  §8 — the snapshot redesign and the bag measurement below are DONE):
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

---

## 8. Judgement and consolidated work order (2026-12-23, HEAD `2f0c49ad`)

> **Historical snapshot (superseded as work order on 2026-12-24):** the current
> order is `docs/C_PORT_MASTER_PLAN.md` Part 7. This section records the 2026-12-23
> handover order and subsequent progress notes.

This section replaces the scattered "remaining" lists in §5, §7,
`engine_c_wip/LOWRAM_PROFILE.md` and the RAM audit's ROI lists. Those documents
keep the evidence; at the time of writing **this was the order**.

### 8.1 Where things stand

| Area | State at `2f0c49ad` | Source |
|---|---|---|
| Rust rules engine | `cargo test --tests -j 1`: 11 binaries, 6 529 passed, 0 failed. `FINDINGS.md` OPEN table holds only two hygiene rows (CLI-EXIT1, CLIPPY) | handover run, `docs/FINDINGS.md` |
| C port | `bash tools/run_all_parallel.sh --all 6`: 234 PASSED, 0 RED, soak included | handover run |
| Rust↔C oracle | v1 works, but the corpus is **2 scripts** (`01_ceremony_pass`, `02_two_plays`): ceremony + member plays, no choices, no live, no score. Whitelist has zones/phase/turn only. CI workflow `parity-tests.yml` exists, **never run** | `tools/parity/`, `PARITY_HARNESS_DESIGN.md` |
| C `GameState` | **48 696 B** host (−95.6% from 1 111 192) | pin `engine_c_wip/tests/test_harness_self.c` |
| C engine static RAM | **487 600 B `.bss`** in the host engine image — 10× `GameState`; half of it debug probe tables (§8.2 b) | measured this session, `RAM_AUDIT_2026-12-23.md` addendum 5 |
| C runtime heap | **unmeasured** (decoded abilities, `g_ident` lazy blocks, snapshot vector, rule log) | — |
| Working tree | **not clean**: branch `feat/3ds-ui-motion`, ~406 tracked files modified (≈29k+/19k− lines: bots, solver, web server, 3DS UI, parser, `cards.json`, C profile smoke) plus ~500 untracked. The gate numbers above are for HEAD, not for what is on disk | `git status`, `git diff --stat HEAD` |

### 8.2 Judgement — this is a card game

What the product needs, in order: **(1)** every card does what it prints,
**(2)** both engines agree on who wins, **(3)** it runs on the devices people
play on, **(4)** a bot worth playing against. RAM for exotic consoles is in
service of (3); it is not a goal on its own.

a. **Rules correctness is in good shape; the link between the engines is
   the weak point.** Rust is green and its defect ledger is empty of gameplay
   rows. But the differential oracle only sees the ceremony and two member
   plays. A card game is decided at the live: hearts, blades, yell, score,
   success-live count, winner — none of that is diffed. Every remaining C
   RAM redesign (`RbChoice`/`RbQueueEntry` layout, typed prohibitions) lives in
   the choice/queue code, which is exactly the code with the worst bug history
   (`PORT_STATUS.md`: continuation loss, `resume_eff` aliasing). Those changes
   must not run ahead of an oracle that can see them.

b. **`GameState` is no longer where the RAM is.** Measured on the gate's
   engine image (`/tmp/rb_test_cache/rabuka.dll`, x86-64): `.bss` 487 600 B.
   Largest objects:

   | symbol | bytes | what | lever |
   |---|---:|---|---|
   | `g_probe_dropped` | 196 608 | decode-audit probe `[4096][48]` (`vm.c:688`) | already a knob (`RB_PROBE_DROPPED_CAP`); audit-only |
   | `g_probe_keys` | 49 152 | decode-audit probe `[1024][48]` | same (`RB_PROBE_KEYS_CAP`) |
   | `g_pair_index` | 39 360 | card→ability pair index, built + `qsort`ed at load (`card.c:217`) | generate pre-sorted → ROM |
   | `g_ident` | 32 768 | `char*[4096]` (16 KB on 32-bit) + lazy heap blocks | heap side unmeasured |
   | `rb_rules_states` | 27 712 | 4-slot per-`GameState` side table (`rules.c:121`) | a one-match device needs 1 slot |
   | `s_score_current`, `g_flat_failed`, `g_card_alias_plus_one`, `g_decode_fallback_abilities` | 4 × 16 384 | `int`/`uint32` per card id | int16 / bitset where exact; fallback table mirrors Rust (F10) |
   | `s_opp_cause_fired` | 12 288 | opponent-trigger dedupe ring | behaviour-bearing (F13) |

   The probes alone (245 760 B) are 5× the whole `GameState`. The handover's
   next GameState targets are worth ~2–3 KB each, in the riskiest code. The
   static tables are worth ~300 KB, mostly behind profile `#ifndef`s that do
   not touch host behaviour. **Stop GameState surgery until a named target's
   link map says GameState is what does not fit.**

c. **Targets.** A card game needs one `GameState`, no frame-rate-bound
   simulation, and can stream its log. With the probes compiled out and the
   cheap table fixes, the 1–2 MB class (CD-i, PS1, Jaguar) is plausibly
   already reachable — but that is an inference until the whole image + heap
   is measured on a 32-bit build. Genesis (64 KB) is not a diet: `GameState`
   alone is 76% of the RAM before stack, tables or heap. It needs a different
   representation (ROM-resident tables, ordinals instead of strings per §6,
   no runtime decode bag) and should be a deliberate project, not the next
   constant.

d. **Process risk is real now, not theoretical.** The tree on disk is a
   large, unlanded mix of bot/UI/web/parser work on a feature branch. Any gate
   run here measures that mix, and any commit risks sweeping it in. §5.6 (one
   worktree per session) is the first thing to fix.

### 8.3 Ordered work list

Each item: what, why it is at this position, done-when.

1. **Land or isolate the uncommitted tree (§5.6).**
   Why first: every number in §8.1 is for HEAD; nothing built from this
   checkout is HEAD. Owner of the `feat/3ds-ui-motion` work decides: commit
   in reviewed slices through both gates, or stash/move to its own worktree.
   Done when `git status --short` lists only intentional untracked output and
   new engine work happens in its own worktree.

2. **First parity CI run, then make it required (§5.2).**
   Why: cheapest proof that the oracle works off this machine; no code risk.
   Done when `.github/workflows/parity-tests.yml` has one green Actions run
   and is a required check. Fold in the known intermittent
   (`parity_search_reorder` vacuity control under parallel load,
   `engine_c_wip/TESTING.md`): nondeterminism in a card game is a wrong
   winner, so reproduce and fix it here, not later.

3. **Grow the oracle into the parts that decide games.**
   Why before any further C redesign: (8.2 a). Steps, one at a time:
   - whitelist v2 in both dump modes: per-seat score, live results,
     success-live count, hearts/blades on stage, `winner` already present;
   - Rust mapping for `answer <index>` (C already has it);
   - scripts: one full turn through performance/live; then one per choice
     family (select card, stage position, payment, optional cost); then one
     auto-ability trigger chain;
   - every divergence becomes a test on the side that is wrong (Rust is the
     oracle).
   Done when the corpus covers a complete game turn with a live and each
   choice family, and CI gates on it.

   PROGRESS 2026-12-23 (oracle session, measured -- details in
   `docs/PARITY_HARNESS_DESIGN.md` §10):
   - Whitelist v2 landed in both dump modes; `answer`/`skip`/`set_live`/
     `confirm_live`/`skip_live` exist on both sides. The design doc's "C has
     `answer` already" was wrong; it was added to both.
   - `03_live_turn` drives a complete live turn. It exposed four C-vs-Rust
     divergences; three are fixed in C (live-set window stored `active` instead
     of `phase`; double live-zone refill draw; allocator skipped the
     total-bucket borrow when the live needs no heart00) and one is open
     (waitroom order after the live, proven against `scoring.rs:890-909`).
   - Choice families: `04_select_card`, `05_stage_position`,
     `06_optional_cost` and `07_payment` are identical on both engines and
     GATED in CI (alongside 01/02). `08_auto_chain` (a live-start auto chain
     answered with `answer`) is now gated too: it found `pass` while a choice
     is pending (FIXED: C now forwards the empty answer Rust rejects) and a
     zeroed snapshot for an empty live zone (FIXED: the snapshot carries the
     stage pool like Rust's build_snapshot). `06_optional_cost` found a real C bug --
     the hand-cost answer read the stale `queue.actor`, so the OPPONENT paid
     the optional cost and ran the gated look -- now fixed in `choice.c` by
     applying the documented `rb_resolve_master_id` fallback (prompt entry,
     else owner of the activating card) when no queue entry exists.
   - `03_live_turn` is now also identical and GATED: the waitroom-order
     divergence was fixed in `live.c` (failed lives move before the revealed
     drain, batch readers use the snapshot's lives), together with the failed
     live's score line. Item 3's done-when -- a complete live turn plus every
     choice family, gated in CI -- is met except the separate
     auto-ability-chain script.
   - Item 1 (land/isolate the tree) is done: `master` is clean at `c0b1d6c4`.
   - Item 2 measured: `parity-tests.yml` triggers only on `main`, but the repo
     branch is `master` -- fixed. The full C gate today is 232 PASSED / 2 RED
     (`parity_card_score`, `match_soak`), and BOTH fail identically at HEAD
     with the oracle changes reverted, so they are pre-existing, not
     regressions. `parity_card_score` did not reproduce standalone (50/51
     later runs green): a real flake, the same class as the recorded
     `parity_search_reorder` intermittent (250 concurrent runs of that suite
     were clean this session, so it was not reproduced either).
   - Item 2 CI iteration: the first-ever Actions run failed on two repo
     defects the never-run workflow had never exposed -- 12 web decks glued a
     card name onto the card number (`LL-PR-007-PRLOVELIVE!DAYS`), so the deck
     baking step exited 1; and the C parity dump loaded cards from `src/`
     only, while `src/*.bin` are gitignored generated blobs absent on a fresh
     checkout (it now falls back to `../cards/build` like every test suite).
     Both fixed; the CI-shaped local simulation (no `src/` blobs, only
     `../cards/build`) runs the dump cleanly.
   - Item 2 DONE for the run half: Actions run 51339172641 is GREEN (both
     corpus scripts diff identical on the windows-latest runner). Making it a
     REQUIRED check is a repo-settings decision that is deliberately not taken
     silently: master has no branch protection today, and requiring the check
     would gate/block the direct pushes to master this project actually uses.

4. **Measure the whole device RAM, not just `GameState`.**
   Why: it decides every RAM item below. Add a heap high-water to the
   existing `[MEM_PEAK]` hook (`rb_mem_note_peaks`, `RB_MEM_STATS=1`), rank
   `.bss`/`.data` with `nm -n` on the engine image (script used for §8.2 b),
   and repeat on one 32-bit build. Record in `RAM_AUDIT_2026-12-23.md`.
   Done when one table states `.data + .bss + heap peak + GameState + stack`
   for host and one 32-bit target.

5. **Target matrix (§5.4) — DECIDED 2026-12-23 (user).** Player-facing =
   3DS + web + GBA (Rust; the GBA build boots and plays). The C port exists
   for what Rust cannot reach, and its named stretch target is the **Sega
   Genesis (64 KB RAM, m68k)**: any target with less RAM than the GBA has no
   working Rust path, so it is C's job. Intermediate C targets (CD-i, PS1,
   Jaguar) are checkpoints on the way, not goals. See §8.5 for the budget.

6. **Cheap static RAM, console profile only.**
   Why here: ~300 KB for low blast radius, after measurement says where.
   Each change `#ifndef`-gated so the host build (and the parity corpus) is
   byte-identical; each profile gets its own pin + `tools/profile_smoke.sh`.
   - probes: `RB_PROBE_DROPPED_CAP` / `RB_PROBE_KEYS_CAP` = 0 in the profile
     (compile the audit path out) — −245 KB;
   - `g_pair_index`: emit pre-sorted from the generator as `const` → ROM —
     −39 KB RAM on every build;
   - per-card-id `int` tables to `int16_t` / bitset where the value range is
     proven (`s_score_current`, `g_flat_failed`, `g_card_alias_plus_one`);
   - `rb_rules_states` 4 → 1 slot in a single-match profile.
   Done when the profile's image `.bss` is re-measured and recorded.

7. **GameState redesigns — only if items 4–6 show GameState binds**, and only
   after item 3. In this order (benefit ÷ risk):
   - per-role bag split in `RbPlayer` (~2 KB, mechanical type change);
   - typed prohibition encoding (2–3 KB) — do it as the first §5.1 slice in
     *both* engines (closed enum instead of `strstr` text), not as a C-only
     trick;
   - `RbChoice` / `RbQueueEntry` field layout (queue depth 12 is measured
     FULL; only the entry layout can shrink) — needs the choice-family
     scripts from item 3;
   - trace-text pool: **do not build**; the profile knobs
     (`RB_MODS_TRACE_CAP`/`_TEXT`) already cover consoles, and a pool risks
     silent mis-attribution (audit, "RbMods trace-ring audit").
   Also here: the `look.c` `resume_eff` ownership cleanup (memory-safety
   debt, 61 references; needs the alias probe and the item-3 scripts).

8. **§5.1 typed IR, incrementally.** Start with the zone enum (§6.10), then
   prohibitions (item 7), then one condition family at a time behind the
   oracle. This is the long-term lever for *both* goals: it removes the
   string bug class in Rust and the runtime key/value bag (heap + `strcmp`)
   in C — which is the only route that makes the 64 KB class conceivable.

9. **Tooling and structure.**
   - §5.7 first (cheap): a capture wrapper for the `Start-Process` recipe, a
     guard that refuses `cargo check`/`cargo build`, the wrong-card detector
     as a CI check. These can be done any time an agent is idle.
   - §5.3 workspace split last: it touches all 22 bins and the ML/bot code
     that is currently uncommitted (item 1).

### 8.4 Rules that stay (from the handover, unchanged)

- Validation is `cargo test --tests -j 1` (page file is small) and the full C
  sweep `bash tools/run_all_parallel.sh --all 6`; never `cargo check/build`.
- Capacities change only from a measured peak with documented headroom; the
  size pin and the docs change in the same commit as the layout.
- Host defaults are frozen while the parity corpus is the oracle; console
  savings go behind profile macros with their own pin.
- Never weaken or `#[ignore]` a test to land a change; never truncate logs.

### 8.5 Genesis stretch target (decided 2026-12-23)

**Premise (user): a trading card game should not need much RAM.** That is
true of the *game*; today's RAM is spent on *engine machinery*. Floor-up
estimate of what a match actually has to remember (ESTIMATE, from the rules,
not measured):

| what | size |
|---|---:|
| card instances in a match: 2 × (60 main deck + 12 energy) = 144; zone + position per instance, ordered zones as index lists (`uint8_t` instance index) | ~300 B |
| per-instance state (orientation, moved/activated this turn, under-member link) | ~150 B |
| modifiers: only stage members (2 × 3) and lives carry them; small typed records | ~0.5 KB |
| trigger queue (12 measured FULL) × ~16 B typed entries + one open choice | ~0.5 KB |
| turn/phase/score/live bookkeeping, RNG | < 0.2 KB |
| **irreducible match state** | **~1.5–2 KB** |

Today `GameState` is 48 696 B and the engine's static `.bss` 487 600 B
(addendum 5). The gap has three root causes, and each one is a design
change, not a smaller constant:

1. **Global card-id indexing.** Per-card tables are sized
   `RB_MAX_CARD_IDS` = 4096 because ids are global (2 639 templates + a
   monotonic copy pool that reached 3 425, RAM audit F9). A match only ever
   holds 144 instances. **Match-local instance ids (`uint8_t`, ≤ 256)**
   collapse every 4096-wide table — in `GameState` and in the statics
   (`s_score_current`, `g_flat_failed`, `g_card_alias_plus_one`, `g_ident`,
   the moved/activated bitsets) — to 144 entries. Single largest lever.
2. **Strings in RAM.** Prohibition notes, trace labels, choice descriptions,
   `g_ident` blocks and the C condition representation (a runtime key/value
   bag of strings, §6.9) all hold text. On Genesis text lives in ROM and RAM
   holds ordinals/offsets — this is §5.1's closed vocabulary, so for C the
   typed IR stops being "long-term" and becomes the Genesis critical path.
3. **Runtime decode.** Abilities are decoded from bytecode into heap
   structures. On cartridge the card and ability tables must be read in place
   from ROM (`RB_ROM_STRINGS` already does this for strings), so decoded
   ability RAM goes to ~0 and the heap peak becomes the queue + choice only.

**Budget (64 KB total), first cut:**

| consumer | budget |
|---|---:|
| engine match state (`GameState` successor) | ≤ 8 KB |
| engine statics + heap peak | ≤ 8 KB |
| platform (SGDK/libc, VDP shadow, font, input, sound) — `genesis_lib.o` alone was 49 KB `.bss` on 2026-12-22 and needs its own diet | ≤ 32 KB |
| stack | ≤ 8 KB |
| headroom | ≥ 8 KB |

**How it slots into §8.3:** item 3 (oracle covering lives and choices) still
comes first — every Genesis change rewrites core data structures and needs
the differential check. Item 4 measures the 32-bit image *and* the Genesis
link map (m68k toolchain, as on 2026-12-22). Item 6's static-table work is
done by the match-local-id redesign rather than by int16 patches where the
two overlap. Item 7's GameState redesigns are re-scoped to "build the
match-local, ordinal-only state", and item 8 (typed IR) becomes a
prerequisite for C instead of an option. The host build keeps its current
layout behind the profile until the new representation passes the full C
gate and the parity corpus; then it becomes the only layout.
