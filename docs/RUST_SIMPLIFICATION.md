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

## Landed simplifications

### Per-unit subsystem (`ability/util/per_unit.rs`)

- Removed the uncalled public wrappers `resolve_per_unit_score_sum`,
  `resolve_per_unit_score_sum_with_mods` and `resolve_per_unit_count_with_mods`.
  The per-unit tally counts **printed** cost everywhere (Q298); `PerUnitRequest.mods`
  and the dead `matches_with_mods` / `count_filtered_with_mods` threading in that
  resolver are gone, collapsing the `_with_mods` duplicate body into
  `resolve_per_unit_count`.
- Made the internal helpers `calculate_per_unit_multiplier` and
  `resolve_discard_per_unit_count` private (they have no external callers) and
  trimmed the `util.rs` re-export surface to `resolve_per_unit_count` plus the
  crate-internal shared request/profile types.
- Moved the generic per-unit helpers out of the score/resolver effects into
  `ability/util/per_unit.rs`: `per_unit_base`, `capped_units`,
  `per_unit_source_cards` and `PerUnitFilter`. Required-heart-only
  `OriginalScoreFilter` now lives in `ability/effects/required_hearts.rs`.
- Removed a dead identity conversion (`map(|s| s)`) in `EffectiveTypeMode` and the
  leftover `let _ = card_db` in the raw-zone count arm; dropped the unused
  `_moved_cards` parameter from `GameState::moved_count_request`.

### Per-unit request collapse (Track E, `826cba37`)

- Removed the profile indirection layer: `PerUnitArm` (13 variants),
  `PerUnitOverride` (4 variants), `EffectiveTypeMode` (3 modes), `PerUnitProfile`
  + `GAIN_PROFILE` / `CONSTANT_PROFILE` / `DRAW_PROFILE`, the 20-field
  `GainCountRequest`, `eval_per_unit_arm` / `eval_per_unit_override` and the
  profile-driven `resolve_per_unit_matching_count` dispatcher.
- Replaced with one typed request enum `PerUnitCountRequest<'a>` with three
  variants carrying only the fields each caller supplies:
  `GainPerUnitRequest` (resource.rs), `ConstantPerUnitRequest` (hearts.rs),
  `DrawPerUnitRequest` (deck.rs), dispatched to three explicit resolvers whose
  branch precedence is written directly in source.
- Callers construct only their variant fields; `deck.rs`'s always-unused
  `placeholder_filter` / conditional `tracked_filter` plumbing removed and its
  discard filter built inside the discard branch. Debug log output unchanged.
- Full Rust gate: **6,531 passed / 0 failed**, before and after.

### Follow-ups (planned)

- Parser-emitted typed per-unit descriptor (`kind/source`, divisor, cap, colour
  filter, aggregate, host-drop) so both engines read one resolved shape instead
  of re-deriving it from `per_unit_type` / `location` / `per_unit_heart_colors`
  strings.
- Fix `surplus_heart_count_for` reading the *oldest* performance snapshot for the
  colour-filtered surplus count (tracked as C387 in `COMPLAINTS.md`); this is a
  deliberate behaviour change and needs trace regeneration plus the matching C
  change. **Landed:** `score.rs`, `condition/card_count.rs` and
  `resource.rs` now take the newest snapshot for the player in the current
  turn; the C `per_unit.c` / `condition.c` / `misc.c` readers match. Traces
  regenerated (5,999), Rust 6,531 passed / 0 failed.
- **Landed `826cba37` (Track E):** `GainCountRequest` + the per-unit profile
  tables were replaced by `PerUnitCountRequest` and explicit per-caller
  resolvers; the Rust gain path no longer encodes profile tables. The next step
  was C mirror simplification, now folded into
  [DIVERGENCE_BURNDOWN_PLAN.md](DIVERGENCE_BURNDOWN_PLAN.md) Wave 4 (per-unit /
  dynamic-count count resolution).
