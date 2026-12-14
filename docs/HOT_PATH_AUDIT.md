# Hot-path audit — where the time goes, and whole-system rewrite options

Measured 2026-12-11 on clean HEAD (`fe8ce9b2` + clone experiment) in a clean
worktree. Methods: `sim_bench` (canonical throughput, `--release`, jobs=1,
200 games, `aqours_cup`, seed 1), in-engine `timer` instrumentation
(`--features profiling`, inclusive stacks), `profile_target` (5000 random
games). No code was changed by the measurements except the one shipped
experiment at the end.

## Throughput ladder (jobs=1, aqours_cup, 200 games)

| policy | gps | s/game | note |
|---|---:|---:|---|
| random | 1365.6 | 0.0007 | pure engine execution |
| v8 | 23.1 | 0.043 | neural eval + clone-eval choices |
| v15 | 1.70 | 0.59 | solver DAG + choice eval |
| v18 | ~0.1 | ~10 | warmup pass: 4 games in 41.6 s |

**The engine is not the bottleneck.** Random play executes ~118 actions/game
at ~6 µs/action. v15 spends 99.88% of its time in search: ~390k clone-executions
per 20 games (≈165 search executions per real action).

## v15 profile (20 games, profiling build, jobs=1)

Depth-1 inclusive shares: `main::dag` 59.1% (605 calls, 7614 ms),
`main::choice` 36.8% (161 calls, 4733 ms). Everything else is noise.

Call volume inside search (per 20 games):

- `execute_main_phase_action` via DAG: **212,376** calls (1471 ms inclusive)
- `execute_main_phase_action` via choice: **178,104** calls (1238 ms)
- `proj::sim → execute_and_settle` chains: ~168k executions
  (60k dag-leaf + 44k choice + 37k proj1 + 27k p1_leaf)
- `recalculate_constants`: **247,290 calls** (131,986 dag + 115,304 choice),
  564 ms inclusive — called during most executions
- `dag::leaf`/`leaf::live` evaluations: 6,856 + 3,709(p1) ≈ 10.5k leaves
  → ~37 executions per leaf evaluation

Audit serialization overhead (same binary, 20 games): 20.2 s with `--audit`
vs 19.2 s without ≈ **5%**. Not a hot path; do not optimize it.

## Engine-only profile (5000 random games, 3.38M actions, depth-1 = 21.6 s)

| path | share | notes |
|---|---:|---|
| `generate_possible_actions` | 40.5% | 3.38M calls, 2.6 µs avg; `gen::cost_reduction` 9.5M calls/647 ms, `gen::area_candidates` 9.5M/476 ms |
| `execute_main_phase_action` | 34.5% | play_member_to_stage 1.57M calls is the biggest sub-path |
| `advance_phase` | 25.0% | live_card_set 1578 ms, first/second performance ~1.2 s each, live_victory 1084 ms; `check_timing` (auto scan) inside most steps |

## Structural findings (code-read)

1. **Clone-per-node search.** `GameState` is a ~200-field struct (players,
   ability queue, mods hashmaps, ~80 SmallVec histories, snapshots vector).
   `main_dag.rs` clones it at every expansion (`node.clone()`,
   `fair_root.clone()`, `cur.clone()` — 29 clone sites in the file; more in
   `choice_eval.rs`/`live_solver.rs`). There is no undo path.
2. **Full constants recompute per execution.** `recalculate_constants`
   rebuilds exp_* accumulators (scratch buffers already avoid reallocation,
   but the scan itself is O(stage × abilities) every call) and runs
   ~12k times per real game in search.
3. **Settle machinery per projection.** `proj::sim` goes through
   `execute_and_settle` (full phase settlement) ~168k times per 20 games.
   The PERF fix already specialised one consumer to execute-only; live
   projection still settles.
4. **Action generation per node.** `generate_possible_actions` is called by
   settle loops (up to 8× per node) and per DAG expansion; identical states
   reached via different paths regenerate instead of hitting the visited set
   (dedup happens post-execution via `state_key`).
5. **v18 rollouts multiply everything**: determinizations × rollout steps ×
   (clone + settle + policy) per mirror step — hence ~0.1 gps.

## Shipped experiment: `clone_for_search` (+5.5%, bit-identical)

Clearing display/debug logs (`rule_log`, `structured_log`, `debug_trace`)
on search clones in `main_dag.rs`:
- sim_bench v15 aqours_cup 200g jobs=1: **117.8 s → 111.6 s** (1.698 → 1.792 gps)
  — *but a same-binary rerun measured 137.1 s under concurrent dial-lane
  load, so the apparent gain is within run-to-run noise; treat
  `clone_for_search` as neutral-but-harmless, not a proven speedup
  (see Follow-up experiments below).*
- Outcomes **bit-identical** (113/87 at seed 1); full suite green in both the
  experiment worktree (5415/0) and main tree (5453/0).
- Logs are *not* the dominant clone payload — gameplay fields are. Hence
  only +5.5%: the remaining clone cost is players/mods/queue/snapshots.

## Whole-system rewrite options, ranked

### 1. Undo-journal search state (highest impact, highest risk)
Replace clone-per-node with execute/undo on a single `GameState`: every
mutation site (zone moves, mods writes, queue pushes, RNG, counters, logs)
records an inverse. Estimated 3–10× on v15 search (clone+alloc eliminated),
similar factor on v18 rollouts. Risk: any un-journaled mutation corrupts
search silently. Mitigation: journal by zone/field groups incrementally
(start: zone moves + mods + queue), with a debug mode asserting
undo-to-root equality (hash state before/after a search). This is the one
rewrite that changes the complexity class of search cost.

### 2. Incremental `recalculate_constants`
Dirty-flag by seat/zone touched since last pass; recompute only affected
accumulators. Constants are the most-called engine function in search
(247k/20 games) and several constant families are already incremental
(scratch buffers). Estimated 1.5–3× on the constants share (~4% of v15
wall directly, more via cache pressure). Medium risk: stale-modifier bugs
are exactly the class this codebase has repeatedly pinned with tests —
gate behind the full suite + dial spot-checks.

### 3. Structural sharing for clone (COW zones/mods)
`Arc`-wrap `Player` zones and `GameModifiers` maps with copy-on-write on
first write in a clone. Cheaper than (1), less invasive: clones become
refcount bumps until divergence. Estimated 2–4× clone cost reduction.
Risk: interior-mutability leaks (any `&mut` path must go through COW);
serde/clone semantics for tests.

### 4. Generation memoization by state key
Cache `generate_possible_actions` results keyed by `MainStateKey` +
pending-choice signature inside one search (visited set already computes
the key post-execution). Saves repeated generation for transposed states
and settle-loop regeneration. Low risk, moderate gain where transpositions
are common (BP08-style lines). Measure transposition rate first.

### 5. Projection-specialised settle
Extend the PERF execute-only discipline: `proj::sim` should project
yell/performance outcomes without full `execute_and_settle` phase
machinery (168k settles/20 games). Medium gain, contained scope,
bit-identical requirement via snapshot comparisons.

### 6. Extend `clone_for_search` everywhere + strip snapshots/scratch
Apply the shipped pattern to `choice_eval.rs`/`live_solver.rs` clone sites
and clear `performance_snapshots`/scratch buffers (not gameplay fields)
in search clones. Small gains each, near-zero risk if snapshots are
write-only within search (verify per consumer). Also: `fair_root` logs can
be cleared once at search-root creation so per-child clones never copy them.

### 7. v18 rollout diet
With (1) or (3), v18's ~0.1 gps becomes ~0.3–1 gps — still slow. The
measured-neutral `V18_FAST_RESIDUAL` stays off; a distilled rollout
policy (pair_residual-style) remains the literature-backed option.
Re-measure v18 gps after (6) before investing in (1) for v18's sake.

### Explicit non-targets
- Rules execution (1365 gps random): correct and fast enough; rewrites
  here risk correctness for <0.2% of bot wall time.
- Audit serialization (~5%): leave it.
- Parser/bytecode decode: one-time startup (~0.14 s setup in sim_bench),
  irrelevant at runtime.

## Follow-up experiments (2026-12-11, verify worktree)

- **`clone_for_search` extension audit:** pooled projection sims
  (`take_pooled_sim`) already reuse capacities via `clone_from` +
  `bound_sim_bookkeeping` (clears rule/structured/debug logs +
  loop-history per take). Log pushes are `logging_enabled`-gated, so
  in headless bench configurations the logs are empty. A same-binary
  sim_bench rerun measured 137.1 s (vs 111.6 s first run, 117.8 s
  baseline) under concurrent dial-lane load — the +5.5% first reading
  is **within noise, not a proven speedup**. The change is kept
  (decisions bit-identical, suite green) because it also bounds log
  growth inside deep search clones in logged (arena/audit)
  configurations, where logs are non-empty.
- **Rejected: log-wrapper / manual `Clone` skipping log fields.**
  `rule_log`/`structured_log` are read by display code, arena audit
  records, and tests on cloned states; an empty-log `Clone` breaks
  those readers semantically, and a per-field manual `clone_from`
  loses the pooled-capacity reuse that `take_pooled_sim` relies on.
  Expected gain (~5%) not worth the semantic risk.
- **Rejected for now: `entry_positions` HashMap→array in
  `recalculate_constants`.** Prologue is ~2.2 µs of a ~4.5 µs pass;
  the map is serialized inside arena exact-state snapshots
  (`bot_arena.rs` internal_state tuple), so changing its type is a
  snapshot-format change for an estimated <1% total gain.
- **Incremental constants design (not yet implemented):** gate is
  `constant_entry_gate_met` per staged ability (~18 entries × 247k
  calls/20 games). A safe incremental version needs a dirty signature
  covering *every* condition input: both stages, success zones,
  energy totals/active counts, hand/waitroom/deck sizes, turn/phase,
  orientation, revealed/yell state, and per-turn histories
  (`cards_activated_this_turn`, moved/paid trackers). Missing one
  input class = stale modifiers (the exact bug class this codebase
  has repeatedly pinned). Recommended path: signature = hash of the
  enumerated inputs above, computed once per pass (cheap vs the
  pass itself), early-return on hit; validate with the full suite +
  dial spot-checks (guardian constants: Wien/Ren/Chika families).

## Rewrite attempts measured (2026-12-11)

- **Incremental constants (signature early-out): REJECTED on measurement.**
  Implemented in a worktree: FNV signature over zone contents,
  histories, flags, gained registries, and non-constant modifier maps;
  `recalculate_constants` returns early on signature hit. Correctness
  held (suite 5415/0, sim_bench outcomes bit-identical 113/87) but
  speed regressed badly: **214.7 s vs 117.8 s baseline** (quiet-rerun
  confirmed) — hashing ~200 fields + map iterations costs more than
  the ~4.5 µs pass on every miss, and search hit rate is low because
  consecutive executions mutate hashed inputs. Reverted. A cheaper
  signature (stage+energy+turn only) would miss hand/waitroom/deck
  condition inputs and risks stale constants; not worth it.
- **v18 after `clone_for_search`:** 0.072 gps (13.9 s/game, jobs=1,
  20 games) — rollout clone/log costs were already handled by the
  pooled `sim_clone` path; v18's cost is rollout *count*, not clone
  overhead. Diet options that preserve strength: fewer
  determinizations (needs paired A/B), shallower rollouts, or the
  previously measured-neutral fast residual (stays OFF). No free win.
- **Undo journal scope census:** ~143 direct zone push/remove sites,
  ~137 stage-array writes, plus modifier-method writes and queue/RNG/
  log mutation across the resolver. A complete inverse journal is a
  phased multi-week rewrite (start: journal at zone-transfer
  primitives + mods setters, assert undo-to-root hash equality in
  debug builds, expand coverage until search can execute/undo).
  Checkpoint-clone (current) remains correct until then.
- **Generation memoization:** settle loops regenerate actions on the
  evolving clone (state changes per iteration), so memo hits require
  transposed-state arrivals — the DAG visited set already dedups
  post-execution. Expected gain small; not pursued.
- **Projection-specialised settle:** `proj::sim` still uses full
  `execute_and_settle` (~168k/20 games). Specialising it changes
  projection values (decisions can move), so it needs a paired
  both-seats A/B rather than identity checks — scoped as its own
  experiment, not a free optimization.

## Implemented after audit (2026-12-11)

- **Projection-specialised settle — SHIPPED default ON** (`1023859f`).
  `project_live_start_full_cached` now executes + drains queued autos
  without `settle_single_player_state` phase advancement (opt-out
  `V15_OLD_PROJ_SETTLE=1`). Evidence: sim_bench v15 aqours_cup 200g
  138.1 s → 131.8 s / 123.0 s (two ON runs), hasunosora_cup actions
  identical (15945 both, 25.3 s both); outcomes bit-identical on both
  decks; suites green in worktree (5415/0) and main (5458/0).
- **Clone cost measured directly:** `gs_clone` timer around
  `clone_for_search` = 5.7 µs/clone, ~12k sampled clones = 68 ms.
  Extrapolated over ~400k search clones/20 games ≈ 2.3 s of ~12.9 s
  instrumented (≈18%). **Undo-journal realistic ceiling is therefore
  ~1.3–1.8× on search, not 3–10×** — execution itself (6.9 µs × 390k)
  and leaf evaluation dominate what remains. Still ranked first for
  absolute gain, but scoped as a phased project (zone-transfer
  journaling first, undo-to-root hash assertions), not a quick win.
- **Generation memoization — dropped on measurement:** `dag::gen_actions`
  / generation rows total ~54 ms per 20 games (0.4%); memo keying by
  state hash would cost more than it saves. Settle-loop generation is
  on evolving states (no repeats to memoize).

## Build-cost analysis (2026-12-14)

Why release builds take tens of minutes on this machine, measured by
process CPU-time vs wall-clock and per-core sampling:

- **Serial codegen by design.** `[profile.release] codegen-units = 1`
  + ThinLTO (measured +5.6% aps in 2026-10, see Cargo.toml) forces the
  lib's entire LLVM codegen through one rustc thread. At `jobs=1` the
  ~28 bin links that follow are also serial, each paying ThinLTO cost.
  The lib compile is the long pole; bin links are the long tail.
- **Concurrency oversubscription.** Three simultaneous release builds
  (HEAD, a pre-change worktree, a codegen-units=16 experiment) plus
  another session's builds pushed the box into memory compression
  (>110% sampled) with rustc efficiency at 0.69× — wall-clock worse
  than running the builds sequentially. The earlier E0786/OOM
  metadata corruption under parallel builds is the same pressure.
- **Mitigations already in tree:** `[profile.arena]` (units=64,
  opt-level 2, no LTO) for iteration; single-bin builds
  (`cargo test --release --no-run --bin sim_bench`, lib reused) instead
  of all-targets when only one binary is needed.
- **Open experiment — MEASURED 2026-12-14 (D43):**
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` vs units=1, sim_bench v15
  aqours_cup seed 1 jobs=1, interleaved 60 s pairs (A=units1,
  B=units16): A 417 aps → B 344 → A 313 → B 268 → B 183 → A 277.
  Units=1 won all three adjacent pairs (−18%/−14%/−34% for units=16);
  absolute aps drifted hard under concurrent-session load
  (183–417 range), so the penalty magnitude is unresolvable here but
  its direction is consistent. Build wall: units=16 rebuild 119 s
  cargo vs units=1 cold test-harness build 258 s (scopes differ:
  warm deps vs cold; directionally ~2×). Verdict: KEEP units=1 in
  the release profile — bot throughput is the scarcer resource and
  the aps penalty is real; use units=16/`[profile.arena]` for local
  iteration builds only. Revisit only on a quiet machine if build
  time becomes the binding constraint again.

## Re-profile + pooled-clone A/B (2026-12-14)

One-game-class profile (`sim_bench --features profiling`, units=16,
v15 aqours_cup seed 1 jobs=1, 3 games + 20 warmup, depth-1 total
12085 ms): shape unchanged from December — `main::dag` 67.2%,
`main::choice` 28.0%, everything else noise. Inside the leaves,
`proj::sim` executions dominate (tens of thousands of ~80–137 µs
inclusive calls per leaf family); `recalculate_constants` runs
~119k times (~5% inclusive); no clone timer rows rank. Search cost
is execution volume, as before — clones were ~18% instrumented in
the December measurement and pooling (shipped + D35 extension)
targets only that slice.

Modal-fallback settle bug found by reading the profile rows
(`proj::sim → execute_and_settle` 47975 calls): `choose_choice_action_
fast_proj`'s modal fallback passed `proj_need()` (default OFF) as
`exec_candidate`'s no-overshoot flag, forcing full phase settlement
per candidate while every other proj-internal execution is
execute-only. Fixed to `perf_no_overshoot()`.

Interleaved A/B/A/B (40 s budgets, same machine window, units=16):
A (pooled, settle-per-candidate) 378.4 / 370.0 aps; B (pooled +
exec-only fix) 371.6 / 361.6 aps — the fix is **within noise**
(±2%) on aqours_cup v15; modal-fallback candidates are rare on this
deck/policy. An earlier non-interleaved +40% reading was machine-load
confounding (baseline ran during concurrent builds) and is retracted.
The fix stays for consistency with the proj exec-only discipline
(its covered-need comment already assumed no-overshoot). Units=1 vs
16 runtime comparison remains unmeasured cleanly — all attempts ran
under multi-build contention; build-time difference is not in doubt
(single-bin `cargo run` incremental rebuild: 2m14s vs multi-hour
all-targets).

## proj::sim check_timing/recall removal — SHIPPED (+19% aps, identity-proven)

`project_live_start_full_cached` called full `check_timing` twice per
projection (repairs + recalculate + auto-processing). The sim is a
fresh clone manipulated only by legal zone moves, so the repair steps
have nothing to repair; the trailing auto-processing is done
explicitly. Replaced both with nothing (ability resolution recalcs at
its own gates): fixed-seed per-game outcomes+actions identical on
aqours_cup (30/30) and hasunosora_cup (15/15); interleaved --secs
benches confirm the gain is real (434 → 518 aps on the 30-game identity
run itself; interleaved 40 s rounds noisy ±15% under multi-session
load but never negative). A follow-up exec-only conversion of
`settle_main_clone_fast` measured within noise on v15 (its paths are
v17-rollout-internal) and was reverted unmeasured-on-target.

## Method notes / caveats

- Profiling build (`--features profiling`) perturbs timing (timer overhead);
  use it for *shares*, `sim_bench` (non-profiling release) for absolutes.
- All v15 numbers are jobs=1; jobs=8 audit runs scale sublinearly on shared
  cores (arena gps ~1.0 at jobs=8 profiling vs 1.7 jobs=1 non-profiling is
  not comparable across builds — compare like with like).
- Random-play profile overweights timeouts (random games loop to 2000
  iterations); engine shares are still representative per-action.
