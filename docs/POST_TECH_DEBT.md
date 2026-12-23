# Post-tech-debt programme — big bold ideas (2026-12-16)

Successor to [TECH_DEBT.md](TECH_DEBT.md) (closed at D202). Census at
adoption: `engine/src` 172,678 lines (bot 38,178), `engine/tests`
~241k lines / 6,113 tests (measured by `cargo test --tests`), `cards/ability_extraction/parser*.py`
24,702 lines, `GameState` 142 pub fields
(`engine/src/core/game_state/mod.rs:178`), `EffectFilter` 163 pub
fields (`engine/src/core/card/effect.rs:390`).

**User directive 2026-12-16:** item 1 (LLCG) is **exempt** — it is an
experiment and stays. Everything else: do all of it, in the sequence
below, each batch gated on the full suite (`cargo test --tests` from
`engine/`, private `CARGO_TARGET_DIR`, per AGENTS.md).

## Measured dead — do not retry

Undo-journal flip (D189 bound ≈3.5–4% of loop wall vs ±12% threshold;
D196/D197 ABs +2.9% slower, identical games); incremental
`recalculate_constants` (214.7s vs 117.8s); leaf cache (1.2%, D173);
generation memoization (0.4%); v18 race (p=0.105, D180); neural
pooling (neutral, D179). The journal *twin loop* is deleted under B5;
the core per-op journals (zones/mods/queue, D188/D196/D197) stay.

## Programme

### Tier 0 — pure deletion, zero gameplay change

| # | Item | Status |
|---|---|---|
| B1 | **LLCG: KEEP.** Experiment (`game/llcg.rs` 9,123 lines + bridge tests). Exempt per user directive; do not delete, do not spend cleanup budget. | EXEMPT |
| B2 | **Dead bot generations.** Delete V1–V6, V9, V10, V12, V13, V14-as-kind (reproducible via `V15_LA_MODE=0`), V15Probe-as-kind, V16, V17, V19, `v8_main.rs` (not a played bot), `v7_ismcts.rs`, `conductor.rs`, `rollout.rs` (env-only). Registry 29→~13 kinds; est. −7,500…8,500 lines. Fix `bot_arena` default (was v2), UI dropdown, bins referencing dead kinds. | DONE (2026-12-16): registry 29→12 kinds; 12 bot modules + 3 generation-only bins deleted; transplants into `solver/exact_pass.rs`, `strategy_common.rs`, `evaluation.rs`, `neural_search.rs`. Suite 6,113 passed / 0 failed + all 21 bins compile, zero warnings. pimc internal drivers (`choose_action`, `_v15_probe`, `_v17`, `_v19`) retained as pub solver fns — v18 calls v17 internally; collapse is D3. |
| B3 | **`decks_baked.rs` centralisation.** Byte-identical copy in 7 ports (MD5 `5b238fb4…`, 1,860 lines each). One canonical file + `include!` from holders. Est. −11,160 lines at zero risk. | DONE (2026-12-16): canonical `platforms/shared/decks_baked.rs`; ds/gba/jaguar shims (`include!("../../shared/decks_baked.rs")`); wasm orphan copy deleted; baker writes canonical + shims only. Platform toolchains not run in this env — shim paths verified by inspection. |
| B4 | **Stub ports + duplicate artifacts.** Delete cdi/genesis/ps1/wii/sdl ports (114–319 hand lines each over shared `match_runner`). Jaguar: BLOCKED while concurrent jaguar work is dirty in-tree — delete when clean. Duplicate writes in `cards/compile_abilities.py` (byte-identical `bytecode_data.c` ×2, `abilities_gen.rs` ×2) → single canonical write each; stale `engine_c_wip` copy is out of scope (C port). Byte-deterministic regen: `generated_at`/`engine_commit` out of tracked `abilities.json` into the untracked manifest. | DONE except jaguar port (blocked, dirty concurrent work; its decks_baked shim landed). C-port copies: writes removed 2026-12-16 (user: C port experimental, don't worry). Deterministic regen landed: stamps removed from payload, `unique_abilities` sha256 identical (`5edc3049…`), refresh PASS. |
| B5 | **Journal twin loop.** Delete `solver/journal.rs` consumer path (`fast_root_loop_journaled` in `main_dag.rs`, env `RABUKA_AB_FAST_JOURNAL`) — flip criterion unreachable (see Measured dead). Core journals untouched. | DONE (2026-12-16): twin loop + `solver/journal.rs` + `journal_equivalence.rs` root (33 tests) deleted; suite 6,113 passed / 0 failed. |

### Tier 1 — representation: less code and fewer bugs

| # | Item | Status |
|---|---|---|
| C1 | **Deferred attribution.** `recalculate_constants` builds 9 `Vec<BonusSource>` of Strings per pass (17 `BonusSource::new` sites, `modifiers.rs`), read only by display. Record Copy tuples `(target, kind, amount, source_card, ability_idx)`; format strings lazily in display projection. | DONE via deferral (2026-12-16): census showed the waste was eager argument evaluation at the 12 `DisplaySources` push sites (color `String` allocs evaluated even when Off discards the record; `ui_text` was already free). `DisplaySources::push` now takes `FnOnce() -> BonusSource` — Off never evaluates the closure. Copy-tuple storage dispositioned unnecessary: Off vecs are empty (clone already free in search), and the tuple form would churn serde shape + display resolution for no measured gain. The 5 `if action_display_enabled()`-gated sites were already deferred. |
| C2 | **`enum Seat {P1,P2}`.** Replace `PlayerId(Arc<str>)` string layer (~120 impl lines for a 2-value type; `"player1"→"p1"` normalization ×2 in one fn, `game_state/mod.rs:712,740`). Serde rename keeps wire bytes. First slice: movement events stop round-tripping `ZoneId → as_str → re-parse`. | PARTIAL (2026-12-16): slice 1 DONE (typed movement inner recorder, semantics preserved incl. EnergyZone→Energy collapse). Slice 2 DONE — `Zone` alias deleted: `enums.rs:41` is now a plain `pub use ZoneId` re-export; ~925 refs renamed across 68 engine files + 4 test files; effect decoder regenerated (Zone→ZoneId tokens only); zero code refs to the alias remain (prose mentions kept). Slice 3 DONE — `PlayerId` is enum-backed (`Seat` + `Custom` escape hatch; seat clones are memcpy, serde wire-identical, `default()` empty sentinel and player1/player2 spellings preserved). Remaining nicety: effect-target `"player1"→"p1"` string sites (6) still hand-parse — cosmetic, resolvers already fail-closed. |
| C3 | **Delete `CardFilter`.** Make `EffectFilter::matches` the one filter; delete the translation layer that downgrades enums to `&str` and hardcodes `cost_values: None` (`ability/util/filter.rs:647`), `exclude_cards: None` (:696). First slice: wire the dropped fields (fidelity fix). | PARTIAL (2026-12-16): `cost_values` wired from `effect.cost_values_any()`. Census: corpus carries `cost_values`/`exclude_cards`/`exclude_names` **0 times**; `EffectFilter` has no exclude fields (prompt-side only) — so no live fidelity hole existed. Full layer deletion still TODO. |
| C4 | **`GameState` Core/Display split.** 142 fields; `sim_clone()` clones logs/snapshots then clears them (`tracking.rs:214`); `performance_snapshots` never cleared. Display/session state behind `Option<Box<…>>`, `None` before clone. | PARTIAL (2026-12-16): scoped wins landed — `bound_sim_bookkeeping` + `clone_for_search` now also clear `performance_snapshots` (ever-growing, cloned per node) and `last_ability_trace`. Full split dispositioned as multi-week migration (142-field direct-access surface across engine/bins/tests + serde flatten; several "display" fields are gameplay-adjacent: `ability_applications`/`considered_abilities` feed turn/live resolution, snapshots feed llcg/replay on real states; scratch buffers are read by bot_arena exact-state snapshots and recalc take/restore is not reentrancy-proven for TLS). Log clone-then-clear measured non-dominant in headless configs (logs empty when logging off). |
| C5 | **One event log with cursors.** One movement stored 5× (`modifiers.rs:3024-3125`); queue entries snapshot 4 more times (`queue.rs:125-147`). Single `events: Vec<GameEvent>` + cursor windows (batch/turn/entry). Finishes E1 structurally. | PARTIAL (2026-12-16): slice 1 DONE — `batch_movements` Vec deleted; batch is now a cursor window (`batch_start`) into `turn_movements` via `batch_movements()` (one stored clone per movement instead of two; serde-skipped derived field). Remaining stores dispositioned: `recently_moved_typed` derivation loses the Some(empty) snapshot-terminal distinction fixtures seed; `cards_moved_this_turn` has a second writer (modifiers.rs:2852) not via the log; `position_change_events` is a distinct typed watcher list written by position effects directly; queue-entry snapshots must stay durable copies while the turn log clears/retains. Full single-log design needs an epoch-stamped append-only log (no clear/retain) — multi-week E1 migration. |
| C6 | **Deterministic modifier tables.** Replace 20 `HashMap`s in `GameModifiers` with sorted dense structures; kills hash-order gameplay dependence (`compat.rs:36-52`). Moonshot: needs outcome-diffing budget. | DONE as measured rejection + journal sort (2026-12-16): full BTreeMap swap implemented (suite green, bench `total_actions` identical 33,570) but **allocations +7.3%** (1,761,027 → 1,889,615, release alloc_tracker build, aqours_cup 200g random) — BTreeMap node-per-insert in the recalc rebuild hot path fails the PERF alloc gate. Census showed no order-sensitive iteration over mods maps outside the journal key-collect, so the swap bought determinism where nothing iterates. Reverted; landed instead: `journal_touch_all` keys sorted (canonical capture, journaled-mode only, zero hot-path cost). Revisit only if a real order-sensitive site appears. |

### Tier 2 — speed: attack execution volume, not clones

v15 profile: ~390k clone-executions/20 games, ~37 executions/leaf,
clones ≈18% of wall (HOT_PATH_AUDIT). Execution *count* is the mass.

| # | Item | Status |
|---|---|---|
| D1 | **Distill v18 → root policy (`v15d`).** `pair_residual_v2` precedent: +0.93pp/6,000g (p=0.0403) at 1.10× cost. Train root-action ΔQ on CRN groups at 10× data; ship exact live-set+mulligan + 1-exec/root scoring. Target 8–20 gps, retain +1.8…3.7pp of v18's edge. Gates: held-out pairwise agreement >65%, unseen-deck paired arena vs v15+v18. | TODO |
| D2 | **Exec-only Main projection.** Live projection already executes without settle (+19% aps). Extend to DAG nodes: execute + drain choices/autos, no phase advancement. Gate: bit-identical fixed-seed pins; else paired A/B. | MEASURED-NEGATIVE (2026-12-16): implemented behind `exec_only_main` gate at 10 Main-expansion sites; identity proven (`sim_bench --ab`: identical_games=true, actions 12,135 both arms, outcomes 43/57) but speed delta **−0.3%** (37.65s vs 37.76s interleaved) — settle in Main early-returns (pending-choice/non-automatic checks), so there is no phase-advance cost to remove. Gate code deleted (no dead machinery kept); revisit only if profiling shows settle share in Main nodes. |
| D3 | **One CRN driver + one determinizer.** pimc has 5 `choose_action_*` drivers, 5 `rollout_action*`, 4 determinizers. One `crn_rerank(cfg)` + `sample_world(Mode)`: pimc 2,254→~850 lines, bit-identical gate. Delete multi-live enumeration (measured ±0.00pp). | PARTIAL (2026-12-16): dead drivers deleted — v12 `choose_action` set, `choose_action_v15_probe` set, v19 set (exclusive helpers included; callerless after B2 kind deletion): pimc 2,254→1,554 lines, v18 identity pins bit-identical (7,299 actions, 28/32, aqours 60g seed1, two build configs). Determinizers: pimc kernel already single (`determinize_fair_opts` + fair wrapper; live variant separate); cross-kernel unification with `DeterminizationSampler` dispositioned NOT identity-preserving (different RNG streams/consumers). Remaining: v17/v18 skeleton unification (v18 faithful actor vs v17 fast actor share CRN rerank shape but differ in continuation/leaf — parameterized driver is the remaining ~700-line opportunity, needs its own identity gate). |

### Tier 3 — parser & tests economics

| # | Item | Status |
|---|---|---|
| E1 | **Strip prose from bytecode.** `abilities_strings.bin` 858KB, 60% verbatim `full_text`/`triggerless_text`; condition `text` decoded only under `debug_conditions`. Exclude prose keys from the bytecode blob (JSON keeps them); audit runtime readers first. | REJECTED on corpus evidence (2026-12-16): `full_text` is gameplay identity (`trigger.rs:832` text equality, trigger scans) — load-bearing. Stored `triggerless_text` ≠ Rust `【】`-derivation for **1143/1143** abilities (parser strips `{{icon.png|…}}` prefixes), so stripping it changes `triggerless_text()` everywhere. Node `text` feeds describe fallback. Remaining strippable subset (condition-only `text`) unmeasured, est. ≤150KB raw — not worth a bytecode format change. |
| E2 | **One decoder generator.** Hand-written `kind_from_action` (~300 lines, `effect.rs:834`) duplicates generated `effect_decoder_gen.rs`. Emit the JSON-oracle fn from the existing generator; delete hand copy. Later: typed const emission replacing JSON→binary-JSON→BcReader→generated decoders (host first). | TODO |
| E3 | **Clause grammar for the singleton cascade.** 44/77 effect handlers fire exactly once (measured wins over 1,141 texts); 38 normalize + 9 finalize + 6 corpus post-hoc steps. Tokenizer + compositional builders for the 3 dominant shapes; est. −8…12k of 24.7k parser lines. Stage handler-by-handler behind zero-diff regen gate. | TODO |
| E4 | **Scenario-file tests.** Effects: 152k lines/3,993 tests in one binary at ~38 lines/test; `scenario_oracle` + C fixtures prove 10–14 lines/test. Migrate formulaic categories (gain/score/draw/cost_mod ≈1,507 tests): ~57k→~15k lines. Setup slices first: split effects root, helpers compiled once. Seeded conservation-fuzz root in the cargo gate. | TODO |
| E5 | **Web: one transport + prod debug gating.** Two client stacks (server fetch/SSE vs WASM worker) over one engine — pick one. Unconditional: gate `exec_code`/`debug_*` endpoints (`web_server.rs:1802-2248`) out of prod builds, merge duplicate undo/redo pairs, unify DeckLog parsing (3× JS + 1× Rust). | PARTIAL (2026-12-16): debug gating DONE — 8 handlers (`exec_code`, `debug_rewind/redo`, `debug_snapshot`, `debug_frames`, `debug_dump_frames`, `bot_eval`, `debug_conditions` + helper) behind new `server_debug` feature (OFF default; routes 403 via stubs); verified under `--features server` suite, zero warnings. Transport unification (product decision), undo/redo merge, DeckLog unify still TODO. |

## Fix log

(populated as batches land; each entry: batch id, what landed, suite result)

- **2026-12-16, adoption:** programme recorded; B1 LLCG exempted by user
  directive (experiment, keep). Tree check: engine/src, engine/tests,
  cards clean; dirty concurrent work confined to platforms/ds,
  platforms/jaguar/c, platforms/nitro_shared — B4 jaguar deletion
  blocked until that work lands/cleans.
- **2026-12-16, Batch A (B3+B4+B5):** decks_baked centralised (7 copies
  → 1 canonical + 3 shims, wasm orphan deleted); stub ports
  cdi/genesis/ps1/wii/sdl deleted (58 tracked files, `git rm`);
  compile_abilities dual writes removed (canonical engine/snes writes
  only; stale `cards/build/` copies deleted from disk); abilities.json
  stamps removed with `unique_abilities` sha256 unchanged and full
  `cards/refresh.py` PASS; journaled twin loop + `solver/journal.rs` +
  equivalence root deleted. Jaguar port deletion deferred (dirty
  concurrent `jaguar/c/` work). Suite: **6,113 passed / 0 failed**,
  zero warnings (6146 − 33 journal tests).
- **2026-12-16, Batch C (C3 slice + E5 gating; E1 rejected):** C3 —
  `cost_values` wired in `CardFilter::from_effect`
  (`ability/util/filter.rs`); corpus census shows the three `None`
  fields never occur in abilities (0/1143), so this is
  correctness-by-construction, not a behavior change. E1 strip
  **rejected** (see Tier 3 table: full_text is trigger identity;
  triggerless derivation mismatch 1143/1143). E5 gating landed
  (`server_debug` feature, 8 stub handlers, unused-import fix).
  Verified: `cargo test --features server --tests` **6,113 passed /
  0 failed, zero warnings** (two runs; first caught the `Card` import
  warning, fixed by cfg-gating the import).
- **Batch B census (ready to execute, recorded 2026-12-16):**
  Registry `engine/src/bot/registry.rs` (521 lines): delete variants
  V1–V6, V7Rollout, V9, V10, V12, V13, V14, V16, V15Probe, V17, V19,
  Conductor (+ KINDS rows, dispatch arms, PROBE block :250-294 which
  uses `v8_main`); drop `v2_policy`/`plan` params from
  `choose_action`/`choose_live_set` (:241-248, :349-357); Random
  live-set fallback `strategy::choose_live_set_action` (:403) →
  first-action. Keep: V7, V7Plain, V8, V8Commit, V11, V15, Azalea,
  Vbr, Vbr15, V18, Neural, Random (12).
  Files to delete: `strategy.rs`, `strategy_v2/v3/v4/v5/v6.rs`,
  `conductor.rs`, `search_bot.rs`, `v7_ismcts.rs`, `rollout.rs`,
  `v8_main.rs`, `v10_live_solver.rs` — with transplants:
  `v10_live_solver::exact_pass_probability{,_from_categories}` →
  `solver/live_solver.rs` (call sites :124,:173,:867,:885; types
  already imported there); `v7_ismcts::sample_world`+`Config` →
  `bot/neural_search.rs` (sole remaining user after v7_main edits);
  `v7_main.rs` uses `ability_is_worth_spending` (:1309), `class_value`
  (:1325), `refine_scores` (:1475), `rollout::price_main_actions`
  (:868) + `price_main_actions_at_horizons` (:1491) — move the two
  predicates into v7_main, delete/branch-off the env-gated pricing +
  refine (verify gating at each site first);
  `strategy_v7.rs` env branches `V7_ROLLOUT` (:496),
  `V7_ROLLOUT_ASSIST` (:2560) deleted;
  `v8_live.rs` env-gated `v8_main::evaluate_actions` (:1544) branch
  deleted; `strategy_v8::score_actions_v8` (delegates to v8_main,
  `strategy_v8.rs:75`) deleted (check bin callers);
  `bot/evaluation.rs:12` `strategy::choose_action_heuristic` →
  first-action;
  `ismcts.rs` KEPT (neural_search + `Bot` use it).
  `bot/mod.rs`: remove deleted mod decls + re-exports (:1-40 region).
  Signature callers to update (drop 2 args + constructions):
  bins `bot_arena`, `sim_bench`, `bot_replay`, `calibrate`,
  `live_calibrate`, `ppo_collect`, `turn_replay` (V2Policy/V3Plan
  hits measured), `human_vs_v7` (v10 ref); `web_server.rs`;
  `web_ui/index.html` dropdown options; change `bot_arena` default
  opponent from v2. Solver-internal drivers for deleted kinds
  (`solver::choose_action_v14/v16/exact`, `pimc::choose_action{,_v15_probe,_v17,_v19}`)
  delete if no non-registry callers (census before cut; else D3).
  Gate: full suite + `cargo test --bin bot_arena`/`--bin sim_bench`
  compile checks + `--features server` suite.
- **2026-12-16, Batch B (B2 dead generations) EXECUTED:** registry
  29→12 kinds (V7, V7Plain, V8, V8Commit, V11, V15, Azalea, Vbr, Vbr15,
  V18, Neural, Random); `v2_policy`/`plan` params dropped from
  `choose_action`/`choose_live_set`; PROBE block deleted. Files
  deleted: `strategy(_v2..v6).rs`, `conductor.rs`, `search_bot.rs`,
  `v7_ismcts.rs`, `rollout.rs`, `v8_main.rs`, `v10_live_solver.rs` +
  bins `bad_game_report`, `calibrate`, `turn_replay` (generation-only
  tools) + Cargo entries. Transplants (verbatim, diff-checked):
  v10 exact-DP → `bot/solver/exact_pass.rs` (live_solver repointed);
  `sample_world`/`mix64`/`own_visible_pool` → `neural_search.rs`
  (Config narrowed to `own_pool: bool`); v4/v5 helpers
  (`flip_stats`, `heart_pool*`, `alloc`, `hand_lives`, `binom_ge`,
  `estimate_opp_score`, `choose_mulligan_v4`, `lives_in_hand`
  re-export) → `strategy_common.rs` (observation/v7/v8_model/v8_live/
  live_game repointed; env branches V7_MAIN_V6/V7_LEASE_V6/
  V7_LIVE_V6/V7_ROLLOUT*/V8_LIVE_START_PROJECTION deleted with their
  modules — defaults unchanged); v1 heuristic → `evaluation.rs`
  (ismcts Bot rollouts preserved); `strategy_v8::score_actions_v8`
  now delegates to v7_main's scorer (llcg/replay tooling; v8_main's
  two-ply scorer deleted). `solver::choose_action_v14/v16/exact`
  deleted (callerless). Bins updated: bot_arena (default v2→v8),
  sim_bench, bot_replay, live_calibrate, ppo_collect (ladder map),
  human_vs_v7 (V10 seat removed; harness test pins rejection);
  match_runner + llcg signature updates; web dropdown trimmed.
  pimc drivers retained (v18→v17 internal call) — D3 scope.
  Verification: full suite **6,113 passed / 0 failed** (jobs=1; two
  jobs=2 attempts died on machine RAM — 1.1GB free — not code), all
  21 bins compile (`cargo test --bins`), zero warnings. Note: first
  census truncated per-pattern hits at 14 and missed v8_model/
  v8_live/live_game `flip_stats` refs — caught by compiler, fixed.
- **2026-12-16, Batch C1 (deferred BonusSource attribution):**
  `DisplaySources::push` closure-deferred at all 12 accumulator sites
  (`engine/src/core/game_state/modifiers.rs`); BonusSource shape/serde
  unchanged (On-path records byte-identical by construction). No bench
  taken (box RAM-starved mid-batch: 1.1GB free, jobs=1 needed; the win
  is structural — Off closures never run — not a tuned-hotpath claim).
  Suite: **6,113 passed / 0 failed**, zero warnings.
- **2026-12-16, Batch C2 slice 3 (Seat-enum PlayerId):**
  `PlayerId(Arc<str>)` → `PlayerId(PlayerIdRepr::{Seat, Custom})` in
  `core/player.rs`; new pub `Seat` enum (index/opponent/as_str) +
  `PlayerId::seat()`. Invariants preserved by construction: From/
  Deserialize normalize exact "p1"/"p2" (Custom never holds them);
  "player1"/"player2" stay Custom (current distinct semantics);
  `default()` = Custom("") sentinel; serde writes plain strings
  (wire-identical). 78 `.id.clone()` sites now memcpy for seat ids.
  Suite: **6,113 passed / 0 failed**, zero warnings (one unused
  OnceLock import caught + removed).
- **2026-12-16, Batch C5 slice 1 (batch cursor window):**
  `batch_movements` storage deleted; `batch_start: usize` +
  `batch_movements()` accessor + `clear_batch_movements()` in
  `core/game_state/mod.rs`; single push in the movement recorder;
  turn turnover resets the window, `clear_turn_area_movements`
  retain rebases it; profiling feature still reads the window empty.
  Readers repointed (queue snapshot collect, event_bus, movement
  conditions ×4, display, replay) + 8 test sites. Remaining stores
  dispositioned in the C5 row. Suite: **6,113 passed / 0 failed**,
  zero warnings.
  Environment note: disk hit 0-free mid-batch (target incremental
  cache 8.3GB+); deleted `rabuka_target/debug/incremental` (31.9GB
  recovered; first rebuild slower, correctness unaffected).
- **2026-12-16, Batch C6 (deterministic modifier tables — measured
  rejection):** census first: no iteration over GameModifiers maps
  anywhere outside the D196 journal key-collect (`for`/`.iter()`/
  multiline forms all checked; readers are `get`/`entry`/clone).
  BTreeMap swap implemented anyway as the experiment (20 fields +
  scratch/accumulators + ~25 signature sites + HeartColor Ord +
  compat unconditional BTreeMap): full suite green, bench
  `total_actions` identical (33,570), but allocs **+7.3%**
  (1,889,615 vs 1,761,027 baseline, same release alloc_tracker
  build, aqours_cup 200g seed1 random) — node-per-insert in recalc
  rebuilds. Per PERF contract (gate on alloc counts) the swap was
  **reverted**; landed instead: sorted journal key capture in
  `journal_touch_all` (game_modifiers.rs). Suite after sort:
  **6,113 passed / 0 failed**, zero warnings.
- **2026-12-16, Batch D2 (exec-only Main — measured-negative,
  reverted):** gate + `execute_main_action` at 10 Main-expansion
  sites in main_dag.rs (run_dag_world_inner ×4, choose_main_action_fast,
  _2ply ×2, _1ply_v15, top_root_candidates ×2; next-turn sims and
  settle internals untouched). Pins: aqours_cup 100g seed1 v15 —
  OFF identical to pre-change baseline (12,135 actions, 43/57);
  `--ab exec_only_main` interleaved: **identical_games=true,
  −0.3% secs** (37.65 vs 37.76). Settle in Main is early-return
  checks; no advance cost exists to remove. Gate deleted; tree
  restored to 35670299 code (suite state carried, md-only commit).
- **2026-12-16, Batch D3 (pimc dead-driver deletion):** deleted
  v12 set (`choose_action`, `rollout_action`, `rollout_from_state`,
  `det_count`), v15-probe set (`choose_action_v15_probe`,
  `rollout_action_v15`, `rollout_full_game_v15`), v19 set
  (`choose_action_v19`, `rollout_action_v19`, `rollout_v19`,
  `eval_rollout_leaf_rb`) from `bot/solver/pimc.rs` (2,254→1,554
  lines). Shared helpers kept (`eval_rollout_leaf` used by v17/v18;
  `determinize_fair*` kernel; v17 kept as v18's ablation fallback).
  Identity: v18 aqours_cup 60g seed1 — 7,299 actions + 28/32
  outcomes identical pre/post on two build configs (profiling and
  plain release). Suite: **6,113 passed / 0 failed**, zero warnings.
- **2026-12-16, Batch C2 slice 1 (movement ZoneId round-trip):**
  `push_movement_event_inner` extracted in
  `core/game_state/modifiers.rs`; typed entry canonicalizes
  (EnergyZone→Energy, the former round-trip's one lossy step) and
  delegates with typed ids; string entry parses once + drift log;
  `GameEvent::CardMoved` zones derived from typed ids
  (Unknown→None ≡ former `Zone::from_str`). Suite: **6,113 passed /
  0 failed**, zero warnings. Alias census for slice 2: `Zone` is
  only `pub use ZoneId as Zone` (enums.rs:41), no local `enum Zone`
  anywhere; ~925 bare-word refs / 68 files; no platform importers.
- **2026-12-16, Batch C2 slice 2 (Zone alias deleted):** enums.rs
  re-export renamed to the type's own name; token renames
  (`Zone::`/`Option<Zone>`/import tokens) across 68 engine files +
  4 test files (2 missed by truncated census — `effects/target.rs`,
  `choice/target.rs` — caught by compiler); effect decoder
  regenerated via `cards/generate_effect_decoder.py` (READER_MAP key
  updated; diff = Zone→ZoneId tokens only); false-positive files
  (EncodedZone/EnergyZone/ResolutionZone substrings, prose) excluded
  by census. Suite: **6,113 passed / 0 failed**, zero warnings.
  Bins not re-run (no bin referenced the alias; lib API name set
  unchanged apart from the deleted alias).
- **2026-12-16, Batch C4 (scoped GameState display clearing):**
  `bound_sim_bookkeeping` (tracking.rs) and `clone_for_search`
  (main_dag.rs) now clear `performance_snapshots` +
  `last_ability_trace` alongside the logs. Census basis:
  snapshot readers are display/replay/live_calibrate/llcg (llcg
  never routes through bound paths — verified); trace store already
  debug-gated (`resolver.session.debug_trace`), test-diagnostics
  readers only. Full Core/Display split dispositioned in the C4 row.
  Suite: **6,113 passed / 0 failed**, zero warnings.
- **2026-12-16, CI provenance repair (working-state pass):** the
  `cards/refresh.py --check` gate was red on the default Python 3.13
  (plain zlib 1.3.1) because the committed `cards.bin.z` was written by
  CPython 3.14's zlib-ng (95,603b vs 95,732b recompiled from the same
  `cards.json`). The gate now decompresses both streams and compares
  payloads; a different zlib build is reported as a note, while a
  truncated stream or stale payload still fails. Added
  `cards/ability_extraction/tests/test_refresh_provenance.py` (4 tests:
  exact pass, compression-only difference pass, truncation fail,
  stale payload fail) to the wire-contract runner, and aligned
  `docs/ADDING_AN_EXPANSION.md` with the new semantics. No generated
  artifact recompressed and no engine code touched. `refresh.py --check`
  **clean** under both 3.13/plain-zlib and 3.14/zlib-ng; two earlier
  runs had shown 6/7 gates PASS with only build provenance red.
- **2026-12-16, fuzz-gate id exhaustion (working-state pass):** the CI
  corpus fuzz (`bot_arena --games 400 --fuzz-decks`) panicked at
  `core/card/data.rs` `next_id += 1` — it pre-built 400 deck pairs,
  ~57k per-copy ids against an `i16` id space. Added
  `CardDatabase::truncate_copies(base)` (reclaims every copy id since
  `base` from cards/flags/group bits/ability indices/suppress/name
  index) and changed `--fuzz-decks` to sample all decklists up front
  but build templates in bounded ≤128-game chunks, recycling ids after
  each chunk. Global game numbers (and therefore seeds/recipes) are
  unchanged: `run_and_merge` takes a `game_start`, `Matchup` carries
  `fuzz_start`, and `RunStats` now has `AddAssign` so chunk totals fold
  into one report. Non-fuzz paths are byte-for-byte unchanged (same
  shared templates, same `game_start = 0`). Smoke (8 games, 6-0-2 with
  the same outcome split as the pre-fix run) and the 400-game seeded
  fuzz both pass after
  the fix (E400 in 27.6s, 14,501 actions, no conservation break); the
  fuzz gate had been red since it was introduced in `9a79f04e`
  (2026-12-14). Final gates after the change: `cargo test --tests`
  **6,113 passed / 0 failed**, `--features server --tests` **6,113
  passed / 0 failed**, `cargo test --bins` all bins compile, no compiler
  warnings (only the two informational bytecode-size lines from
  `build.rs`), `refresh.py --check` clean under both interpreters.
