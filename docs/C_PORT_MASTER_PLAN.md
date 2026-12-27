# C Port Master Plan — Active Work Order

Canonical, current-state plan for `engine_c_wip/`. **Only current measurements and active rewrites live here.** Historical design rationale (2026-12-26 "Rust truth / Verified C confusion / Target C shape / Strangler steps" walls, plus the original R0–R7 execution order) was moved verbatim to [archive/C_PORT_DESIGN_HISTORY.md](archive/C_PORT_DESIGN_HISTORY.md) via `git mv` — read it for *why* a choice was made, never as current status.

- **Phase 1 (ACTIVE):** make C a faithful 1:1 translation of Rust's typed, lifetime-scoped engine, then burn down the remaining `DIVERGED` traces by translating Rust modules rather than patching C symptoms. **Code quality outranks trace count:** deleting approximations, global relays, string bags and duplicate executors is the goal; 1–2 PASS regressions from an honest rewrite are accepted as tracked debt and fixed later through the underlying mechanism. Keeping bad code to preserve a green number is the failure mode.
- **Phase 2 (DEFERRED):** RAM / `.text` compression for Genesis / Amiga / CD-i once Phase 1 parity lands.
- **Companions:** [NEXT_WORK_HANDOFF.md](NEXT_WORK_HANDOFF.md) (ranked targets & mandatory environment), [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) (trace-v2 oracle contract), [archive/README.md](archive/README.md) (retired docs), `COMPLAINTS.md` (C/architecture defect ledger).

---

## 1. Single Source of Truth — Measured State

Last full verification on `master`: commit `c68b5e07`, parity report `report_r3f_inline` (5,999 traces, host AST-only default `-DRB_NO_FLAT_ISA`).

| Gate | Measured result |
|---|---|
| Full 5,999-trace parity | **4,671 PASS / 323 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY**, 0 crashes |
| Action / sync / prompt metrics | `actions_ok=29,580`, `actions_fail=553`, `ar_mismatch=25`, `sync_ok=21,527`, `sync_bad=15`, `checks_ok=112`, `checks_fail=12`, `blocked_steps=788`, `resyncs=1,346` |
| C host gate (`bash tools/run_all_parallel.sh 4`) | **60 PASSED, 0 RED / 0 INCONCLUSIVE** |
| `make regen-check` | PASSED, `sizeof(GameState)=106,616 B <= 131,072 B` soft ceiling |
| Rust oracle (`cargo test --tests`) | 6,532 passed, 0 failed (2026-12-26 full gate; unchanged since) |
| Amiga ELF (dated snapshot) | `.text + .rodata` 642,472 B, `.bss` 86,296 B |

**Delta vs `b05a963d` baseline (`4,662 PASS / 332 DIVERGED`, `actions_ok=29,563`, `actions_fail=570`, `resyncs=1,363`):** +9 PASS, -9 DIVERGED, **0 PASS→non-PASS regressions**, +17 `actions_ok`, -17 `actions_fail`, -17 `resyncs`. R3f inline-resolver ownership (`c68b5e07`) restored this exact baseline after fixing the 4 Hazuki Ren mill-blade regressions by transferring the resolver instead of pooling evidence.

### What the non-PASS buckets actually are

- **411 `PARTIAL`:** 411/411 contain `SYNC`; 757 `prompt_blocked`; 0 `actions_fail`. Rust's pending prompt came from an untraced fixture call and was imported by `SYNC` without the queue serialized, so C has no live prompt to answer. The harness blocks the step and resyncs. Under the owner's M5 rule (no `SYNC` queue import to chase PASS) these are **harness artifacts, not C defects**.
- **594 `SETUP_ONLY`:** 594/594 have **zero `A` ops, zero `CHECK`, zero `X`** — fixture-only traces that never execute an engine step.
- Neither group is a PASS target. Both are only a coverage map of what the trace suite never exercises.

### What a trace is (definitive)

A `.trace` file is Rust's own test run recorded by `engine/tests/helpers/trace.rs`: `V 2`, `SYNC` + `S` state blocks, `A ...` engine actions, post-action `S` blocks (`Z` zones, `ST` stage, `PD` pending prompt, `PF` prompt options, `PH` phase, `E` energy), `AR ok/err`, `CHECK`. `tools/trace_replay.c` replays the `A` lines into C and diffs C's state dump against Rust's `S` block. **It is a differential oracle, not a fix list.** The unit of work is always: pick the Rust module that owns the ability's path → read Rust and C side by side → rewrite the C function to match Rust's field accesses and branch order → delete the disagreeing C workaround. Chasing per-trace PASS with special cases is explicitly forbidden.

---

## 2. Translation Test & Owner Rules

> Given a Rust function and its inputs, can you write its C twin with the **same field accesses and the same `if`/`match` order**, without (a) parsing or formatting strings (`atoi`, `strtok`, `snprintf("%d")`, `strstr(target, ...)`), (b) linear-searching `extra_k`/`fields` for a key name, (c) reading/writing a global or `GameState` side-slot to guess what an earlier step did, or (d) deciding which of 2–4 duplicate entry points is "the real one"? If any answer is no, the shared primitive is not ported yet.

**Priority order (owner-mandated):** (1) **kill the bad code** — approximations, global relays, wire-string `strcmp` bags, duplicate executors, unowned scratch; (2) match Rust's typed field accesses and `if`/`match` order; (3) trace PASS. **The code being shit is a travesty; one or two trace regressions are not.** A verbatim rewrite that deletes a real approximation and costs 1–2 PASS regressions **lands now**: the regression is measured, root-caused, recorded as tracked debt in §4, and fixed later by fixing the shared mechanism (e.g. event-bus order), never by reintroducing the deleted approximation or adding a test-specific branch. Conversely, a patch that buys PASS by reconstructing Rust's state from a different shape is rejected however green the sweep. RAM compression is deferred. Always measure `actions_ok`, `actions_fail`, `resyncs`, and the C host gate alongside PASS; the trace is a **measurement and regression detector, never a merge veto over good code**.

### 2.1 Main focus: ONE owner with ONE lifetime — make the code not shit first, fix regressions later

The governing question for every Phase 1 rewrite is **not** "which trace fails next?" but **"which object owns this fact, and when does it die?"** Rust encodes that in types and lifetimes: `Option<Box<AbilityResolver>>` is created once per ability resolution (`turn/actions/mod.rs:1707-1716`), moved into its queue entry (`:1884`), and taken back out on resume (`:1705`). Its `Selection.moved_cards` (`resolver.rs:235`) therefore survives cost payment, move triggers, and every prompt round-trip **by construction** — there is no second object to fall back to and no global slot to guess from.

C does not have a borrow checker, so it must get the same boundary from its struct layout and ownership moves:

- **Target shape:** embed `RbResolverState` **inline in `RbQueueEntry`** (and as `GameState.inline_resolver` for unqueued host entry points). No heap `RbResolverState *`, no lazy `rb_resolver_state_new()` / `rb_resolver_state_free()`. When an unqueued resolution pushes its first queue entry, **move** the inline resolver's state into that entry and reset the inline one — the C twin of `Option::take()`. From then until the entry completes, `rb_cur_resolver(g)` has exactly one storage location and one lifetime.
- **Why not the "simpler" global relay?** Going back to `GameState.resolution_moved[64]` is *less* faithful, not less complex: it leaks across resolutions, has no death time, and forced the T2-3 pooling approximation (`moved_evidence_add` mixing `ctx->moved_cards`, `g->those_cards`, and an entry snapshot). That approximation is the symptom of missing ownership, not a fix.
- **Why the pointer diagnostic mattered:** a batched replay showed `push ... n_entries=0 r=<inline>` followed by `read ... n_entries=1 r=<entry>` with the same `g` and `cur=0`. The hex values were irrelevant; the *identity change* proved cost and effect were running on two different resolver objects. Embedding alone does not fix that — the ownership transfer on push does.
- **Rule:** diagnose through batched replay of a whole cluster (`trace_replay` takes many `.trace` paths in one process, with full output captured to a file), then fix the **shared storage/ownership mechanism** and delete the superseded relay. Never add a test-specific branch, pooling heuristic, or global side-slot to make a cluster green.
- **Merge rule (explicit):** a structural rewrite is judged by how much bad code it deletes and whether it matches Rust's ownership and branch order — **not** by a zero-regression gate. Up to ~2 measured, root-caused PASS regressions are acceptable debt on a real rewrite (logged in §4 with cause and the later mechanism fix); 3+, any crash, or a failed C host gate means the rewrite itself is wrong. Do not hold good code hostage for one or two traces, and do not restore the deleted approximation to avoid the debt.

**Anti-goals (never re-propose):**
- No greenfield rewrite of working leaf executors (`draw`, `score`, etc.) — strangler migration behind shared seams, deleting the old path once grep proves zero callers.
- No piecemeal `flat_isa` lowering, no Rust-on-Saturn (`wasm2c`), no C test-harness meta-gate churn.
- No M5 `SYNC` queue import *for PASS gain* (queue+prompt serialization only becomes interesting after R3–R5 make those values real serializable state).
- No `step_results` / `ValueRef` / `RbStepState` wiring (0 `id` fields in `cards/abilities.json`; `ValueRef` never constructed outside `types.rs`).
- No new global relay added to make one cluster green. **Every new carrier must live on `RbResolverState` / `RbQueueEntry` and replace an existing relay or dead string bag.**

---

## 3. What Has Landed (compact ledger)

All entries verified on `make -j4 all`, 60/60 C gate, `make regen-check`, and full 5,999-trace parity with 0 regressions unless noted.

| Refactor | Commit(s) | Landed result |
|---|---|---|
| **R0** | `1cd9ef47` | Host AST-only default (`-DRB_NO_FLAT_ISA`); 0 `rb_flat_isa_run` refs in host objects |
| **R1** | `4bb23746`..`1144d4d1` | Typed `RbActionType`/`RbOperator`/zones/`RbEffectExtras` (195 fields)/`RbCardFilter`; `extra_k`/`extra_v`/`char *action`/`source`/`destination` deleted from `AbilityEffect`; exhaustive `switch` in `executor.c` |
| **R2a–R2c** | `bb8c11c9`, `d62e0179`, `721a063d` | `RbCondCtx` + `rb_cond_eval`; structural `rb_condition_equal` + one condition cache (pointer-hash deleted); generated `rb_condition_types.h` (107 typed fields, 22 variants); 493 O(1) condition reads |
| **R3a–R3d** | `4cd7974d`, `ba112c44`, `420bbb24`, `232ee7a4` | Per-entry `RbResolverState` + `rb_cur_resolver(g)`; real `selection.chosen_names` (40-line `condition.c` reconstruction hack deleted); `cancel_remaining_commands` + 10 file statics into resolver |
| **R4a–R4b** | `06a79b7d`, `247e7bda` | 7-variant `RbChoiceVariant`; `rb_build_choice_result` + Rust-order `rb_dispatch_choice_result` + `rb_provide_choice_result`; heuristic-free `trace_replay.c` |
| **R5a** | `dfc3901a` | O(1) typed dispatch/verdict; `consequence.rs`/`post_step.rs` helpers in `compound.c`; `deferred_conditional_gate` on resolver |
| **R6a–R6b** | `197980e4`, R6b-1..3 | `move_missing.c` merged into `move.c`; explicit `RbMoveCause`; single `rb_move_cards_core` owning transfer, reveal purge, `mods` clear, movement events, `deck_emptied_by_effect` |
| **R7a / R7b-1..5** | R7a, `4d1ab809`.. | Deleted `RbStepState`, `tools/zzout/`, 7 corpse functions; `condition.c` split into `condition/{location,comparison,movement,group_appearance,state_compound}.c` behind `condition_internal.h`; `condition.c` 7,556 → 3,353 lines |
| **R3e** | R3e-1..3 | 0 mutable gameplay statics in `choice.c`, `cost.c`, `look.c`; `GameState.cost_tx` (9 fields), `GameState.look_tx` (16 fields), one reset each |
| **R4c-1..5** | R4c series | `RB_CHOICE_SELECT_NUMBER` deleted; dead duplicate dispatch deleted; typed `RbAnswerCtx` / `RbResumeCtx` handler families extracted from `rb_resume_with_choice_indices_impl` (~1,140 → ~590 lines) |
| **R2d-1..7** | R2d series | Every condition evaluator and helper takes `const RbCondCtx *`; typed `RbCoreZone`/`RbOperator`; **0 `(g, actor, ...)` static helpers left in `condition.c`** |
| **T2-1 / T2-2 / T2-3** | `cd17a763`, `dbb2974c`, `228a9508` | Looked-at reveal on every re-prompt (+4 PASS); `selected_for_current` pre-filter (+2 PASS); Rust moved-source evidence & turn-log gate (+3 PASS, **contains the R3f pooling approximation to be deleted**) |
| **R3f (ownership half)** | `c68b5e07` | `RbResolverState` embedded inline in `RbQueueEntry` / `GameState.inline_resolver`; 0 heap `new`/`free`; `rb_resolver_handoff_to_entry` moves the unqueued resolver on all 5 entry-append sites (Rust `Option::take`); real `selection.moved_cards` + `RbCondCtx` from the resolver; 4,671 PASS / 323 DIVERGED, 0 regressions, `sizeof(GameState)=106,616 B` |

### Measured remaining legacy (2026-12-27)

- `engine_c_wip/src`: **114,571 lines / 62 files**; `engine/src/ability`: **58,351 lines / 93 files**.
- **~1,352 `strcmp`** on wire strings across C ability/core files (`move.c` 165, `choice.c` 140, `condition.c` 137, `misc.c` 129, `look.c` 112, `game_state_abilities.c` 108, `state.c` 106).
- Largest unsplit blobs: `choice.c` **10,108 lines**, `game_state_abilities.c` 5,658, `move.c` 5,081, `util.c` 4,217, `misc.c` 4,037, `cost.c` 3,816, `condition.c` 3,395.
- ~20 `queue.resume_*` scratch fields + `queue.resume_mode` carry control flow Rust keeps typed on `Choice`/`ChoiceRoute`/`AwaitingChoice`.
- Global relays substituting for Rust's lifetime-scoped state: `g->those_cards`, `g->recently_moved`, `g->selected_cards`, `g->batch_movements` (`g->resolution_moved` deleted in `c68b5e07`).
- `RbResolverSelection.moved_cards` / `n_moved_cards` now have real reads and writes on the inline per-entry resolver; `g->resolution_moved` is deleted. `moved_evidence_add` pooling is deleted by R3f-2 (`e02086ab`, ready to land); **`g->those_cards` backing (`mc_sel_moved_*`) and C's event-bus enqueue ordering are the remaining R3f debt** (see §4 R3f).

---

## 4. Active Big Rewrites (in order)

Each is a real ownership/typed-state rewrite, **not** a patch on top of the old carrier. Each lands as a structural commit verified by §5 (build + 60/60 C host gate + `make regen-check` + full measured parity delta), deletes the superseded C state/helpers (grep-verified zero remaining references), and leaves **no new approximation**. **1–2 root-caused PASS regressions do not block landing a rewrite that deletes bad code** — they are logged below as tracked debt and fixed later through the shared mechanism.

### R3f (ACTIVE) — Ownership half LANDED (`c68b5e07`); verbatim evidence READY TO LAND with 1 tracked regression

- **Rust owner:** `resolver.rs:235` (`Selection.moved_cards: SmallVec<[i16; 4]>`), `resolver.rs:681-687` (`ConditionContext::with_moved_selected_names`), `condition/mod.rs:62,149-177`, `condition/movement.rs:20-33,149-184,301-414`, `move/mod.rs:914`, `choice/{payment,mod,stage_discard,position,select_card}.rs`, `effects/move/{handlers,source}.rs`, `turn/actions/mod.rs:1705-1716,1884`.
- **C owner:** `include/rabuka.h` (`RbResolverSelection.moved_cards`, `RbCondCtx.moved_cards`, `RbQueueEntry.resolver`), `ability/resolver.c`, `ability/condition.c` (T2-3 pooling), `ability/effects/move.c:181-188` (`mc_sel_moved_*`), `ability/choice.c`, `ability/condition/*.c`.
- **DONE (committed `c68b5e07`):** inline `RbResolverState` in `RbQueueEntry` + `GameState.inline_resolver`, 0 heap `new`/`free`, `rb_resolver_handoff_to_entry` called on all 5 entry-append paths (Rust `Option::take`), `selection.moved_cards` + `selection.cards` + `chosen_names` threaded into `RbCondCtx`, `g->resolution_moved` deleted, 4,671 PASS / 323 DIVERGED with 0 regressions, `sizeof(GameState)=106,616 B`.
- **READY TO LAND (branch `r3f-2-verbatim-moved-source`, commit `e02086ab`):** verbatim `preceding_moved_pool_evidence` + `moved_source_new_format` + `tm_event_matches` + `turn_movements[64]` log + `has_trigger_moved_snapshot` (`Some(empty)` terminal); **deletes `moved_evidence_add` and its T2-3 pooling comment**. Measured 4,670 PASS / 324 DIVERGED — **1 regression** (`hanabiko_baton_touch_replaced_triggers`). Per the §2 code-quality-first rule, **merge this to `master` now** rather than keeping the better code stranded on a branch for one trace.
- **Tracked debt (1 PASS regression, fix later via the mechanism):** C's event-bus enqueue order puts Shioriko's debut (`cur=1`) ahead of the live-card watcher (`cur=2`), so C evaluates the moved-source condition on `entries[1].resolver` with `ev_n=1` while Rust evaluates it on the resolver still in scope with `event_cards=3` (`[RWC] after provide: moved_cards=[8109, 14715, 12600]`). The deleted `g->those_cards` pooling was masking this ordering defect. Later fix: thread `RbResolverState *` explicitly into condition evaluation / choice resume (Rust passes `&mut AbilityResolver`), and align C's event-bus flush timing with `provide_choice_result` so watchers are enqueued before the next queued ability starts. **Do not** reintroduce pooling or add a test-specific patch.
- **Exit:** verbatim `resolve_moved_cards_source` with no pooling, landed; `mc_sel_moved_*` and `g->those_cards` backing deleted; the 1 regression above explicitly tracked for the event-bus ordering rewrite; no new global relay.

### R4c core — Typed `RbResumeRoute` on producers; kill `resume_mode` and answer string round-trips

- **Rust owner:** `choice/mod.rs:349-370`, `choice/result_handlers.rs:215-272` (8-variant `match (choice, result)`), `turn/actions/mod.rs:1443-1520` (`build_choice_result`).
- **C owner:** `choice.c:7660+` (`rb_resume_with_choice_indices_impl`, `resume_mode` ladder), `rabuka.h` (`queue.resume_*`), `trace_replay.c`.
- **Rewrite:** stamp a typed `RbResumeRoute` at choice-production sites; route `rb_provide_choice_result` through ONE Rust-order `dispatch_choice_result` with typed handlers; delete the `resume_mode` ladder, `snprintf("%d")`/`atoi` answer round-trips, and every `queue.resume_*` field whose lifetime is now on `RbResolverState`.
- **Exit:** `queue.resume_mode` and `snprintf("%d")` answer round-trips = 0; `rb_resume_with_choice_indices_impl` gone; typed dispatch ≤ ~150 lines + Rust-mirroring handlers.

### R7b `choice.c` split — Mirror `engine/src/ability/choice/`

- Split 10,108-line `choice.c` into `choice_select_card.c`, `choice_payment.c`, `choice_stage_discard.c`, `choice_position.c`, `choice_target.c`, `choice_result_handlers.c`, plus a ≤1,200-line `choice.c` core (`rb_provide_choice_result`, `rb_resume_pending_actions`). Update `Makefile`, all platform build scripts, and all test-harness object globs; use `choice_internal.h` as the `pub(super)` boundary exactly as `condition_internal.h` does.

### R2d tail — Typed targets/zones in `condition/` and `effects/`

- Replace the remaining `strcmp` on wire strings inside `condition/*.c` evaluation paths with `RbCoreZone` / `RbActionType` / `RbOperator` / typed target enums decoded once at load. Exit: 0 string comparisons in condition evaluation outside `from_str` decoders.

### R8 `look.c` lifecycle — Port `effects/look.rs` as a module rewrite

- Port blind-reveal / looked-at / re-prompt lifecycle against `GameState.look_tx` and `RbResolverState.carried.looked_at_*`, deleting the `umi_pr014_*`-cluster prompt patches rather than adding another one.

---

## 5. Verification & Commit Discipline

1. **Grep before & after:** count call sites/writers of the carrier being replaced; delete the old field/helper only at 0 references.
2. **Rust fidelity:** port 1:1 in Rust's branch order; check liveness in Rust callers before porting any field.
3. **Full 5,999-trace parity sweep** (from repo root; AST-only is the default):
   ```
   py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c \
     --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_20261227_043348_30412 \
     --limit 0 --out C:/Users/trios/AppData/Local/Temp/rb_trace_parity/<run_name>
   ```
   Compare PASS, `actions_ok`, `actions_fail`, `resyncs` against §1. Every PASS regression must be **measured and root-caused** before commit (batched replay + Rust debug); 1–2 root-caused regressions are acceptable debt on a rewrite that deletes bad code, are logged in §4, and are fixed later through the shared mechanism. Never suppress them with a special case or by restoring the deleted approximation.
4. **C host gate — devkitPro MSYS2 login shell ONLY** (never bare Git Bash / PowerShell `make`/`cc`; max 4 workers):
   ```
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j4 all && bash tools/run_all_parallel.sh 4 && make regen-check'
   ```
   Always `rm -rf /tmp/rb_test_cache` after editing `include/*.h`; C exes need `C:\devkitPro\msys2\usr\bin` on `PATH` (`cygwin1.dll`). Target: `60 PASSED, 0 RED`, `sizeof(GameState) <= 131072 B`.
5. **Never truncate failing output:** redirect full run output to a file and read it. No throwaway Python/PowerShell scripts to patch files — use exact Edit replacements.
6. **Rust gate** (only if Rust files changed): `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests` from `engine/`, full and unfiltered. Never `cargo check` or `cargo build`. Never hand-edit `*_decoder_gen.rs`.
7. **Commit every verified structural milestone with git** (build + 60/60 C host gate + `make regen-check` + measured parity delta; 1–2 tracked regressions allowed). No `git revert`/`reset` fallbacks — fix forward. Use `git mv`/`git rm` when restructuring docs or deleting dead code.

---

## 6. Phase 2 (DEFERRED until Phase 1 parity lands) — RAM & `.text` Compression

**Blueprint (GBA, verified):** XIP from ROM (`.text` + `abilities.bin` ~112 KB + string table; one ability decoded at a time), deck-only `compact_cards` (~30–50 distinct cards, ~15 KB RAM vs 729 KB), `LOG_BOUND_RULE=0` / `LOG_BOUND_STRUCTURED=0` (zero ~116 KB log buffers), no `[4096]` static `.bss` arrays or `char[512]` inline `RbChoice` strings in `GameState`. Every Phase 1 rewrite above is compatible with this blueprint: typed per-entry resolver state lives on the queue entry, and string-pool IDs replace inline text at the UI boundary.

**Already DONE — do NOT redo:** `rb_game_destroy()` (`3db16540`, `2b12bdbe`; 32-match `match_soak` leak -90%); 16 KB LRU / deck-only `cards.bin` (`CDI_DISC_DATA`, `src/core/data.c`); console `RB_FEAT_STDIO=0` / `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0`, zero undefined `fprintf`/`getenv` in Amiga ELF.

**Remaining Phase 2 queue:** (1) match-local `uint8_t` card IDs `0..191` + `uint16_t match_template[192]`, shrink zone arrays 4×, retire `RB_MAX_CARD_IDS 4096`; (2) numeric `RbChoice` presentation IDs replacing `description[512]`/`description_en[512]`/`description_ja[512]`/`filter_group[64]` with string-pool IDs; (3) console `.text`/stack sweep and measured Amiga `.text+.rodata` / Genesis stack budget (1,024 B; prior max 968 B).
