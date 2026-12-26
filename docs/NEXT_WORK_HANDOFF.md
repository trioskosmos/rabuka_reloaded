# Next Work Handoff — Active Work Order

**Current status and next actions only.** Canonical details live in [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md); Trace-v2 oracle contract in [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md); Rust defect ledger in [FINDINGS.md](FINDINGS.md); C/architecture defect ledger in [COMPLAINTS.md](../COMPLAINTS.md). Dated 2026-12-26 snapshots (old T0–T5 ranking, 4,662/332 and 4,619/375 epochs) are in [archive/HANDOFF_20261226.md](archive/HANDOFF_20261226.md) and [archive/C_PORT_DESIGN_HISTORY.md](archive/C_PORT_DESIGN_HISTORY.md) — **do not work from those numbers**.

## Measured state (2026-12-27, `228a9508` + honest audit)

| Gate | Result |
|---|---|
| Full 5,999-trace parity (`report_20261227_045343`) | **4,671 PASS / 323 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY**, 0 crashes |
| Parity metrics | `actions_ok=29,580`, `actions_fail=553`, `ar_mismatch=25`, `sync_bad=15`, `blocked_steps=788`, `resyncs=1,346` |
| C host gate | `60 PASSED, 0 RED / 0 INCONCLUSIVE` |
| `make regen-check` | PASSED, `sizeof(GameState)=53,832 B <= 131,072 B` soft ceiling |
| Rust oracle | `6,532 passed, 0 failed` (`cargo test --tests`, 2026-12-26 full gate) |

411 `PARTIAL` are `SYNC`-imported prompt artifacts; 594 `SETUP_ONLY` execute zero engine steps. Neither is a C correctness target.

## Active queue (biggest ownership rewrites first)

1. **R3f — Real per-resolver moved/selected evidence (ACTIVE).** Make `RbResolverSelection.moved_cards` the single per-activation carrier, thread it plus `selection.cards`/`chosen_names` into `RbCondCtx` at all resolver condition gates, port Rust `condition/movement.rs:149-184,301-399` verbatim, and **delete** the T2-3 pooling approximation in `condition.c:2268-2341` plus the `mc_sel_moved_*` `g->those_cards` backing and `g->resolution_moved` relay. Full file list and exit criteria: [C_PORT_MASTER_PLAN.md §4 R3f](C_PORT_MASTER_PLAN.md#r3f-active--real-per-resolver-movedselected-evidence-retire-the-t2-3-pooling).
2. **R4c core — Typed `RbResumeRoute`; delete `queue.resume_mode` and `snprintf("%d")` answer round-trips.**
3. **R7b `choice.c` split — 10,108 lines → Rust-mirroring `choice_*.c` modules behind `choice_internal.h`.**
4. **R2d tail — typed targets/zones for remaining `strcmp` in `condition/`.**
5. **R8 `look.c` lifecycle — port `effects/look.rs` blind-reveal / re-prompt lifecycle (the `umi_pr014_*` cluster), not another prompt patch.**

**Method (owner-mandated):** pick the Rust module that owns the path → translate its field accesses and branch order 1:1 into C → delete the disagreeing C workaround/relay. `abilities.json` and cluster reports are triage/blast-radius indices only, never architecture selectors. No new approximations, no per-card heuristics, no `SYNC` queue import for PASS gain, no `step_results`/`ValueRef`/`RbStepState`.

**Every green milestone:** full 5,999-trace parity (0 PASS regressions; track `actions_ok`/`actions_fail`/`resyncs`) → MSYS2 `make -j4 all` + `bash tools/run_all_parallel.sh 4` (`60 PASSED, 0 RED`) + `make regen-check` → git commit.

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
5. **Commit every green milestone with git; no `git revert`/`reset` fallbacks.**

## Explicit Anti-Goals (Do Not Re-Propose)

- Piecemeal Flat ISA lowering; Rust-on-Saturn (`wasm2c`); C test-harness meta-gate churn; M5 `SYNC` import to chase PASS.
- Adding a global `GameState` relay to fix one divergence cluster.
