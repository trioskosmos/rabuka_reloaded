# C Port Master Plan — Active Work Order

Canonical, current-state plan for `engine_c_wip/`. **This is the only active work order for the C port.** Historical rationale and superseded status live in [archive/](archive/README.md) or git history; the trace protocol contract is [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md).

## 1. Scope and governing rules

- **Target:** the full current card game — **all 1,143 unique abilities across every ability-bearing card** — running on C with full behavioural parity against the frozen Rust oracle. The next expansion is not part of this scope; the current card corpus and Rust rules are the spec until the port is done.
- **No calendar estimates.** Work order is dependency order, not weeks. Stop when the Definition of Done in §5 is met.
- **Phase 1 (active):** make C a faithful, clean, C-native implementation of the Rust engine, then close every trace divergence. **Phase 2 (deferred):** console RAM/`.text` compression. **RAM is not a Phase 1 design constraint** (RAM can go up): use dynamic/generous storage and typed records; only genuine target toolchain limits (e.g. stack/endianness on real console builds) may impose a bound, and those bounds must be checked, never silently truncated.
- **Code quality outranks trace count, but the steady state target is zero divergences.** Delete approximations, global relays, wire-string bags, duplicate executors and fixed-capacity drops; do not buy a trace with per-card hacks or by restoring deleted bad code. A verbatim rewrite may temporarily show a root-caused regression, which must be tracked and then retired through the shared mechanism.
- **Rust is the behavioural oracle, not sacred text.** Bad Rust — duplicated state, dead fallbacks, stringly bags, shadow latches, approximations, accidental complexity that also makes the C port worse — can and should be refactored or rewritten. You have git and the 6,000+ Rust tests: use them. Behaviour-preserving Rust refactors land whenever the full unfiltered Rust gate stays green; deliberate behaviour changes are gated by the Rust suite, trace regeneration and the matching C port. Record the oracle commit/trace corpus before and after. Keep the Rust module layout familiar because C deliberately mirrors it.
- **C-native end-state, not Rust-shaped emulation.** Rust is the behavioural oracle; C gets its own clean runtime shapes:
  - one owner with one lifetime for resolver/continuation state (inline queue-entry ownership, moves on push);
  - immutable effect/condition trees in a match-lifetime arena or stable handles — no deep cloning, pin pools or allocation ledgers;
  - explicit typed continuations/choices/results/routes; generated enums/tables/decoders from one schema; no `strcmp` in engine logic;
  - dynamic collections/strings or generous checked bounds; explicit error statuses instead of ignored `void`/`int` failures;
  - real internal headers and opaque engine boundaries; test/web/console host code outside the core library.
- **Anti-goals (never re-propose):** greenfield rewrite of working leaf executors; new global relays; fixed-capacity truncation or pointer-keyed side tables; per-card special cases; `step_results`/`ValueRef`/`RbStepState`; M5 `SYNC` queue-import-for-PASS hacks; piecemeal Flat ISA lowering or Rust-on-Saturn (`wasm2c`); keeping bad code to preserve a green number.

## 2. Current measured state

Last recorded full trace sweep: `report_pass9` on the current working tree (5,999 traces, host AST-only `-DRB_NO_FLAT_ISA`):

| Gate | Recorded result |
|---|---|
| Full trace parity | **4,973 PASS / 332 DIVERGED / 217 PARTIAL / 477 SETUP_ONLY**, 0 crashes |
| Trace metrics | `actions_ok=30,777`, `actions_fail=536`, `ar_mismatch=25`, `sync_bad=16`, `checks_ok=115`, `checks_fail=9`, `blocked_steps=440`, `resyncs=981` |
| Prior baseline (`report_passed3`) | 4,880 PASS / 414 DIVERGED / 228 PARTIAL / 477 SETUP_ONLY; `ops_skipped=52` |
| C host gate | **60 PASSED / 0 RED**, `make regen-check` PASSED |
| Rust oracle | `cargo test --tests` — 6,531 passed, 0 failed |
| Ability corpus | 1,143 parsed unique entries = **1,141 real abilities** + 2 `is_null` reminder-text entries; 51 action kinds, 24 condition kinds |
| Ability execution coverage | **1,133 / 1,141 real unique abilities** exercised by `# RESOLVE`/`# ABIL` trace hooks (8 missing; 2 `is_null` excluded); manifest: `engine_c_wip/tools/ability_exec_coverage.py` |

**Interpretation of non-PASS buckets:**
- `DIVERGED` (375) are real behavioural differences in C and must reach zero. Direct fixture ops turned previously opaque fixture-mutated prompts into verified C transitions; the false-mid-action ops were suppressed with the trace-only `EngineActionGuard` + direct-trigger arming flag.
- `PARTIAL` (216) are blocked/unverified steps: untraced high-level direct `TurnEngine::execute_main_phase_action` / trigger-scan test calls and prompts whose source state is not serializable yet. They are not accepted as permanent artifacts.
- `SETUP_ONLY` (477) execute zero engine transitions (pure helper/fixture tests). They are honest non-coverage and must not be counted toward ability coverage.

### Already-landed foundation (do not redo)

Stage 1 coverage baseline: Rust trace hooks `TRACE_RESOLVE_HOOK` + `# RESOLVE` comments (`runtime_flags.rs`, `process_current_ability`, constant scans) and `engine_c_wip/tools/ability_exec_coverage.py`; full Rust gate green (`cargo test --tests`), 5,999 traces regenerated, 1,133/1,141 real unique abilities covered (8 remaining: ab#171, #346, #539, #642, #691, #730, #912, #1077).

Stage 1 direct-fixture op tracing landed: `TRACE_DIRECT_ENTER_HOOK`/`TRACE_DIRECT_LEAVE_HOOK` wrap direct `GameState::trigger_auto_ability` and `process_pending_auto_abilities` calls as verified `A trigger_auto_idx` / `A process_pending` ops (Rust `trigger.rs`/`queue.rs`, C `tools/trace_replay.c`); `EngineActionGuard` + trigger arming suppress partial ops inside untraced high-level actions. Fixed two C bugs exposed by this: `rb_trigger_auto_ability_by_index` hardcoded `"自動"` trigger match and `rb_move_gate_optional_source` offered a pay/skip prompt for an empty source zone (HOT PASSION!! empty energy deck). Result: `report_pass9` 4,973 PASS / 332 DIVERGED / 217 PARTIAL / 477 SETUP_ONLY. Next: burn down the 332 verified divergences by Rust module; remaining Stage 1 items are direct high-level action tracing / queue-pending serialization for the 217 PARTIAL and the 8 uncovered abilities.

R0 AST-only host default; R1 typed `RbActionType`/`RbOperator`/zones/`RbEffectExtras`/`RbCardFilter`; R2 typed `RbCondCtx`/`rb_cond_eval`, structural condition equality and generated condition types; R3 per-entry/inline `RbResolverState` with `rb_cur_resolver` and ownership handoff; R4 7-variant `RbChoiceVariant`, `rb_build_choice_result`, Rust-order `rb_dispatch_choice_result` and `rb_provide_choice_result`; R5 typed dispatch; R6 single `rb_move_cards_core`; R7a/b deleted corpse helpers and split `condition/`; R3e moved cost/look/choice scratch onto `GameState`; R4c began typed routes and deleted file statics. `sizeof(GameState)` is no longer a correctness target; its old pinned-byte ceiling is retired.

### Rust oracle cleanup / parser-owned semantics (Stage 1, in progress)

The engine is being stripped of text and field-shape sniffing: the parser owns printed-language interpretation and emits explicit typed fields; the engine reads fields only. This also removes guessing that the C port would otherwise have to mirror.

- Removed duplicate `EffectFilter` storage for `source`, `target`, `destination`, `count`, `optional`, `non_stackable`, `alternative_condition`; getters read the one canonical field on `AbilityEffect`/`CompoundBranch` (`e4b901e1`, `39b450d0` for comment-archaeology batch 1).
- Retired the dead `_EFFECT_BLADE_EQUAL_GAIN` rule and its setter: after the matcher rejected `同じことを行う` it matched zero real dispatch inputs; the effect-registry coverage test caught it, and removing it keeps a zero corpus diff.
- Removed the dead position-keyword scan in `zones.rs` / `Ability::trigger_position_allows` (zero corpus triggers carry position words; parser `activation_position` owns the real gate), the dead `wants_wait_energy_to_zone` inverted-source branch in `energy.rs`, the dead `ability_gain.contains("ALL")` branch and printed-text `gain_text.split('+')` fallback in `modifiers.rs`.
- Trace v2 direct ops now carry `maps=rid:card_no` hints for cards that never appear in a canonical SYNC block, and hidden fixture state is imported on SYNC: `TS` (turn_state_changes), `RS` (recently_state_changed + owner want), `RM` (recently_moved), `YC` (yell_occurred), `DR` (deck_refreshed_this_turn), `RV` (reveal owner/kind). This dropped `ops_skipped` from 52 to 0.
- C parity fixes: standalone double-baton answer path (option-index pair resolution + play-path delegation), `paid_cost_this_turn` membership scan (was indexing the list by card id), `state_change_condition` primary window + target either/both union, state-change window cleared at queue drain (Q323), revealed-pool owner scoping (`zone_ids_cond`), and Riko deck_top_or_bottom keeping the selected waitroom card until the position answer.
- C cleanup pass 5: deleted ~2,280 lines of uncalled duplicate executors/accessors from `rules.c`, deleted duplicate score group matchers, removed stringly debug spam/archaeology, fixed truncation warnings; C host gate stays 60/60.
- C cleanup pass 6: `rules.c` perform_yell now reads resolver-owned moved cards + full per-unit branch, heap-grown rule state; trigger matching uses exact token kinds (`rb_trigger_is`/`rb_parse_triggers`), dead printed-trigger position scan and `g_ident` side table deleted, action prompts use typed triggers; parity `4973 PASS / 332 DIVERGED`.
- Parser-emitted fields now consumed by the engine:
  - `play_time_cost` (`"reduction"` / `"alternate_cost"`) and `play_time_payment` (`"shuffle_waitroom"` / `"wait_stage"`): replaces `is_ll_bp7_play_cost` shape sniffing, `is_play_time_cost` text matching, `そうしたとき` matching, and the shape branch in `play_time_alt_cost_chars`.
  - `heart_colors_from_discarded_cards`: replaces the `handle_bp6_pattern` field-shape detector (`resource=heart + per_unit + per_unit_type=discard + multiple_targets`).
  - `select_stage_members`: replaces the gained-ability text check (`ステージ`/`メンバー`) in `ability_ops`.
  - `copy_ability_from_cost_card`: replaces the `そのカードが持つ` text check in `ability_ops`.
  - `revealed_from_hand`: replaces the `"PL!-sd1-006-SD"` card-number literal in `move/placement.rs` (also covers `PL!-pb2-014`, same printed clause).
  - Condition `trigger_event.type = "deck_refresh"` (parser-stamped) replaces the `リフレッシュ` condition-text check in `watch.rs`; `watches_ability_resolution` effect field replaces the `能力が解決` text check; the `ライブが成功/に成功` text fallback was removed (the parser already emits `live_success` trigger events).
  - `choice` option-group propagation keys off the existing parsed `per_unit` field instead of `effect.text.contains("につき")`.
- Remaining Stage 1 parser/schema work: move the `energy.rs` under-member→energy/empty_area "special case" shapes to canonical parser output; decide whether the legacy trigger-text position scan in `zones.rs` is still reachable (current corpus triggers contain no position words); continue typed-enum / payload migration for `EffectFilter`.
- Rust oracle simplification (rules in [RUST_SIMPLIFICATION.md](RUST_SIMPLIFICATION.md)): write down the refactor purpose/rules and start with the per-unit subsystem — delete uncalled `resolve_per_unit_score_sum*` / `resolve_per_unit_count_with_mods` wrappers and the dead `PerUnitRequest.mods` threading, make internal helpers private, and move the shared per-unit helpers (`per_unit_base`, `capped_units`, `per_unit_source_cards`, `PerUnitFilter`) into `util/per_unit.rs`; next, emit a typed per-unit descriptor from the parser and then port the single resolver to C and delete C's duplicate per-unit implementations (`score.c`, `dynamic_count.c`, `draw.c`, `modifiers.c`, `misc.c`).

## 3. Golden path

### Stage 0 — Freeze the oracle and establish the real baseline

1. Tag/record the Rust oracle commit and trace corpus. Rust gameplay rules are the spec unless a deliberate, tested Rust refactor/cleanup improves both engines. Behaviour-preserving Rust refactors are always allowed (full Rust gate green, regenerate traces if trace output changes); gameplay-behaviour changes require Rust suite green → regenerate traces → port change → update C. See the Rust-refactor permission in §1.
2. Run fresh baseline: Rust full suite, full 5,999-trace parity (both host and `--no-flat-isa`), C host gate, soak, and record the trace-corpus hash.
3. Build an **ability coverage manifest** from `cards/abilities.json` + `cards/cards.json`:
   - every unique ability id → the Rust test/trace that executes it (not merely constructs state);
   - every ability-bearing card → at least one executed trace;
   - target 100% of unique abilities and ability-bearing cards.
   - `SETUP_ONLY` traces do not count as coverage.

### Stage 1 — Rust oracle hardening and Rust-quality cleanup (behaviour-preserving)

Touch Rust test/trace serialization/accessors first, and also refactor/rewrite bad Rust when you find it. The 6,000+ Rust tests and git history are the safety net. Rust `cargo test --tests` must remain green with the same passing count for behaviour-preserving work; never weaken/delete tests to land a cleanup.

1. **Trace v3 paused-state serialization:** export/import ability queue entries (identity, flags, `pending_actions`, conditional choices, trigger snapshots, choice repeats, condition cache), pending choice and variant/options, resolver selection/awaiting/in-flight/carried state, and queue state/current index in `SYNC` blocks. The queue's private fields and resolver's `serde(skip)` need a small public snapshot accessor or dedicated trace serializer.
2. **Close comparison blind spots:** stop excluding semantically relevant hidden ledgers (`CL`, `TM`, `AH`, `AP`, `PC`, and `PD`/`PF` on `SYNC`) from equality once C can represent them; classify anything intentionally non-canonical explicitly.
3. **Turn the 411 `PARTIAL` traces into real verified steps** by importing the new state; do not whitelist them away.
4. **Complete ability coverage traces:** add missing Rust test-only scenarios until the manifest reaches 100%; each should exercise the ability through the engine action API and assert real outcomes.
5. **Add full-match differential record/replay:** same seeded match + same legal-action sequence in Rust and C; compare full canonical state after every action.
6. **Wire gates into CI as a ratchet:** Rust tests → regenerate traces → replay C; PASS/`actions_ok`/`actions_fail`/`ar_mismatch`/`sync_bad`/`checks_fail`/`resyncs`; `--no-flat-isa` parity; C host gate + soak; ASan/UBSan host build.

### Stage 2 — C-native foundation

Implement as real structural commits, each verified against the expanded oracle and C host gate.

1. **Kill low-RAM correctness hazards:** replace fixed tables/strings that drop or truncate (`prohibition_effects`, route strings, choice lists, etc.) with dynamic/generous owned storage. Delete pointer-keyed process-lifetime side tables; never add another.
2. **Arena/immutable effect trees:** load card effects/conditions once per match into an arena; queue entries and pending actions hold stable handles/pointers into it. Delete deep cloning of effect trees, keep pools and allocation-ledger machinery where arena ownership replaces them.
3. **One continuation state machine:** `RbQueueEntry` owns inline resolver state, `pending_actions` as owned values, awaited choice, in-flight execution context and selection. Delete `queue.resume_*` scratch fields, `resume_mode` ladders and cross-call relays. Paused state must be serializable and restorable.
4. **Typed values from one schema:** generate C enums/tables/decoders/field accessors from the card/ability schema and Rust type schema; typed `Choice`/`ChoiceResult`/`ExecutionContext`/route/zones/actions. Keep strings only for presentation at UI/renderer boundary. Compile dispatch with `-Wswitch-enum -Werror=switch`.
5. **Explicit error propagation:** typed status/result returns where Rust returns `Result`/`Option`; checked calls; no silently ignored failures.
6. **Module boundaries:** split `choice.c` along Rust's `choice/` modules behind internal headers; shrink `rabuka.h`; move test/web/console host tooling out of the engine library. Retire `flat_isa` if host and console both run the AST executor.

### Stage 3 — Divergence burn-down

- Cluster every remaining `DIVERGED`/prompt trace by owning Rust module (`resolver`, `choice`, `condition`, `cost`, `move`, `triggers`, `live`, `modifiers`).
- Translate the Rust module's field accesses and branch order verbatim into C; delete the superseded C approximation.
- No per-card branches, no restored pooling, no `SYNC` queue-import-to-PASS hacks. Target **0 DIVERGED, 0 PARTIAL with real steps, 0 `actions_fail`, 0 `ar_mismatch`, 0 `sync_bad`, 0 `checks_fail`.**

### Stage 4 — Full-game / all-abilities gate

- Ability manifest: 100% unique abilities and ability-bearing cards exercised and passing.
- Full trace corpus: every trace with executed ops PASS (no blocked prompt steps); `SETUP_ONLY` non-coverage explicitly listed.
- Full-match differential replay across many seeds and complete games; full state equal after every action; zero crashes/leaks under ASan/UBSan.
- C host gate all suites including soak; `--no-flat-isa` identical; target platform profile builds compile and pass a scripted match smoke test (endianness/stack checked per target; RAM is not a gate).
- Only after this may Phase 2 RAM/`.text` compression begin, measured against a correct, clean engine.

## 4. Verification, environment and commit discipline

1. **Grep before/after** for carriers being replaced; delete the old field/helper only at zero references.
2. **Rust fidelity:** port in Rust's branch order; check liveness in Rust callers before porting any field or state.
3. **Full parity sweep** (from repo root; AST-only is the default):
   ```
   py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c \
     --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/<trace_dir> \
     --limit 0 --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/<run_name>
   ```
   Compare every metric; root-cause every regression before commit. `--no-flat-isa` parity must match.
4. **C host gate — devkitPro MSYS2 login shell only** (never bare Git Bash / PowerShell `make`/`cc`; max 4 workers; after editing any `include/*.h`, clear the cache):
   ```
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j4 all && bash tools/run_all_parallel.sh 4 && make regen-check'
   ```
   C exes need `C:\devkitPro\msys2\usr\bin` on `PATH` (`cygwin1.dll`). Target: 60 PASSED, 0 RED. Tier flags and soak commands are in [engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md).
5. **Never truncate failing output:** full output to file, then read it. No throwaway scripts to patch files — use exact edits.
6. **Rust files:** refactor/rewrite bad Rust freely when it is accidental complexity or a porting hazard; keep behaviour identical unless the change is intentional and regression-tested. Gate every Rust change with the full unfiltered suite from `engine/`:
   ```
   CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests
   ```
   Never `cargo check`/`cargo build`; never hand-edit `*_decoder_gen.rs`. Python may have been edited without BOM-aware tooling, so keep literal Unicode edits to this file or framework. Never delete or weaken a test to make a refactor pass.
7. **Commit every verified milestone** with git: build + C host gate + `make regen-check` + measured parity delta (and Rust gate if Rust changed). No `git revert`/`reset` fallbacks; fix forward. Use `git mv`/`git rm` when restructuring docs or deleting dead code.

## 5. Definition of Done (full port)

- [ ] Rust oracle frozen at recorded commit; trace contract v3 exports/imports full paused state and compares hidden state.
- [ ] 1,143/1,143 unique abilities and all ability-bearing cards covered by executed passing traces.
- [ ] Full trace corpus: 0 `DIVERGED`, 0 `PARTIAL` with real steps, 0 `actions_fail`, 0 `ar_mismatch`, 0 `sync_bad`, 0 `checks_fail`, 0 `blocked_steps` from missing state.
- [ ] Full-match differential replays pass across the seed corpus with zero crashes/UB/leaks.
- [ ] C host gate 60/60 (+ soak) and `--no-flat-isa` parity green; console profile builds compile and run scripted match smoke tests.
- [ ] No pointer-keyed global side tables, no fixed-capacity silent truncation/drops, no engine-logic `strcmp` dispatch, no `queue.resume_*`/`resume_mode` continuation scratch, no deep-cloned effect trees/pin ledgers; typed schema-generated definitions; explicit error propagation.
- [ ] Trace/coverage gates in CI as regression ratchets.

## 6. Companions

- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) — trace protocol, statuses, oracle contract and Stage 1 additions.
- [engine_c_wip/TESTING.md](../engine_c_wip/TESTING.md) — C build shell, test tiers, cache and soak commands.
- [engine_c_wip/tools/TRANSLATION_BRIEF.md](../engine_c_wip/tools/TRANSLATION_BRIEF.md) — how to port a Rust module into C.
- [archive/README.md](archive/README.md) — retired historical documents.
- [COMPLAINTS.md](../COMPLAINTS.md) — C/architecture defect ledger; [FINDINGS.md](FINDINGS.md) — Rust defect ledger.
