# Testing: tiers, tooling and what to run when

Canonical C-port work order and Definition of Done: [docs/C_PORT_MASTER_PLAN.md](../docs/C_PORT_MASTER_PLAN.md). Trace oracle contract: [docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md](../docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md).

The serial gate is `make run-all-tests`; the fast parallel path is below. The 60-suite host gate is C-only soundness; the behavioural rules gate is the Rust trace oracle replayed through `tools/run_rust_trace_parity.py` (and belongs in CI as a ratchet).

## Shell requirement (Windows host)

Run every `make` / `bash tools/...` command below inside the **devkitPro MSYS2 login shell**, from `/c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip`:

```
C:/devkitPro/msys2/usr/bin/bash.exe -lc "cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && <command>"
```

Do NOT run these from Git Bash's bare `bash`/`cc` or PowerShell: devkitPro's gcc uses prefix `/opt/devkitpro/msys2/...` and fails with `fatal error: stdint.h: No such file or directory` outside its own mount table. Inside MSYS2, `/tmp/rb_test_cache` is `C:\devkitPro\msys2\tmp\rb_test_cache` (NOT Git Bash's `/tmp`, which is `C:\Users\trios\AppData\Local\Temp`). Executables built here need `cygwin1.dll` — run them in this shell or put `C:\devkitPro\msys2\usr\bin` on `PATH`. See `AGENTS.md` "C port build & tests".

## Tiers

Commands in the table are relative to `engine_c_wip` inside that MSYS2 login shell:

| Tier | What runs | When | Command |
|---|---|---|---|
| 0 inner loop | the 1-5 suites covering the code you touched (+ `harness_self` if you touched `rabuka.h`/struct layout) | after every edit | `bash tools/run_all_parallel.sh --only <substr>` or `bash tools/run_one_suite.sh tests/test_<stem>.c` |
| 1 gate (default) | all 62 suites **except** the two soak suites and `coverage_gate`, then `coverage_gate` last over the fresh verdicts (60 suites total) | before every commit | `bash tools/run_all_parallel.sh 4` |
| 2 full | gate + `match_soak` + `multi_match_soak` (all 62) | before merges, or after shared movement/queue/trigger/zone changes | `bash tools/run_all_parallel.sh --all 4` |
| soak only | `match_soak` + `multi_match_soak` | on demand / nightly; multi-seed runs via `RB_SOAK_SEED` / `RB_SOAK_SEEDS` | `bash tools/run_all_parallel.sh --only-soak 4` |
| oracle | Rust tests → traces → C replay; corpus audit classifies Rust tests with no trace | every C milestone and in CI | `py -3 tools/run_rust_trace_parity.py ...` and `py -3 tools/trace_corpus_audit.py ...` see [oracle contract](../docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md) |

`--with-soak` runs the gate set plus the two soak suites and `coverage_gate`.

Why the split:
- `match_soak` / `multi_match_soak` play full AI-vs-AI matches — 12-18 s each even on a quiet Ryzen 5 5600H, and they are the tail of a parallel sweep. They are not needed for every edit.
- `coverage_gate` is a meta-test over `verdicts/*.json`: it is only meaningful after a sweep has written fresh verdicts, so the driver runs it last, alone.
- **Trace oracle is the rules/card behavioural gate; the C sweep is C-only invariants.** The 173 hand-ported `test_parity_*` and `test_ability_coverage_*` suites were pruned on 2026-12-25 because they duplicated Rust test assertions and rotted whenever Rust fixed a bug. The 62 remaining suites test C-only soundness that the trace oracle cannot see: card census/destruction, soak stability, decoder/VM, allocator, harness struct layout, platform glue, console shell. Use `4` workers on this host (6+ can hit Cygwin fork exhaustion).
- Rust gameplay is frozen for the port; any Rust change is regenerated through Rust's full gate before traces are replayed in C.

## How the parallel driver works

`tools/run_all_parallel.sh` (bash) uses a rolling pool (`wait -n`), default 6 workers (12 threads on this host; 8+ trips MSYS2 fork/resource limits and produces false `exit=127` REDs). Use 4 workers in practice. It calls `tools/run_one_suite.sh` per suite, which:

- links the engine **once** as `$RB_TEST_CACHE/rabuka.dll` + `librabuka.a` (`/tmp/rb_test_cache` in MSYS2 = `C:\devkitPro\msys2\tmp\rb_test_cache` by default) and links each test against the small import library (~120 KB exe, not 1.7 MB);
- caches `<stem>.exe` and rebuilds it only when the test source is newer (`bash -nt`, no fork), so an engine `.c` edit rebuilds only the DLL. A **header** edit invalidates the whole exe cache (`$RB_TEST_CACHE/.flags` is older than any `include/**.h` / `tests/**.h`), because cached exes embed struct offsets from the headers;
- compiles tests at `-O1` (`-O2` for `match_soak`, `multi_match_soak`, `harness_self`), uses bash builtins instead of Cygwin forks;
- writes the same `tests/<stem>.log` and `verdicts/<stem>.json` as the serial gate, and prints `TIME <ms> <stem>` when `RB_TIMING=1` (driver sets it and prints the 8 slowest suites).

Cache lives on the local temp disk, never in the OneDrive-synced workspace (writing/launching exes there was ~10x slower). `RB_TEST_CACHE` overrides the cache dir.

## Reading results

- A suite is green when `tests/<stem>.log` ends with `PASSED: ...`.
- `RED:` in the sweep output means a real failed assertion; `BUILD RED:` means the test did not compile/link; `INCONCLUSIVE:` means it died without a verdict line.
- `exit=127, 0 result lines` is a process-spawn failure (usually too many workers), not a test failure; re-run that suite.
- `coverage_gate` fails if any verdict JSON is `FAILED` with 0 result lines (e.g. a stale `exit=127` verdict from a fork-failed run). Re-run the failed suite, then `coverage_gate`.

## Workspace hygiene

The `ccwrap` wrapper writes temp `.o` files to `%TEMP%`, test binaries and the shared DLL live in `/tmp/rb_test_cache`, and sweep logs are small. Do not put build outputs or probe binaries in the repo root (`engine_c_wip/`); the `tests/_parallel_sweep.out` file is removed by the driver on exit.

## Low-RAM profiles (Phase 2, not a Phase 1 gate)

`bash tools/profile_smoke.sh` copies sources to a temp tree, builds with `-DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=0` (override via `PROFILE_CFLAGS`) and runs `harness_self` + `mechanics` + `decode_bytecode_shape`. It never touches the host workspace. Phase 1 must not trade correctness (truncation, drops, pointer-keyed side tables) for this profile; revisit RAM compression after the full port gate in the master plan §5 is met.
