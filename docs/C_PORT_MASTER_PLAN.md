# C port master plan: Rust-vs-C parity at scale, rules correctness, and the path to full conversion

Status: **canonical forward plan** (written 2026-12-24). This is now the single
ordered work list for the C port. It consolidates `ENGINE_STRATEGY.md` (kept as the
rationale + worked-example annex), `LOWRAM_PROFILE.md`, the RAM audit addenda,
`PARITY_HARNESS_DESIGN.md`, `DESIGN_AUDIT.md`, the C test-corpus audit, and the
open items at the tail of `engine_c_wip/PORT_STATUS.md`.

Numbers here were measured or read directly from the tree on 2026-12-24. Where an
older document disagrees, this file wins for **what to do next**; the dated files
remain the record of *why* and of raw measurements.

---

## Current state & output artifacts (2026-12-24) — read this first to resume work

**What is built and working (Trace-v2 differential replay, Part 2 §2.2):**
- `engine/tests/helpers/{trace.rs,mod.rs,choices.rs}` — Trace-v2 Rust trace emitter
  (`RABUKA_TRACE_DIR` env-gated; no test files edited).
- `engine_c_wip/tools/trace_replay.c` — C live-state replayer (production C entry
  points, state compared without importing expected state on action steps).
- `engine_c_wip/tools/run_rust_trace_parity.py` — batch driver (builds C via MSYS2,
  generates traces, replays in crash-isolated batches, writes `summary.json` +
  `report.md`). Full Rust gate: `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests` = **6 529 passed, 0 failed**.

**Latest measured run (all Rust tests, v17 deterministic trace corpus — 25 842 verified transitions):**
- Full report: `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\v17_det_traces\report.md`
- Machine-readable (per-trace rows, diffs, metrics): `...\v17_det_traces\summary.json`
- Traces (5 999 `.trace` files, reusable via `--skip-cargo --trace-dir <this>`):
  `C:\Users\trios\AppData\Local\Temp\rb_trace_parity\traces_det_a`
- **Replay trap:** `run_rust_trace_parity.py --skip-cargo` does NOT rebuild C unless
  `--build-c` is passed (or `trace_replay.c` itself is newer than `trace_replay.exe`).
  Always pass `--build-c` after editing `engine_c_wip/src/`.
- **Deterministic traces (v17):** trace mode now seeds Rust's per-thread RNG
  (`TestGame::new` → `rabuka_engine::rng::seed(0x5EED_2026)` when `RABUKA_TRACE_DIR`
  is set; production play stays entropy-seeded) and `Trace::flush` serialises
  appends with a process-wide mutex + single `write_all`. Two independent full
  regenerations produced **5 998 / 5 999 byte-identical trace files**; the one
  remaining difference is `unknown.trace` (corpus-smoke worker threads have no
  thread name, so their blocks share one file): identical 30 060-block multiset,
  only the cross-worker block ORDER varies, and replaying both copies gave
  identical metrics (`actions_ok=8400 actions_fail=21 sync_ok=8422`). Shuffle
  flips between regenerations are gone; the old entropy-noise note is retired.
- Results: 6 529 Rust tests → 5 999 traces, **0 crashes**, 2 808 PASS / 511
  DIVERGED (all on Rust-passing tests) / 915 PARTIAL / 1 765 SETUP_ONLY;
  `actions_ok = 25 842`, `actions_fail = 966`, `ar_mismatch = 58`,
  `sync_ok = 19 934` / `sync_bad = 0`, `ops_skipped = 33` of 28 337,
  `resyncs = 2 510`.
- Progression: v3 786 DIVERGED → v4 783 → v5 738 → v6 711 → v7 697 →
  v8 667 (play-time cost prompt flow, 30 traces) → v9 664 (unconditional
  LiveVictoryDetermination on pass, 3 traces) → v10 625 (Q213 ungated
  `evict_non_live_from_live_slot` for both seats at LiveCardSetSecond→
  FirstPerformance, 39 traces) → v11 615 (stamp `FirstAttackerPerformance`
  before the live-start trigger scan so the Q72 empty-live-zone guard fires on
  the engine path, 10 traces) → v12 598 (queue 2+ debut abilities for the
  Rule 9.5.3.2 `SelectAutoAbility` ordering prompt, 17 traces) → v13 598
  (ability property flags + O(1) card ability table + AI single-enumeration
  refactor, perf-only, 0 row changes) → v14 594 (live-start scan gates
  aligned to Rust `trigger_scan.rs:265-340`: drop C-only `cannot_live` gate and
  limit Butterfly Wing `live_start` suppression to stage members only, 4
  traces) → **v15 529** (Trace-v2 canonical state extended with
  `Z <seat> energy_deck <cards>` and `DA <rust_id> <turns>` delayed-cannot-active
  counters on both sides — `trace.rs::canonical_lines` + `trace_replay.c`
  import/dump; energy placements from `energy_deck` and WWD delayed-active
  states now survive SYNC. 66 DIVERGED→PASS incl. the energy-placement and
  `energy_deck` clusters, 0 sync_bad) → **v16 511** (baton-play auto-queue
  parity: C now pre-queues baton movement 自動 abilities before the debut and
  routes 2+ entry plays through the real auto queue so `SelectAutoAbility`
  ordering fires; baton_touch watchers no longer dropped by the stale-discard
  guard; standard-zone self_target selection pins to the activating card like
  Rust `resolve_selection`; inline debut `those_cards` reads the
  `recently_moved` snapshot Rust's debut entry carries. 18 DIVERGED→PASS,
  0 regressions) → **v17 511** (deterministic trace corpus: trace-gated RNG
  seed + serialised trace flush; two regenerations byte-identical except the
  order of independent blocks in `unknown.trace`. Net 0 status flips vs v16:
  `failed_live_still_resolves_yell_draw_icons` DIVERGED→PASS (old entropy-noise
  flip) and `score_icon_revealed_by_yell_adds_to_cheer_and_score`
  PASS→DIVERGED — a deterministic, now-reproducible C divergence that the old
  shuffle hid).
- Earlier v3 baseline: `...\all_rust_tests_v3\report.md`, 2 535 PASS / 786
  DIVERGED, `actions_ok = 25 917`, `actions_fail = 1 665`, `ar_mismatch = 151`.

**Other logs kept for reference:**
- Full Rust test gate log: `C:\Users\trios\AppData\Local\Temp\full_rust_gate.log`
- Negative control (mutation test, 40 PASS traces → all 120 mutations caught):
  `C:\Users\trios\AppData\Local\Temp\neg_control_clean.txt` (mutated traces in
  `...\Temp\rb_negative_control2\`). Earlier 15-trace run: `...\neg_control_result.txt`.
- Earlier slices: `...\rb_trace_parity\replay_final_debut\report.md` (812 debut
  traces), `...\rb_trace_parity\baton_400\report.md` (264 baton traces),
  `...\rb_trace_parity\all_rust_tests\` and `all_rust_tests_v2\` (pre-fix runs).
- Note: `%TEMP%` = `C:\Users\trios\AppData\Local\Temp`; MSYS2 `/tmp` =
  `C:\devkitPro\msys2\tmp` (built `trace_replay.exe`, `rabuka.dll`, `librabuka.a`
  in `C:\devkitPro\msys2\tmp\rb_test_cache`).

**To resume:** follow **Part 7 Phase 1** (burn down the 786 `DIVERGED` traces from
`all_rust_tests_v3\report.md` in order: replayer sanity check → high-fanout
mechanical rule fixes → P3.0 → prompt/continuation refactor pulled from P3.2 →
residual `Z`/`AR` burn-down). Re-run
`py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c --trace-dir <traces dir> --limit 0 --out <new report dir>`
(~1 m 26 s, no Rust rebuild needed) after each fix to measure progress.

---

## 0. Scope decisions recorded from the owner (2026-12-24)

1. **"Gate features" means compile-time feature flags for debug/display code**, like
   Rust's Cargo features (`headless`, `compact_state`, `debug_conditions`,
   `compact_all`), so the C engine fits low-RAM targets. The design is kept in
   **Part 1**, **but the owner DEPRIORITIZED this track on 2026-12-24** (weak as
   a leading step; existing `RB_TINY_STATE` / `RB_COMPACT_STATE` flags already
   cover the current targets' immediate needs). It is no longer Phase 1 — run FG
   items later, on demand, when a specific low-RAM target needs them.
1a. **Primary early track: reuse the existing 6,000+ Rust tests to compare Rust
   vs C directly.** Implemented via **Trace-v2** (Part 2 §2.2): `trace.rs` v2
   hooks in the shared `TestGame` helpers (no test edits, env-gated on
   `RABUKA_TRACE_DIR`), `engine_c_wip/tools/trace_replay.c` (live C execution +
   state comparison without importing expected state on action steps), and
   `engine_c_wip/tools/run_rust_trace_parity.py` (batch driver + crash isolation
   + summary/cluster report). Complemented by random full-game trace fuzzing (§2.3).
1b. **Rust on Saturn has already been tested and did not go well — DO NOT re-test
   Rust/`wasm2c` on Saturn.** The earlier SP-0 pruned-Rust `wasm2c` Saturn spike
   (old §5.2) is **withdrawn and deleted**. Saturn's engine path is native C
   (§5.3). Dreamcast keeps its existing, already-working Rust `wasm2c` build.
2. **C test-harness meta-gate remediation is NOT wanted and is deferred.**
   Specifically, do **not** schedule or propose as priority work:
   - making the full C sweep a required CI gate;
   - fixing the 3 fork parents that only check `WIFSIGNALED`
     (`test_parity_t6_action_setup.c`, `test_parity_fw_effects.c`,
     `test_parity_fw_cost_cardtype.c`);
   - plumbing fork-child `n_assert` into `verdicts/*.json` or adding
     `n_assert == 0` checks to `coverage_gate`;
   - a campaign to burn down `EXPECTED_GAP` sites or delete `zzprobe_shioriko`.
   Consequence to keep in mind: **a green C sweep proves exit 0, not behaviour.**
   Therefore cross-engine verification in this plan relies on **differential trace
   replay** (Part 2), which compares real state against Rust directly and does not
   depend on C's test-harness verdict accounting. Running the existing C sweep as a
   smoke signal after engine edits is still fine and costs nothing.
   - Never weaken or delete an assertion to make red go away. If a real engine fix
     contradicts a stale C test expectation, check Rust first; if Rust is the
     correct side, update that one C fixture to the Rust behaviour and cite the
     Rust line.
3. **Full conversion (eventually retiring Rust so C is the only engine) is a
   future option to consider now, not an immediate commitment.** All considerations,
   blockers and end-state options are in **Part 6**, and the ordered path in
   **Part 7** reaches a decision gate where either staying Rust+oracle+C or going
   full C can be chosen on evidence.

---

## 1. Where the C port actually stands (2026-12-24, verified on disk)

### 1.1 Real state

| Area | Verified state | Source |
|---|---|---|
| Host C sweep | **232/232 suites PASSED** in the default gate; `match_soak` (32/32) and `multi_match_soak` (20/20) green (subject to §1.2 caveat) | `engine_c_wip/PORT_STATUS.md` entry `dc4886a8` |
| `sizeof(GameState)` | **48 824 B** host pin (was 1 111 192 B on Dec 22; Q353 standing recolour added 128 B to 48 696 B) | `RAM_AUDIT` addendum 6, `PORT_STATUS` tail |
| Host static `.bss` | **378 624 B** on `rabuka.dll` (was 487 600 B): pair index to ROM (-39 360 B), `g_ident` heap-on-demand (-32 736 B), `int16`/bitset table diet (-32 256 B), ability-cache `valid[]` removed (-4 576 B). Probe tables (245 760 B) compile to **0** when caps are 0 (`vm.o` `.bss` 270 432 -> 16 448 B); `RB_RULES_STATE_POOL=1` drops `rules.o` `.bss` 27 808 -> 7 040 B | `LOWRAM_PROFILE.md` header |
| Heap | `RB_HEAP_METER` lower bound: **~286 KB peak / ~180 KB live** for one match. Re-init without a destructor retains ~87 KB+ per match (32 matches peak 2.85 MB via `rb_malloc`). Card/`vm.c` loaders also call libc `malloc` directly outside the meter | `RAM_AUDIT` addendum 6, commit `a511b724` |
| Rule log | Heap-on-demand pointer (`char (*rule_log)[LINE_MAX]`), allocated only on push when `rb_ability_debug_enabled()` is true (false in default builds). `RB_COMPACT_STATE` = 60x128; **`RB_TINY_STATE` already exists** (`RB_GSC_RULE_LOG_MAX=0`, push compiles to a no-op) | `include/rabuka.h:2170-2202`, `:2699-2710` |
| Rust oracle parity | Scripts `01`–`09` (`09_activate` added Dec 24) all diff identical. CI workflow `parity-tests.yml` has a green Actions run (51339172641) on **scripts 01–08 only** (`09_activate` not yet added to the workflow); not a required branch-protection check | `PORT_STATUS.md` Dec 23/24 entries, `.github/workflows/parity-tests.yml` |
| Q353 heart recolour | **Fixed** (`0002f131`, `84fd9fd9`). The "Still open: Q353" note at `PORT_STATUS.md:1407` predates those commits | git log |
| Platforms on C | **Saturn** (native C + Jo Engine, SH-2, runs full AI matches in Ymir, 2 MB work RAM + **32 Mbit / 4 MB DRAM cart** for card blobs; text UI; controls + AI takeover). **Jaguar** (native C under `platforms/jaguar/c`; GPU text open). C Dreamcast port exists (`engine_c_wip/platforms/dreamcast`), and Genesis C skeleton (`platforms/genesis` + `engine_c_wip/platforms/genesis`) | Saturn `README.md`, `README.md` table |
| Platforms on Rust | PC/web, Android (Termux), **3DS** (works), **GBA** (288 KB, `agb`, boots & plays), **Dreamcast** (full Rust via `wasm2c` in Flycast, 16 MB), DS (4 MB, boots/plays, needs hardware check), PSP (code complete, font bug), WASM headless | `README.md` Target Platforms |
| Toolchains for real 32-bit measurement | **Present on this machine**: `engine_c_wip/toolchains/m68k-gcc/m68k-elf/bin/m68k-elf-gcc.exe` (**m68k-elf-gcc 13.2.0**, verified runs `--version` on Dec 24) and Saturn's Jo Engine `sh-elf-gcc` (32-bit SH-2). RAM audit addendum 6's claim "no m68k or 32-bit cross toolchain is installed" is **stale** — full m68k / SH-2 link maps can be measured today | checked directly |

### 1.2 Known caveats on the C gate (recorded, remediation deferred per §0.2)

From `engine_c_wip/docs/C_TEST_CORPUS_AUDIT_2026-12-23.md`, re-verified on disk
2026-12-24: the 3 fork suites above still count a non-signal non-zero child exit as
`n_tests_ok` (`else n_tests_ok++`); `tests/test_zzprobe_shioriko.c` (0 assertions)
still exists; `grep` finds 199 `EXPECTED_GAP` lines across 37 test files (up from
153 on Dec 23 — verify definitions vs uses before comparing). Verdict JSONs record
`n_assert = 0`. Treat local C `PASSED` lines as corroboration, never proof.

### 1.3 Doc hygiene items still on disk

- Uncommitted diff: 38 C files (+~1 848 lines) that are rule-citation comments plus
  `README.md` / `.gitignore` for Saturn (`+!platforms/saturn/README.md`). Commit or
  land them as comment-only changes so they stop mixing with engine diffs.
- Root clutter still inside `engine_c_wip/`: `zz*` probes/dirs, `choicemeas_*`,
  `sweep*.out`, `*_now.log`, `*.err` soak logs, and `.o` build objects inside `src/`
  (`src/engine.o`, `src/test_game.o`, etc.). Move measurement output to `%TEMP%` or
  a gitignored `out/` dir.
- Root `PORT_STATUS.md` is a stale 4-line Dec 20 fragment — now points to the
  canonical journal and this plan.
- Per-session worktrees (`ENGINE_STRATEGY` §5.6): use a separate git worktree per
  concurrent agent session so one session's half-built state is never measured by
  another. `cargo` rules if Rust is touched: **only `cargo test --tests`** (never
  `cargo check`/`cargo build` — a guard is landed in `fdad9ac5`), always set
  `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target`, never edit
  generated decoder files directly.

---

## Part 1 — Feature-gating debug and display features for low-RAM targets

> **Priority status (2026-12-24): DEPRIORITIZED / on-demand.** The owner judged
> the feature-gating track weak relative to proving rules parity and asked to
> push it down the order. Keep this section as the reference design for when a
> concrete low-RAM target needs smaller debug/display footprints; do not start
> FG-1…FG-6 ahead of Part 2 trace parity or Part 3 rules/memory correctness.

This is the C equivalent of Rust's Cargo feature bundles: compile-time switches
that remove debug, trace, audit, stdio, and display-text machinery from the
binary and its RAM footprint, while keeping 100% of gameplay-relevant state and
rules.

### 1.1 What Rust gates today (the model to mirror)

From `engine/Cargo.toml` and `engine/src/core/runtime_flags.rs`:

| Rust feature / constant | What it removes | Default & console presets |
|---|---|---|
| `headless` | Compiles `action_display_enabled()`, `logging_enabled()`, and `review_capture_enabled()` to **`false`** (`runtime_flags.rs:58-95`). Per its own doc comment it **explicitly keeps** movement events, appearance records, and baton-touch history because ability conditions read them | Off on host; used for bot/training builds |
| `debug_conditions` | Condition-verdict / debug-condition instrumentation | **In Rust `default` AND kept in `psp` and `dc` features** — dropped in `gba`, `jaguar`, `wasm`, `genesis` (all `compact_all` + `no_std` without `debug_conditions`) |
| `compact_state` + `LOG_BOUND_RULE` | Caps log/application `Vec`s; `LOG_BOUND_RULE` = 500 host, **60** under `compact_state`, **0** on GBA | In `ds`, `ps1` (deleted dir, feature still in Cargo.toml), `gba` (`compact_all`) |
| `compact_cards` | Strips display-only fields (`img`, `product`, `rare`, ability text, `faq`) from runtime `Card` | In `compact_all` (`gba`, `jaguar`, `wasm`, `genesis`) |
| `compact_card_data` | Binary card blob in `rodata`; loads **only deck cards** into RAM | In `compact_all` and `ds` |
| `external_card_data` | Card blob read from platform-provided statics at runtime (PS1 streamed from CD) | Platform-supplied loader pattern |
| `compact_all` | Umbrella = `compact_cards` + `compact_card_data` + `compact_state` | `gba`, `jaguar`, `wasm`, `genesis` |
| `serde_support` | JSON serde decode of cards/abilities (`serde_json`, `serde`) — ~heavy ROM/code | **Off** on all console builds (`default-features = false`); consoles use the binary blob |
| `neural` | Policy-net GEMM (`matrixmultiply` crate) | **Host-only default; off on every console** — even Rust does not run the neural bot on GBA/Saturn/Jaguar |
| `no_std` | Also compiles out thread-local `SEARCH_QUIET_DEPTH` (`runtime_flags.rs:9-31`) and `env_logger` | All console bundles |
| `bytecode_abilities` | Bytecode blob decode instead of JSON serde (~7 KB vs ~1.4 MB card/ability footprint claim in Cargo.toml) | On for all targets |

**Key lesson from Rust:** "console" = three independent layers turned off at
compile time: (a) *logging/trace/display strings*, (b) *full-card display fields and
JSON serde decode*, (c) *unbounded history/log capacities*. Gameplay tracking
(movement, appearance, baton-touch) is never turned off.

### 1.2 What C already gates at compile time

| Existing knob (host default) | Effect | Status / measurement |
|---|---|---|
| `RB_COMPACT_STATE` (off) | Rule log bounds 500x256 -> 60x128 | Done |
| `RB_TINY_STATE` (off) | `RB_GSC_RULE_LOG_MAX=0`, rule-log push compiles to a no-op | **Already implemented** (`rabuka.h:2180`); `LOWRAM_PROFILE.md` §A still calls it TODO — stale |
| `rule_log` heap-on-demand (always) | 0 inline bytes in `GameState` and 0 in `.bss` unless filled | Done — only pays heap when debug is enabled |
| `RB_MODS_TRACE_CAP` (32) / `RB_MODS_TRACE_TEXT` (1) | Trace ring length; `_TEXT=0` shrinks entries 136 -> 8 B (drops `ability_text` labels) | Done; `RB_MODS_TRACE_TEXT=0` is already in Saturn `makefile` |
| `RB_PROBE_DROPPED_CAP` / `RB_PROBE_KEYS_CAP` (4096 / 1024) | Decode-audit tables in `vm.c`; `0` compiles arrays and writers out | Done — `vm.o` `.bss` 270 432 -> 16 448 B |
| `RB_RULES_STATE_POOL` (4) | `rb_rules_states[]` side-table slots; `1` for single-match targets | Done — `rules.o` `.bss` 27 808 -> 7 040 B. **Warning:** pool overflow destroys another game (§1.5 rule 6, Part 3) |
| `RB_FREED_EFFECT_RING` (65536) | UAF diagnosis ring; heap-on-demand unless `RB_TRACE_UAF`, `0` compiles out | Done |
| `RB_SNAPSHOT_CAP_MAX` (0 = unbounded) | Bounds heap-grown `snapshots` vector if set | Knob exists; **never set a cap without auditing snapshot readers** (§1.5) |
| `RB_ROM_STRINGS` (off) | Ability/card strings read from ROM instead of copied to heap/RAM | Used by Genesis & Saturn |
| `RB_SMALL_STACK` (off) | Makes the 16 KB stack array in the cost recalculator `static` | Used by Saturn — **trades stack overflow risk for +16 KB static `.bss`**; not re-entrant across two concurrent callers, fine for one match thread |
| `RB_HEAP_METER` (off) | Counts `rb_malloc`/`rb_free` high-water | Diagnostic only; keep off in console builds |

Current Saturn `makefile` profile is the informal `tight` bundle:
`RB_ROM_STRINGS RB_COMPACT_STATE RB_PROBE_DROPPED_CAP=0 RB_PROBE_KEYS_CAP=0
RB_RULES_STATE_POOL=1 RB_MODS_TRACE_TEXT=0 RB_FREED_EFFECT_RING=0 RB_SMALL_STACK`
plus `-Os`. It is a good starting point, but none of the C debug *code paths* or
description strings below are feature-gated yet.

### 1.3 Debug/display bloat C still compiles into every build (measured Dec 24)

1. **Runtime `getenv()` debug checks: 261 sites in `src/`** — 184 of them
   `getenv("RB_MOVE_DEBUG")` alone, plus `RB_TRACE_PENDING` (11), `RB_TRACE_CARD` (8),
   `RB_DRAIN_TRACE` (7), `RB_STATE_DEBUG` (7), etc. A `getenv()` call cannot be
   constant-folded by the compiler: every one keeps its string literal in `.rodata`,
   its branch body (often `snprintf` + `fprintf`) in `.text`, and forces consoles
   to link or stub libc `getenv` (Saturn stubs it to return NULL just to avoid
   newlib's envlock).
2. **Runtime atomic debug flag: 54 `rb_ability_debug_enabled()` call sites** backed
   by `atomic_bool g_ability_debug` (`src/ability/debug.c:5-12`), plus
   `g_debug_buf[256]` (256 heap-allocated trace strings, `debug.c:27`). Because it is
   an atomic global load, the compiler must keep all 54 guarded blocks and their
   format strings in non-debug builds.
3. **539 `fprintf(` sites in `src/`, some unconditional in normal play** — e.g.
   `[DISCARD_RESULT] ...` at `src/ability/choice.c:4794` formats and prints 14 fields
   on **every discard selection**, with no debug flag around it. On Saturn `fprintf`
   is shimmed out, which drops the I/O but leaves the string literals and argument
   setup in `.text`/`.rodata` unless feature-gated.
4. **Choice description strings: 768 B inside `RbChoice`** —
   `description[256]` + `description_en[256]` + `description_ja[256]` out of a
   2 096 B `RbChoice` (**36.6%** of the struct), plus `describe.c` (3 168 lines,
   ~71 KB `.o`) and `choice_renderer.c` (1 997 lines, ~34 KB `.o`). The base/en/ja
   descriptions were sized to 256 B from measured peaks (118 / 79 / 114 B).
   - **CRITICAL BLOCKER before stripping descriptions:** engine control flow reads
     display text! `src/ability/choice.c:1300` defines
     `CHOICE_COST_REPROMPT_TAG` as the English phrase `"from hand for cost"` and runs
     `strstr(ch->description, CHOICE_COST_REPROMPT_TAG)` at **`choice.c:1336`** and
     **`choice.c:6692`** to decide cost re-prompt behaviour. Also ~13 `strstr` sites
     test struct string fields (`zone`, `target`, `card_type`, `action`). If
     descriptions were compiled out or localized without removing that tag,
     cost re-prompts would silently change behaviour.
     **Fix first:** add a typed `int is_cost_reprompt` flag on `RbChoice` (or compute
     it from the prompt kind/payment state) and replace those `strstr` branches and
     the string tag. Also audit the ~13 other struct-string `strstr` sites.
   - `cost.c` has multiple description writers with "first non-empty wins" logic
     (`cost.c:694`), so shrinking buffer size also needs the 256 B bound checked
     (measured max 118 B base, so `RB_CHOICE_DESC_MAX=128` is safe *if* text is kept;
     `=1` only after all `description` readers are gated to compile-time 0).
5. **String-bag IR representation (RAM + ROM + CPU):** C's `Condition` is a
   `CondField { char *key; CondValue v; }[]` array decoded with ~150 KB of hand-written
   `vm.c` `strcmp(key, ...)` code, and `AbilityEffect` carries the C-only dual
   `extra_k`/`extra_v` string bag (J1 confirmed Rust has no extras bag — C's is
   load-bearing and read at ~56 keys). Eliminating string keys/values requires
   **Part 4 (typed IR)**, not a `#define`.
6. **Global-card-id-indexed tables (`RB_MAX_CARD_IDS` = 4 096):** per-card statics
   and `GameState` arrays are sized 4 096 because IDs are global templates plus a
   monotonic copy pool (3 425+). `s_score_current` (int16 now, 8 KB), `g_ident`
   heap blocks, `cards_activated_this_turn` etc. collapse to 144-entry tables with
   **match-local IDs** (Part 5, Genesis).

### 1.4 Target design: `include/rb_features.h` + named profiles (Rust Cargo features for C)

Create one header `engine_c_wip/include/rb_features.h` included from the top of
`rabuka.h` (before struct definitions, because some knobs change struct field
sizes/types). Rules:

- Every knob has an `#ifndef` fallback to **host defaults**, so building with zero
  flags produces the exact current host engine (byte-identical `GameState` pin and
  parity dumps).
- Users select a profile with **one `-D` flag** (`-DRB_PROFILE_EMBEDDED`), or
  override any individual `RB_FEAT_*` / capacity macro after it. Never scatter raw
  flags in platform makefiles once a named profile exists — platform makefiles
  become `-DRB_PROFILE_...` plus target-specific macros like `RB_ROM_STRINGS`.
- Map each feature flag onto existing knobs rather than inventing parallel macros
  (e.g. `RB_FEAT_PROBES=0` sets `RB_PROBE_DROPPED_CAP=0` and `RB_PROBE_KEYS_CAP=0`
  unless explicitly defined).

Proposed feature flags:

| Feature macro (host default) | When `0` (compiled out) | Gates |
|---|---|---|
| `RB_FEAT_DEBUG_TRACE` (1) | `RB_DBG_ON(flag_id)` macro expands to constant `0` — no `getenv()`, no string literal, guarded trace blocks fold away at `-O2` | All 261 `getenv()` debug sites (convert `getenv("X")` -> `RB_DBG_GETENV(X)` that compiles to `0` or uses a static flag table when enabled) |
| `RB_FEAT_RULE_LOG` (1) | `rb_ability_debug_enabled()` becomes a compile-time `0` macro; `RB_TINY_STATE` auto-selected (`RB_GSC_RULE_LOG_MAX=0`); `debug.c`'s 256-string buffer and `rb_abdebug_*` bodies compile out | 54 `rb_ability_debug_enabled()` sites + rule log heap block + `g_debug_buf` |
| `RB_FEAT_STDIO` (1) | `RB_DIAGF(...)` expands to `((void)0)` — no format literal, no `fprintf` symbol pulled from libc | All engine-internal `fprintf`/`printf` diagnostics (incl. unconditional `[DISCARD_RESULT]`). Platform/UI code can provide an explicit `rb_platform_log()` callback instead |
| `RB_FEAT_MODS_TRACE_TEXT` (1) | Drives existing `RB_MODS_TRACE_TEXT=0` | `trace[]` 136 -> 8 B entries |
| `RB_FEAT_PROBES` (1) | Drives `RB_PROBE_DROPPED_CAP=0` / `RB_PROBE_KEYS_CAP=0` | -245 KB `.bss` |
| `RB_FEAT_UAF_LEDGER` (1) | Drives `RB_FREED_EFFECT_RING=0` | Frees ledger ring on console builds |
| `RB_FEAT_DESC_TEXT` (1) | `RB_CHOICE_DESC_MAX=1` (or removes description members under `#if`) and `describe.c`/`choice_renderer.c` heavy text paths stubbed to card short label / `card_no` | 768 B per `RbChoice` + ~105 KB of describe/choice-renderer objects (ROM). **Prerequisite:** remove `CHOICE_COST_REPROMPT_TAG` `strstr` control flow first |
| `RB_FEAT_DESC_JA` (1) | `RB_CHOICE_DESC_JA_MAX=1`, skips `description_ja` formatting and Japanese describe strings | Independent of English so English-UI consoles (Saturn today) can drop Japanese text without losing English prompts |
| `RB_FEAT_COMPACT_CARDS` (1) | Mirrors Rust `compact_cards`: drops display-only `Card` fields from the in-RAM runtime struct on match load (keep ROM blob for lookup) | Per-card RAM; needs field census of `Card` first — do **after** `FG-3` when oracle fuzzing exists |
| `RB_FEAT_MEM_STATS` (0 on console) | Compiles out `[MEM_PEAK]` / heap-meter print hooks | Diagnostic counters |

Named presets (all host defaults untouched):

| Preset `-D` | Rust analogue | Settings on top of host |
|---|---|---|
| `RB_PROFILE_HOST` (default) | Rust `default` features | Nothing changed; current 48 824 B `GameState` pin and parity corpus |
| `RB_PROFILE_TIGHT` | `compact_state` subset (current Saturn profile, formalized) | `RB_COMPACT_STATE`, `RB_FEAT_PROBES=0`, `RB_RULES_STATE_POOL=1`, `RB_FEAT_MODS_TRACE_TEXT=0`, `RB_FREED_EFFECT_RING=0`, `RB_ROM_STRINGS`, `RB_SMALL_STACK` |
| `RB_PROFILE_HEADLESS` | Rust `headless` + `compact_state` | `TIGHT` + `RB_FEAT_DEBUG_TRACE=0`, `RB_FEAT_RULE_LOG=0` (sets `RB_TINY_STATE`), `RB_FEAT_STDIO=0`, `RB_FEAT_DESC_JA=0` (if UI English-only) |
| `RB_PROFILE_EMBEDDED` | `compact_all` + `headless` + no `debug_conditions` (GBA/Jaguar bundle) | `HEADLESS` + `RB_FEAT_DESC_TEXT=0` (after typed-flag fix) or `RB_CHOICE_DESC_MAX=128` for template-driven UIs, `RB_FEAT_COMPACT_CARDS=1` (after oracle fuzzer), `RB_FEAT_MEM_STATS=0`, `-Os -ffunction-sections -fdata-sections` + `-Wl,--gc-sections` at link |
| `RB_PROFILE_TINY` | `genesis` / GBA (`LOG_BOUND_RULE=0`, 64 KB class) | `EMBEDDED` + **match-local `uint8_t` IDs** + **ordinal-only typed IR read in place from ROM** + rules state inline in `GameState` (Part 5 §Genesis — cannot fit 64 KB from these flags alone) |

### 1.5 Hard rules for feature-gating C (so gating never changes a game's outcome)

1. **Gate only display/debug/audit consumers.** Never `#if 0` movement events,
   `turn_area_movements`, `card_appearance_source_*`, `revealed_kind` provenance,
   baton-touch history, `moved_this_turn`, modifiers, or rule-10.2 / loop-detection
   bookkeeping. Rust's `headless` keeps these for the same reason.
   - **Specific trap:** `player1/2_cheer_revealed_cards` and `revealed_cost_cards` in
     `GameState` currently have 0 writers/0 readers in C (`rabuka.h:2271`, `:2301`),
     which looks like dead debug state — in **Rust they have real gameplay
     readers** (`resolve_source_revealed_cards`, `dynamic_count.rs`, `choice.rs`,
     `modifiers.rs`). They are *unported twins*, not removable fields (Part 3).
2. **Promote string tags to typed flags before dropping display strings.** Minimum
   item: `CHOICE_COST_REPROMPT_TAG` (`choice.c:1300`, readers at `:1336` and
   `:6692`) -> explicit `RbChoice.is_cost_reprompt` flag (or derive from payment
   state). Audit the other ~13 `strstr` sites on struct string fields (`zone`,
   `target`, `card_type`, `action`) and convert control-flow `strstr` to typed enums.
3. **Make debug-off a compile-time constant, not a runtime variable.** Replace
   `atomic_load(&g_ability_debug)` with a `static inline int` / macro returning `0`
   under `RB_FEAT_RULE_LOG=0 && RB_FEAT_DEBUG_TRACE=0` so `-O2`/`-Os` dead-code
   elimination removes the guarded formatting blocks and their string literals.
   Keep `rb_ability_debug_set()` as an empty inline stub in that profile so callers
   and tests still compile without `#ifdef` sprawl.
4. **Do not bound `RB_SNAPSHOT_CAP_MAX` blindly.** `live.c` reads pushed snapshots
   for batch pre-score and `LiveSuccess` score revert (`PORT_STATUS` Dec 23 entry).
   Audit every `snapshots[` reader and only set a cap above what live-resolution
   history can need, or leave the heap vector (console live histories are small:
   1–3 lives per turn, snapshots are 130–132 B each).
5. **Every profile gets its own measurement and pin.** Record `.text`, `.rodata`,
   `.data`, `.bss` (from a real linker `-Map` file or `size -A`), `sizeof(GameState)`
   pin for that profile, and host heap peak via `RB_HEAP_METER` built with the same
   `RB_FEAT_*` flags. Verify with `bash tools/profile_smoke.sh` and, for console
   profiles, a real cross-compile link map.
   - **Real 32-bit cross toolchains exist here now** (§1.1): measure m68k with
     `engine_c_wip/toolchains/m68k-gcc/m68k-elf/bin/m68k-elf-gcc.exe` and 32-bit SH-2
     with Saturn's `sh-elf-gcc` — this closes RAM audit item 4 with real target-ABI
     numbers instead of `-m32` struct-size guesses.
6. **Fix `rb_rules_states` overflow before using tiny pools anywhere non-trivial.**
   Today (`src/ability/effects/rules.c:127-148`) when all slots are taken by *other*
   `GameState*`s, `rb_rules_state` falls through to `s = &rb_rules_states[0]`,
   **`rb_effect_free`s slot 0's pointers and `memset`s it**, then claims it for `g`.
   With `RB_RULES_STATE_POOL=1` a second `GameState` in the same process **destroys
   the running game's rules/replacement/choice state**. A bot doing speculative
   `GameState` clones (what Rust's `SearchQuietGuard` bot does) would trigger this
   instantly.
   - Fix in single-match profiles by **embedding `RbRulesState` directly in
     `GameState`** (behind `RB_RULES_INLINE` for `EMBEDDED`/`TINY`, removing the
     `.bss` array completely) or storing an allocated/owned pointer on `GameState`.
     At minimum on host, replace silent slot-0 reuse with a loud failure so pool
     exhaustion is never silent corruption.

### 1.6 Ordered feature-gating work items

- **FG-0 — Prerequisite for `RbChoice` size changes:** land the `move_missing.c`
  uninitialised-read fix (Part 3, item P3.0). Shrinking `RbChoice` descriptions or
  adding `is_cost_reprompt` changes `sizeof(RbChoice)` and stack-frame layout — the
  exact trigger of the current `l_burn_1under_10` latent bug.
- **FG-1 — `rb_features.h` + named profiles skeleton + debug-compile-out macros.**
  Add header and presets `HOST`, `TIGHT` (matches today's Saturn `makefile` flags);
  convert Saturn `makefile` to `-DRB_PROFILE_TIGHT`. Add `RB_DBG_GETENV` and
  `RB_DIAGF` macros (host expands identically to `getenv`/`fprintf`), mechanically
  convert debug `getenv` sites and engine-internal `fprintf` sites. Done when host
  gate and parity scripts are unchanged and `EMBEDDED`/`HEADLESS` objects contain
  no `getenv` symbol references (check `nm -u`).
- **FG-2 — Compile-time `rb_ability_debug_enabled()` and stdio-off cleanup.**
  Done when `RB_PROFILE_HEADLESS` link has zero `getenv`/`fprintf` undefined refs
  (except an explicit UI/platform log hook if a shell chooses one) and `.rodata`
  debug strings are measurably gone from `size -A` / `strings` on the `.elf`.
- **FG-3 — Remove `CHOICE_COST_REPROMPT_TAG` from display text (typed flag).**
  Replace `choice.c:1336`/`:6692` `strstr` with typed state; verify `06_optional_cost`,
  `07_payment`, cost reprompt C suites, and parity traces match.
- **FG-4 — Gate choice descriptions (`RB_FEAT_DESC_JA` then `RB_FEAT_DESC_TEXT`).**
  English-only Saturn profile sets `RB_FEAT_DESC_JA=0` immediately after FG-3;
  template-drawing UIs then set `RB_FEAT_DESC_TEXT=0` (or `RB_CHOICE_DESC_MAX=128`)
  and skip linking unused `describe.c`/`choice_renderer.c` objects. Measure `RbChoice`
  and `GameState` size drops and re-pin profile sizes.
- **FG-5 — Measure real 32-bit link maps for `TIGHT` and `EMBEDDED`.**
  Compile/link with m68k-elf-gcc (from `engine_c_wip/toolchains/`) and Saturn's
  `sh-elf-gcc`; record `.text`, `.rodata`, `.data`, `.bss`, stack budget, and host
  `RB_HEAP_METER` peak for each profile in `RAM_AUDIT_2026-12-23.md` (append a dated
  addendum) and in this file's target table.
- **FG-6 (after Part 2 fuzzer oracle) — `RB_FEAT_COMPACT_CARDS` and multi-match
  static cleanup.** Only after trace replay can prove display-field removal and
  compact state don't alter gameplay.

---

## Part 2 — Proving C matches Rust without relying on C's test harness

Since test-harness verdict meta-work is deferred (§0.2), cross-engine equivalence is
proven by **differential trace replay**: feed both engines the exact same action
and choice sequence and compare normalized game state after every step. This tests
real behaviour directly and automatically bypasses vacuous C assertions and
`EXPECTED_GAP` skips.

### 2.1 Why current tests are weak (measured / verified on disk, 2026-12-24)

There are three test layers, and each fails for a different, specific reason.

**(A) C's hand-ported corpus (`engine_c_wip/tests/test_*.c`, 232-suite gate)**
- **It is a transliteration, not the Rust tests.** 84.1% of C case names do not
  match Rust fn names; AST translation (`tools/port_one.py`) measured only a
  5–10% assertion yield (J3). Where C re-implements an assertion by hand, it often
  checks a proxy for what Rust checks.
- **Shared-template ID aliasing.** C's `test_id(tg, card_no)` hands out the
  **shared template ID** for a `card_no` (unlike Rust `TestGame::id()`/`new_id()`
  which draw distinct per-instance IDs from `PRELOADED.pool`). Two physical
  copies staged via `test_id` therefore share one C `card_id`, and `RbMods`
  (indexed by `card_id`) and "did card X move / belong to this specific copy"
  tracking conflate them. C suites that do call `test_new_id` hit a process-global
  copy pool of ~1 457 IDs that nothing resets automatically (exhaustion returns
  `-1` — a loud stderr line, not a test failure).
- **Hardcoded seat 0 and shims around shims.** Many `test_*` helpers hardcode seat
  0 (`test_play_to_stage` → `test_play_to_stage_for(tg, 0, ...)`,
  `test_activate_ability` → seat 0) and wrap direct placement functions
  (`rb_play_member`) rather than driving the full `TurnEngine` action path.
  `test_set_live_card_for` directly manipulates `P->live` bags instead of running
  the live-set action procedure.
- **Verdict & skip blind spots (remediation deferred by §0.2, but they explain
  weak signal):** 3 fork suites count non-signal non-zero child exits as pass;
  `verdicts/*.json` record `n_assert = 0` (assertion counts never checked by
  `coverage_gate`); 199 `EXPECTED_GAP` lines across 37 files skip expected
  failures; `zzprobe_shioriko` has 0 assertions. Inline `BLOCKED-ON` comments are
  frequently stale (`score.c` claims `operation:"set"` applies as a delta, while
  the code already refuses `set`; `score.c` comments also contradict themselves
  about deleted symbols). Net: 232/232 green is largely a **corroborating smoke
  signal**, not evidence that C matches Rust.

**(B) The previous Option-D Rust-trace bridge (`trace.rs` v1 + `tests/replay.c`) — why it produced false confidence**
- **C loaded Rust's answer before comparing.** In `replay.c` `tr_run` (line ~957),
  `if (!pending) tr_load(&tg, lines, lo, hi);` imported Rust's expected `S` block
  into C on **every state with no pending choice**, and *then* printed `S` +
  `tr_dump_sections`. So `diff` on quiescent states compared Rust against Rust —
  a structural false green. Only pending-choice blocks were checked without import.
- **Skips exited 0 and counters were broken.** `activate_idx` and `selgen` printed
  `# SKIP` and incremented `tr_skips`, which **never affected exit status**
  (`return tr_failed_checks ? 1 : 0;`). `tr_checks` was declared but never
  incremented, so stderr always printed `checks=0`.
- **Occurrence refs and `#id` resolution were unsound.** `card_no#k` occurrence
  numbers are recomputed per snapshot, so a card's reference changes as it moves
  zones; `#<id>` refs fell through to `atoi(ref+1)` treating Rust's raw card ID as
  a C card ID; `tr_load` inserted `test_id(tg, q)` (shared template IDs → aliased
  copies and cross-contaminated modifiers).
- **Wrong seat and unimplemented ops.** `play` called `test_play_to_stage` (seat 0
  hardcoded) and `setlive` called `test_set_live_card(tg, 0, id)`. Meanwhile Rust's
  `trace.rs` emitted **no `A` line at all** for `try_play_to_stage_for`,
  `activate_ability_for` (P2 actions!), `play_to_stage_no_baton`,
  `play_to_stage_double_baton`, `fire_trigger`, or direct `game.state` mutations.
- **Only 5 assertion kinds hooked.** `trace::check` had 5 call sites (`hand 1`,
  `stage`, `energy`, `blade`, `pending`) and no batch driver or CI/test-target
  integration existed. `replay.c` was only wired to legacy `make test`, never run
  over a corpus of traces.

**(C) The 9-script `parity_dump` oracle and `scenario_oracle`**
- **9 fixed scripts, narrow decks:** fixed non-shuffled decks, forced RPS/mulligan,
  a handful of mirror decks — thousands of cards and most batch/refresh/replacement
  interactions never run. Whitelist omits standby queue contents/order, card
  orientation (`is_wait`), and open-prompt identity (`queue.pending` is a bare
  boolean), so both engines raising *different* prompts can look identical.
- **`scenario_oracle` (`RABUKA_SCENARIO`)** requires hand-written pipe-format
  scenario files and only exports whatever fixture fields each scenario sets up —
  it never taps the 6,000+ existing behavioural Rust tests.

### 2.2 Trace-v2 bridge over the existing Rust tests (primary track — implemented 2026-12-24)

Built so the **unmodified 6,000+ Rust tests** drive C directly through their shared
`TestGame` helper layer (`engine/tests/helpers/`). All tracing is strictly
env-gated on `RABUKA_TRACE_DIR` — default `cargo test --tests` overhead is a single
`Option::is_some()` check per call, and normal runs write zero files.

Components (all on disk):
- `engine/tests/helpers/trace.rs` — Trace-v2 format + dirty-tracked snapshots.
- `engine/tests/helpers/mod.rs` — hooks `try_play_to_stage_for`,
  `activate_ability_for` (now emitting P2/seat-explicit `A play ... <seat>` and
  `A activate ... <seat>`), `play_to_stage_no_baton` (`A play_nb`), and
  `play_to_stage_double_baton` (`A play_double`); `run_main_action` uses
  `trace::emit_action` (pre-action dirty sync) and emits `AR ok|err` after each
  state block.
- `engine/tests/helpers/choices.rs` — `select_indices` emits `A select <csv|->`;
  `select_option`/`select_choice_option`/`select_generated` unify on
  `A resume <selected_or_-> <indices_csv_or_->` carrying the exact
  `(card_id, card_indices)` passed to `TurnEngine::resume_with_choice` (eliminates
  the unimplemented `selgen` op); `drain_auto_ability_choices` emits `A drain`.
- `engine_c_wip/tools/trace_replay.c` — standalone C replayer (built against
  MSYS2 `librabuka.a` + `rabuka.dll`, **not** a `test_*.c` gate suite).
- `engine_c_wip/tools/run_rust_trace_parity.py` — batch driver: builds C via
  `C:\devkitPro\msys2\usr\bin\bash.exe -lc`, runs filtered `cargo test --tests`
  with a fresh `RABUKA_TRACE_DIR` and the working `CARGO_TARGET_DIR`, replays
  traces in batches of 50 per C process (bisecting recursively to isolate
  segfaulting traces instead of losing the batch), and writes `summary.json` +
  `report.md` with status buckets and top divergence clusters.

Protocol and honesty guarantees (how Trace-v2 fixes v1):
1. **`SYNC` vs verified steps are explicitly separated.** `Trace` remembers the
   last canonical snapshot. Before emitting any `A` action line (`emit_action`),
   and at idle `dump_state`, if Rust's canonical state changed **without** a
   preceding traced action (fixture `add_to_hand`/`add_to_stage`/`give_energy`,
   direct `game.state.*` pushes, `mods` pokes, `fire_trigger`, `set_active_side`,
   etc.), it emits `SYNC` + `S` block first. C **imports** `SYNC` blocks (and checks
   the round-trip import → dump equality as `sync_ok`/`sync_bad`); `SYNC` blocks
   are **never** counted as verified engine transitions. Only `A ...` followed by
   `S` with no intervening unexecuted op is a verified transition (`actions_ok` or
   `actions_fail`).
2. **C's state is compared live, never overwritten before comparing.** After `A`
   ops C dumps its own canonical state and compares sorted normalized blocks
   against Rust's expected `S` block. Only **after** a mismatch is recorded
   (counted in `actions_fail` and printed as `DIFF` lines) does C optionally
   resync to Rust's expected state (counted in `resyncs`) so one early bug doesn't
   drown out independent later checks in the same test. `--no-resync` disables
   resync for pure lockstep debugging.
3. **Skipped ops can never produce PASS.** Unimplemented/unsupported ops (e.g.
   `activate_idx`, whose C `rb_setup_execute_action` arm ignores `ability_index`
   and would risk running the wrong ability) increment `ops_skipped` and set a
   poison flag: the following `S` block is counted as `blocked_steps` (not pass,
   not false C-bug blame), resynced, and the trace is at best **`PARTIAL`**.
4. **Instance-faithful card mapping.** Rust `card_no@<rust_id>` tokens map each
   Rust raw `i16` card ID to a **fresh C card copy** via `test_new_id` on first
   sight (`c_of_rust` / `rust_of_c` tables), reused across moves and resyncs.
   `O` and `M` modifier/orientation lines are keyed by permanent `rust_id` (not
   shifting `card_no#k`), and `Z`/`ST`/`U` compare `card_no` sequences (order +
   print) while `M` checks per-instance modifiers. `PH` uses Rust `Phase` Display
   strings, which are identical to C `rb_phase_display`.
5. **Production C action entry points + accept/refuse (`AR`) check.** C runs ops
   through `rb_setup_execute_action` (`PLAY_MEMBER_TO_STAGE`, `USE_ABILITY`,
   `SET_LIVE_CARD`/`SELECT_LIVE_CARD`, `PASS`), `rb_play_double_baton_ex`,
   `rb_resume_with_choice` / `rb_resume_with_choice_indices`, and
   `test_drain_auto_choices`, with `g->active`/`first_attacker` aligned from seat
   and `FA` fields. `AR ok|err` checks that C **accepts** an action Rust accepted
   and **refuses** one Rust refused — catching wrongly-allowed illegal moves and
   wrongly-rejected legal ones even when board state barely changes.

Per-trace status buckets:
- `PASS`: `actions_ok >= 1`, zero `actions_fail`/`ar_mismatch`/`checks_fail`/
  `sync_bad`/`idle_bad`, zero `ops_skipped`/`blocked_steps`.
- `DIVERGED`: at least one live C diff or AR/CHECK/sync round-trip failure.
  **Important when triaging:** `DIVERGED` on a trace whose **Rust test itself
  failed** may still be a bad test fixture, but if Rust passed (`rust_failed =
  false` in the report, i.e. `diverged_but_rust_passed`), that is high-priority
  C-vs-Rust divergence signal.
- `PARTIAL`: clean on executed steps, but some ops were skipped/unloaded.
- `SETUP_ONLY`: fixture-only trace (0 verified engine transitions).
- `CRASH`: C crashed on that trace (isolated to the single file).

How to run (from repo root, Windows):
```
py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter debut --limit 200
py -3 engine_c_wip/tools/run_rust_trace_parity.py --filter ability_ --limit 1000
py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --trace-dir <existing_traces> --out <report_dir>
```
Note: filtered `cargo test` runs here are **trace generation / diagnosis**, not
gate verification — Rust engine/helper verification still requires the full
unfiltered `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`.

Follow-ups to widen verified coverage of Rust tests:
- Give C `activate_idx` a true `ability_index`-aware entry point (today C's
  `USE_ABILITY` dispatcher drops `ability_index`, so specific-index activations
  stay honestly `PARTIAL`).
- Hook `fire_trigger`/`fire_trigger_nth` as verified actions via C's existing
  `test_fire_trigger_on_card_nth` bridge (currently handled as `SYNC` imports).
- Triage `DIVERGED` clusters top-down: for each cluster, determine whether it is a
  real C engine bug (fix C, keep Rust oracle), a test-only fixture artifact (e.g.
  `PD` import gap on `SYNC` blocks with a pre-existing prompt), or a C-only phase
  representation difference (e.g. C folding `LiveCardSet` windows differently).
- Add minimized failing traces to a permanent replay regression corpus that runs
  `trace_replay.exe` without needing Rust recompilation.

Measured validation of Trace-v2 (2026-12-24, against `engine_c_wip` MSYS2 build):
- Full unfiltered Rust gate after the `trace.rs`/`helpers` changes:
  `CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`
  → **6 529 passed, 0 failed** across all 11 test targets.
- **All Rust tests traced and replayed in C** (`--limit 0`, no filter): 6 529 Rust
  tests passed → **5 999 trace files** produced (the remaining ~530 tests never
  instantiate `TestGame`, e.g. pure decoder/parser/LCG unit tests). All 5 999
  replayed in C with **0 crashes** in 1 m 26 s. Statuses: **2 535 PASS**,
  786 `DIVERGED` (all on Rust-passing traces), 913 `PARTIAL` (blocked steps:
  untraced fixture prompts / unimplemented ops), 1 765 `SETUP_ONLY` (fixture-only,
  0 traced actions). Totals: **`actions_ok = 25 917`** verified live C action
  blocks matched Rust, `actions_fail = 1 665`, `ar_mismatch = 151`,
  `sync_ok = 20 708` / **`sync_bad = 0`**, `ops_skipped = 33` of `ops = 29 111`,
  `blocked_steps = 1 528`, `resyncs = 3 215`, `checks_ok = 87` / `checks_fail = 37`.
- **Negative control (mutation test)** on 40 `PASS` traces: 40/40 originals stayed
  `PASS`; corrupting the expected `E` line → 40/40 `DIVERGED`; corrupting the
  expected `PH` line → 40/40 `DIVERGED`; injecting an unknown `A` op → 39
  `PARTIAL` + 1 `DIVERGED`, never `PASS`. (Initial 2 "false PASS" in the first
  control run were unmutated files — the mutation script had not changed them.)
- Iterating on samples caught and fixed real **replayer** bugs (not C engine bugs):
  uninitialised card DB (`rb_load` missing at startup), per-`TestGame` copy-ID
  namespace reset at `V 2` boundaries, `V 2` swallowed inside `S` block scanning,
  `SelectAutoAbility` drain convention, an arbitrary byte-margin cap in the C
  zone-line formatter, `PH` phase scan stopping at `RB_PHASE_DONE` (enum puts
  `MULLIGAN_*`/`LIVE_SET_SECOND`/`PERFORMANCE_SECOND` after it), and `A setlive`
  mapping to `SELECT_LIVE_CARD` (toggle selection) instead of `SET_LIVE_CARD`
  (the direct move Rust's helper runs). That last fix alone took `DIVERGED` from
  1 613 → 786 and `actions_ok` from 24 498 → 25 917.
- Remaining `DIVERGED` clusters are candidate C engine / representation diffs for
  triage: `PD none` (extra/missing prompt after resume/pass: 56 + 29), `PD
  SelectAutoAbility` (51), `E` active-energy count after baton-cost plays (48),
  `Z live` (40), `PD SelectTarget` (39), `M blade` (33), `PD SelectCard` (32),
  `PH Perform (2nd)` (26). Fix C against Rust as oracle; persist minimized failing
  traces as a permanent `trace_replay.exe` regression corpus.
- Earlier slices during development: `debut` 812 traces → 515 PASS / 114 DIVERGED /
  81 PARTIAL / 102 SETUP_ONLY; `baton` 264 traces → 155 PASS / 65 DIVERGED / 40
  SETUP_ONLY / 4 PARTIAL.

### 2.3 Complementary fuzz oracle: random full games from real decks (`parity_dump`)

The 9 hand-written scripts and Trace-v2 test traces cover targeted scenarios; a
seeded random full-game fuzzer from real decks covers emergent multi-turn,
multi-player, full-ceremony interactions that unit tests rarely reach.

- Contract + differ + both dump bins work: `docs/PARITY_HARNESS_DESIGN.md`,
  `tools/parity_harness.py`, `engine/src/bin/parity_dump.rs`,
  `engine_c_wip/tools/parity_dump.c`.
- 9 scripts exist (`01`–`09`); all 9 currently diff identical; scripts `01`–`08` run
  in `parity-tests.yml`. Adding `09_activate` to the workflow (and/or globbing
  `tools/parity/scripts/*.txt` with a per-script deck map) is a one-line convenience
  whenever CI is next edited — optional housekeeping, not a gate programme.
- Blind spots of the current 9 scripts:
  1. All use **fixed, non-shuffled explicit decks** and forced RPS/mulligan, and
     narrow card sets (`mirror`, `choice_mirror`, `live_mirror`, `payment_mirror`,
     `auto_mirror`, `activate_mirror`). Thousands of cards and most multi-trigger,
     refresh, replacement, batch-move and interrupt interactions never run.
  2. `queue.pending` is a bare boolean in the whitelist. Both engines can raise
     **different prompts** with different options and `answer 0` will look
     identical until later state diverges. Standby queue contents/order and card
     orientation (`is_wait`) are also outside the whitelist (orientation affects
     blades/hearts; standby order decides which ability resolves first).

Steps to build the random full-game trace fuzzer (OR-1 … OR-4):

- **OR-1 — Whitelist v3 in both `parity_dump` tools.** Add: open prompt `kind`
  and normalized offered option identity (card_nos/indices/count bounds, `allow_skip`
  or option labels) plus picker seat; per-card stage/energy orientation (`wait` vs
  active); standby queue `(master_seat, card_no, ability_index)` in order; current
  `activating_card` identity where applicable. Keep pointer/capacity fields out.
  Re-run 01–09; fix any real prompt-routing mismatch it exposes (Rust is oracle).
- **OR-2 — Rust trace generator (no shared RNG needed).** Add a mode to
  `parity_dump.rs` (or a sibling bin `trace_gen`) that plays N games with Rust's
  action list (`generate_possible_actions`) driven by a seeded RNG (random legal
  moves + Rust's simple bot policy mix so games reach live scoring and choices):
  - Record the **exact ordered deck list after setup/shuffle** and the ceremony
    result in the trace header, then write deck files + action script so C starts
    from the identical physical state (the §7 pattern in `PARITY_HARNESS_DESIGN.md`).
  - Record every semantic action applied (`play`, `activate`, `answer`, `skip`,
    `pass`, `end_turn`, `set_live`, `confirm_live`, `skip_live`, and `mulligan` if
    mulligan isn't forced skip — mulligan shuffle uses RNG, so prefer `mulligan
    skip` in traces until a shared shuffle recording is added).
  - Draw decks from the real deck pool (`platforms/shared/decks_baked.rs` or the
    baked web decks; filter out deck lists with malformed names — the 12 glued
    `card_no` names from `ENGINE_STRATEGY` Dec 23 note were fixed, re-check before
    baking).
- **OR-3 — C trace replay + recursive diff driver.** A driver script (extend
  `tools/parity_harness.py` or a sibling `tools/trace_fuzz.py`) runs batches of
  traces through `parity_dump` and `rb_engine_parity_dump`, diffs every record,
  and on mismatch runs **delta debugging (minimization)** to shrink to the shortest
  action prefix + minimal deck cards that still reproduce the divergence. Store
  minimized failing traces as permanent regression scripts.
- **OR-4 — Scale and coverage target (proposed measurable bar).** Run in batches
  (background/bench machine, not on every edit) until **≥1 000 000 action transitions**
  across hundreds of distinct real decks diff with zero unresolved divergences.
  Gate ordinary commits on the fixed curated script set (scripts 01–09 + all
  minimized regressions) via the existing fast parity runner. Track a ledger of
  confirmed C-vs-Rust divergences and fix them (Rust oracle wins; add a C regression
  only if its suite harness supports it cleanly, otherwise keep the script in the
  permanent trace corpus — no test-harness meta-plumbing required).
- **OR-5 — IMPLEMENTED & SUPERSEDED by Trace-v2 (§2.2).** Rust test trace export
  is now live via `RABUKA_TRACE_DIR` + `trace.rs` (Trace-v2) + `trace_replay.c`.
  It uses `SYNC` import + round-trip verification to absorb arbitrary test-only
  state mutations without needing dedicated C primitives for every helper, and
  replaces AST translation (`tools/port_one.py`, 5–10% assertion yield) with
  behaviour replay. Further work on this axis is scaling Trace-v2 coverage
  (`activate_idx` entry point, `fire_trigger` as traced `A` ops) — Phase 1.

---

## Part 3 — Finishing rules parity and safe C state (prerequisite for layout changes & full conversion)

### P3.0 — Fix the `move_missing.c` uninitialised-read bug (blocks FG-0 and all `RbChoice` edits)

Recorded at `engine_c_wip/PORT_STATUS.md` tail and commits `242881a9`..`41a20bfa`:
- Growing `RbChoice` by ≥20 B (at start or end) makes `parity_look_per_card`
  `l_burn_1under_10` fail deterministically (`1 under + 9 = 10 with 1 moved -> +1`,
  got 0 expected 1). +4 B and +16 B pass; +20 B/+24 B/+32 B fail.
- Full consistent rebuild with `-ftrivial-auto-var-init=zero` passes; pattern-init
  fails. File-level zero-init scan over all 45 src files isolated **one** file:
  `src/ability/effects/move_missing.c` (`rb_move_execute_move_cards_ported`,
  `rb_move_resolve_source_looked_at`, `rb_move_ask_optional_move_gate` are on the
  burn path). Therefore a local in that file is read before its real write and its
  required value happens to be `0`.
- **Method to pin the exact local:** inside `move_missing.c`, explicitly initialize
  candidate locals in halves (half initialized to 0, half to a sentinel like `-777`)
  on a consistent rebuild with the `+20 B` `RbChoice` probe applied. Once one local
  flips fail<->pass with sentinel vs 0, you have found it in ~5–8 builds. Also run
  MemorySanitizer (`clang -fsanitize=memory`, tracks uninit reads directly, or
  Valgrind `--track-origins=yes` on a Linux build) on `parity_look_per_card` to get
  the exact stack trace in one run without bisecting. Keep a permanent targeted
  regression (a non-zero sentinel must also not break `l_burn_1under_10`).
- Revert the size probe afterwards; land the real fix and verify the full C sweep
  as a smoke check.

### P3.1 — Mechanical census of unported/BLOCKED-ON notes, re-verified against HEAD

There are **29 `BLOCKED-ON` markers** across `include/rabuka.h` and `src/*.c`, plus
`STILL 0 writers / 0 readers` and `0 C callers` notes. Many are **stale** — the code
below them was fixed later but the comment stayed:
- `score.c:655-682` comment claims `operation:"set"` on `live_total` applies as a
  delta and is blocked on a test — the code immediately below already **refuses**
  `set` (`if (!strcmp(op, "set")) ... return 0;`), matching Rust `score.rs:274-287`.
- `PORT_STATUS` listed Q353 open; it landed in `84fd9fd9`.

Do **one** table-driven census (script + manual read of Rust twin per hit, output a
short appendix to this file or a dated audit doc), classifying each item into:
(1) already implemented — delete/update the stale comment; (2) unreachable on
current corpus cards (`0 of 985` reachable in `abilities.json`, like `live_total
set`) — mark `VERIFIED-NOOP`, do not port speculatively; (3) **reachable real
gameplay gap — port it and prove with a trace-replay script.**

Priority candidates to verify first (all have Rust gameplay readers):
- `player1/2_cheer_revealed_cards` (`rabuka.h:2271-2294`): check whether `live.c`
  producer (`yell_cards` -> cheer pool) and `move.c` `resolve_source_revealed_cards`
  (`:1780`) / `dynamic_count.c` (`:681`) consumer branches are wired at HEAD; close
  any remaining producer/consumer gap together (never land a producer alone).
- `revealed_cost_cards` (`rabuka.h:2301-2315`): `push_revealed_cost_card` producer
  in `cost.c`/`choice.c` and Rust readers (`remove_revealed_cost_card`,
  `remove_from_source_hands`, `choice.rs:3377`, `move/mod.rs` membership).
- `cards_activated_this_turn` consumers around Rust `abilities.rs:3061-3173` and
  the `rb_mods_*` clear setters noted as having 0 C callers (`rabuka.h:2263`).
- `choice.c:1433` 「unless you pay」 `alternative_effect` branch clearing
  `pending_actions` — verify whether any current card reaches the inline path
  without a queue entry via OR-2/OR-3 traces before porting blindly.
- `choice_renderer.c:1921` note about `Rust game/menu.rs` being unported — check
  whether console menus need it or only web UI uses `menu.rs`.

### P3.2 — C memory/ownership safety cleanup in the judge-verified order

Order from `DESIGN_AUDIT.md` judges J2/J4/J1 (consensus: cheap safe enums first,
ownership after oracle exists, **no tagged-union rewrite**):

1. **Named tri-state `Option` enums (`RbOptBool`: `RB_OPT_UNSET=0` is fine ONLY if
   UNSET is truly the neutral meaning — where Rust `Option<bool>` distinguishes
   `None` from `Some(false)` use explicit `RB_OPT_NONE` default and explicit
   assignments, never relying on memset 0 to mean a false verdict).** Apply to the
   ~75 bare tri-state sites (`optional_cost_result`, Q118 placement, etc.). Named
   constants replace `-1`/`-2`/`0`/`1` magic where meaning differs by site.
2. **One entry/resolver-owned `Selection` + `pending_actions` continuation.** Merge
   the three copies of selected card lists into one owner (J2 confirmed: keep
   distinct Rust concepts like `resolution_moved` separate, eliminate only the
   duplicate copies of `cards`). Consolidate per-entry selection load/store so a
   later prompt never inherits an earlier entry's picks.
3. **Delete shadow latches once continuation is entry-owned.** After (1)-(2),
   collapse `entry.optional_cost_result` vs `queue.last_optional_cost_result` vs
   `s_cost_parked` (`cost.c`), and eliminate stale `queue.actor` reads by always
   resolving master seat through `rb_resolve_master_id` (prompt entry player_id,
   else owner of `activating_card` — already fixed at two cost-prompt sites in
   `0cae57b8` and `06_optional_cost`, extend to remaining paths).
4. **`look.c` `resume_eff` ownership cleanup.** 61 references across ~25 park/resume
   paths; a half-conversion previously caused 32 alias hits and 10 lost assertions.
   Do it only after OR-2/OR-3 trace fuzzing is live and run with the alias probe
   (`tools/alias_probe.c` / `alias_probe.sh`) plus the trace corpus. Goal: remove
   stack-escape/park-pointer conventions like the `sel_override` stack escape fixed
   earlier in `look.c`.
5. **Effect-tree lifetime & arena ownership + `rb_game_free` (needed for multi-match
   and full conversion, Part 6).**
   - Give C an explicit `rb_game_free(GameState*)` (or `RbArena` per match reset)
     and route **all** allocations — including `vm.c` condition decodes and card
     loaders that currently call raw libc `malloc` — through that allocator so a
     match's memory can actually be released. Target: 1 000 sequential matches in
     one process hold heap flat after match 1 (today: ~87 KB+/match retained).
   - Replace open-ended keepalive leaks of effect trees with a bounded **resolver
     lifetime arena** (bump-allocated per in-flight activation/resolver session,
     freed as a batch when the resolution completes and after continuations no
     longer reference it). Do not add runtime refcounting to hot paths (audit:
     refcounting if kept belongs in debug-only `RB_DEBUG_RC`).
   - **Move file-static per-match state into `GameState` / context:**
     `src/ability/cost.c` has mutable file-statics `s_pending_energy_payment` (`:24`),
     `s_stage_select_intent` (`:25`), `s_conditional_choice` (`:26`),
     `s_cost_optional_skipped` (`:87`), `s_cost_deferred_host` (`:100`); `debug.c`
     has `g_ability_debug` and `g_debug_buf`; `rules.c` has the `rb_rules_states`
     pool (fix overflow destruction per §1.5 rule 6). Any multi-game or threaded
     server use in full conversion requires these to live per-`GameState`.
6. **Do NOT do:** tagged-union `AbilityEffect` rewrite (tried and reverted in Rust
   `edae728e -> 87cbb811`; J1/J4 judged not worth risk) or deleting `extra_k/extra_v`
   wholesale (load-bearing 56-key inheritance overlay per J1 — generate key string
   constants instead to stop typo bugs until Part 4 typed IR lands).

---

## Part 4 — Shared typed IR: one language contract for both engines

Rationale and full worked example: `docs/ENGINE_STRATEGY.md` §6 (especially
§6.9–§6.11). Summary and ordering here.

- **Problem:** C decodes wire strings into a runtime key/value bag (`vm.c` hand
  `strcmp` chain) and handlers `strcmp` values at runtime (2 461 `strcmp`/`strstr`/
  `strncmp` sites in C `ability/` vs 685 string dispatches in Rust). A field rename
  in Rust silently reads as absent in C; a value typo compiles in both languages.
- **Target architecture:**
  ```text
  cards/schema/ability_ir.(yaml|toml)   (single source of truth: variants, fields, closed enums)
     |--> compile_abilities.py validator  (unknown enum value / zone -> build error)
     |--> Rust: enums + structs + decoder  (generated from schema, not regexed from hand Rust)
     |--> C:    enums + typed structs + generated switch/table decoder (replaces vm.c key bag)
     |--> wire: numeric field ids + enum ordinals (no runtime strings for IR keys/enum values)
  ```
- **Normalize in the compiler, not in accessors:** resolve zone aliases
  (`energy_zone -> energy`, `waitroom -> discard`, `success_zone -> success_live`)
  once at compile time so `Zone` has one canonical value; fold accessor fallbacks
  like `get_unit() -> sub_checks.unit` in the compiler so handlers read one field;
  represent heart colour identity explicitly (`HeartColor` ordinals matching the
  raw 11-variant space, with bucket `index()` a pure function — the Dec 24 `b_all`/`all`
  fix stays valid underneath).
- **Incremental migration (each slice gated by Part 2 trace replay):**
  1. `Zone` enum (small, immediately kills the `zone_ids()` vs `zone_kind()`
     divergent alias-set bug class and `count_in_zone` 12-way `strcmp`).
  2. Typed prohibitions in **both** engines (`(kind, source_card, dest)` struct
     instead of `[16][64]` strings and `strstr`/`strstr` scans — shrinks GameState
     and removes string parsing; C dedupe already shrunk them to `[16][64]`).
  3. `Unit`, `HeartSource`, `Op` closed enums, then condition families one at a
     time. Generated key-name constants for `extra_k` in the interim so no new
     string-typo bugs enter.
  4. **ROM-resident ability records for console profiles:** once wire fields are
     numeric/ordinal, store the compiled ability IR in cartridge ROM (`const`
     tables / packed binary in `.romdata`) and read it **in place from ROM** (like
     Rust's XIP `compact_card_data` and C's `RB_ROM_STRINGS`) instead of heap-decoding
     `Condition`/`AbilityEffect` nodes per match. That removes most of the ~180 KB
     live match heap and is required for 64 KB Genesis.
- **Honest scope (`ENGINE_STRATEGY.md` §6.11):** this removes decoder duplication
  (~150 KB `vm.c`), string plumbing, alias drift, C's runtime key strings in RAM, and
  the "Rust renamed a field" bug class. It does **not** by itself merge handler
  semantics. Lowering descriptive flag combinations to a smaller set of composable
  primitives (`Compare(ge, Count(Cards(self, energy)), 11)`) only shrinks handlers
  to the extent combinations collapse — **run a flag-combination census per handler
  family before committing to big primitive-lowering work.**

---

## Part 5 — Platform & low-RAM strategy (where C should run, and per-target path)

### 5.1 Strategy decision and target matrix

- **Rust keeps modern player-facing targets it already runs well on:** PC/web, 3DS,
  GBA (288 KB, works via `agb`), Android, Dreamcast (Rust `wasm2c` build already
  playable in Flycast). Don't port 3DS or GBA UI to C just to have C there.
- **C's core justification:** CPUs LLVM/Rust cannot target (SH-2 without Rust std
  support, m68k 68000 for Genesis, 68000 Jaguar) and places where Rust's binary
  format is too large — Saturn measured Rust `wasm2c` at **6.28 MB** vs ~991 KB
  program area. Intermediate C targets (CD-i, PS1) were **deleted 2026-12-16**; do
  not plan around them (stale references remain in `engine/Cargo.toml` comments and
  old `LOWRAM_PROFILE.md` tables). Keep Dreamcast on the Rust `wasm2c` build unless
  there is a specific reason to switch — maintaining two DC ports splits effort.

| Target | RAM | Status today | Next step on C |
|---|---:|---|---|
| **Saturn** (SH-2 28 MHz) | 2 MB work + 4 MB DRAM cart | Native C playable in Ymir with **subsetted Japanese UTF-8 VDP2 font**, **shared `console_shell`** (PVP / VS AI / SOAK), `rb_load_mem()` (no `RB_ROM_STRINGS`), and O(1) ability table + `RB_ABFLAG_*` bitmask (4×–7× AI speedup); no audio, requires DRAM cart, boot CD load is several seconds, SOAK hits ~1.6 MB due to missing `GameState` destructor | Closest C product win — §5.3 path: add `rb_game_destroy()` to stop multi-match heap growth -> pre-bake compact `CARDS.BIN` (strip URLs) + pre-baked card-ability index for fast boot -> drop DRAM cart via CD streaming -> audio/UI polish |
| **Dreamcast (C)** (SH-4 200 MHz) | 16 MB | Native C port refactored onto shared `console_shell` (`engine_c_wip/platforms/dreamcast/dreamcast_main.c`, ~210 lines of KOS/bfont/VMU glue) alongside the existing Rust `wasm2c` build | Shared shell keeps C DC in sync for free whenever `console_shell.c` improves |
| **Jaguar** (68000 + GPU/DSP) | 2 MB | Native C port; GPU text presentation open | Re-measure m68k link map (with 48 KB `GameState` instead of old 1.1 MB, 2 MB should be comfortable) -> finish GPU text presentation (optional Part 1 FG profile if binary size needs it) |
| **Genesis** (68000 7.6 MHz) | 64 KB | Skeleton + linker script (`genesis.ld`: 2 MB ROM XIP for `.text`/`.rodata`/`.romdata`, 64 KB RAM for `.data`/`.bss`/stack/heap) | Stretch target. Needs **representation change**, not flags alone — §5.4. Do **after** Part 4 IR + match-local IDs + trace fuzzer |

### 5.2 Rust-on-Saturn re-test: REMOVED (do not re-propose)

**Owner decision, 2026-12-24:** Rust on Saturn was **already tested and it did not
go well**. Do **not** schedule another Rust-on-Saturn spike — including a pruned
`cdylib` compiled to `wasm32` and run through `wasm2c` with `sh-elf-gcc -Os` (the
former "SP-0" proposal that lived here). The earlier measurement of a 6.28 MB
unpruned Saturn `wasm2c` image (and the ~991 KB SH-2 program area) already steered
Saturn to native C; the live experience testing Rust on Saturn settled it.
Saturn's forward path is **native C** (§5.3). Other non-C routes
(`rustc_codegen_gcc`, `mrustc`) are likewise not planned spikes; Dreamcast simply
keeps its existing, working Rust `wasm2c` build.

### 5.3 Saturn path to a standalone C product (no exotic cartridge required)

1. Measure the current native C build's `.bss`, code size and free work RAM in Ymir
   with the link map. Only **if** RAM or bot-loop overhead requires it, apply
   Part 1 debug/display feature flags (`RB_FEAT_HEADLESS` / `RB_FEAT_DESC_TEXT=0`
   once FG-1/FG-3 exist — Part 1 is deprioritized, not a Saturn prerequisite).
   English descriptions are needed only if the UI renders engine strings;
   otherwise draw UI from `kind`/`target`/`card_no`.
2. **Remove the 4 MB DRAM cartridge requirement by streaming from CD-ROM.**
   Card + ability string blobs total ~1.6 MB (`cards.bin` 728 998 B +
   `abilities_strings.bin` 857 966 B in `LOWRAM_PROFILE.md` §2), which fits easily
   on a Saturn CD (~650 MB). Work-RAM can't hold all decoded abilities at once, so:
   - Pre-bake a **card index table `(card_no -> sector/offset, length)`** in ROM
     (2 MB cart/ROM space or CD) and stream/read card records on demand through a
     **fixed-size RAM cache** (e.g. 64–128 card slots, LRU, sector-aligned buffer
     allocated from Jo Engine's work-RAM heap).
   - At match start, preload both decks' cards; on a cache miss during an effect
     that references an out-of-deck card by `card_no`, fetch from CD synchronously
     (between turns/frames — never mid-frame during animation if avoidable).
   - Keep ability bytecode reading direct from ROM/CD buffer (or compact IR from
     Part 4) instead of heap-decoding all 1 142 abilities at boot. Verify Jo Engine
     filesystem read APIs (`jo_read` / sector seeks) and real seek latency in Ymir.
   - This turns Saturn from "needs a rare 32 Mbit DRAM flash cart" into **runs from
     a normal CD / single binary with stock 2 MB RAM**.
3. **Japanese text without ROM explosion:** today VDP2 font is ASCII so Japanese
   names render `?`. Options: (a) Saturn BIOS SJIS font via hardware BIOS calls
   (zero ROM font cost, SJIS lookup table ~a few KB in ROM), or (b) a 16x16 bitmap
   font subset containing **only the unique characters used in card names and
   choice strings** (a few thousand glyphs x 32 B = ~100–200 KB in ROM/CD, tiny).
   Wire language toggle to `RB_FEAT_DESC_JA` / `RB_FEAT_DESC_EN` flags.
4. **AI speed on 28 MHz SH-2:** profile `rb_match_ai_step`/`rb_match_choose` under
   Ymir (count instructions or time slices per decision), remove unconditional
   `snprintf`/`getenv` overhead via FG-1/FG-2, replace `strcmp` dispatch on hot
   paths with enums (Part 4), and cache per-turn candidate evaluations. Keep the
   200-steps-per-frame budget cap as a UI responsiveness guard.

### 5.4 Genesis 64 KB path (representation change, in order)

Why dieting can't work: 64 KB total must hold match state, engine statics+heap,
platform libc/VDP/pad code data, and stack (budget from `ENGINE_STRATEGY.md` §8.5:
match state <= 8 KB, statics+heap <= 8 KB, platform <= 32 KB, stack <= 8 KB, headroom
>= 8 KB). Irreducible match state estimated from rules is only ~1.5–2 KB; C spends
~48.8 KB in `GameState` + ~180 KB live heap because of design, not rules.

Prerequisites before starting Genesis surgery: **OR-2/OR-3 trace fuzzer running**
and **Part 4 numeric-ordinal IR** (or at least Zone + typed op structs for a subset).

1. **Match-local instance IDs (`uint8_t`, 0..143) instead of global card IDs**
   everywhere in per-match arrays and statics: a match holds at most 2 x (60 main +
   12 energy) = **144 card instances** (plus a bounded reserve for effect-created
   copies if any — measure max instances created per match in soak before setting
   the hard bound, or reserve e.g. 192–224 with a guard). Collapse
   `cards_activated_this_turn`, moved/appeared sets (18-bit/24-bit bitsets or 144-byte
   arrays), `s_score_current`, `g_card_alias_plus_one` lookups, and modifier per-card
   indexing to match-local IDs. Global `card_no` strings/IDs stay in ROM only for
   initial deck load and external display.
2. **ROM-resident typed IR read in place (zero ability decode heap):** compiled
   abilities stored as packed const records in ROM with numeric opcodes and inline
   operands; handlers interpret directly from ROM pointers instead of building
   `AbilityEffect child[64]` trees (`AbilityEffect` is 964 B on 32-bit!). If a
   pointer-free node layout is used (child index `uint8_t` into ROM table instead
   of 64 pointer fields = 256 B of pointers per node!), node size drops by an order
   of magnitude. This is the Genesis critical path — do not try to keep
   `child[64]` heap trees on a 64 KB machine.
3. **`RB_PROFILE_TINY` feature set:** `RB_TINY_STATE` rule log 0, `RB_MODS_TRACE_CAP=0`
   (check trace readers first — audit noted `live.c` heart tally and score-source
   test read the trace ring! Gate those two readers or compute tally directly from
   stage pool before setting `RB_MODS_TRACE_CAP=0`; if live tally depends on trace,
   keep a tiny numeric ring with no text), `RB_FEAT_DESC_TEXT=0`, `RB_FEAT_STDIO=0`,
   `RB_FEAT_DEBUG_TRACE=0`, `RbRulesState` inline in `GameState` (no static pool),
   one live snapshot pair rather than unbounded history (after snapshot reader audit).
4. **Platform `.bss` and stack budget:** `genesis_lib.o` was ~49 KB `.bss` on Dec 22
   (later shrinks not re-measured) against a <=32 KB platform budget — audit its
   font/VDP shadow/heap buffers. Stack: measure true stack high-water via stack
   painting in an emulator (e.g. BlastEm / Exodus / Gens KMod) before budgeting 8 KB
   — `choice.c` and recursive effect-tree walkers plus `RB_SMALL_STACK` static 16 KB
   buffer need explicit stack accounting on a machine with no memory protection.
5. **Whole-image proof:** link with `m68k-elf-gcc` (`genesis.ld`) under `-Os` and
   verify `.data + .bss + heap_watermark + stack_watermark <= 65 536 B` while playing
   a scripted full match in an emulator against trace-replay checkpoints.

### 5.5 Shared console shell & next console target research (2026-12-24)

**Modular console shell (`include/console_shell.h` + `src/game/console_shell.c`):**
Both Saturn and Dreamcast now share one platform-neutral UI/match-loop driver
(`RbConsolePlatform` vtable: ~150–250 lines of hardware glue per console for
display, pad polling, millisecond clock, deck table, and optional backup-RAM/VMU
hooks). New console ports automatically inherit PVP, VS AI, SOAK, paginated
menus, 400 ms / 80 ms D-pad auto-repeat, UTF-8/ASCII text fitting, and stall
recovery.

**Saturn lessons that shape the next target:**
- `rb_load_mem()` (contiguous NUL-terminated string arenas) replaces
  `RB_ROM_STRINGS` on raw `.bin` files — `ABSTR.BIN` has 0 NUL bytes, which
  previously caused `pair_source_fingerprint()` to hash ~1.7 GB on Turn 1 Active.
- O(1) card-to-ability table (~9 KB) + 985-byte lazy `RB_ABFLAG_*` bitmask +
  eliminating double `rb_match_options()` in `rb_match_ai_step()` cut host soak
  step time **4×–7×** (`0.68 -> 0.07–0.17 ms/step`).
- Two remaining Saturn pain points to fix in shared engine code: (1) adding
  `rb_game_destroy()` so SOAK stops retaining ~87 KB/match (~1.6 MB peak), and
  (2) stripping unused URL/display fields + pre-baking the card-ability table so
  initial CD load is much faster.

**Next console target evaluation (C engine + `console_shell`):**

| Priority | Console | CPU / RAM / Media | Why it fits (or doesn't) | Toolchain & Emulator | Est. Effort |
|---|---|---|---|---|---|
| **#1** | **Nintendo 64 (N64)** | 93.75 MHz MIPS R4300i (64-bit), **4 MB RAM** (8 MB Expansion Pak), **64 MB cart ROM** | **Best overall next console.** No stable Rust N64 target, so C is genuinely required. 3.3× faster CPU than Saturn with native 64-bit multiply (instant FNV-1a), 4–8 MB RAM fits the full engine + blobs cleanly, and cart ROM DMA (~5–20 MB/s) gives near-instant boot compared to 2× CD-ROM. `console_shell.c` drops straight into a ~150-line libdragon driver. | **libdragon** (`mips64-elf-gcc`, Docker/MSYS2) + **ares / RMG** | 1–2 days |
| **#2 (tie)** | **GameCube / Wii** | 486 / 729 MHz PowerPC, **24 / 88 MB RAM**, disc / SD | **Fastest bring-up on this machine.** `C:\devkitPro` is already installed (`devkitPPC` + `libogc` gives console, pad, and DVD/SD out of the box), huge RAM/CPU headroom, no Rust `ppc32` std target. | **devkitPPC** + `libogc` + **Dolphin** | ~1 day |
| **#2 (tie)** | **PlayStation 2 (PS2)** | 294 MHz MIPS R5900, **32 MB RAM**, DVD/ISO | Huge RAM/CPU headroom, no Rust target, `console_shell.c` drops straight in. | **ps2dev / ps2sdk** (Docker) + **PCSX2** | 1–2 days |
| **#3** | **PlayStation 1 (PS1)** | 33.9 MHz MIPS R3000A, **2 MB RAM** (no expansion cart), CD-ROM | **Best 2 MB-class target.** Directly shares the CD-streaming + `rb_game_destroy()` work needed to drop Saturn's 4 MB DRAM cart requirement (§5.3). Do right after Saturn CD streaming lands. | **PSn00bSDK** + **DuckStation** | 3–5 days (after CD streaming) |
| **Finish** | **Atari Jaguar** | 13.3 MHz 68000 + GPU, **2 MB RAM**, 4–6 MB cart ROM | Already links and boots in BigPEmu (`platforms/jaguar/c`, `m68k-elf-gcc` installed); only GPU 1bpp text presentation remains. Good "finish what's started" milestone, but slower CPU and harder video hardware than N64/GC. | `m68k-elf-gcc` (installed) + **BigPEmu** | 2–3 days |

**Recommendation:** Hit **Nintendo 64 (libdragon)** next for the highest retro-console payoff (authentic non-Rust target, fast 64-bit CPU, instant cart loads, fits 4–8 MB RAM with zero streaming hacks), or **GameCube (devkitPPC)** if you want a 1-day proof of `console_shell.c` portability using the existing `C:\devkitPro` install. Pair **PS1 (PSn00bSDK)** with Saturn's §5.3 CD-streaming milestone once `rb_game_destroy()` is in place.

---

## Part 6 — Full conversion considerations (if C eventually replaces Rust)

"Full conversion" = C becomes the only game engine, on modern platforms and legacy
consoles alike. Below is what C has to clear, what does **not** need porting, and the
three possible end states.

### 6.1 Why full C conversion could be attractive (the honest upside)

- **One engine codebase for every target** — no Rust/C drift, no writing each new
  card handler twice. Today C is a *second* implementation; full conversion deletes
  the duplicate by deleting the Rust twin.
- **C reaches modern AND retro compilers natively:** Clang/Emscripten compiles C to
  browser WASM cleanly (no `wasm-bindgen` or `wasm2c` needed), devkitARM compiles C
  for 3DS and GBA and DS (libctru/libtonc/libnds are C SDKs), KOS compiles C for
  Dreamcast, Jo Engine for Saturn, NDK for Android `.so`, desktop gcc/clang for PC.
  That eliminates `wasm2c` (20 MB generated C, 4–5 min builds, 6.28 MB Saturn binary)
  and Rust cross-backend experiments (`rustc_codegen_gcc`, `mrustc`) permanently.
- **Toolchain pain disappears:** no `rustc` ICE dumps, no ThinLTO linking 28 binaries
  for a test run, monocrate cargo build pain replaced by one Makefile/CMake library.

### 6.2 Hard blockers in C today before it can be the sole engine

| # | Blocker | Evidence in tree today | Required fix to graduate |
|---|---|---|---|
| B1 | **Per-match state stored in file-statics & tiny side-table pools (not re-entrant, not multi-game safe)** | `cost.c` statics `s_pending_energy_payment`, `s_stage_select_intent`, `s_conditional_choice`, `s_cost_optional_skipped`, `s_cost_deferred_host` (`cost.c:24-100`); `rules.c:127` `rb_rules_states[RB_RULES_STATE_POOL]` **frees & memsets slot 0's state on pool overflow** (`:136-148`); `debug.c` `g_debug_buf[256]`; `g_ident` / ability-cache / pair-index global mutable caches | Move per-game statics into `GameState` (or a `RbContext` owned by `GameState`); keep global card/ability DB **immutable after load** so all threads can read it concurrently without locks. Replace rules side-table pool with a field in `GameState`. Done-when: 8 threads run 8 independent `GameState` matches to completion concurrently under ThreadSanitizer with zero races, and interleaved execution matches single-run traces bit-for-bit |
| B2 | **No `GameState` destructor & allocations bypassing engine allocator (unbounded multi-match leak)** | `RAM_AUDIT` addendum 6: ~180 KB live per match retained on re-init (~87 KB+/match net heap growth); `vm.c` condition decodes and card loaders call libc `malloc` directly outside `rb_malloc`; keepalive trees freed by convention | Arena-owned match lifetime: every match allocation goes through one `RbArena`/allocator interface; `rb_game_free` releases everything (or resets the bump arena on bare-metal targets). Done-when: 1 000 sequential matches + 1 000 concurrent matches in a server process hold flat RSS after warmup |
| B3 | **Memory-unsafe continuation & UB debt** | `move_missing.c` uninitialised read (active), `look.c` `resume_eff` 61 manual references with stack-escape history, sentinel `-1`/`-2`/`0` `Option` collisions, past dangling-effect crashes (`draw_flat`, `yell`) | Land Part 3 P3.0/P3.2 before consolidating. Run full trace-replay fuzzing and self-play arena under **ASan + UBSan** (and TSan for B1) in CI on a Linux runner — sanitizer checks do not depend on C test verdict plumbing |
| B4 | **Stringly-typed IR & string control flow** | C `Condition` key/value bag; 2 461 `strcmp`/`strstr` sites; `CHOICE_COST_REPROMPT_TAG` inside English `description`; `extra_k` bag | Part 4 typed IR + FG-3 typed flags. Also needed for speed: on 7.6 MHz 68000 and 28 MHz SH-2 `strcmp` chains in conditions are a real frame-rate cost |
| B5 | **Deep recursion & stack usage unknown on small targets** | Recursive effect/compound resolution, `choice.c` (~9k lines), `RB_SMALL_STACK` 16 KB array moved to static `.bss` | Measure stack high-water on every target via stack watermarking; refactor or bound deep recursion where needed; add `-Wstack-usage=` build warnings on profiles |

### 6.3 Non-engine workstreams for full conversion (and what NOT to port blindly)

1. **Bots / AI — tier by target, don't port `neural` everywhere.**
   - Rust's strength: `v15`/`v18` exact hypergeometric Live-Set solver,
     transposition-deduped Main DAG, CRN rollouts (`MATH_SOLVER_DESIGN.md`,
     `BOT_STRATEGY.md`), and optional `neural` policy MLP (`pair_residual_v2.bin`).
   - **Rust itself disables `neural` on all consoles** (`neural` is host-only).
     Saturn's 28 MHz SH-2 has **no FPU** and Genesis's 68000 has **no FPU** — CRN
     rollouts and solver search at Rust's depth are unrealistic there regardless
     of language. Keep C's existing fast heuristic bot (`match_runner.c`
     `rb_match_ai_step`/`rb_match_choose`) on tiny targets, after FG debug-strip
     and hot-loop optimization (§5.3 item 4).
   - On **desktop / web / mobile / FPU consoles** (PC, Android, web WASM with SIMD,
     3DS/PSP/DC-class), port solver + MLP inference to C if full conversion is
     chosen: exact combinatorial solver uses integer/binomial tables (no GPU
     needed); MLP inference is a small pairwise residual network — quantize weights
     to `int16`/`int8` fixed-point (verify policy KL divergence against float model
     on arena games) or run float on FPU targets, avoiding `matrixmultiply` or
     soft-float. Validate C bot strength head-to-head against Rust's bot in an arena
     (same decks, thousands of games, win-rate confidence interval) — a bot port
     must match *strength*, not bit-identical play.
2. **ML training & the 22 Rust binaries — training stays in Python/PyTorch.**
   - Do **not** port PPO/value training or regret-mining to C. Training runs on GPU
     via Python (`HANDOFF_ML.md`, `requirements-ml.txt`).
   - What C needs if Rust binaries are retired is **3–4 tools (or one `rb_tool`
     multi-command binary)**: (a) `collect` — fast self-play trajectory generator
     callable from Python (`ctypes`/CFFI shared lib or batched subprocess with
     binary/JSONL trajectory output in the existing format); (b) `arena` —
     paired-seat win-rate benchmark + JSONL decision audit (`bot_arena` role);
     (c) `replay` / `parity` — trace replay and state dump (already exist as
     `parity_dump` and match runner, merge them); (d) `bench` — actions/sec and
     profile hook (`sim_bench` role). Archive or port the remaining niche tools
     (`turn_tree`, `regret_miner` data extractors) only when someone needs them.
3. **Web server & multiplayer.**
   - Rust `server` feature = actix-web + tokio: real room registry, multi-room
     concurrent matches, SSE live streaming, chat, player tokens/sessions, i18n,
     QR deck sharing (`QR_DECK_SHARING.md`, `WEB_MULTIPLAYER_ARCHITECTURE.md`).
   - C `src/web_server.c` (987 lines) is a **single hardcoded room `SANDBX`** with
     `api/rooms/list` returning one fixed JSON object, `api/rooms/join` returning
     `success` unconditionally, and polling via `/api/game-state/version`. It is a
     local sandbox server, not a multiplayer server.
   - For pure-C full conversion, two clean options:
     - **C multiplayer server:** use a small embeddable C HTTP/WebSocket/SSE event
       library (e.g. libuv + mongoose or civetweb — do not hand-roll epoll/IOCP
       concurrency on raw Winsock sockets) with one `GameState` per room on a
       serialized room task/thread (so each `GameState` is single-threaded and B1
       is only violated if globals are shared — fix B1 anyway). Port the API routes
       and exact JSON schema that `web_ui` expects, then run the existing
       **`web-ui-tests.yml` Playwright/frontend suite** unchanged against the C
       server. That test suite is the acceptance oracle for a C server — very clean.
     - **Serverless client-side WASM:** compile the C engine with **Emscripten** to
       WASM and run single-player / hotseat / bot matches directly in the browser
       (today Rust `web_ui` already supports wasm32 headless AI-vs-AI via a C ABI
       per `README.md`). For online multiplayer you still need a relay/server
       (or WebRTC via JS signalling in the existing web client). C's WebSocket
       client/server can also be a tiny relay forwarding signed action messages
       between browsers, with **each client simulating or host-authoritative C
       simulation** — verify trust model before replacing host-authoritative Rust
       server.
   - C's `serialize_state` (`web_server.c`) must emit the exact JSON schema `web_ui`
     consumes today (including `card_no`, modifiers display fields, logs/choices
     `web_ui` renders, choice option text). Diff it against Rust server's
     `/api/game-state` response on identical scripted games — another differential
     test that needs no Rust engine internals.
4. **Platform UIs and frontends.**
   - **Browser:** JS/HTML/CSS in `web_ui` is language-neutral — keep it! Compile C to
     Emscripten WASM exporting the same C ABI surface that `web_ui` calls (or expose
     an equivalent `rb_*` JS wrapper replacing `wasm-bindgen` imports). Check every
     `wasm-bindgen` function `web_ui` imports (`platforms/wasm/src/`) and provide C
     equivalents returning JSON or packed binary buffers.
   - **3DS (128 MB):** C is first-class via devkitARM + **libctru** (pure C SDK).
     Port the 3DS rendering/input/menu layer (`platforms/3ds`, see
     `docs/3ds/VISUAL_DESIGN.md`) to C or share a C UI layer across 3DS/DS. Easy on
     RAM once B1–B3 are fixed.
   - **GBA (288 KB RAM):** Rust GBA works via the `agb` crate. Pure C GBA uses
     **devkitARM + libtonc** (C). Card data and ability IR live in **32 MB cartridge
     ROM as `const` tables (XIP from 0x08000000)** — GBA carts map ROM directly into
     CPU address space, so there is no need to copy card data into EWRAM at all
     (mirror Rust's `compact_card_data` philosophy, but C `const` structs in ROM
     make it even simpler). Keep only match state (~47 KB `GameState` today,
     shrinking further with typed IR and smaller `RbChoice`) + small UI caches in
     EWRAM (256 KB) / IWRAM (32 KB, code that benefits from speed). Port the current
     `agb` object/text screens to libtonc tile/OAM backgrounds & sprites and verify
     full flow in mGBA. Note: doing this only pays if you want GBA on C too — GBA
     already works on Rust today, so under End-state C it becomes optional until
     Rust retirement is close.
   - **DS (4 MB) / PSP (32 MB) / Dreamcast (16 MB) / Android:** DS via libnds (C);
     PSP via pspsdk (C) — note Rust PSP never fixed its font rendering bug, so a C
     PSP port would need a clean font blitter anyway; Dreamcast via KallistiOS
     (KOS is C) — replaces DC's slow `wasm2c` build with a native C compile;
     Android via NDK native `.so` (Termux native C compile or JNI wrapper for a
     frontend).
5. **Card data and parser pipeline — already language-neutral, keep it.**
   - `cards/` Python extraction (`ability_extraction/`) and `compile_cards.py`
     already emit shared binary blobs and bytecode that C consumes today. Keep the
     parser in Python; with Part 4's neutral schema, parser changes validate against
     one IR schema and both (or the one remaining C) decoder is generated — no
     hand-porting `card.rs`/`vm.c` changes.
   - Remaining C ports of `Card` helper methods (`card.rs` logic mirrored by hand in
     `card.c`) must be audited against Rust before retiring Rust (e.g. group/series
     mapping, rarity equivalence, heart rules). Once Rust is retired, C's `card.c`
     becomes the reference by definition, so catch divergences *before* retirement.
6. **Localization / text display (`describe.c`, i18n).**
   - Web UI displays English/Japanese card text and ability prompts. C `describe.c`
     + `choice_renderer.c` + Japanese translation tables exist partially (C checks
     canonical prompt templates have Japanese translations per `engine.c:2665`).
     On full conversion, run a prompt-description golden diff (`tools/gen_describe_golden.py`
     exists!) comparing every `Choice` variant's rendered text in Rust vs C for the
     full card corpus — golden-compare all prompts, don't eyeball a few.
7. **Build, distribution and CI retirement order.**
   - Replace monocrate linking with a small C build (`Makefile` exists; add a top-level
     `CMakeLists.txt` or keep Makefile + toolchain files per SDK: devkitARM, KOS,
     Jo Engine, Emscripten, host MinGW/Linux).
   - CI order when retiring Rust: first add C trace-replay + ASan/UBSan + `web-ui-tests`
     against C + platform smoke builds (mGBA, Flycast, Ymir, Citra/hardware where
     available); only after a sustained green window (proposed: 4+ weeks of normal
     development with no unresolved oracle divergence found against archived Rust
     reference runs) remove `engine-tests.yml` and archive Rust `engine/` to a tag/
     branch or read-only subtree. **Never delete the Rust oracle before the trace
     corpus and web UI test suite are proven on C.**

### 6.4 The three end-state architectures (choose at the Part 7 decision gate)

| | **A. Rust spec + C deployment** *(recommended today)* | **B. C core everywhere, host tooling stays Rust/Python** | **C. Pure C sole engine** |
|---|---|---|---|
| What runs where | Rust runs modern targets & is oracle; C runs C-only consoles | C engine linked via C ABI (`cdylib`/FFI) into Rust/Python host for tests, bots, server | C compiled natively + via Emscripten WASM for every target; Python only for card parser & ML training |
| Rust engine retired? | No | Replaced in production, kept as thin FFI wrapper + test driver | Yes, fully |
| Biggest new C work | FG profiles + trace fuzzer + typed IR slices + Genesis IR/ID representation | B1–B5 blockers, `rb_game_free`, stable C ABI for `Choice`/state serialization, C bot policy (or Rust bot drives C core over FFI) | All of B + C solver/MLP inference, C HTTP/SSE server (or serverless WASM model), Emscripten `web_ui` glue, devkitARM/libtonc 3DS/GBA UIs |
| Duplicated rules code | Yes (shrinks via Part 4 shared IR + compiler lowering; bounded by trace fuzzer) | No | No |
| Who checks C correctness | Rust test suite + trace replay vs Rust | **Rust's 6 529 tests run against C core over FFI** (huge advantage: immediate oracle replacement of engine internals) | Trace-replay corpus recorded before retirement + golden prompt/state/JSON suites + `web-ui-tests` |
| Main risk | Ongoing hand-port of new mechanics (mitigated by Part 4 & trace fuzzer) | C memory-unsafe core under all platforms; C statics/thread safety (B1) must be rock solid | Largest upfront rewrite; browser multiplayer and console UIs must be rebuilt/bridged in C |

**Recommendation:** execute **Phases 0–4** below under End-state A — every item is
useful regardless of which end state you pick later (feature gating helps consoles
under all three; trace replay is needed under all three; B1–B3 safety/lifecycle
fixes and Part 4 typed IR are prerequisites for B or C and also cut Genesis RAM and
drift under A). **Do not commit to End-state C** until Phase 4 has measured how much
of handler semantics Part 4 actually shares and trace-replay coverage reaches the
millions-of-transitions scale. Move to End-state C only if B1–B3 are closed and you
explicitly prefer one C codebase over keeping Rust tooling.

---

## Part 7 — Consolidated master work order ("the path to doing everything")

Dependencies, not wall-clock estimates. Each phase lists *done-when*. Items marked
**[deferred by owner]** must not be re-proposed as next steps (see §0.2).

### Phase 0 — Consolidate docs and clean the tree (no behaviour change)
- Done now with this file: `docs/README.md` points here as canonical C-port plan;
  `ENGINE_STRATEGY.md` kept as rationale/worked-example annex with its §8 pointer
  redirected here; `LOWRAM_PROFILE.md`, root `PORT_STATUS.md`, `PARITY_HARNESS_DESIGN.md`
  status headers, RAM audit, design audit, test audit and `TRANSLATION_BRIEF.md`
  cross-linked with stale claims corrected or flagged.
- Remaining: commit the uncommitted C rule-comment diff (+ Saturn README/.gitignore
  changes) as comment-only changes; clear `engine_c_wip/` root `zz*`/`choicemeas_*`/
  `sweep*.out`/`*_now.log` and `src/*.o` clutter (keep or move evidence to `%TEMP%`);
  enforce one git worktree per concurrent agent session.
- Optional one-line CI hygiene whenever touching `parity-tests.yml`: include
  `09_activate`. (No full-sweep CI mandate — deferred by owner.)

### Phase 1 — Burn down the 786 Trace-v2 divergences (grouped by mechanic + canary)
*Primary correctness track — 5 999 traces already generated and replay in ~90 s
(`--skip-cargo --trace-dir <traces>`). Do **not** build the random fuzzer yet:
fix the 786 known failures on targeted tests before hunting for more bugs.*

**Measured bucket breakdown of all 786 `DIVERGED` traces (by FIRST diff line only, from `all_rust_tests_v3\summary.json`):**
- Total unique `(first diff kind, action verb)` buckets: **145**
- Top 10 buckets cover **290/786 (36.9%)**; top 20 cover **443/786 (56.4%)**.
- Rollup by card-game mechanic (first diff only; note sorted-block diffs pair an
  extra `M` line against `PD none` when lengths differ):
  - **Prompts/Resume (`PD`):** 378 traces (48.1%)
  - **Zone/Orientation (`Z`/`ST`/`U`/`O`):** 233 traces (29.6%)
  - **Legality/Cost (`E`, `M cost`, `AR`):** 79 traces (10.1%)
  - **Effect Math (`M blade`/`heart`/`score`):** 47 traces (6.0%)
  - **Phase/Clock (`PH`):** 35 traces (4.5%)
  - **Other (`CHECK`):** 14 traces (1.8%)

**Top actionable buckets + shortest canary (work ONE canary at a time, then re-run the 90 s sweep):**

| Bucket (first diff, action) | Traces | Shortest canary (actions) |
|---|---:|---|
| `Z live vs Z live` after `A pass` | 52 | `live_success_placed_energy_skips_next_active_phase_wwd_pl_sp_bp7_027_l` (2) |
| `Z deck vs Z deck` after `A pass` | 38 | `butterfly_suppresses_only_the_owners_live_start_members` (8) |
| `PH Perform (2nd) vs (1st)` after `A select` | 33 | `yell_proper_all_blade_blocks_via_live` (10) |
| `PD SelectAutoAbility vs SelectCard` after `A play` | 29 | `kanan_bp7_both_debut_abilities_in_queue_from_start` (1) |
| `E vs E` after `A play` | 28 | `q326_waited_kotori_pays_four_energy` (1) |
| `PD SelectTarget vs none` after `A play` | 27 | `without_the_discount_eleven_energy_is_not_enough` (1) |
| `M blade vs PD none` after `A play` | 23 | `q340_hand_at_or_below_five_discards_nothing` (1) |
| `PD none vs M heart` after `A pass` | 20 | `q292_live_start_resolved_but_did_nothing_still_arms_watcher` (8) |
| `Z hand vs Z hand` after `A select` | 20 | `issue2_kanan_discard_2_gain_2_exact_aqours_lives` (2) |
| `PD none vs M cost` after `A play` | 20 | `chika_q218_baton_play_of_no_ability_member_is_discounted` (1) |
| `PD none vs SelectCard` after `A select` | 18 | `maki_q256_selects_exact_success_card` (2) |
| `M heart vs PD none` after `A play` | 18 | `mari_debut_bottom_cost_ten_member_grants_hearts` (1) |
| `Z energy vs Z energy` after `A resume`/`A select` | 28 | `ayumu_energy_under_member_triggers_energy_deck_move` (2) |
| `PD SelectCard vs SelectCard` after `A activate` | 15 | `chisato_reveal_creates_choice` (1) |
| `PD SelectAutoAbility vs none` after `A play` | 14 | `baton_touch_does_not_lock_all_full_lanes` (2) |

**Execution order (card-game pipeline order — stop chasing downstream diffs):**
1. **1a. Replayer sanity check (before editing C):** inspect 1 canary per `PD`
   sub-cluster (`PD none`, `SelectAutoAbility`, `SelectTarget`, `SelectCard`) to
   separate `A resume`/`A drain`/`PD` encoding gaps from genuine C bugs.
2. **1b. Clock / Phase & Cost / Playability (fast 1-action canaries first):**
   - `PH Perform (2nd)` vs `(1st)` after `A select` (33 traces).
   - `E vs E` / `M cost` on `A play` (`q326_waited_kotori_pays_four_energy`,
     `chika_q218_baton_play_of_no_ability_member_is_discounted`, `48+` traces).
   - `M heart` / live-start cascade (`live_each_time_victory_road_*`, extra
     `M heart 3906 7 1`).
   Re-run the 90 s sweep after each canary flips `PASS`.
3. **1c. Fix `P3.0` (`move_missing.c` uninitialised read):** cheap prerequisite
   before touching `RbChoice` layout or refactoring `choice.c`.
4. **1d. Prompt / choice / continuation root fix (pulled forward from P3.2):**
   the 378 `PD`-first traces and many of the 151 `ar_mismatch`es map directly
   onto C's lack of typed `Choice` / entry-owned `Selection` + `pending_actions`
   continuation (shadow latches and `queue.actor` guesses). **Do not patch prompt
   symptoms one by one** — land P3.2 items 1–3 here:
   - Named tri-state `Option` enums (replace bare `-1`/`-2`/`0`/`1` magic).
   - Single entry/resolver-owned `Selection` + `pending_actions` continuation.
   - Delete shadow cost latches (`s_cost_parked`, `last_optional_cost_result`)
     and stale `queue.actor` reads in favor of `rb_resolve_master_id`.
   Re-run the 90 s sweep after each slice.
5. **1e. Residual `Z`/`ST`/`U` and `ar_mismatch` burn-down:** re-triage whatever
   remains after steps 1b and 1d (starting with `Z live after A pass`, 52 traces,
   canary `live_success_placed_energy_skips_next_active_phase_wwd_pl_sp_bp7_027_l`).
   Persist minimized failing traces as a permanent `trace_replay.exe` corpus.
6. **1f. Widen Trace-v2 coverage** (turns `PARTIAL` into `PASS`/`DIVERGED`):
   add an `ability_index`-aware `USE_ABILITY` entry point (`activate_idx`) and
   trace `fire_trigger`/`fire_trigger_nth` as `A` ops (`test_fire_trigger_on_card_nth`)
   instead of `SYNC` imports; extend `PD` comparison to offered options list
   identity once type+count matches cleanly.

**Progress log (2026-12-24):**
- 1a/1b done: v4 783 → v5 738 (`1b` batch 1) → v6 711 (post-play
  `recalculate_constants` + `mods_clear_cost_set`, 0 regressions) → v7 697
  (`heart_variant` trace-dumper slot 7 → `HeartColor::All`, cleared 14
  traces, Rust gate 6 529 passed / 0 failed).
- 1d slice landed (play-time cost prompt flow): the C now ports Rust
  `play_time_cost_reduction_hook` (phases.rs:2160-2399) as a real prompt
  flow — `rb_play_time_cost_hook` raises `SelectTarget
  target="play_time_cost_reduction"` (Yes/No or alternative-cost options),
  pauses the play (`ptc_*` on GameState), and `rb_ptc_reenter` re-enters the
  same placement after `rb_ptc_answer_target` / `rb_ptc_answer_select_card`
  (WaitStage payment `SelectCard` with filtered candidates, per-answer
  accumulation). Supports ShuffleWaitroom (PL!N-bp7-011), WaitStage (PB2-012
  / Q350), and named-discard alternative set cost (LL-bp7-001). Cleared 30
  traces → **v8: 667 DIVERGED / 2 654 PASS**, `ar_mismatch` 148 → 60.
  All 19 C suites touching `ptc_active` pass; GameState pin 48 824 → 48 864 B.
- 1e first slices: v9 664 (`rb_advance_phase` RB_PHASE_VICTORY now runs
  `rb_execute_live_victory_determination` unconditionally on pass, matching
  phases.rs:718-726 rather than gating on `live_victory_pending`, 3 traces) →
  **v10 625** (`evict_non_live_from_live_slot` ported as an UNGATED helper
  called for BOTH seats at LiveCardSetSecond→FirstPerformance, phases.rs:
  670-680, Q213; `check_timing`'s face_up gate stays for its own path. Cleared
  39 traces incl. `dia_sd1_optional_draw_pay_then_deck_top` and
  `tie_at_two_successes_blocks_third_placement`). 0 regressions v8→v10.
- 1e/1d queue slices: **v11 615** (`src/turn/phase.c` now stamps
  `RB_PHASE_PERFORMANCE` BEFORE `rb_trigger_live_start(g,0/1)`, matching Rust
  phases.rs:621; this makes `triggers.c` Q72's guard live from the engine path
  so a non-first-attacker with an empty live zone after Q213 eviction skips its
  `ライブ開始時` scan. Cleared 10 traces incl. canary
  `both_seats_live_start_abilities_get_distinctly_stamped_prompts`, 0 reg.) →
  **v12 598** (`rb_count_debut_abilities` in `triggers.c` + `rb_play_member_ex`
  route 2+ debut abilities through `rb_trigger_debut` /
  `rb_process_pending_auto_abilities` instead of inline execution, raising
  Rule 9.5.3.2's `SelectAutoAbility` ordering prompt; `s_ability_controller_pl`
  in `state.c` prefers `activating_card`'s owner over a stale queue entry's
  `player_id`. Cleared 17 traces incl. canary
  `kanan_bp7_both_debut_abilities_in_queue_from_start`, 0 reg. Full C suite
  228 PASSED, same 4 pre-existing RED suites). 0 regressions v8→v12.
- Perf + console slice (**v13**): 1-byte lazy `RB_ABFLAG_*` ability property
  bitmask + O(1) card-template→ability-pair table (`card.c`, `modifiers.c`,
  `util.c`, `game_setup.c`, `game_state_abilities.c`) and `match_execute_row`
  refactor in `match_runner.c` so `rb_match_ai_step` executes its chosen option
  row without re-enumerating `rb_match_options`. Identical parity (2 723 PASS /
  598 DIVERGED, 0 changed rows). Also landed shared console UI shell
  `src/game/console_shell.c` + `include/console_shell.h` + host suite
  `tests/test_console_shell.c` (used by Saturn and Dreamcast drivers; also
  cross-built cleanly for Saturn SH-ELF).
- 1b live-start gate slice (**v14**): `rb_trigger_live_start` in
  `src/turn/triggers.c` dropped the deliberate C-only `cannot_live` early
  return and narrowed `rb_is_trigger_suppressed(..., "live_start")` to skip
  ONLY stage members, matching Rust `trigger_scan.rs:265-340` (live-zone live
  cards such as Special Color still fire under Butterfly Wing). Cleared
  `q195_existing_modifier_stacks_on_set_value` and both
  `special_color_*_in_one_live` / `special_color_no_score_*` canaries, plus
  `blade_set_then_additive_stacks_through_real_cards` moved DIVERGED → PARTIAL
  with `diffs = []` and 8/8 actions ok. → **v14: 594 DIVERGED / 2 726 PASS /
  914 PARTIAL**, `actions_ok = 26 397`, 0 regressions v8→v14. Report:
  `...\rb_trace_parity\v14b_ls_gates\report.md`. Updated
  `test_parity_q68_cannot_live.c` sections 3–4 to pin the Rust contract (scan
  fires; `cannot_live` enforced at the live in `live.c`). Replayer note:
  `--skip-cargo` alone does NOT rebuild C — pass `--build-c`.
- Trace-v2 canonical-state slice (**v15**): added `Z <seat> energy_deck <cards>`
  and sorted `DA <rust_id> <turns>` (delayed cannot-active counters) to the
  canonical state on BOTH sides — `engine/tests/helpers/trace.rs::canonical_lines`
  (+ energy_deck in the modifier id scan) and `engine_c_wip/tools/trace_replay.c`
  (`zone_bag` knows `energy_deck`; `load_block` pass 2 imports `DA` via
  `rb_mods_add_delayed_cannot_active`; `dump_live_lines` widened to 7 zones and
  dumps `DA` via `rb_mods_delayed_get`). Trace-v2 `S` blocks previously never
  serialized `energy_deck`, so SYNC-dropped energy placements (e.g.
  `seat2_rin_places_active_energy_for_seat2_not_seat1`) and untraced setup
  delayed-active state (e.g. `live_success_placed_energy_skips_next_active_phase_wwd_pl_sp_bp7_027_l`)
  were lost in the C replay. → **v15: 529 DIVERGED / 2 790 PASS / 915 PARTIAL**,
  `sync_bad = 0`, 66 DIVERGED→PASS (energy-placement, `energy_deck`,
  `energy_watch`, `q239` and `q261` clusters), 0 content regressions; the 2
  PASS→DIVERGED flips are entropy-seeded shuffle order (the deterministic-trace
  slice v17 removes that noise; see the v17 entry below). Report:
  `...\rb_trace_parity\v15_sync_state\report.md`.
- Baton-play auto-queue parity slice (**v16**):
  - `engine.c` `rb_play_member_ex`: on a baton play, pre-queue this seat's
    movement-triggered 自動 abilities (`rb_queue_trigger_abilities(g, pl,
    "自動")`, undrained) BEFORE the debut, mirroring Rust `phases.rs:2047-2121`
    (`trigger_auto_abilities_for_player` → `trigger_debut_abilities` → rescan →
    `process_pending_auto_abilities`). When `ndebut + pre_autos >= 2` the play
    goes through the real queue (`rb_trigger_debut` + rescan +
    `rb_process_pending_auto_abilities` + `rb_drain_ability_queue`) so the
    Rule 9.5.3.2 `SelectAutoAbility` ordering prompt is raised; single-entry
    plays keep the inline debut path (whose post-debut `rb_fire_auto` drains
    the pre-queued autos).
  - `game_state_abilities.c` `queue_zone_abilities`: the stale-discard guard
    (`trigger_event.location == "discard"` + card not in waitroom → skip stage
    card) no longer applies to `movement == "baton_touch"` conditions. Rust's
    `evaluate_baton_touch_condition` has no such check (the legacy Rust polling
    scanner that did was removed, `trigger.rs:480-483`), so the guard dropped
    every displaced member's `バトンタッチ` watcher (e.g. `PL!SP-bp7-001-R`
    ab#1, `PL!HS-sd1-001-SD` ab#0) at enqueue time.
  - `move.c`: `cmf_is_self_target` now mirrors Rust `effect.is_self_target()`
    (`self_target == true && under_self != true`, `effect.rs:1638-1654`), and
    `rb_move_take_cards_from_standard_zone` dropped the C-only
    "only pin when the activating card is in the source zone" fallback —
    Rust `selection.rs:196-198` → `util/selection.rs:96-100` always retains
    only candidates equal to `activating_card` when both are present, so an
    absent activating card yields an EMPTY candidate list (Skip). Fixed the
    regression `baton_displaced_self_as_arriver_not_displaced` (arriving
    kanon's own baton-touch self-target move grabbed the displaced filler).
  - `move.c` `rb_move_resolve_from_those_cards`: the inline debut path creates
    no queue entry, so `rb_entry_trigger_moved_cards` was empty and
    `those_cards` fell through to the discard pile. For the inline debut
    (`play_depth > 0`, no current entry) the pool now reads the live
    `recently_moved` batch the inline loop took before the debut — Rust's
    `trigger_debut_abilities` passes `recently_moved_cards()` as the entry's
    `trigger_moved_cards` (`trigger_scan.rs:209`). Fixed hazuki
    `PL!SP-pb2-005` ab#0 (`play_baton_touch` → `those_cards` → `under_member`).
  Result: PASS 2 790 → **2 808**, DIVERGED 529 → **511**, PARTIAL 915,
  SETUP_ONLY 1 765, `sync_bad = 0`, `actions_ok = 25 832`,
  `actions_fail = 976`, `ar_mismatch = 58`; 18 DIVERGED→PASS (baton_touch,
  hanaho/hanabiko, leaves_stage, q356 kosuzu, miyamiya clusters), 0
  regressions vs v15 (the two intermediate hazuki PASS→DIVERGED flips of the
  self_target pin change were fixed by the `those_cards` snapshot slice before
  commit). Full C gate sweep: **229 PASSED, same 4 pre-existing RED suites**
  (`parity_integration`, `parity_integration_extra`, `parity_jidou_watch`,
  `parity_wave1b`). Report:
  `...\rb_trace_parity\v16c_those_snapshot\report.md`.
- Deterministic trace corpus slice (**v17**, Rust test-helper only, no engine
  semantics changed; Rust gate re-run: 6 529 passed / 0 failed):
  - `engine/tests/helpers/mod.rs` `TestGame::new`: when `RABUKA_TRACE_DIR` is
    set, seed Rust's per-thread shuffle stream to `0x5EED_2026`
    (`rabuka_engine::rng::seed`). Production play stays entropy-seeded
    (`rng.rs` C6); tests that seed the RNG themselves still override it.
  - `engine/tests/helpers/trace.rs` `Trace::flush`: process-wide `Mutex` +
    single `write_all` so TestGames created on unnamed worker threads
    (`corpus_smoke_test`'s per-card pool, `game_link_tests`' scoped threads)
    stop interleaving mid-block in the shared `unknown.trace`.
  - Verification: two independent full `cargo test --tests` regenerations →
    5 998 / 5 999 trace files byte-identical; `unknown.trace` differs only in
    cross-worker block order (identical 30 060-block multiset; replaying both
    copies gave identical metrics). Replay of the deterministic corpus:
    PASS 2 808 / DIVERGED 511 / PARTIAL 915 / SETUP_ONLY 1 765,
    `actions_ok = 25 842`, `actions_fail = 966`, `ar_mismatch = 58`,
    `sync_bad = 0`, `resyncs = 2 510`. Net 0 status flips vs v16:
    `failed_live_still_resolves_yell_draw_icons` DIVERGED→PASS (old entropy
    flip) and `score_icon_revealed_by_yell_adds_to_cheer_and_score`
    PASS→DIVERGED — now a deterministic, reproducible C divergence (yell
    reveal/deck-order path) that the old shuffle hid. Traces:
    `...\rb_trace_parity\traces_det_a`; report:
    `...\rb_trace_parity\v17_det_traces\report.md`.
- Remaining after 1d/1e/v15/v16/v17: `PD SelectAutoAbility` on non-play triggers
  (auto / live-start / each_time watchers), `Z deck` / `M blade` diffs in
  full-round walkthroughs, P3.2 items 1–3, 1f coverage widening.

- Done when: `DIVERGED` (on Rust-passing traces) is driven to near-zero (or
  explicitly triaged to zero unexplained engine diffs), `ar_mismatch = 0`, and
  minimized regressions are committed to the standalone `trace_replay.exe`
  corpus. No test-harness meta-gate work required (deferred by owner).

### Phase 2 — Random full-game fuzz oracle (OR-1…OR-4) & remaining C safety/ownership
*Run OR-2…OR-4 only after Phase 1 drives Trace-v2 `DIVERGED` down, so the
fuzzer hunts emergent multi-turn bugs instead of rediscovering the 786 known ones.*
- **Complementary random full-game oracle (OR-1…OR-4, §2.3):**
  **OR-1** (whitelist v3 prompt identity/orientation/standby) -> **OR-2** (Rust
  seeded random game trace generator from real decks) -> **OR-3** (C replay + diff
  + delta minimization) -> **OR-4** (long-running batches to ≥100k verified
  transitions with no unresolved divergences; keep minimized regressions).
- **Remaining P3.2 memory/lifecycle/safety items** (items 1–3 moved to Phase 1d):
  `look.c` `resume_eff` ownership cleanup (with alias probe + trace replay)
  -> `rb_game_free` / arena allocation unifying libc `malloc` callers (B2) and moving
  `cost.c` file-statics into `GameState` (B1) -> rules state inline in `GameState`
  for single-match profiles (§1.5 rule 6) + stack high-water measurement (B5)
  -> ASan/UBSan clean on trace corpus (B3).
- **P3.1 (demoted):** re-census only still-relevant `BLOCKED-ON` / dead-field
  notes (`cheer_revealed_cards`, `revealed_cost_cards`, `rb_mods_*` clear hooks)
  that Trace-v2 does not already exercise; close stale comments.
- Done when: OR random full-game batches reach ≥100k verified transitions with
  zero unresolved divergences; `GameState` re-init in a loop holds heap flat;
  thread/interleave test for two independent `GameState`s shows no cross-talk;
  ASan/UBSan clean on the trace corpus.

### Phase 3 — Shared typed IR, ROM-resident data, and Genesis decision (Part 4)
- Order: schema file + validator -> `Zone` enum slice -> typed prohibitions (both
  engines) -> `Unit`/`HeartSource`/`Op` enums -> condition families incrementally
  behind trace replay -> numeric/ordinal wire format + C typed decoder replacing
  `vm.c` string bag -> ROM-resident packed ability records read in place on console
  profiles. Do a flag-combination census before deciding how much primitive
  lowering to invest in.
- **No SP-0 / Rust-on-Saturn re-test** (§5.2: Rust on Saturn was already tested and
  went badly — permanently removed). Saturn and Jaguar proceed on native C.
- **Decision Gate G1 (end of Phase 3):** review (a) C-vs-Rust divergence rate on trace
  fuzzing, (b) how much `vm.c`/handler duplication Part 4 actually removed, (c)
  Genesis link-map projection with ordinal IR. Choose explicitly between staying
  **End-state A** (Rust spec + C consoles), **End-state B** (C core over FFI), or
  committing to **End-state C** (pure C conversion — Part 6). Until G1, do not
  delete or fork off Rust engine development.

### Phase 4 — Debug & display feature gating for low-RAM targets (Part 1 — DEPRIORITIZED / on-demand)
*Only pull this forward if a specific low-RAM target demands smaller binaries,
faster debug loops, or lower RAM than the default C build already achieves.*
- Order (when taken up): P3.0 (already done in Phase 2) then **FG-1 -> FG-2 ->
  FG-3 -> FG-4 -> FG-5**; `FG-6` (`compact_cards`) only behind Trace-v2 parity.
- Done when: `rb_features.h` + named presets (`HOST`, `TIGHT`, `HEADLESS`, `EMBEDDED`)
  exist with host defaults byte-identical; `HEADLESS` link has zero `getenv`/`fprintf`
  undefined references; `CHOICE_COST_REPROMPT_TAG` `strstr` replaced by typed state;
  `EMBEDDED` builds with descriptions gated; real **m68k-elf-gcc** and **sh-elf-gcc**
  link maps + host heap meter numbers for each profile are recorded.

### Phase 5 — Console products that run on C today/next (Parts 5.3–5.4)
- **Saturn (native C — no Rust re-test):** use current C build (plus optional Part 1
  flags only if link map/work-RAM requires); measure link map and stack watermark;
  wire **CD-ROM streaming card cache** to drop the 4 MB DRAM cart requirement
  (§5.3 step 2); add Japanese text (BIOS SJIS or subset bitmap font); optimize bot
  speed; add audio if desired. Verify unattended full-match completion in Ymir via
  `SATURN_AUTOPLAY=1` backup-RAM trace and manual play against Rust trace.
- **Jaguar:** build native C + `g_pair_index` in ROM; measure m68k link map (C
  `GameState` is ~47 KB); apply Part 1 flags only if needed; finish **GPU text
  presentation** (the standing Jaguar blocker); verify playable match in a Jaguar
  emulator.
- **Dreamcast:** keep existing Rust `wasm2c` build (already playable); only switch to
  native C if End-state B/C is chosen at G1 or `wasm2c` becomes a maintenance burden.
- **Genesis:** only after Phase 3 IR + match-local IDs (Part 5.4 steps 1–5). Do not
  start constant-diets on `GameState` chasing 64 KB before match-local IDs and
  ROM-resident IR land.

### Phase 6 — Conditional full-conversion execution (only after G1 chooses B or C)
- **If End-state B (C core + Rust/Python host shell):**
  1. Close B1 (zero mutable globals per game; TSan-clean), B2 (`rb_game_free`/arena,
     1 000-match flat RSS), B3 (ASan/UBSan clean on full trace corpus).
  2. Define opaque-handle C ABI (`rb_game_create/deck/step/get_state_json` or binary
     state snapshot + `rb_choice_view`) — no struct-layout pointers exposed across
     DLL boundary so Rust and C can change layout independently.
  3. Bridge Rust's `TestGame` and Rust bot/server to drive C over FFI behind a
     feature flag in a worktree; run Rust's full `cargo test --tests` suite live
     against C (superseding Trace-v2 replay once the C core replaces Rust).
  4. Port solver + MLP inference to C (fixed-point/int16 MLP validated by arena win
     rate against Rust bot) or keep Rust bot driving C core (acceptable under B).
  5. Cut modern targets (PC/web/Android/3DS/GBA/DC) over one by one, each gated by
     its platform test/frontend suite and emulator boot-to-winner verification.
- **If End-state C (pure C everywhere):**
  Everything in End-state B except keeping Rust tools, plus:
  1. Port solver + MLP inference to C (fixed-point ML, arena-verified strength) on
     FPU/modern targets; keep fast heuristic bot on non-FPU consoles.
  2. Build the **`rb_tool` CLI** (`collect`, `arena`, `replay`/`parity`, `bench`)
     for Python/PyTorch training data generation and evaluation; verify
     `HANDOFF_ML.md` data pipeline consumes `collect` output without schema breaks.
  3. Build C web backend (libuv/mongoose rooms + SSE/WebSocket + chat + exact
     `web_ui` JSON schema, `serialize_state` diffed against Rust on identical
     traces) and pass **`web-ui-tests.yml` unchanged**; and/or Emscripten C WASM
     module replacing `platforms/wasm` in `web_ui` with matching JS exports.
  4. Build C platform UIs for any modern target being converted (3DS via devkitARM/
     libctru, GBA via devkitARM/libtonc with ROM-resident `const` card/IR tables in
     EWRAM-limited RAM, DS via libnds, PSP via pspsdk with working font renderer,
     native C DC via KOS) and verify boot-to-winner in emulators on each.
  5. Run `tools/gen_describe_golden.py` full-corpus prompt golden diff between C and
     archived Rust before retirement so prompt strings/i18n don't regress silently.
  6. Only after sustained green C CI (trace corpus + ASan/UBSan/TSan + web UI tests +
     emulator smokes) and ≥1 000 000 diffed trace transitions, retire Rust test/CI
     workflows and archive `engine/` with a tagged reference commit.

---

## Appendix — Document roles after consolidation (one plan, separate evidence)

Do not delete dated audits or measurement logs — they are the only record of why
sizes, bounds and guards were chosen. Their roles are now:

| File | Role now |
|---|---|
| **`docs/C_PORT_MASTER_PLAN.md`** | **The single canonical path / ordered work list** (this file) |
| `docs/README.md` | Documentation index; links here for C direction and full conversion |
| `docs/ENGINE_STRATEGY.md` | Rationale + IR worked examples annex (§6.9–§6.11 worked card example, §1–§6 reasoning, §8 progress log). Its old "§8 is the work order" role is superseded by this file |
| `docs/PARITY_HARNESS_DESIGN.md` | Protocol/JSON/CLI contract specification for `parity_dump` and trace formats (status header updated to current state) |
| `engine_c_wip/PORT_STATUS.md` | Chronological C port journal (append at bottom; newest entry points to this plan). Never use its older "still open" lines without checking git log |
| `PORT_STATUS.md` (root) | Redirect stub to the journal and this plan |
| `engine_c_wip/LOWRAM_PROFILE.md` | Historical low-RAM census & knob reference (header banner links here; `RB_TINY_STATE` TODO / PS1 / CD-i stale claims annotated) |
| `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md` | RAM measurement log + addenda (m68k toolchain stale note corrected in addendum 6; append new profile link-map addenda here and summarize numbers in this plan) |
| `engine_c_wip/DESIGN_AUDIT.md` | Complexity audit + J1–J4 judge verdicts (source of Part 3 P3.2 ordering and the "no tagged union" rule) |
| `engine_c_wip/docs/C_TEST_CORPUS_AUDIT_2026-12-23.md` | Test-quality audit — kept as the record of **known limitations of the C sweep**; its harness/verdict/`EXPECTED_GAP` remediation items are **deferred per owner decision** (§0.2) |
| `engine_c_wip/TESTING.md` | How to run the C tiers, cache layout and lock rules (operational reference, unchanged) |
| `engine_c_wip/tools/TRANSLATION_BRIEF.md` | Agent brief for transliteration fixes (points here first for priorities) |
| `research/RAM_REDUCTION_TECHNIQUES.md` | General RAM measurement/reduction methodology checklist (use with Part 1 link-map rules) |
| `HANDOFF_ML.md`, `docs/MATH_SOLVER_DESIGN.md`, `docs/WEB_MULTIPLAYER_ARCHITECTURE.md`, `engine/PORTS.md` | Domain specs for ML/bots, web multiplayer and Rust target portability referenced by Part 6 |
