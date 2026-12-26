# RAM reduction techniques: this repository and in general

> Note (2026-12-24): the ordered plan for C low-RAM work (compile-time debug feature
> gating like Rust's Cargo features, profiles, and Genesis representation changes)
> is now `docs/C_PORT_MASTER_PLAN.md` (Parts 1 and 5). This file is the general
> measurement/reduction methodology checklist.

Status: working notes, 2026-12-23. The repository-specific numbers are
MEASURED and their detail lives in `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md`,
`docs/archive/LOWRAM_PROFILE.md` and `docs/archive/ULTRA_LOW_RAM_LADDER.md`. The general
catalog is distilled engineering practice, not a claim of fresh web research:
use it as a checklist, then measure in the target tree.

Context: the C port's `sizeof(GameState)` went from **1 111 192 B to 76 648 B
(-93%)** in one audit, with the full 234-suite gate green at every step. That is
the worked example behind most of section 2.

---

## 1. The method (measure -> classify -> choose -> gate)

The order is the whole technique. Shrinking first and measuring later is how
RAM work turns into debugging.

### 1.1 Measure

| What | How | Where it lives here |
|---|---|---|
| Exact struct and field sizes | `sizeof` / `offsetof` in a throwaway TU compiled against the live header | `engine_c_wip/tools/ram_probe.c` |
| Per-field reference count | join field sizes with comment/string-blanked identifier counts over `src/`, `tests/`, `platforms/` | `tools/field_census.py` |
| Capacity high-water marks | counters at choke points, printed at process exit under an env flag | `rb_mem_note_peaks` / `[MEM_PEAK]`, `RB_MEM_STATS=1` |
| 32-bit ABI sizes | cross-compile the probe, read DWARF | `tools/ram_dwarf.py` (ARM) |
| Where `.bss`/`.data` actually go | `nm --size-sort`, `readelf -S`, ELF symbol ranking | `tools/ram_nm.sh`, `ram_elf_symbols.py` |
| Behaviour | the full test suite, never a subset | `tools/run_all_parallel.sh --all 6` |

Two rules that came out of this repo's incidents:

- **A log line is evidence only if all of it is visible.** Truncated captures
  made fields look absent. Redirect with `Start-Process` (or a file), then read
  the file.
- **Never name a culprit without a meter.** "OneDrive is slow" was wrong once;
  a per-process utilisation reading settled it.

### 1.2 Classify every byte

For each field ask, in this order:

1. **Dead?** 0 writers and 0 readers outside the declaration -> delete with a
   tombstone explaining why it must not come back.
2. **Duplicated?** The same value stored N times (per queue entry, per
   snapshot, per struct copy) -> keep one owner.
3. **Derived?** Recomputable from something already stored -> drop it or make
   it an accessor.
4. **Over-wide?** An `int` holding a card id, an orientation, a 0/1 flag ->
   the width of the domain (or the oracle's own type).
5. **Over-capacity?** A fixed array much larger than its measured peak ->
   lower it, with documented headroom. If it measures FULL, do **not** lower
   it: that is a design question, not a constant.
6. **Cold?** Only the newest entry (or only display/replay) is read ->
   split it out of the history ring.
7. **Externalizable?** Read-only data can live in ROM / a file / the bytecode
   blob instead of RAM.

The census is a locator, not a verdict: a 0 reference count can hide a macro, a
string name, or an access through a sub-object pointer. Every 0 is confirmed by
hand before deletion.

### 1.3 Gate

Every change runs the full suite. A shrink that changes behaviour is a bug, not
a tuning. When a test asserts on the representation, update the test to assert
the same property through the new accessor -- never weaken it.

---

## 2. What worked in this repository (measured)

### 2.1 Widths to the domain (or the oracle's type)

- `moved_this_turn`: `int[4096]` -> `uint8_t[4096]` (-12 288 B). Every writer
  stores 1, every reader tests `!= 0`.
- `cards_activated_this_turn`: `int` -> `int16_t`; later the list itself was
  sized from its measured peak (3) instead of `RB_MAX_CARD_IDS` (-8 064 B).
- `live_pre_score`: `int[2][4096]` -> sparse `int16_t` maps (-15 340 B).
- `Ability` flags: four `int` -> `int16_t` + three `uint8_t`; keyword array
  64 -> 16 on a vocabulary of 10 (Ability 120 -> 64 B, -14 672 B).

Lesson: the Rust oracle usually already names the right width (`i16`, `u8`,
`Option<u8>`). Mirror the oracle's type instead of inventing one.

### 2.2 Dense by id -> sparse by occupancy

`RbMods` keyed every modifier map by card id in dense arrays:
`[4096]` and `[4096][8]` per family, 594 648 B = 69% of `GameState`.
Open-addressed tables (`RbModMap`, `RbSparseI16`) hold only live entries:
**594 648 -> 28 160 B** at 128 slots, then 18 304 at 64 slots, once the
measured peak (6 and 12 entries) said 128 was 10x over.

Design notes that matter:

- Slot encoding `k1 = key + 1`, 0 = empty, so a zeroed struct is a valid empty
  table and `memset` initialisation keeps working.
- Backward-shift deletion, no tombstones, so probe chains do not degrade over
  a long match.
- A hard capacity that aborts loudly on overflow instead of silently dropping.
- Capacity chosen from a measured peak and a load factor (64 slots at 12
  entries = 19% load), not from "a big number".

### 2.2b Fixed capacity -> measured capacity

Every capacity constant must be a measured peak plus headroom:

| Array | Peak | Capacity chosen |
|---|---:|---:|
| `snapshots` | 64 | **64 (kept: FULL)** |
| `prohibition` | 64 | **64 (kept: FULL)** |
| `temp_effects` | 14 | 32 |
| `mod_trace` | 14 | 32 |
| `gained_card_*` | 2 slots / 2 per | 8 x 4 |
| `RbQueueEntry.n_sel_cards` | 2 | 16 |
| `RB_MAX_ZONE` bags | 55 (deck starts 60) | 128 |
| `RB_MAX_CARD_IDS` | 3425 used | 4096 (kept: 84% used) |

The two FULL arrays were the point of the exercise: they prove the method is
not just "halve everything". `snapshots` stays a recorded parity risk because
Rust's `Vec` is unbounded while the C ring drops the newest push.

### 2.3 Remove duplicated storage

- `RbQueueEntry.pending_choice`: a full `RbChoice` copy in each of 12 queue
  entries, 0 writers / 0 readers -> deleted (-43 584 B).
- `RbAbilityQueue.pending_reprompt_choice`: 0W/0R -> deleted.
- `RbLiveSnapshot.member_contributions[2][...]`: one seat was unreachable
  (every access indexed by the snapshot's own performer) -> one seat, then the
  historical copies were dropped entirely because nothing read them
  (RbLiveSnapshot 688 -> 130 B over the audit).

Lesson: a mirror struct copied "to be faithful" is often faithful to the shape
and not to the data flow. Follow the accesses, not the declaration.

### 2.4 Bitsets and bit-packing

- `seen[4096][8]` dedupe -> one bit per colour (-28 672 B).
- `state_change_from/to`: `int8_t[4096]` each, values 0/1 ->
  1 bit per card each (-7 168 B).
- `RbMods.orientation`: values 0/1/2 -> 2 bits (-3 072 B).
- `delayed_cannot_active`: remaining turns (production always 1) -> 2 bits
  (-3 072 B).

The pattern: keep the named field but replace the storage behind accessors,
and update every access site (including tests) in the same commit.

### 2.5 Cold detail out of history rings

The 64-entry snapshot ring stored per-live detail that the readers either
replayed with a dedupe or never read:

- need-heart entries: the restore deduped by `(card_id, colour)` across all
  snapshots, so a single first-occurrence union on `GameState` is equivalent
  (and no longer loses entries when the ring wraps).
- member contributions: no consumer of the historical copies.

Ring entry 544 -> 130 B; the ring 34 816 -> 8 320 B.

### 2.6 One shared bound, not many

`RB_MAX_ZONE` sizes bags, choice candidate slots and reveal pools, and every
guard uses the same constant. Lowering it once (512 -> 128) shrank all of them
consistently, instead of a second constant that guards could get wrong.
`RB_MAX_ZONE` is also the cautionary tale: the first attempt at 128 crashed,
and the cause was a **stack escape** (`sel_override` parked into
`resume_eff`), not capacity. Fix the bug, then lower the constant.

### 2.7 Heap-on-demand and profile knobs

- Diagnostic-only storage is allocated on first use, not statically:
  the 1.5 MB freed-effect ledger ring and the 128 KB rule log.
- Compile-time knobs let a console profile trade features for RAM without
  touching the host defaults: `RB_COMPACT_STATE`, `RB_FREED_EFFECT_RING`,
  `RB_MODMAP_BITS`, `RB_SI16_BITS`, `RB_PROBE_*_CAP`, and the capacity
  constants are `#ifndef`-guarded.
- The profile is verified by `tools/profile_smoke.sh`, not assumed.

### 2.8 ROM / external data

Card data and ability bytecode already live in ROM on cartridge targets
(`RB_ROM_STRINGS`, `cards.bin`, `abilities_strings.bin`), so they do not
compete with the match state for RAM. Keep that boundary when adding data.

---

## 3. General technique catalog

Grouped by what you are willing to change.

### 3.1 Representation (local, low risk)

- **Smallest sufficient integer**: `uint8_t` for counts, `int16_t` for card
  ids, `uint8_t` enums. Check every address-taken site first (`int *` outlives
  the type change).
- **Bit fields / manual bit-packing**: 1 bit for booleans, 2 bits for 0..2
  enums, nibbles for small counters. Prefer explicit shift/mask accessors over
  C bitfields (layout is compiler-defined).
- **Bitset for membership**: `uint8_t set[(N + 7) / 8]`, test/set/clear
  helpers. Also bitset + popcount for counting, bitset + rank for order
  statistics.
- **Tagged union**: one `uint8_t tag` + a union of the variant payloads,
  instead of every variant's fields side by side.
- **Fixed-point instead of float** where the domain allows, and `int16_t`
  where the range is bounded.
- **Pack parallel arrays**: `(card_id, colour)` fits one 15-bit int when
  `card_id < 4096` and `colour < 8`.
- **Reorder struct fields** by alignment (largest first) to remove padding;
  measure before/after, padding can be 10-20% of a struct.

### 3.2 Layout (medium risk, big wins)

- **Array of structs -> struct of arrays** for fields traversed independently
  (SoA), keeping an index array for identity.
- **Hot/cold splitting**: the fields read every action stay in the hot struct;
  display, history and diagnostics go to a side structure or a ring.
- **Index instead of pointer**: 16-bit card/slot indices instead of 8-byte
  pointers. On 32-bit targets this halves link-heavy structures; on 64-bit it
  is even better. Keep one resolver table.
- **Small inline + spill** (`SmallVec`): a small fixed array plus a pointer for
  the rare overflow. Rust's `SmallVec<[i16; 8]>` is the model; in C, an inline
  array plus a heap pointer and a count.
- **Ring buffer for history**: overwrite oldest instead of dropping newest;
  make the reader order-aware.
- **Arena / region allocator**: allocate a whole match phase or effect tree
  from one block, free it at once; no per-object headers, no fragmentation.
- **Object pool / slab**: fixed-size blocks for same-sized objects (effects,
  choices), free list inside the pool.

### 3.3 Data structures (algorithmic)

- **Open addressing** (linear/quadratic/robin hood) for small maps: no
  per-node pointers, cache friendly, easy to make allocation-free.
- **Sorted array + binary search** when the map is small and read-mostly.
- **Sparse set** (`dense[] + sparse[]`) for id-keyed sets with iteration:
  O(1) insert/remove/lookup, dense iteration, memory proportional to
  occupancy.
- **Interning**: store each distinct string once, refer by `uint16_t` id.
- **Delta encoding**: store sorted ids as differences (varint / 8-bit when the
  gap is bounded).
- **Two-level / bucketed tables** when the key space is huge but clustered.
- **Copy-on-write** for state that is cloned speculatively (search, rollouts):
  share immutable substructure, clone only on write.
- **Persistent/undo log** instead of copying the whole state for each search
  node: record the inverse operations, roll back.

### 3.4 Data (what is stored at all)

- **Do not store what can be derived.** Replace a cached total with an
  accessor if it is not hot; if it is hot, store the delta and recompute.
- **Do not store history nobody reads.** A ring that is "for display" belongs
  in the display layer or on disk, not in the match state.
- **Normalize strings to ids** at the boundary; the engine should hold ids.
- **Bytecode / compressed tables** for read-only data; decompress one record
  at a time instead of inflating the whole table.
- **Log/record for replay** rather than keeping every intermediate state.
- **Snapshot only what is needed to resume**, not the whole world: a choice
  needs its prompt and the parked continuation, not a copy of every queue
  entry's state.

### 3.5 Platform / build (for the absurd targets)

- Linker script placement: hot state in fast/on-chip RAM, cold data in slower
  memory, read-only data in ROM (`-fdata-sections`, `-ffunction-sections`,
  `--gc-sections`).
- **Overlays / banking**: more code/data than address space, page it in.
- **XIP (execute in place)** from ROM, DMA for asset loads.
- `-Os`, LTO, no exceptions/RTTI, `--gc-sections`, `-fno-stack-protector` only
  where the platform has no guard and you accept it.
- Static allocation over `malloc` on consoles with no OS; if you must
  allocate, use pools with a hard budget and no fragmentation.
- Stack budgeting: pin the worst-case frame and prove it against the linker
  stack size (this repo does that in `test_harness_self.c` section A).
- Profile builds: `-DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=0` etc., and run
  the smoke tests against that build, not the host build.

### 3.6 Measurement tooling

- `sizeof`/`offsetof` probe per struct, compiled for the target ABI.
- `nm --size-sort`, `readelf -S`, linker map file for `.bss`/`.data` ranking.
- Peak counters for every fixed array (occupancy, not just final state).
- Heap profilers: Valgrind Massif, heaptrack, ASan/UBSan, MSan; on Windows,
  Application Verifier / PageHeap for overruns, and a VEH handler with
  `CaptureStackBackTrace` when there is no debugger (used here to catch the
  stack escape).
- Compile-time asserts (`_Static_assert(sizeof(X) == N)`) and an exact-size
  pin test so an accidental append fails CI on purpose.
- Coverage inventory so a "small" change cannot silently skip a family.

---

## 4. Decision tree for a big field

```
field is big
├─ 0 writers and 0 readers?           -> delete + tombstone
├─ same data stored elsewhere?       -> keep one owner
├─ derivable cheaply?                -> accessor / recompute
├─ value domain small?               -> narrow type / bit-pack
├─ keyed by id but sparse?            -> open-addressed map / sparse set
├─ fixed cap >> measured peak?       -> lower cap, document headroom
├─ measured at cap?                 -> redesign (ring policy, stream, heap)
├─ only history/display reads it?     -> split cold, or move out of state
├─ read-only?                        -> ROM / external data
└─ still big?                        -> change representation:
                                       SoA, indices, arena, streaming,
                                       or bank/overlay on the target
```

---

## 5. Failure modes to avoid

- **Stale build inputs.** A header edit with a cached shared library or cached
  test binaries gives layout-mismatch crashes that look like engine bugs. In
  this repo: wipe the test cache after header changes, and remember
  `run_one_suite.sh` reuses an existing `rabuka.dll`.
- **Guarding with the wrong constant.** If the array shrinks but the guard
  still compares against the old bound, you get an overflow instead of a
  truncation.
- **Address-taken narrow fields.** `int8_t turns` passed as `int *` to an
  API compiles only until someone changes the type.
- **Alignment eating the win.** Removing 7 bytes from a struct can save 0.
  Re-run the probe after every change.
- **Half-converted ownership.** Turning one alias into an owning copy while
  another slot still aliases it can turn a leak into a use-after-free. Convert
  the whole ownership set in one pass, and keep an alias probe as the gate.
- **Silent truncation.** Lowering a cap that a producer fills without a guard
  is a behaviour change. Every push site must check the same constant.
- **Weakening tests to make a shrink pass.** If a test asserts on the
  representation, port it to the accessor and assert the same property.
- **Shrinking a measured-FULL array.** That is where the redesign starts, not
  the constant.

---

## 6. Where this repo stands

- Host `GameState`: **76 648 B** (from 1 111 192 B), gate 234/234 green.
- Largest remaining: `RbMods` ~12 KB, `RbAbilityQueue` ~13 KB,
  `RbPlayer[2]` ~5.8 KB, snapshot ring ~8 KB, prohibition ~8 KB.
- Measured FULL and left alone: `snapshots[64]`, `prohibition[64]`,
  `trigger_appeared_cards[16]`.
- Profile work still open: compact-state census beyond the fields already
  split, wider profile smoke coverage, and the Dreamcast/Genesis budgets
  (`LOWRAM_PROFILE.md` section 5: 64 KB Genesis is not reachable by dieting
  this design).
