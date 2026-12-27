# TRANSLATION BRIEF — C port of the Rust engine (`engine_c_wip`)

Read [docs/C_PORT_MASTER_PLAN.md](../../docs/C_PORT_MASTER_PLAN.md) first: it is the single active work order, current measured state and Definition of Done. The trace oracle contract is [docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md](../../docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md).

The Rust engine (`../engine`) is the behavioural ORACLE; the C port must behave identically for every ability, all 1,143 unique abilities across every ability-bearing card.

Rust is not sacred: if you see bad Rust (duplicated state, dead text fallbacks, stringly bags, shadow latches, accidental complexity) that makes the port worse, refactor/rewrite it. You have git and the 6,000+ Rust tests — use them. Behaviour-preserving Rust refactors must keep `cargo test --tests` green with the same passing count; deliberate gameplay changes require regenerating the trace corpus and porting both sides. Never weaken/delete a test to land a refactor.

## Where things are

- C sources:      `src/` (layout mirrors `engine/src/`)
- public header:  `include/rabuka.h` (being split; do not add ad-hoc externs in new code, use internal headers)
- test harness:   `include/test_game.h`, implementation `src/test_game.c`
- Rust twins:     `../engine/src/...`; Rust tests under `../engine/tests/...`
- Trace oracle:   `tools/run_rust_trace_parity.py` → `tools/trace_replay.c`
- Verdicts:       `verdicts/<suite>.json` (C host suites only)
- Historical:     `../docs/archive/` (never a work order)

## Golden-path constraints for every change

1. **Code quality first:** one owner with one lifetime; no new global relay/static side table; no fixed-capacity truncation or silent drop; no deep-cloned effect trees or pin ledgers; no wire-string `strcmp` in engine logic; no per-card hacks.
2. **RAM is not a Phase 1 design constraint.** Do not shrink state or add side tables to fit a footprint; use dynamic/generous storage or typed records. Only real console profile constraints are separate and must be checked, not silently truncated.
3. **One owner/lifetime:** resolver/continuation state lives on the queue entry (inline) and moves on push; a paused state must be serializable/restorable. Carriers belong on `RbResolverState`/`RbQueueEntry`, replacing an existing relay rather than adding one.
4. **Rust fidelity:** translate the Rust function's field accesses and branch order 1:1. Cite the Rust `file:line` in comments for every non-obvious decision. Check liveness in Rust callers before porting a field.
5. **Runtime gaps are fixed end-to-end** (decoder → condition → effect → action), never documented around. No `#if 0`, no early return hiding the path, no weakening/skipping/deleting an assertion to get green.
6. **Identity matters:** `test_id()` aliases the shared template; use `test_new_id()` / `test_IDENTITY_TRACKED()` for distinct copies. Read the card's real entry in `cards/cards.json` before concluding anything (`bp2` vs `pb2` are different cards).
7. **Positive and negative controls must both be real.** A case that passes because nothing happened is worthless.
8. **Permanent `[TAG]` diagnostics** behind `getenv("RB_..._DEBUG")` are welcome; ad-hoc prints are removed before finishing.
9. Do not edit `src/core/generated/*` or `cards/.../generated` files; regenerate via the pipeline.

## Acceptance for a unit of work

- Target suites/traces: failure count strictly down, ideally 0; no new red C suite vs baseline.
- Full C host gate in MSYS2: `make -j4 all`, `bash tools/run_all_parallel.sh 4`, `make regen-check` (60 PASSED, 0 RED; clear `/tmp/rb_test_cache` after header edits).
- Trace parity: run the full sweep (or the relevant expanded corpus) and record PASS/`actions_ok`/`actions_fail`/`ar_mismatch`/`sync_bad`/`checks_fail`/`resyncs`; root-cause every regression. No restoring a deleted approximation to make a trace green.
- If Rust files changed: `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests` full/unfiltered from `engine/` (never `cargo check`/`cargo build`).

## Report format

```
TARGET: <suites / trace cluster / ability ids>
RESULT: <before -> after>; full sweep <parity counts + metrics>; C host gate <n PASSED / m RED>
CHANGED FILES: <list>
WHAT EACH HUNK DOES: <short prose>
RUST CITATIONS: <file:line per semantic decision>
TEST CHANGES: none | <file:line + Rust citation>
OPEN: <unresolved with probe/report evidence>
```
