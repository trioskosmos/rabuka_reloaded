# C Port Master Plan

Canonical plan for the C engine (`engine_c_wip/`).

- **Phase 1 (ACTIVE) — Big Translation-Spine Refactors (§2 R0–R7):** make C a faithful, low-friction 1:1 translation of Rust's engine so implementing what a card says is a mechanical port of Rust's branch logic, not an exercise in decoding C's string bags and side-channels. This is also the parity burn-down plan.
- **Phase 2 (DEFERRED until Phase 1 lands) — RAM / `.text` compression (§6):** compress a *correct* engine onto Genesis 64 KB / Amiga / CD-i using the GBA blueprint.

Cross-references: [NEXT_WORK_HANDOFF.md](NEXT_WORK_HANDOFF.md) (gates & environment rules), `COMPLAINTS.md` C388–C395 (audit ledger), [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) (trace oracle contract).

---

## 1. Baseline, Priority & the Translation Test

**Measured baseline (2026-12-26, after `5f967862` single-runner convergence):**
- Trace-v2 (5,999 traces): `4,662 PASS / 332 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`, `actions_ok=29,563` / `actions_fail=570`, `resyncs=1,363`, 0 crashes. (`--no-flat-isa` is metric- and trace-identical; see R0.)
- C host gate: `60 PASSED, 0 RED` (`bash tools/run_all_parallel.sh 4` in devkitPro MSYS2).
- Rust oracle: `cargo test --tests` (last full runs `6,529`–`6,532 passed, 0 failed`).
- `sizeof(GameState)` is a **soft ceiling of 131,072 B** (`tests/test_harness_self.c`), currently ~49.5 KB. Spend budget on real per-entry resolver state freely.

**Why C diverges even though every action exists:** all 51 corpus action kinds have C arms and 79–98% family pass rates (`NEXT_WORK_HANDOFF.md` T2). Divergences concentrate in **choice/prompt lifecycle (53% of divergences), sequential/compound cross-step state, and shared filter/condition/movement primitives**. Root cause: Rust stores each fact **once, in a typed field or enum, on a lifetime-scoped struct**. C re-encoded those facts as `char *` wire strings, CSV `extra_v[]` bags, ~20 `queue.resume_*` scratch fields, a stack-local resolver that gets `memset` per call, and overloaded `target` strings — then patched the seams per card.

**The Translation Test (litmus test for every refactor below):**
> Given a Rust function and its inputs, can you write its C twin with the **same field accesses and the same `if`/`match` order**, without:
> (a) parsing or formatting a string (`atoi`, `strtok`, `snprintf("%d")`, `strstr(target, ...)`),
> (b) linear-searching `extra_k`/`fields` for a key name,
> (c) reading or writing a global/`GameState` side-slot to guess what an earlier step did, or
> (d) deciding which of 2–4 duplicate entry points is "the real one"?
> If any answer is no, the shared primitive is not ported yet.

**Owner priority override (2026-12-26):** correctness and shared-spine fidelity first; Phase 2 RAM compression is deferred. Trace is the **regression referee, not the architecture selector** — do not reject a refactor because it converts `PARTIAL` → `DIVERGED` or leaves `PASS` flat on day one, and do not pick a design because it adds 5 `PASS` via a reconstruction hack. Measure `actions_ok`, `actions_fail`, and C host gate alongside `PASS`.

**Anti-goals (never re-propose):**
- No greenfield rewrite of working leaf handlers (`draw`, `score`, etc.) — strangler migration behind shared seams, deleting the old path once grep-verified at zero callers.
- No piecemeal `flat_isa` lowering (20 abilities at a time); no Rust-on-Saturn (`wasm2c`); no C test-harness meta-gate churn.
- No M5 `SYNC` queue import *to chase PASS*. (After R3–R5, queue+prompt+resolver state *are* serializable values if imported later to convert `PARTIAL` into real verified execution; expect initial `PARTIAL`→`DIVERGED` conversions and judge by `actions_ok`.)
- No `step_results` / `ValueRef` / `RbStepState` wiring and no per-card string heuristics in place of Rust's shared helper (§4 liveness ledger).

---

## 2. Seven Big Refactors (R0–R7)

**Execution order:** `R0 → R1 (incl. filter primitive) → R2 (conditions) → R3 (per-entry resolver) → R4 (choice + ChoiceResult) → R5 (execute_effect + sequential/pause pipeline) → R6 (move/zone primitive) → R7 (file split & corpse cleanup)`.
- R2 can run immediately after R1 (parallel with R3 if separate threads; keep single-thread on `choice.c`/`rabuka.h` to avoid rebase churn).
- R6 depends only on R1's `RbCardFilter`; it can run after R2 if M2/M4 movement clusters are the focus.
- Each refactor lands in **2–5 small commits**, green on §5 gates at every commit. Old fields are deleted **only** after grep proves zero writers/readers (mark tombstones in `rabuka.h` so nobody re-adds them).

### R0 — One engine on host (`AST` only) + one ability-id check — **LANDED** (2026-12-26)
- Host `Makefile` `CFLAGS` now defaults to `-DRB_NO_FLAT_ISA` (`make WITH_FLAT_ISA=1` or explicit `CFLAGS=` opts out); `.o` rules depend on `Makefile` so flag edits rebuild objects. Host default sweep on `traces_20261226_abil` matches baseline exactly (`4,662 PASS / 332 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`, `actions_ok=29,563`, `actions_fail=570`, `resyncs=1,363`), C gate `60 PASSED, 0 RED`, `regen-check` green, `nm -u` shows zero `rb_flat_isa_run` refs. `trace_replay.c` `fire_idx`/`activate_idx` cross-check printed vs `RB_GAINED_ABILITY_INDEX_BASE` (10,000) namespaces on stderr (verified the lone `ab_idx=10000` trace hit was a legitimate gained slot 0).
- **C confusion today:** host runs `rb_flat_isa_run()` first and falls back to AST (`src/core/game_state_abilities.c`), so host C tests/parity exercise a dispatch mix no console ships (all consoles define `CDI_DISC_DATA`/`RB_ROM_STRINGS`/`RB_NO_FLAT_ISA`). T0 already proved AST-only is metric- and per-trace-identical across all 5,999 traces. Ability identity spans 5 namespaces (`unique_abilities` index, `card_no`+`ability_index`, `rust_id`+`aidx`, `global_aidx`, `RB_GAINED_ABILITY_INDEX_BASE`; `COMPLAINTS.md` C392).
- **Change:**
  1. Compile host library, C test suites, and `trace_replay` with `-DRB_NO_FLAT_ISA` by default (`Makefile` default flag; keep `--with-flat-isa` opt-in escape hatch until C389 CI ratchet lands).
  2. Assert `(cid, aidx)` → card's declared ability index on `fire_idx`/breadcrumbs in `trace_replay.c`; add explicit `ability_id` to trace `# ABIL` breadcrumbs on the Rust side only if Rust tests are being regenerated anyway (otherwise assert on C's resolved tuple — do not regenerate corpus just for cosmetics).
- **Exit criteria:** `nm -u` on host objects shows zero `rb_flat_isa_run` references; `flat_isa` files frozen (no maintenance edits). Delete `flat_isa` sources in R7 once CI gates `--no-flat-isa`.

### R1 — Typed `AbilityEffect` & `EffectFilter` at decode time (kill the string bag + 26 `extra` scanners + CSV filters)
**Rust truth:** `AbilityEffect` (`engine/src/core/card/effect.rs:646-699`): `action: ActionType` (enum), `source`/`destination: Option<ZoneId>` (enum), `compound: Option<Box<CompoundBranch>>`, `kind: Option<Arc<EffectFilter>>`. `EffectFilter` (`effect.rs:394+`) is a typed struct (`Option<u8>` counts, `Option<Operator>` enums, `Option<Vec<String>>` lists — `card_type` is `CardType` enum, `Operator` is enum). `CardFilter::from_effect` + `matches(card, mods)` (`engine/src/ability/util/filter.rs`) is the ONE card matcher; `mods: Option<&Modifiers>` explicitly selects printed vs current cost/blade.

**Verified C confusion today:**
- `AbilityEffect` (`rabuka.h:107-159`) stores `char *action`, `char *source`, `char *destination`, `char *card_type_field` plus `char *extra_k[24]` / `char *extra_v[24]` string bags.
- Enums **already exist but are bypassed**: `RbActionType` (`rabuka.h:884`) + `rb_action_type_from_str` (`enums.c:74`), `rb_ability_zone_from_str` (`enums.c:519`), `rb_effect_card_type_from_str` (`enums.c:459`), `rb_parse_operator` (`card.c:667`, raw `int` 0..4 with no named enum type). Meanwhile runtime still runs **314 `strcmp` on `action`**, `executor_table` linear `strcmp` lookup (`executor.c:124-141`, searched twice per effect via `has_executor` + `execute`), and alias pairs in hot code (`"draw_card" || "draw"`, `"pay_cost_all:discard_all"` colon micro-DSL).
- **Four zone vocabularies coexist:** `char *source` strings (`"discard"` vs `"waitroom"`, `"energy"` vs `"energy_zone"`), `RbZone` (`RB_ZONE_*`, `rabuka.h:767`), `RbZoneId` (`RB_ZONEID_*`, `rabuka.h:790`, which even declares `DISCARD` and `WAITROOM` as separate variants!), and `RbAbilityZone` (`RB_ABILITY_ZONE_*`).
- **Filter sprawl:** **26 static copies** of `*_extra` (`choice_effect_extra`, `eff_extra`, `cost_extra`, `d_extra`, `fx_extra`, …), **191 `n_extra` sites**, **48 `strtok` calls** (non-reentrant global cursor). `RbCardFilter` exists but compares `group_names` as one whole CSV string; `collect_stage_candidates` (`misc.c`) hand-scans `extra_k` for `cost_limit`/`blade_limit` and bypasses `RbCardFilter`; `build_filter` (`vm.c:2938`) is a dead ABI stub. `extra_v[]` ownership is broken (`cost.c` casts string literal `k_false` to `char *` into a slot other code `free()`s). Legacy C tests (`parity_gain_delta`, `parity_blades2`) pinned the broken `group_names` CSV compare (`misc.c` comment).

**Target C shape:**
1. **Match Rust's field types 1:1** on `AbilityEffect` (`vm.c` decodes once at load):
   - `uint8_t action` (`RbActionType`); `int16_t source_zone` / `dest_zone` (`ZoneId` discriminant matching Rust `ZoneId`, `-1` = None — canonicalize wire aliases like `waitroom`/`energy_zone` **only per Rust's `ZoneId::from_str` mapping**, never in handlers). Keep `action` string available only via `rb_action_type_to_str(action)` for debug/UI — do not store a second mutable copy.
   - `Operator` → real `typedef enum { RB_OP_GE, RB_OP_LE, RB_OP_GT, RB_OP_LT, RB_OP_EQ, ... } RbOperator` replacing magic `int` 0..4.
   - Embed a typed `RbEffectFilter filter` struct on `AbilityEffect` (or replace top-level `count`/`target`/etc. + `extra` directly with its typed fields so there is no duplicate storage). Scalar fields: `int16_t` with `-1` = `None` (or explicit `has_` bits where `0` is a legal value). Array-of-string fields: **ROM string-pool slices** `struct { uint16_t idx[N]; uint8_t n; }` referencing the existing `abilities_strings.bin` / string table (`rb_get_string(idx)`), never CSV strings. Small numeric lists (`cost_values`): fixed `int16_t v[N]; uint8_t n;` sized with headroom (measured max per key, documented in `rabuka.h`). Sub-structs (`dynamic_count`, `position`, `quoted_text` where live) → small typed structs.
   - Consolidate zones to **one `ZoneId` enum** matching `engine/src/core/types.rs:810` for runtime zone math, plus explicit conversion `rb_ability_zone_to_zone_id` for the 3 stage-area/pseudo-zone values in `enums.rs::Zone`. Retire `RbZone` / duplicate `RB_ZONEID_DISCARD`+`RB_ZONEID_WAITROOM` split so `waitroom`/`discard` alias is resolved **once** at decode.
2. **ONE filter builder + matcher:** port `CardFilter::from_effect` (`rb_card_filter_from_effect(const AbilityEffect*, RbCardFilter*)`) and `rb_card_matches_filter(g, cid, &f, mods_or_null)` (plus `rb_collect_matching(g, pool, n, &f, out, max)`). Explicit `cost_total`/`current_blade_limit` post-filter stage mirrors `filter.rs` (those are caller post-filters in Rust too). Replace all `strtok` with cursor-based helpers; list comparisons are element-wise on slices, never whole-CSV `strcmp`.
3. **One `rb_effect_extra` helper only as a temporary bridge** during migration; route all 26 `*_extra` call sites through typed fields and delete each static copy as its file migrates. Fix `extra_v` const-literal `free()` hazard immediately (const-correct ownership or pool strings).

**Strangler steps & exit criteria:**
- Commit 1: add `RbOperator` enum + `action_type`/`source_zone`/`dest_zone`/`filter` typed fields populated alongside legacy strings in `vm.c` (additive, 0 behavior change); add round-trip enum invariant test across all `RbActionType` ordinals (`from_str(to_str(x)) == x`, `to_str`/`label` table length checks — kills the `enums.c` header drift class).
- Commit 2: fix `RbCardFilter` `group_names`/`characters` list semantics + printed/current cost mode. Switch `collect_stage_candidates`, `dynamic_count.c`, `ability_effects.c`, and `move.c` collectors. **Legacy C tests that go RED because they pinned the C bug: audit each against Rust on the same input and fix the test in the same commit with a Rust file:line citation** — never leave a shared matcher wrong to protect an accidental green.
- Commits 3–5: migrate `executor.c` to `switch (e->action)` (exhaustive over `RbActionType`; enable `-Wswitch` on `executor.c`), then `choice.c`/`cost.c`/`move.c`/`state.c`/`score.c`/`look.c`/`rules.c` `extra` readers onto typed fields. **Exit:** `*_extra` static definitions = 1 (or 0); `n_extra` readers in `src/` outside `vm.c` = 0; `strcmp(action, ...)` in `src/` = 0; `build_filter` stub deleted; `AbilityEffect` carries no `extra_k`/`extra_v` and no `char *action`/`source`/`destination`.

### R2 — Typed `Condition` + explicit `RbConditionContext` + verbatim condition cache
**Rust truth:** `Condition` is a typed enum (`condition.rs:762+`, 21 variants) where every variant flattens a typed `ConditionCommon` (`~76` typed fields, `condition.rs:599` area: `Operator`, `ZoneId`, `CardState`, typed lists). Conditions evaluate against an explicit **`ConditionContext`** carrying `moved_cards`, `selected_cards`, `chosen_names` (e.g. `sequential.rs:route_sequential_step` builds `ConditionContext::with_moved_selected_names(gs, &moved, &selected, &chosen_names)`), not ambient global scratch. `cache: true` (`get_cache()`, `condition.rs:1183`) is memoized by `cached_condition_verdict` / `store_condition_verdict` (`resolver.rs:563-590`) on `entry.condition_cache: SmallVec<[(Condition, bool); 2]>` using **structural `PartialEq` equality** and `retain` + `push` (replace-and-move-to-end; `SmallVec` spills past 2 — no hard 8-entry drop).

**Verified C confusion today:**
- `Condition` (`rabuka.h:58-63`) is `{ uint8_t variant; uint8_t n_fields; CondField fields[24]; }` where `CondField` is `{ char *key; CondValue v; }` (24 heap-string key/value slots per node). Every field read is `cond_find` linear `strcmp` (`condition.c` top), and `condition.c` alone has **371 `strcmp`** calls parsing string values (`"opponent"`, `">="`, `"hand"`/`"waitroom"`/`"energy_zone"`).
- Two public evaluators `rb_eval_condition(g, actor, c)` vs `rb_eval_condition_for_host(g, actor, host_cid, c)` force callers to guess whether to thread `host_cid` (plus dozens of inline helpers reading `g->selected_cards` / `g->resolution_moved` ambient state).
- `condition_cache` is re-implemented twice (`compound.c` `cached_condition_verdict`/`store_condition_verdict` and `resolver.c` copies sharing `e->cond_cache_keys[8]`), with a key hash `cond_cache_key` that mixes `(uintptr_t)c & 0xFFFFFF` (**pointer address bits!**) so structurally identical cloned conditions miss each other and only an 8-entry cap applies. Its comment history admits the two copies already drifted once on tag shapes.

**Target C shape:**
1. Generate typed C structs from the **same source schema** that generates `condition_decoder_gen.rs` (`cards/generate_condition_decoder.py` — edit the generator, never generated files): `RbCondCommon` (typed fields, `RbOperator` enums, string-pool index slices) + per-variant payload structs in a `union` on `Condition` (`variant` = `RB_COND_*`). `Condition` nodes are heap-allocated off `GameState`, so their size costs **0 B of `GameState`**. Decode via a generated key→field-offset/descriptor switch, so unknown keys are caught by tests instead of silently dropped into `fields[]`.
2. ONE evaluator taking an explicit context: `int rb_cond_eval(const RbCondCtx *ctx, const Condition *c)` where `RbCondCtx` bundles `{ g, actor, host_cid, moved_cards, moved_n, selected_cards, selected_n, chosen_names, chosen_n }`. Keep `rb_eval_condition`/`_for_host` as thin 3-line wrappers until call sites migrate, then delete them. Port Rust `condition/` files branch-for-branch against `ctx` fields; keep Rust's fail-closed rule whenever selected/moved side is missing.
3. Port `cached_condition_verdict`/`store_condition_verdict` (`resolver.rs:563-590`) **verbatim** as ONE pair of functions (in `resolver.c` or `condition.c`, called by both sequential loop and activation gate): compare `condition_equal(cached_cond, cond)` structurally (no pointer bits, no FNV collision-only match), store owned refs/IDs (or string-pool/arena node IDs so equality is cheap and lifetime-safe), `retain` + `push` semantics without silent 8-cap drop. Delete `cond_cache_keys`/`cond_cache_vals`/`cond_cache_key` and all duplicate copies.

**Strangler steps & exit criteria:**
- Commit 1: typed `RbCondCommon` + union fields added and populated by `vm.c` alongside `fields[]` (additive); structural `rb_condition_equal` + single cache pair landed and both call sites switched over; `cond_cache_key` pointer hashing deleted.
- Commits 2–4: migrate `condition/` families (`comparison.c`, `card_count.c`/`location.c`, `movement.c`/`state.c`, rest) to `ctx` + typed fields. **Exit:** `Condition.fields`/`CondField` deleted; `strcmp` in condition evaluation files = only inside enum `from_str` at decode (0 in eval path); all eval paths take `RbCondCtx`; only one cache get/store implementation exists.

### R3 — ONE persistent per-entry `AbilityResolver` (`Option<Box<AbilityResolver>>` twin) + zero file-static gameplay state
**Rust truth:** `AbilityQueueEntry.resolver: Option<Box<AbilityResolver>>` (`engine/src/ability/queue.rs:155`, ~1.9 KB of execution state kept alive across every choice round-trip). `AbilityResolver` (`resolver.rs:377+`) groups state by lifetime into exact sub-structs:
- `session` (valid for whole ability: `activating_card_id`, owner/master, etc. — see `ResolverSession` above `resolver.rs:162`)
- `in_flight` (`ExecutionContext` enum — only 4 variants: `None`, `SingleEffect`, `LookAndSelect`, `MoveCardsPosition { card_id, state_change, target, source_zone }` (`types.rs:381`) — plus `deferred_conditional_gate`, `cancel_remaining_commands`, `sub_choice_created`, `spawn_context.target`)
- `awaiting` (`choice`, `reprompt`, `deferred_costs`, `repeat_actions`, `energy_payment`, `stage_select_intent`/drain limit)
- `selection` (`cards`, **`chosen_names`** parallel list, `changed_state_members`, `area`, `moved_cards`, `count_at_save`, `keep_shuffle_*`)
- `carried` (`last_move_moved_any: Option<bool>`, `last_action_result`, `last_gain_effect_data` as structured `EffectData`, `formation_plan`, `looked_at_origin`, `looked_at_deck_position`, `looked_at_taken` + `looked_at_taken_series`, `both_activation_*`).

**Verified C confusion today:**
- `RbAbilityResolver` (`choice.c:56`) is **stack-local and `memset(&self, 0, ...)` on every call** (`choice.c:1170`, `choice.c:7746`), so anything needed after an answer must be copied out into ad-hoc entry fields (`sel_cards` swapped in/out of global `g->selected_cards` by `rb_selection_enter` (`ability_queue.c:748-777`) via `queue.sel_owner`; `deferred_gate_consumed`; `spawn_target`; entry `conditional_choice` clone) or into `g->queue` scratch fields (~20 `resume_*` fields: `resume_mode`, `resume_is_select`, `resume_filter_group`, `resume_after_look`, `target_selection_eff`, `resume_draw_*` [6], `resume_move_*` [5], `last_optional_cost_result`).
- Answer handlers read/write global `g->selected_cards`, `g->resolution_moved`, `g->recently_moved`, and `RbAbilityResolver.selected_cards`/`moved_cards` depending on which file you're in — forcing hacks like reconstructing `chosen_names` from leftover `pending.filtered_indices`.
- **~177 file-scope mutable `static` globals** across `src/**/*.c` (`s_cost_parked`, `s_pos_plan`, `s_order_cards`, `s_discard_def_reprompt`, `g_current_ability`, `g_activating_card_id`, `g_cancel_remaining_commands`, `s_deck_refresh_pending`) escape `GameState` init/reset → cross-trace and cross-match bleed ("passes standalone, fails in batch").
- Static recursion/mode side-channels in `engine.c` (`s_exec_depth` silently **drops effects past depth 64**; `s_activation_cost_depth` / `rb_effect_exec_depth` guessed via global depth flags so move code can guess cost vs effect).
- `target` seat resolution re-implemented locally in `state.c` (`s_who`), `score.c`, `draw.c`, etc. instead of Rust's `try_resolve_target_player` + `picker`-first choice seat rule (`abilities/mod.rs:369-390`).

**Target C shape:**
```c
typedef struct RbResolverState {   /* heap-allocated per entry: entry->resolver (Option<Box<...>> twin) */
    RbResolverOwner   owner;      /* executing effect node id/ptr, entry root effect id */
    RbResolverSession session;    /* activating_card_id, master_id, player, cost_paid... */
    RbResolverInFlight in_flight; /* RbExecutionContext tagged union (4 Rust variants) + flags + spawn_target */
    RbResolverAwaiting awaiting;  /* reprompt, deferred_costs[], repeat_actions[], stage_select_intent... */
    RbResolverSelection selection;/* cards[], chosen_names[] (str pool ids), changed_state_members[], moved_cards[], area */
    RbResolverCarried  carried;   /* last_move_moved_any (-1/0/1), formation_plan[], looked_at_*... */
} RbResolverState;
```
- `entry->resolver` (`RbResolverState *`) lives on `RbQueueEntry` (pointer only = 4–8 B per entry inside `GameState`), allocated once on entry start, freed on entry completion and in `rb_game_destroy`. ONE accessor `rb_cur_resolver(g)` returns the active entry's resolver (or the single `g->inline_resolver` for non-queued host API entry points — never two live copies; writes go through `rb_cur_resolver`).
- `g->selected_cards`, `g->resolution_moved`/`n_resolution_moved` and entry `sel_cards` become **dead** — all readers/writers use `res->selection.cards` / `res->selection.moved_cards`. Populate `selection.chosen_names` at deck name-pick time exactly like `select_card.rs:146-188` and run `PreviousSelected::last_with_chosen` lockstep guard (`resolver.rs:267-272`) directly; delete the `filtered_indices` reconstruction hack in `condition.c` (replaces the `d549ee09` bridge with the real field).
- `in_flight.execution_context` becomes the **4-variant tagged union** of `types.rs:381`. Delete `resume_draw_*`, `resume_move_*`, `resume_after_look`, `resume_mode` (R4 removes its remaining router role). Every consumer of `MoveCardsPosition { card_id, ... }` reads the typed union member instead of string-encoded `target` CSV.
- All ~177 mutable file statics: move gameplay state into `RbResolverState` or `GameState` (transients sub-struct). Eliminate `s_exec_depth` silent drop (loop-driven `pending_actions` keeps stack shallow; track `exec_depth` in `GameState` for debug assertion/logging only, never silently skip a card effect). Move counters (`s_activation_cost_depth`) replaced by explicit context passed to move (`MoveCause` in R6).

**Strangler steps & exit criteria:**
- Commit 1: add `RbResolverState` with sub-structs + heap alloc/free on queue entries (plus single `g->inline_resolver`), with `rb_cur_resolver(g)`; move `selection.cards`/`chosen_names` first and switch `rb_selection_enter` to a no-op, then delete it and `sel_owner`/`sel_cards`.
- Commits 2–4: migrate `in_flight`/`session`/`carried` fields family-by-family (`resume_draw_*` → `ExecutionContext::LookAndSelect`, `resume_move_*` → `MoveCardsPosition`, etc.), switching readers+writers together so no field is dual-written. Delete each `queue.resume_*` field once grep shows zero references.
- Commit 5: sweep `^static` mutable globals into `GameState`/`RbResolverState` (or a single `RbModuleTransients` on `GameState` with one `rb_reset_transients(g)` called by `rb_game_init` and `load_block`). **Exit:** `rb_selection_enter` gone; `queue.resume_*` fields gone; mutable file-scope gameplay `static` globals = 0; `selected_cards`/`moved_cards`/`chosen_names` read from one `RbResolverState`.

### R4 — Explicit 7-variant `Choice` + 8-variant `ChoiceResult` + ONE `dispatch_choice_result`
**Rust truth:**
- `Choice` (`types.rs`) has **exactly 7 variants**: `SelectCard`, `SelectTarget`, `SelectPosition`, `SelectHeartColor`, `SelectHeartType`, `SelectAutoAbility`, `SelectLiveSuccess`.
- `ChoiceResult` has **8 variants**: `CardSelected { indices }`, `TargetSelected { target }`, `PositionSelected { ... }`, `HeartColorSelected`, `HeartTypeSelected`, `AutoAbilitySelected`, `LiveSuccessSelected`, `Skip` (position reads global slot vs offered ordinal per variant precedence in `turn/actions/mod.rs:1443-1520`).
- Entry point: `AbilityResolver::provide_choice_result` (`choice/mod.rs:349-370`) → **`dispatch_choice_result`** (`choice/result_handlers.rs:215-272`, ~57 lines): one `match (choice, result)` in exact arm order (`SelectCard count:0 allow_skip` + `Skip` → `handle_any_number_skip`; `SelectTarget target=Order allow_skip:false` + `Skip` → `handle_order_skip` error; `SelectCard` + `CardSelected` → `handle_select_card` (passes typed `SelectionContext` built by destructuring `Choice`); `SelectCard|SelectTarget` + `Skip` → `handle_general_skip`; `SelectTarget` AreaSelect; `SelectTarget` TargetSelected; `SelectPosition` PositionSelected; `SelectHeartColor`; `SelectHeartType`).
- `select_number` does **NOT** emit a special prompt kind in Rust: `execute_select_number` (`effects/selection.rs:125-166`) emits **`Choice::SelectTarget { target: "choice_string", options: ["1".."67"] }`** and sets `entry.conditional_choice = Some(ConditionalChoice::Strings(options))`.

**Verified C confusion today:**
- `RbChoice` has only **6 `RB_CHOICE_*` kinds** (`rabuka.h:1209-1215`) and invents `RB_CHOICE_SELECT_NUMBER` (which Rust never emits!), while `SelectHeartType` has no kind of its own. Variants are overloaded via `target` string (`"select_live_success"`, `"position|destination"`, `"pay_skip"`, `"deck_top_or_bottom"` + `is_deck_placement` flag), `n_auto_options == 0` (reused for `SelectLiveSuccess`), etc. `trace_replay.c` `tr2_pd_body` and `exec_a` must reverse-engineer the Rust variant and guess `card_id` vs `card_indices` channels (~90 lines of channel guessing, `normalize` filters `PD` on SYNC).
- Answers are collapsed into `int selected_idx` + `selected_indices[]`, and then **`choice.c` formats `int` back into a string** (`snprintf(choice_sel, ..., "%d", selected_idx)` at `choice.c:7767`) to pass to `rb_resolver_handle_*(&self, g, target_string, const char *selected)` which `atoi`/`strtok` it back — with stringly target sub-dispatch (75 `strstr`/`strcmp` on `target` across `src/`) inside a ~1,543-line `rb_resume_with_choice_indices_impl` (`choice.c:7660+`) gated by `queue.route` (`RB_ROUTE_*`, 6 values) AND `resume_mode` (0..4) AND `kind`.
- `SelectPosition` answer (`MoveCardsPosition` resume) has handler twins and CSV-parses `ch->target` (`left,center,right`, `left_side` aliases) to map global slot ↔ ordinal.

**Target C shape:**
1. `RbChoice`: `uint8_t variant` (7 values, 1:1 with Rust `Choice` discriminant — add `RB_CHOICE_VARIANT_HEART_TYPE`, never emit a non-Rust variant) + typed union or named-field struct holding that variant's Rust fields (`SelectCard` carries `RbSelectionParams` — typed filter fields matching `SelectionContext` minus `indices`, `picker`, `is_select_action`, `filtered_indices` slice — etc.). Keep `kind`/`target` only as derived display/compat views while producers migrate; **producers stamp `variant` at construction**.
2. `RbChoiceResult`: `{ uint8_t tag; /* 8 Rust ChoiceResult tags */ int32_t card_id; int16_t indices[RB_MAX_ZONE]; uint8_t n_indices; int16_t pos; const char *target_str; /* or str-pool id / inline token */ }` — tagged union or tagged struct with explicit `has_` channel markers (`card_id` and `card_indices` are two independent channels in `turn/actions/mod.rs`; encode presence explicitly so `card_id=0` vs None is never conflated).
3. ONE entry `rb_provide_choice_result(GameState *g, const RbChoiceResult *cr)`:
   - Implements `provide_choice_result` + `dispatch_choice_result` (`result_handlers.rs:222-270`) in **Rust's exact arm order**, including the `Skip`/`SelectTargetKind::from_str(target) == Order` rule via existing `rb_select_target_kind_from_str` (`enums.c:411`) and `SelectTargetKind` enum fields stored on `RbChoice` at prompt creation.
   - Handlers take typed values (`const RbSelectionContext *ctx` + `const int *indices, int n_indices` or `RbChoiceResult`), **never `const char *selected` CSV strings**. Delete the `snprintf("%d")` round-trip at `choice.c:7767` and `atoi` parsing of card-id lists.
   - Keep `rb_resume_with_choice(g, int)` and `rb_resume_with_choice_indices(g, idx, n)` as 5-line adapters packing `RbChoiceResult` during migration; delete them and `resume_mode`/`route` branches once all engine callers call `rb_provide_choice_result` directly.
4. `trace_replay.c`: `tr2_pd_body` prints `ch->variant` directly (zero reverse-mapping); `A select`/`A resume` pack `RbChoiceResult` straight from trace fields (`sel`→`card_id` channel, `csv`→`card_indices` channel, position ordinal/slot handled by `dispatch_choice_result` per Rust `build_choice_result_*` precedence, not by harness CSV parsing of `ch->target`).

**Exit criteria:** `RB_CHOICE_SELECT_NUMBER` deleted; `n_auto_options == 0` and `target == "select_live_success"` overloads replaced by `variant`; `rb_resume_with_choice_indices_impl`'s `resume_mode`/`route`/`strstr(target)` ladder gone (replaced by `dispatch_choice_result` ≤ ~150 lines of C mirroring the 8-variant match + handlers in Rust's `choice/*.rs`); 0 `snprintf`/`atoi` round-trips on choice answers; `trace_replay.c` `tr2_pd_body`/`exec_a` contain no `kind`/`target` heuristic tables.

### R5 — ONE `execute_effect` pipeline + decode-normalized steps + verbatim `sequential.rs`/`pause.rs`/`post_step.rs`/`consequence.rs`
**Rust truth:**
- `AbilityResolver::execute_effect` (`engine/src/ability/effects/mod.rs:181-280`) is ONE linear function with a fixed gate order:
  1. `gate_effect_activation` → 2. `gate_incomplete_placement` → 3. `check_non_stackable` → 4. `prepare_opponent_routing` → 5. `run_replacement_effects` (and `replacement_original_suppressed` consume) → 6. `register_replacement_effect` → 7. `handle_both_targets` (generic `target="both"` split, `target.rs:81-148`) → 8. `normalized_sequential_steps` (`mod.rs:158-178` — **ONLY `Sequential` and `LookAndSelect`** with non-empty steps!) → `execute_sequential_effect` → 9. `execute_effect_dispatch` (`dispatch.rs:62+`: exhaustive `match effect.action`, **never a generic pre-order child walk**).
- Sub-effect child lists: `AbilityEffect::normalized_steps` / `normalized_steps_cow` (`effect.rs:1891-1955`) normalizes the legacy `CompoundBranch` shapes (`LookAndSelect` = `[look_action, select_action, followup_action]`; `ConditionalAlternative` = `[alternative with alternative_condition attached, primary]`; `ConditionalOnResult` = `[primary, followup with result_condition attached]`; etc.) into **one ordered step list**. (Compound execution for `ConditionalOnResult`/`ConditionalOnOptional`/`ConditionalAlternative` non-sequential shapes is owned by their own `compound/*.rs` executors.)
- Sequential loop: `compound/sequential.rs` (`route_sequential_step` `:52`, `prepare_sequential_action` `:216`, main loop `:367-450`) tracks loop-local `condition_failed: Option<bool>` (`AlwaysTrue` condition = `そうでなければ`/otherwise branch), `moved_before`/`selected_before`, calls `gate_sequential_consequence` (`consequence.rs:11` — `last_move_moved_any == Some(false)` skips move→score/hand consequence steps), `execute_effect`, `record_step_output`, and on choice pause calls **`pause_for_sequential_choice`** (`pause.rs:39-116`) which:
  - arms `in_flight.deferred_conditional_gate` (consumed by `consume_deferred_gate`, `choice/mod.rs:375-389` — clears `entry.pending_actions` on empty selection),
  - for an **optional current step** re-saves `repeat_actions[i..]` with `acts[0].optional` cleared (not `i+1..` raw!), unless the choice completes in its handler (`SelectCard` or `target=="position|destination"`),
  - on `condition_failed == Some(false)` strips `AlwaysTrue` conditions and clears `AllRevealedMatchHeartColor` conditions on saved steps,
  - stashes `repeats_remaining` iterations of a `repeat_procedure` into `awaiting.repeat_actions`,
  - and saves via `save_remaining_actions` (prepends to existing pending). After non-pause steps, `track_sequential_post_step` (`post_step.rs:15-60`) computes `condition_failed` from `was_moved`/`was_selected` deltas for `conditional` sequences and handles `optional` no-op stop (`optional_cost_result = Some(false)`).
- Drain: `resume_pending_actions` (`choice/mod.rs:125-179`) + `requeue_remaining_after_choice` (`:95-123`) — drains `entry.pending_actions` in order; if a step opens a choice, merges inner remainder ahead of outer remainder (`[inner..., outer...]`).

**Verified C confusion today:**
- Rust's single `execute_effect` is **smeared across two files**: `rb_execute_effect_ex` (`src/engine.c:534-705`) does string-gated condition check (`conditional_alternative` string-exempted!), replacement hooks, then a **generic pre-order child walk** (`for i < e->n_child` at `engine.c:637`) gated by a string `structural` column in `executor_table` (`executor.c:16-113` — whose own comments admit `structural` was confused with `verdict_structural`, and that `choose_target_player` ran its steps **before** the player was chosen). Then it calls `rb_executor_execute` (`executor.c:295+`) which re-does `find_executor`, runs `rb_misc_handle_both_targets` (so `both` runs **after** the pre-order walk instead of before it!), then a 75-branch `strcmp(action,...)` chain routing `position_change` and `rotation` to the same arm (`executor.c:391`) and `custom` to an arm with its own `action_by` string check.
- Inline activation wrapper is an **actionless `AbilityEffect`** (`!e->action`) holding `[cost, effect]` in `child[0..1]`, special-cased inside the child walk (`i == 0 && n_child >= 2 && g->activation_act == e`) with a string whitelist (`sequential_cost`, `choice_condition`, `change_state`) deciding whether to call `rb_pay_cost` or `rb_execute_effect_ex`. That bypass is why `s_activation_cost_depth` and cost/effect move flags exist.
- On pause, `engine.c:661` calls `rb_queue_park_sequential_tail(g, e->child + i + 1, ...)` — raw deep clones of remaining siblings with **none of `pause.rs`'s transformations** (no optional re-include with `optional` stripped, no `AlwaysTrue`/`AllRevealedMatchHeartColor` scrubbing, no `deferred_conditional_gate` arming from loop state, no `repeat_actions` accounting). `track_sequential_post_step` and `gate_sequential_consequence` are **not ported anywhere in C** (grep: 0 hits for `track_sequential_post_step`). So "そうした場合" / "そうでなければ" / "…したとき" chains silently depend on leftover globals and ad-hoc checks in `choice.c` (10 separate `rb_execute_effect_ex` re-entry sites in `choice.c:5910–8790`).
- Deep-clone memory ownership is ad-hoc (heap `AbilityEffect` trees + string `extra_v` pointers) → required `paused_cmd_keep[16]` (`ability_queue.c:1496`) and `activation_keepalive` (`ability_queue.c:1894-1896`) to keep parked pointers alive.

**Target C shape:**
1. **ONE `rb_execute_effect(g, res, effect)` function** (put it in `src/ability/effects/mod.c` or keep in `engine.c` and delete the `executor.c` wrapper duplication — never both): a line-by-line C translation of `effects/mod.rs:185-279` in Rust's exact gate order. `rb_executor_dispatch` is ONLY a `switch (effect->action)` over the non-sequential `dispatch.rs` arms (no pre-order child walk, no `structural` flag, no `verdict_structural`/`executor_table` string lookup).
2. **Normalize compound child shapes at decode (`vm.c`)** via a verbatim port of `AbilityEffect::normalized_steps` (`effect.rs:1905-1955`) into ONE canonical `steps[]` list per `AbilityEffect` (owned pool nodes). Keep `effect_steps` vs legacy named pointers ONLY during decode/migration; after decode, runtime readers of child sequences use ONE array (`steps`/`n_steps`). Inline activation is a **real typed cost field on queue entry / activation frame** (`cost` executed by `pay_cost_inner`, then `effect` via `pending_actions` — the Rust queue-entry flow `run_ability_cost` → `run_ability_effect`), not an actionless `child[0]/child[1]` wrapper walked by an `if`.
3. **Port the sequential machine as ONE function pair mirroring Rust:**
   - `rb_execute_sequential(g, res, effect, steps, n_steps)` = `sequential.rs` (`route_sequential_step`, `prepare_sequential_action`, `consequence.rs`, main `repeat_idx`/`i` loop, `post_step.rs` post-step hook, `maybe_prompt_repeat_continue`).
   - `rb_pause_for_sequential_choice(...)` = `pause.rs` verbatim (mutating the saved `AbilityEffect` clones — clear `optional` on element 0, strip/scrub conditions — before pushing to `entry.pending_actions`).
   - `rb_resume_pending_actions` (`ability_queue.c`) = `choice/mod.rs:125-179` verbatim + `requeue_remaining_after_choice`, and every non-sequential compound tail (`conditional_on_result`, `conditional_alternative`, `look`, cost tails) parks into `entry.pending_actions` **with the same owned-clone helper**, never re-entering by raw stored AST child pointers in `g->queue`.
4. **Pool-allocated AST nodes for parked clones:** allocate `pending_actions` effect trees (and their normalized `steps` arrays) from a bump/slab arena owned by the queue entry (reset/freed when entry finishes or in `rb_game_destroy`), with ROM string-pool indices (R1) so cloning a node is a **plain struct copy of inline fields + pool pointer copies — no `malloc` per string, no string literal in `free()` paths, no dangling pointers**. Delete `paused_cmd_keep` and `activation_keepalive` once zero borrowed raw AST pointers are stored across pauses.

**Strangler steps & exit criteria:**
- Commit 1: extract the inline-activation wrapper off the effect tree onto the queue entry (`cost` field on entry/frame, run through cost path first then effect); delete `g->activation_act` + `!e->action` child-walk branch and `s_activation_cost_depth`. Verify inline cost tests + traces.
- Commit 2: consolidate pre-dispatch gates in Rust's exact order (`prepare_opponent_routing` before replacement; `handle_both_targets` before compound routing and with no child pre-walk running ahead of it); normalize `LookAndSelect` and `ConditionalAlternative` step lists at decode into `steps[]`; delete generic child walk for sequential-routed actions.
- Commit 3: port `route_sequential_step` + `consequence.rs` + `post_step.rs` (`condition_failed`, `moved_before`/`selected_before`, `optional_cost_result` latch) and `pause.rs` into the sequential executor and `rb_resume_pending_actions`; route `choice.c` sequential-tail re-entries through `rb_resume_pending_actions` instead of `rb_execute_effect_ex` on saved pointers. Delete `resume_eff`/`target_selection_eff` raw pointers as their readers hit zero.
- Commit 4: arena-pool owned `pending_actions` clones → delete `paused_cmd_keep` and `activation_keepalive`. **Exit:** `rb_executor_is_structural` and `structural` table column deleted; pre-order child walk in `rb_execute_effect_ex` deleted (no generic loop over `e->n_child` outside the sequential/compound executors that own children); `rb_execute_effect_ex` + `rb_executor_execute` wrapper split collapsed to ONE `rb_execute_effect` + ONE `switch (action)` dispatch; `paused_cmd_keep` and `activation_keepalive` = 0; `track_sequential_post_step`/`gate_sequential_consequence` present and tested.

### R6 — One physical `move_cards` primitive + one zone pool builder (kill movement twins)
**Rust truth:** card movement resolves through `move/` modules (`move/mod.rs` / `move/source.rs:800-817` writes `deck_emptied_by_effect` only from the *effect* move resolver, never cost); `DiscardCard` and `MoveCards` share `execute_logged_move` (`dispatch.rs:73-74`); `selection.moved_cards` is per-resolver state and condition precedence distinguishes non-empty `self.moved_cards` → entry trigger `Some(empty)` (terminal) → global only on `None` (see §4 liveness row); `record_card_movement` updates movement history and reveal/look snapshots are cleared by the same move pipeline.

**Verified C confusion today:** `move.c` (4,692 lines) and `move_missing.c` (736 lines) are two partial `move_cards` implementations with duplicate `cmf_extra` (`move.c:227` / `move_missing.c:648`); reveal-snapshot purge (`6a8dd5fd`) had to be patched into **two** twins after 6 traces failed. Cost-vs-effect attribution relies on static depth counters (`s_activation_cost_depth` / `rb_in_cost_payment` / `rb_effect_exec_depth`) because callers share move helpers without passing cause. Candidate pool building is re-implemented per action file with hand-written zone loops (`collect_stage_candidates` etc.) and oversized `int zids[RB_MAX_ZONE]` scratch arrays.

**Target C shape:**
1. Merge `move_missing.c` into `move.c`; delete duplicate helpers (`cmf_extra` dies via R1).
2. ONE physical transfer helper `rb_move_cards_core(g, res, card_ids, n, src_zone, dst_zone, const RbMoveOpts *opts, RbMoveReport *out)` — and have `move_cards` effect, `discard_card`, cost moves, and placement helpers all call it for the bag/side-effect mechanics. It alone updates:
   - zone bags (`source` removal, `destination` insertion incl. `under_member` slot and `deck_top`/`deck_bottom`),
   - `res->selection.moved_cards` and `g->recently_moved` with an explicit `Option` representation for trigger-moved snapshot so `Some(empty)` is never collapsed to NULL (respect `test_audit_triggers.c` pin — preserve its observable contract at the entry-trigger boundary),
   - `res->carried.last_move_moved_any` (`true`/`false` — `consequence.rs` consumer from R5),
   - reveal/look snapshot purge (`revealed_cards`, `looked_at` memberships when a revealed/looked card leaves) and `mods` clearing on placement (`clear_all_for_card` per placement rules),
   - `out->deck_emptied_by_effect` **only when `opts->cause == RB_MOVE_CAUSE_EFFECT`** (explicit `MoveCause` enum `{ RB_MOVE_CAUSE_COST, RB_MOVE_CAUSE_EFFECT, RB_MOVE_CAUSE_RULE }` parameter — replaces `rb_in_cost_payment`/`s_activation_cost_depth`/`rb_effect_exec_depth` guessing in move code),
   - movement/watch event recording (one place emitting movement events/triggers).
3. ONE zone pool builder `rb_zone_cards(g, player, zone_id, out, max)` per canonical `ZoneId` (3-slot `stage`/`success` loops bounded to 3, not `RB_MAX_ZONE`), always feeding `rb_collect_matching` (R1 `RbCardFilter`) — never hand-filtering inside action executors.

**Exit criteria:** `move_missing.c` deleted; `rb_move_one`/`rb_move_cards` physical bag+ledger+purge mutation exists in one core function (grep zone-array write helpers outside `zones.c`/`move.c` → 0 new callers); move code reads `opts->cause` instead of `rb_in_cost_payment`/`rb_effect_exec_depth` statics.

### R7 — File layout mirrors Rust modules + delete dead scaffolding
**Why last:** splitting 9.7k-line files before R1–R6 just moves string scanners around and breaks `static` helpers shared across functions. Once R1–R5 replace cross-file string bags/globals with typed helpers, files split cleanly along Rust's exact module tree so a translator opens the same-named file in both languages.

**Target C ↔ Rust file map (after R7):**

| Rust module (`engine/src/ability/`) | C destination (`engine_c_wip/src/ability/`) | What lives there |
|---|---|---|
| `enums.rs`, `types.rs` (enums, `Choice`, `ChoiceResult`, `ExecutionContext`) | `enums.c` + `include/rabuka.h` (types/enums only, one `ZoneId` enum) | `RbActionType`, `RbOperator`, `RbZoneId`, `SelectTargetKind`, `Choice`, `RbChoiceResult` |
| `vm.rs`, `effect_decoder_gen.rs` (decode + normalize) | `vm.c` (+ generated `effect_decoder_gen.c` tables) | Bytecode decode → typed `AbilityEffect`/`Condition`, `normalized_steps` at decode, `CardFilter::from_effect` |
| `util/filter.rs`, `util/predicates.rs` | `util/filter.c` (new; `util.c` keeps pure string/name helpers) | `RbCardFilter`, `rb_card_matches_filter`, `rb_collect_matching` |
| `effects/mod.rs` + `effects/dispatch.rs` | `effects/mod.c` (replaces `engine.c` effect wrapper + `executor.c` string chain) | `rb_execute_effect` gates in `mod.rs` order + ONE `switch(action)` dispatch + `push_effect_verdict` |
| `effects/draw.rs`, `move/`, `look.rs`, `change_state.rs`, `score.rs`, `resource.rs`, `energy.rs`, `blade.rs`, `heart.rs`, `restriction.rs`, `required_hearts.rs`, `ability_ops.rs`, `position.rs` | `effects/draw.c`, `effects/move.c` (absorbs `move_missing.c`), `effects/look.c`, `effects/state.c` (change/heart/blade split if needed), `effects/score.c`, `effects/misc.c` (rest) | One Rust executor function → one C twin with the same name minus `rb_` prefix |
| `compound/sequential.rs`, `pause.rs`, `post_step.rs`, `consequence.rs`, `conditional.rs`, `conditional_on.rs` | `compound.c` (or `compound_sequential.c` + `compound_conditional.c` — max ~700 lines each) | Sequential loop, pause, post-step, consequence, conditional executors |
| `choice/mod.rs` (`provide_choice_result`, `resume_pending_actions`), `choice/result_handlers.rs` | `choice.c` (slim core ≤ ~1,200 lines) | `rb_provide_choice_result`, `rb_dispatch_choice_result`, `rb_resume_pending_actions` |
| `choice/select_card.rs`, `payment.rs`, `stage_discard.rs`, `position.rs`, `target.rs` | `choice_select_card.c`, `choice_payment.c` (cost side in `cost.c` or split cleanly), `choice_stage_discard.c`, `choice_position.c`, `choice_target.c` | Choice answer handlers taking typed `ChoiceResult`/`SelectionContext` — never CSV strings |
| `condition/*.rs` (`comparison`, `location`/`card_count`, `movement`, `state`, `group`, `appearance`, `compound`, `predicates`) | `condition_*.c` split from today's 7,469-line `condition.c` | `rb_cond_eval` switch + family evaluators over `RbCondCtx` |
| `resolver.rs`, `queue.rs` | `resolver.c`, `ability_queue.c` | `AbilityResolver` (`RbResolverState`) helpers, `AbilityQueue` drain — 1 active queue model |

**Corpse cleanup in R7 (only after liveness/usage grep):**
- Delete `types.c` `RbStepState` / `StepState` structs (~155 KB if ever embedded; **0 callers** today), `AbilityEffect.id_field` (`char[32]` per node; 0 `id` keys in corpus `abilities.json`), and `build_filter` dead stub (already removed in R1).
- Delete `flat_isa` sources (`flat_isa_gen.c`, `compile_flat_isa.py` runtime references, `global_aidx` mapping) **only after** CI (`C389`) runs Trace-v2 on `--no-flat-isa` so CI provably gates the shipped engine.
- `describe.c` (3,222 lines) is UI-only: keep its rule_log/describe branches behind `RB_FEAT_DESC_TEXT` so console builds compile it out; never let describe helpers mutate engine state (audit any shared helper it calls).

---

## 3. How to Translate a Card / Rust Function Once R0–R7 Land (Workflow)

1. Find the Rust function (table in §2 R7). Check `abilities.json` and Rust callers for **liveness** (§4). Never port dead Rust fields.
2. Read its inputs off the typed C twin: `e->action` (`RbActionType`), `e->filter.*` (typed `EffectFilter` fields / `RbOperator` / string-pool slices), `res->selection.*`, `res->in_flight.execution_context`, `ctx` (`RbCondCtx`).
3. Write the C body with **the same branch order and early returns** as Rust:
   - Zone compare → `e->source_zone == RB_ZONEID_WAITROOM` (canonical enum — alias resolved at decode).
   - Filter → build `RbCardFilter` via `rb_card_filter_from_effect` + `rb_collect_matching` (no local `extra` loops, no CSV splits).
   - Pause on choice → emit typed `RbChoice` (`variant` 1:1 with Rust `Choice`) and park remaining steps via `rb_queue_park_pending(...)` (sequential cases handled by `rb_pause_for_sequential_choice`). Return immediately after emitting a choice (Rust `return Ok(())` on `awaiting.choice.is_some()`).
   - Consequence (`そうした場合` / `そうでなければ` / `…したとき`) → comes free from the ported sequential loop (`route_sequential_step`, `pause.rs`, `consequence.rs`, `post_step.rs`), NOT re-implemented per card.
4. Verify (§5): targeted failing traces → full 5,999-trace sweep + `--no-flat-isa` equivalence (now default) → MSYS2 C gate `60 PASSED, 0 RED` → commit.

---

## 4. Liveness & Do-Not-Touch Ledger (Audit Rust Before Porting)

| Mechanism | Rust truth (verified file:line) | C status | Action |
|---|---|---|---|
| `step_results` / `ValueRef` / effect `id` | `step_results` written in `post_step.rs:63` (`record_step_output`) **only inside `if let Some(step_id) = action.id_any()`**; corpus `abilities.json` has **0 `id` fields**; `ValueRef` never constructed outside `types.rs`. EffectFilter `position_compare` (`effect.rs:483`) is explicitly **write-only** ("no executor reads the effect copy yet") | `types.c` `RbStepState` (~155 KB if embedded) has 0 callers; `AbilityEffect.id_field[32]` unused | **NEVER wire or embed in `GameState`.** Delete `RbStepState` and `id_field` in R7; omit `position_compare` from C effect filter struct (or store without readers). |
| `ConditionCommon.cache` | **LIVE:** `get_cache()` (`condition.rs:1183`) read by `cached_condition_verdict`/`store_condition_verdict` (`resolver.rs:563-590`) — structural `PartialEq` `c == condition` on `entry.condition_cache` (`queue.rs:182`), `retain` + `push` (no 8-slot drop) | Decoded (`vm.c:1719`), but memo table keys hash `(uintptr_t)c & 0xFFFFFF` pointer bits and cap at `RB_COND_CACHE_CAP 8`, with duplicate helper copies in `compound.c` and `resolver.c` | **Port Rust's exact semantics in R2**, one get/store pair, structural equality, no pointer hash, no 8-cap drop. |
| `selection.moved_cards` & trigger `moved_cards` `Some(empty)` | Live per-resolver pool (`sequential.rs` passes it to `ConditionContext`; `movement.rs:148-182` precedence: non-empty `self.moved_cards` → entry trigger `Some(empty)` terminal → global only on `None`) | C relay `g->resolution_moved` / `RbAbilityResolver.moved_cards`; `rb_entry_trigger_moved_cards` NULL-on-empty is pinned by `test_audit_triggers.c` | `resolve_moved_cards_source` (`condition.c`) already orders `resolution_moved` → entry snapshot (`ev`) → `recently_moved`. **CLOSED precedence — do not rewrite semantics.** In R3/R6 move storage into `res->selection.moved_cards` while keeping observable NULL/empty contract at the `rb_entry_trigger_moved_cards` boundary (or update the pinning test only with proof it contradicts Rust). |
| `reference_card: "previous_selected"` | LIVE (`comparison.rs:101-169, 203-274`): classify `SelectedVsSelfProperty`/`SelectedCostBound` before `PaidCostThisTurn`; `name` early-return (`:219-245`); lockstep `PreviousSelected::last_with_chosen` (`resolver.rs:267-272`); `selection.chosen_names` pushed on deck `is_select_action` pick (`select_card.rs:146-188`) | Landed `d549ee09` (`4,659 PASS` milestone); C recovers constituent name on the fly from `pending.filtered_indices` + `filter_group` | Comparison arms **DONE — keep branch order**. Replace on-the-fly `filtered_indices` reconstruction with real `res->selection.chosen_names` in R3. |
| `entry.pending_actions` single drain | `resume_pending_actions` (`choice/mod.rs:125-179`) + `requeue_remaining_after_choice` (`:95-123`) | Single-runner list landed in `5f967862` (`4,662 PASS`), BUT pause still clones raw `child[i+1..]` without `pause.rs`/`post_step.rs` semantics and `choice.c` re-enters `rb_execute_effect_ex` on stored pointers | **R5 finishes the job:** keep the ONE `pending_actions` list drain, port `pause.rs`/`post_step.rs`/`consequence.rs` so parked values are exact Rust equivalents, and delete `paused_cmd_keep`/pointer re-entries. |
| Inline activation cost vs effect | Rust pays `ability.cost` through `pay_cost_inner` (`cost/handlers.rs:2044`) and runs `ability.effect` as the resolution's main effect (one `activating_card` published across cost+effect until `finish_ability_resolution`, `resolver.rs:1247`) | C wraps `[cost, effect]` in an actionless `AbilityEffect` walked by `engine.c` special case (`!e->action && i == 0 && g->activation_act == e`), `s_activation_cost_depth` flag | **R5 commit 1:** store cost on the activation/queue frame, pay via cost path, then push effect — delete actionless wrapper walking and cost-depth statics. |

---

## 5. Verification & Commit Discipline (Every Refactor Milestone)

1. **Grep before & after:** record call-site/writer counts of the mechanism being replaced. Delete the old field/helper only when its writer count (and reader count for reads) is 0; leave a 1-line `TOMBSTONE` comment in `rabuka.h` naming what replaced it.
2. **Rust source fidelity:** port helpers 1:1 in Rust's exact branch order; audit liveness via callers first (§4); never tune per-card heuristics to force a trace green.
3. **Trace sweep** (from repo root; default profile — R0 makes it AST-only):
   ```
   py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c --trace-dir C:\Users\trios\AppData\Local\Temp\rb_trace_parity\traces_20261226_abil --limit 0 --out C:\Users\trios\AppData\Local\Temp\rb_trace_parity\<run_name>
   ```
   Compare `PASS` and especially `actions_ok`/`actions_fail`/`resyncs` against baseline (`4,662 PASS`, `actions_ok=29,563`). Investigate every `PASS` regression before committing; expected `PARTIAL`↔`DIVERGED` churn is acceptable when it reflects real prompt execution.
4. **C host gate — devkitPro MSYS2 login shell ONLY** (never bare Git Bash or PowerShell `make`/`cc`, max 4 workers to avoid Cygwin fork exhaustion):
   ```
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j4 all && bash tools/run_all_parallel.sh 4'
   ```
   - Always `rm -rf /tmp/rb_test_cache` after editing any `include/*.h`. C exes need `C:\devkitPro\msys2\usr\bin` on `PATH` (`cygwin1.dll`).
   - Target: `60 PASSED, 0 RED` (`sizeof(GameState) <= 131072` budget pin).
   - A legacy C test going red after a shared primitive is fixed is a **test-audit task**: check Rust on the same input, fix code or fix test in the same commit citing Rust file:line.
5. **Never truncate failing output:** redirect full run output to a file and `Read` it (no console `Select-String`/`Out-File` truncation). No throwaway Python scripts to patch C files — use Edit on exact read strings.
6. **Rust gate** (only if Rust files changed): `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests` from `engine/` — full, unfiltered; NEVER `cargo check` or `cargo build`. Regenerate card abilities with `python ability_extraction/extract_card_abilities.py` only if the parser changed, and never hand-edit `*_decoder_gen.rs`.
7. **Commit every green milestone.** No git revert/reset fallbacks — fix forward.

---

## 6. Phase 2 (DEFERRED until Phase 1 parity lands) — RAM & `.text` Compression

**Blueprint: how Rust GBA runs all 1,143 abilities in 256 KB EWRAM.** XIP from ROM (`.text` + `abilities.bin` ~112 KB + string table in ROM, one ability decoded at a time); deck-only `compact_cards` (~30–50 distinct cards per match, display text stripped, ~15 KB RAM vs 729 KB); `LOG_BOUND_RULE=0` / `LOG_BOUND_STRUCTURED=0` (zero ~116 KB log buffers); no `[4096]` static `.bss` arrays and no `char[512]` UI strings inside `GameState`; automatic `Drop` (zero heap leaks). All Phase 1 refactors above are **compatible with — and mostly helpful to — this blueprint**: `EffectFilter`/string-pool slices and typed `ActionType`/`Condition` structs live in decoded AST nodes (ROM or small arena), `entry->resolver` replaces duplicated global side-tables, and numeric `Choice` variants need no inline text buffers.

**Already DONE — do NOT redo:**
- `rb_game_destroy()` (`3db16540`, `2b12bdbe`): 32-match `match_soak` peak leak reduced ~90% (inter-match growth +195 KB flat from M30 onward); `RB_MODMAP_BITS=5` (`need_heart` overflow fix).
- 16 KB LRU / deck-only `cards.bin` (`CDI_DISC_DATA`, `src/core/data.c`): packed offset tables + 64-slot LRU, ~16 KB transient scan buffer freed before return; Amiga ELF builds clean.
- Debug/stdio bloat on console profiles: `RB_PROFILE_EMBEDDED` (`RB_FEAT_STDIO=0`, `RB_FEAT_DEBUG_TRACE=0`), `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0`, `-ffunction-sections -fdata-sections` — zero undefined `fprintf`/`getenv` in Amiga ELF. `flat_isa` already compiled out of all console builds.

**Remaining Phase 2 queue (after Phase 1 exit, in order):**
1. **Match-local `uint8_t` card IDs (`0..191` + `uint16_t match_template[192]`):** shrink zone arrays (`deck`, `hand`, `discard`, `energy`, `stage`, `under_member`, `selected`, `moved`, `revealed`) from `int`/`int16_t` to `uint8_t`, retire `RB_MAX_CARD_IDS 4096` and any remaining `[4096]` static tables. Shrink `sizeof(GameState)` pin back down (`test_harness_self.c`) with measured values.
2. **Numeric `RbChoice` presentation IDs:** R4 already replaces `kind`/`target` routing with `variant` + typed fields. In Phase 2 replace inline `description[512]`/`description_en[512]`/`description_ja[512]`/`filter_group[64]` inside `RbChoice` with string-pool `uint16_t` IDs formatted by `choice_renderer` at the UI boundary only (measure `RB_CHOICE_DESC_MAX` host vs EMBEDDED).
3. **Console `.text` / stack sweep:** audit remaining `RB_FEAT_DESC_TEXT`/`rule_log` paths in `describe.c` and action files; bound scratch arrays by real zone sizes (e.g. `stage`/`success` = 3, `energy` ≤ 12, hand ≤ 48 — no `int[RB_MAX_ZONE]` for 3-slot zones); measure Amiga ELF `.text + .rodata` (baseline 642,472 B, `.bss` 86,296 B) and Genesis stack budget (budget 1,024 B, prior max 968 B — re-measure after `RbResolverState` moves onto heap entry state so stack stays low).
4. **RAM exit targets:** Genesis (64 KB RAM / 4 MB ROM XIP) `GameState` + active heap under budget with all 1,143 abilities on AST; Amiga/CD-i `cards.bin` RSS < 20 KB; multi-match heap leak flat to 0 bytes growth over 32-match `match_soak`.
