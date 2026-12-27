# Archived: Next Work Handoff (superseded)

**Consolidated into [../C_PORT_MASTER_PLAN.md](../C_PORT_MASTER_PLAN.md) on 2026-12-27. Historical only — do not use as an active work order or measured-state source.**

---

# Next Work Handoff — Active Work Order

**Current status and next actions only.** Canonical details live in [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md); Trace-v2 oracle contract in [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md); Rust defect ledger in [FINDINGS.md](FINDINGS.md); C/architecture defect ledger in [COMPLAINTS.md](../COMPLAINTS.md). Dated 2026-12-26 snapshots (old T0–T5 ranking, 4,662/332 and 4,619/375 epochs) are in [archive/HANDOFF_20261226.md](archive/HANDOFF_20261226.md) and [archive/C_PORT_DESIGN_HISTORY.md](archive/C_PORT_DESIGN_HISTORY.md) — **do not work from those numbers**.

## Measured state (2026-12-27, `c68b5e07`)

| Gate | Result |
|---|---|
| Full 5,999-trace parity (`report_r3f_inline`) | **4,671 PASS / 323 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY**, 0 crashes |
| Parity metrics | `actions_ok=29,580`, `actions_fail=553`, `ar_mismatch=25`, `sync_bad=15`, `blocked_steps=788`, `resyncs=1,346` |
| C host gate | `60 PASSED, 0 RED / 0 INCONCLUSIVE` |
| `make regen-check` | PASSED, `sizeof(GameState)=106,616 B <= 131,072 B` soft ceiling |
| Rust oracle | `6,532 passed, 0 failed` (`cargo test --tests`, 2026-12-26 full gate) |

411 `PARTIAL` are `SYNC`-imported prompt artifacts; 594 `SETUP_ONLY` execute zero engine steps. Neither is a C correctness target.

## Main focus (owner-mandated): make the code not shit first; 1–2 regressions are deferred debt

**Code quality outranks trace count.** A verbatim rewrite that deletes an approximation, global relay, string bag or duplicate executor lands even if it costs 1–2 measured, root-caused PASS regressions; those regressions are logged here and in the master plan, then fixed later by fixing the shared mechanism. Holding good code hostage for one or two traces — or putting the bad code back to get a green number — is the travesty. Three or more regressions, a crash, or a failed C host gate means the rewrite itself is wrong.

**One owner with one lifetime — not fixing specific tests while the code is still bad.** Every Phase 1 rewrite answers "which object owns this fact, and when does it die?" Rust's `Option<Box<AbilityResolver>>` is created once per ability resolution (`turn/actions/mod.rs:1707-1716`), moved into its queue entry (`:1884`), and taken out on resume (`:1705`), so `Selection.moved_cards` survives cost payment and prompt round-trips by construction. C must reach that same boundary through its struct layout, not through relays:

- **Embed `RbResolverState` inline in `RbQueueEntry`** and as `GameState.inline_resolver`; delete the heap pointer and lazy `new`/`free`. On first queue push, **move** `inline_resolver` into that entry and reset `inline_resolver` (the C twin of `Option::take()`).
- **Do not "simplify" back to `GameState.resolution_moved[64]`** — that global relay leaked across resolutions and forced the T2-3 `moved_evidence_add` pooling approximation. Approximation is the symptom of missing ownership.
- Diagnose with **batched replay** (`trace_replay` takes many `.trace` paths in one process, full output to a file), then fix the shared storage/ownership mechanism and delete the superseded state. No test-specific branches.

Full rationale: [C_PORT_MASTER_PLAN.md §2.1](C_PORT_MASTER_PLAN.md#21-main-focus-one-owner-with-one-lifetime--make-the-code-not-shit-first-fix-regressions-later).

## Active queue (biggest ownership rewrites first)

1. **R3f — Ownership landed (`c68b5e07`); verbatim evidence READY TO LAND with 1 tracked regression (ACTIVE).** `RbResolverState` is inline in `RbQueueEntry` / `GameState.inline_resolver` with 0 heap alloc/free and `rb_resolver_handoff_to_entry` on all 5 entry-append paths; `g->resolution_moved` is deleted. Branch `r3f-2-verbatim-moved-source` (`e02086ab`) replaces T2-3's `moved_evidence_add` pooling with verbatim `preceding_moved_pool_evidence` / `moved_source_new_format` / `tm_event_matches` + `turn_movements[64]` + `has_trigger_moved_snapshot`; measured **4,670 PASS / 324 DIVERGED — 1 regression** (`hanabiko_baton_touch_replaced_triggers`). **Merge it now**; the single regression is tracked debt rooted in C's event-bus enqueue order putting the next queued ability ahead of the movement watcher (the deleted `g->those_cards` pooling masked it). Later mechanism fix: thread `RbResolverState *` explicitly into condition evaluation / choice resume and align event-bus flush with `provide_choice_result`; then delete `mc_sel_moved_*` / `g->those_cards`. Full detail: [C_PORT_MASTER_PLAN.md §4 R3f](C_PORT_MASTER_PLAN.md#r3f-active--ownership-half-landed-c68b5e07-verbatim-evidence-ready-to-land-with-1-tracked-regression).
2. **R4c core — Typed `RbResumeRoute`; delete `queue.resume_mode` and `snprintf("%d")` answer round-trips.**
3. **R7b `choice.c` split — 10,108 lines → Rust-mirroring `choice_*.c` modules behind `choice_internal.h`.**
4. **R2d tail — typed targets/zones for remaining `strcmp` in `condition/`.**
5. **R8 `look.c` lifecycle — port `effects/look.rs` blind-reveal / re-prompt lifecycle (the `umi_pr014_*` cluster), not another prompt patch.**

**Method (owner-mandated):** pick the Rust module that owns the path → translate its field accesses and branch order 1:1 into C → delete the disagreeing C workaround/relay. `abilities.json` and cluster reports are triage/blast-radius indices only, never architecture selectors. No new approximations, no per-card heuristics, no `SYNC` queue import for PASS gain, no `step_results`/`ValueRef`/`RbStepState`.

**Every verified structural milestone:** full 5,999-trace parity (measure PASS delta and root-cause every regression; 1–2 root-caused regressions allowed as tracked debt, 3+ / crash blocks) + `actions_ok`/`actions_fail`/`resyncs` → MSYS2 `make -j4 all` + `bash tools/run_all_parallel.sh 4` (`60 PASSED, 0 RED`) + `make regen-check` → git commit. **Never reintroduce a deleted approximation to make the sweep green.**

## Mandatory Environment Rules

1. **All C builds/tests MUST run inside devkitPro MSYS2** (max 4 workers; never bare Git Bash or PowerShell `make`/`cc`):
   ```
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j4 all && bash tools/run_all_parallel.sh 4 && make regen-check'
   ```
   C exes need `cygwin1.dll` (`C:\devkitPro\msys2\usr\bin` on `PATH`); MSYS2 `/tmp` = `C:\devkitPro\msys2\tmp`.
2. **After editing any `engine_c_wip/include/*.h`:** `rm -rf /tmp/rb_test_cache` inside MSYS2 before running tests.
3. **Rust gate (full, unfiltered, never `cargo check`/`cargo build`):**
   ```
   CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests
   ```
   from `engine/`.
4. **Never truncate failing output:** full output to file, then Read it. Never hand-edit `*_decoder_gen.rs`.
5. **Commit every verified structural milestone with git (1–2 tracked regressions allowed); no `git revert`/`reset` fallbacks.**

## Explicit Anti-Goals (Do Not Re-Propose)

- Piecemeal Flat ISA lowering; Rust-on-Saturn (`wasm2c`); C test-harness meta-gate churn; M5 `SYNC` import to chase PASS.
- Adding a global `GameState` relay to fix one divergence cluster.
