# Rust oracle simplification

Rust (`engine/`) is the behavioural oracle for the C port (`engine_c_wip/`). Every
piece of accidental complexity in Rust is either copied into C or reappears as a
trace divergence, so simplifying Rust is a first-class part of finishing the port,
not a side quest.

## Purpose

Make the oracle **small, explicit and mechanical to mirror**:

- one canonical implementation per subsystem (no parallel legacy wrappers or
  preserved per-caller accidents);
- one request/result type per operation (no 20-field structs / profile enums where
  a direct shape suffices);
- parser-owned typed fields instead of loose strings and re-derived shapes;
- no dead API, dead variants, dead fallbacks or compatibility shims;
- comments state the rule and the Rust source location, not history.

The oracle stays an oracle: **behaviour is preserved**. Simplification is carried
by the full Rust gate, not by weakening tests.

## Rules

1. **Gate every Rust change with the full unfiltered suite** from `engine/`:
   ```
   CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests
   ```
   Never `cargo check` / `cargo build`. Record the pass count before/after
   (currently 6,531 passed / 0 failed).
2. **Behaviour-preserving by default.** Deliberate behaviour changes (bug fixes)
   are a separate commit that also regenerates the trace corpus and updates the
   C port; never weaken/delete/skip a test to make a refactor pass.
3. **Delete, don't keep.** This repository is self-contained: an API with zero
   callers is removed, a variant with zero producers/consumers is removed.
4. **One subsystem, one resolver.** Prefer one function with explicit data
   (`PerUnitRequest`, `CountSource`, `GainCountRequest`) over several wrappers
   that each re-implement the same tally with slightly different arguments.
5. **Parser owns printed-text interpretation.** If the engine is re-deriving a
   rule from field shapes or text, move that extraction into the parser and emit
   a typed field.
6. **Record what changed and why** in the commit, and keep this file current.
7. **Port the simplified shape to C once**, then delete C's duplicate/approximate
   implementations of the same subsystem rather than patching each copy.

## What is already simplified (do not redo)

- **Per-unit subsystem (`ability/util/per_unit.rs`):** dead `_with_mods`
  wrappers and `PerUnitRequest.mods` threading removed (tally always counts
  printed cost); helpers made private and moved to `util/per_unit.rs`
  (`per_unit_base`, `capped_units`, `per_unit_source_cards`, `PerUnitFilter`);
  re-export surface trimmed to `resolve_per_unit_count` plus crate-internal
  request/profile types.
- **Per-unit request collapse (Track E, `826cba37`):** the profile indirection
  (`PerUnitArm`, `PerUnitOverride`, `EffectiveTypeMode`, `PerUnitProfile`
  tables, 20-field `GainCountRequest`) is replaced by one typed enum
  `PerUnitCountRequest<'a>` with three variants (`GainPerUnitRequest` in
  `resource.rs`, `ConstantPerUnitRequest` in `hearts.rs`, `DrawPerUnitRequest`
  in `deck.rs`) and three explicit resolvers with branch precedence written
  directly in source.
- **Surplus snapshot selection:** `score.rs`, `condition/card_count.rs` and
  `resource.rs` read the newest performance snapshot for the player in the
  current turn; C `per_unit.c` / `condition.c` / `misc.c` match. Traces were
  regenerated for this deliberate behaviour fix.
- **Single operator spelling decoder (`3abde6d6`):** `compare_with_operator`
  now delegates the five canonical `Operator` relations to
  `core/card/condition.rs::parse_operator` (its `json_path_test` cfg gate
  removed), leaving only the three spellings with no `Operator` variant
  (`"!="`, `"exact"`, `"any"`) in `utility.rs`. C's generated
  `rb_compare_op_from_str` reads canonical spellings from `parse_operator`
  plus those three extras. Full Rust gate **6,531 passed / 0 failed**;
  generated C header byte-identical; full parity unchanged at the time
  (see [C_PORT_MASTER_PLAN.md §2](C_PORT_MASTER_PLAN.md) for the current baseline).
- Full Rust gate: **6,531 passed / 0 failed**.

### Follow-ups (P4 in master plan) — **ALL LANDED**

Both P4 follow-ups are done; see the R7 / R9 rows in
[C_PORT_MASTER_PLAN.md §3](C_PORT_MASTER_PLAN.md):

- Parser-emitted typed per-unit descriptor: `PerUnitMode` +
  `ConditionRoute` are stamped at extraction and both engines dispatch on
  them fail-closed; C additionally projects one `RbPerUnitDesc`
  (`per_unit_type`, `location`, `per_unit_source`, `per_unit_mode`,
  `per_unit_heart_colors`) instead of re-deriving strings at each
  evaluation.
- `energy.rs` under-member→energy / empty_area special-case shapes moved to
  canonical parser output (`parser_energy.py` stamps
  `energy_place_shape`; Rust `EnergyPlaceShape` and C
  `rb_energy_place_shape_from_str` dispatch on it, fail closed), and the
  legacy trigger position scan was resolved in favour of typed
  `Ability.keywords` gates.
- No other Rust simplification follow-ups are currently open: the per-unit
  request collapse (Track E), newest-snapshot surplus fix, and per-unit helper
  cleanup are landed and gated at 6,531/0.
