# Next Work Handoff — active path forward (biggest targets first)

**This is the single active work order.** It ranks targets by how much real
behavior or RAM they unlock, not chronologically. Supporting canonical docs:

- [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) — canonical C-engine translation-spine refactors (Phase 1, R0–R7) & deferred RAM/GBA compression blueprint (Phase 2)
- [TRACE_V2_RECOMPUTE_AND_PRUNING.md](TRACE_V2_RECOMPUTE_AND_PRUNING.md) — Trace-v2 oracle contract, burn-down ledger, §7 semantic analysis
- [FINDINGS.md](FINDINGS.md) — Rust defect ledger; `COMPLAINTS.md` — C/architecture complaint ledger (`C388`–`C392` are the current structural findings)
- [README.md](README.md) — full doc index (`docs/archive/` holds superseded history)

---

## Measured state (2026-12-27, after R0–R7a translation-spine refactors)

| Gate | Result |
|---|---|
| Rust oracle | `6,532 passed, 0 failed` (`CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`) |
| Host C sweep | `60 PASSED, 0 RED` (62 C-only suites after pruning 173 redundant Rust ports; `bash tools/run_all_parallel.sh 4`) |
| Trace-v2 breadcrumb corpus (`traces_20261226_abil`, AST-only default) | `4,662 PASS / 332 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`, `actions_ok=29,563`, `actions_fail=570`, `resyncs=1,363`, `CRASH 0` |
| `sizeof(GameState)` | `52,488 B` measured vs `131,072 B` soft ceiling (`make regen-check` PASSED) |
| Amiga ELF | `.text + .rodata` 642,472 B; `.bss` 86,296 B (Phase 2 RAM compression deferred until parity green) |
| Genesis ROM | `platforms/genesis/output/rabuka_genesis.bin` 4,194,304 B, checksum `0x0C12`, stack `max=968 B / budget=1024 B` |

---

## Ranked targets (start at T0, do not jump ahead)

### T0 — Verify the console AST executor on the full Trace-v2 corpus (`C388`, H) — DONE

**Result (2026-12-26):** `run_rust_trace_parity.py --no-flat-isa` builds an
isolated `-DRB_NO_FLAT_ISA` copy (`nm -u` confirms zero `rb_flat_isa_run`
references in `game_state_abilities.o`) and replays all 5,999 traces.
**Exact metric-for-metric and per-trace status identity with the host profile:**
`4,619 PASS / 375 DIVERGED / 411 PARTIAL / 594 SETUP_ONLY`, `CRASH 0`,
`actions_ok=29505`, `actions_fail=628`, `ar_mismatch=26`, `resyncs=1421`,
`blocked_steps=788`, `checks_ok=107`, `checks_fail=17`; 0 per-trace status
differences. Run: `C:/Users/trios/AppData/Local/Temp/rb_trace_parity/run_no_flat_isa_20261226`
(`summary.json`, `semantic_report.md`). The 138 lowered abilities therefore
produce identical state to the AST executor; the console dispatch mix is now
verified. Next: add `--no-flat-isa` to CI alongside T3.

**Why first:** This was the largest blind spot in the entire parity claim. Host
builds try `rb_flat_isa_run()` first (`src/core/game_state_abilities.c:4609-4622`)
and fall through to `rb_execute_effect_ex()` only on failure. Console builds
(Amiga/CD-i `CDI_DISC_DATA`, Genesis `RB_ROM_STRINGS`, Dreamcast
`RB_NO_FLAT_ISA`) compile that branch to `if (0)` — **every ability runs the AST
engine**. `cards/compile_flat_isa.py --why` reports `1143` abilities,
`LOWERED: 138 (12.1%)` (2,908 B opcode ROM), `1,005` sentinels. The 4,619 PASS
number therefore certifies a dispatch mix that no console ships.

**Work:** Add a `--no-flat-isa` mode to `run_rust_trace_parity.py::run_c_build`
that builds the C library with `-DRB_NO_FLAT_ISA` into a separate cache (so the
normal host cache is untouched), then replay the existing corpus
`--skip-cargo --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_20261226_abil`.
Compare PASS/DIVERGED/PARTIAL against the baseline and run
`trace_parity_analysis.py` on the result.

**Exit criteria:** A published `no_flat_isa` summary + semantic report; every
regression vs baseline is either fixed or classified as a pre-existing AST bug
with its card+ability cluster. Do not change C rules in this step unless a
regression is a clear `flat_isa` vs AST divergence.

### T1 — Match-local `uint8_t` card IDs + numeric `RbChoice` (owner-set RAM ladder Task 3)

**Why second:** This is the owner's #3 RAM target and the one that makes Genesis
(64 KB RAM / 4 MB ROM XIP) feasible with all 1,143 abilities. Tasks 1 and 2 are
already done (`rb_game_destroy`, 16 KB LRU / deck-only `cards.bin`).

**Work:** Map the ≤144 match cards to `uint8_t 0..191` via
`uint16_t match_template[192]`, shrink every zone array 4×, retire
`RB_MAX_CARD_IDS 4096` (`include/rabuka.h:220`), and remove
`char description[512]` / `description_en[512]` / `description_ja[512]` from
`RbChoice` (host `RB_CHOICE_DESC_MAX 512`; 128 under EMBEDDED) in favor of
numeric enums + ROM IDs formatted at the UI boundary. `[4096]` static tables
`g_card_alias_plus_one`, `g_ident_n`, `s_str_cache`, `s_opp_cause_fired`,
`s_score_current` are already gone (`5213051f` was the last one).

**Exit criteria:** Amiga `.bss` measurably below 86,296 B, `sizeof(GameState)`
pin updated in `tests/test_harness_self.c`, `bash tools/run_all_parallel.sh 4`
green, Trace-v2 no regressions.

### T2 — Burn down the 375 `DIVERGED` by shared mechanism, target 0

**Why third:** With T0's console profile known, the semantic analyzer's ranked
fix shortlist is the fastest path to real rules parity. **Concentration audit
(2026-12-26, `run_no_flat_isa_20261226`):** there is *no* whole action family
absent from C — all 51 action kinds in `cards/abilities.json` have C executor
arms (`executor.c` has 75 `strcmp(action, …)` branches), 0 decode fallbacks,
and every action family succeeds on 79–98% of its traces (worst populous
family `reduce_live_card_set_limit` 6/29 = 20.7%; baseline 6.2%). Only 2
features with ≥3 traces are ≥75% broken. The 375 divergences spread across
159 card+ability clusters (top 10 = 61/375 = 16%), so per-card whack-a-mole
will not converge. They concentrate into **one weak shared subsystem plus a
handful of shared compound-AST mechanisms**, so work is ordered by mechanism:

| Order | Mechanism | Evidence | C files |
|---|---|---|---|
| **M4** (quick wins, 100%-fail small families) | `restriction`; `reveal_until_live_card` (5/6, 13.3×); `per_group`/`per_group_count` (7/10, 11.2×); `all_moved_heart_colors_included` (4/5, 12.8×) | `PL!S-bp2-024-L` 7/7, `PL!N-bp1-011` 5/6, `PL!SP-bp5-007` 7/10, `PL!N-bp8-028-L` 4/5 | `effects/rules.c`, `effects/look.c`, `choice.c`, `dynamic_count.c`, `modifiers.c` |
| **M1** (largest shared subsystem) | Choice / prompt / `REV` (`g->revealed_cards`) lifecycle | `prompt_mismatch` 120 + `reveal_mismatch` 42 + `prompt_options_mismatch` 38 = **200/375 (53.3%)**; `A select`/`A resume`/`A pass` = 248/375 (66%); `choice.c` 285, `ability_queue.c` 271 | `choice.c`, `ability_queue.c`, `effects/look.c`, `core/game_state_core.c` |
| **M2** | `conditional_on_result` / `result_condition` / `primary_effect` / `cache` | 36 traces at 2.5×; `extra_key=cache` 15/30 (8.0×), top cluster `PL!-bp6-006-R＋ ab#0` 13/21 | `ability/compound.c`, `ability/condition.c`, `choice.c`, `effects/look.c` |
| **M3** | Cross-step `reference_card` (`previous_selected`, `previous_moved_card`), `preceding_moved`, `dynamic_count` | `reference_card` 13/35 (5.9×), `own_waited_side_blade_total` + `blade_limit_from_activating_member` 9/21 (6.9×) | `core/modifiers.c`, `ability/dynamic_count.c`, `ability/util.c`, `ability/condition.c` |
| **M5** | Unlock the 411 `PARTIAL` via ability-queue import | 388 have a `SYNC` with non-`none` `PD` before `A select` (264) / `A resume` (124) — prompts from untraced fixture calls, C's queue not serialized in `SYNC` | `tools/trace_replay.c` (`C391`) |

**Structural refactors + priority order (2026-12-26 — read before T2/M1/M5):**
see [C_PORT_MASTER_PLAN.md §2](C_PORT_MASTER_PLAN.md#2-seven-big-refactors-r0r7) (R0–R7 translation-spine refactors, dependency order, and deletion exit criteria) and [§4](C_PORT_MASTER_PLAN.md#4-liveness--do-not-touch-ledger-audit-rust-before-porting) (liveness ledger). RAM compression is Phase 2 (deferred).
Landmarks already landed: `reference_card` `previous_selected` arms (`d549ee09`) and single-runner `entry.pending_actions` drain (`5f967862`, `4,662 PASS / 332 DIVERGED`, `actions_ok=29,563`). What remains in sequential fidelity (`pause.rs`/`post_step.rs`/`consequence.rs`) is **R5**, not another parallel executor. M5 `SYNC` queue import stays **off** the PASS-chasing menu.

## Active T2 Method — Translation-Spine Refactors (2026-12-27)

Canonical work order: [docs/C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) §2 (R0–R7).

- **Landed (all verified green on 60/60 C gate, `regen-check`, and full 5,999-trace parity = `4,662 PASS / 332 DIVERGED`, `actions_ok=29,563`, 0 status diffs):**
  - **R0** (`1cd9ef47`): host AST-only default (`-DRB_NO_FLAT_ISA`).
  - **R1** (`4bb23746`..`1144d4d1`): typed `RbActionType`/`RbOperator`/zones/filter slices, exhaustive `switch` in `executor.c`, 195-field typed `RbEffectExtras`, legacy `extra_k`/`extra_v`/`char *action`/`source`/`destination` deleted.
  - **R2a–R2c** (`bb8c11c9`, `d62e0179`, `721a063d`): explicit `RbCondCtx` + `rb_cond_eval`, structural `rb_condition_equal` + single condition cache, generated 107-field `rb_condition_types.h`, 493 O(1) ID-addressed condition reads.
  - **R3a–R3d** (`4cd7974d`, `ba112c44`, `420bbb24`, `232ee7a4`): persistent per-entry `RbResolverState` + `rb_cur_resolver(g)`, `selection.chosen_names` populated at deck pick (40-line `condition.c` reconstruction hack retired), `cancel_remaining_commands` + 10 file-static globals moved into `RbResolverState`.
  - **R4a–R4b** (`06a79b7d`, `247e7bda`): 7-variant `RbChoiceVariant`, `rb_build_choice_result` + Rust-order `rb_dispatch_choice_result` + `rb_provide_choice_result`, heuristic-free `trace_replay.c` (`tr2_pd_body` + `A select`/`A resume`/`A drain`).
  - **R5a** (`dfc3901a`): O(1) typed `executor.c`/`engine.c` dispatch & verdict check, factored `consequence.rs`/`post_step.rs` helpers in `compound.c`, `g_deferred_conditional_gate` moved into `RbResolverState.in_flight`.
  - **R6a** (`197980e4`): merged `move_missing.c` into `move.c` across host + all 6 console builds, added `RbMoveCause`.
  - **R7a**: deleted dead `RbStepState` (~155 KB, 0 callers), dead `tools/zzout/` (1.05 MB), and 7 unused static corpse functions.
- **Active next queue — Phase 1B structural completion BEFORE T2 parity burn-down (2026-12-27 owner decision):** Rust is already refactored into clean modules while >55% of the remaining 332 divergences sit inside the remaining `choice.c`/`look.c`/`move.c` scaffolding. Finish these 5 steps in order so T2 fixes are clean 1:1 translations:
  1. **R3e:** move remaining `choice.c` (`s_order_*`, `s_reveal_picked`, `s_discard_def_reprompt`), `cost.c` (`s_cost_*`, `s_stage_select_intent`, `s_pending_energy_payment`), and `look.c` (`g_look[2]`, `g_look_*`) statics into `RbResolverState`/`GameState`.
  2. **R4c:** gut `rb_resume_with_choice_indices_impl` (retire `resume_mode`, `queue.resume_*`, `snprintf("%d")` answer round-trips, `RB_CHOICE_SELECT_NUMBER`) so `rb_dispatch_choice_result` calls typed handlers directly.
  3. **R2d:** thread `const RbCondCtx *ctx` through `condition.c` internals + value-enum reads.
  4. **R6b:** unify physical transfer + reveal purge + `mods` clear + `deck_emptied_by_effect` into one `rb_move_cards_core(..., RbMoveCause)`.
  5. **R7b:** split `choice.c` and `condition.c` into Rust-mirroring module files.
  Then burn down the 332 `DIVERGED` traces cleanly against the refactored C spine.
- **NEVER wire `step_results` / `ValueRef`:** dead/write-only in Rust (0 `id` fields in `abilities.json`); `RbStepState` is now deleted.
- **Rule:** trace is referee, not architecture selector — judge refactors on `actions_ok`, C gate green, and deleted duplicate mechanisms (grep-verified), never on per-card heuristics or M5 `SYNC` import for PASS gain.
- **Gate:** full 5,999 sweep vs `4,662 PASS / 332 DIVERGED` (no PASS loss without root-cause proof) → MSYS2 `bash tools/run_all_parallel.sh 4` + `make regen-check` (never `cargo check`/`cargo build`).

**Method for every fix (no shortcuts):** run `py -3 engine_c_wip/tools/run_rust_trace_parity.py
--skip-cargo --trace-dir C:/Users/trios/AppData/Local/Temp/rb_trace_parity/traces_20261226_abil
--out <run>`; read `<run>/semantic_report.md` + the failing trace's Rust test
and exact Rust function; port the missing arm/guard into the C twin (mapping
table in `TRACE_V2_RECOMPUTE_AND_PRUNING.md §6.2`); re-sweep all 5,999 traces
and check gains vs regressions; run `bash tools/run_all_parallel.sh 4`
(`60 PASSED, 0 RED`); commit each green milestone. **Exit criterion: 0
DIVERGED, 0 CRASH, 0 newly blocked steps.** The 594 `SETUP_ONLY` (`ops=0`)
are honest non-coverage, not hidden gaps.

### T3 — Make Trace-v2 a real CI gate (`C389`, H)

**Why fourth:** `.github/workflows/parity-tests.yml` runs only the legacy
8-script harness (`01_ceremony_pass`..`08_auto_chain`), so CI is green while
375 Trace-v2 divergences exist. Publish Trace-v2 `summary.json` +
`semantic_report.md` as CI artifacts and add a regression ratchet (block on
increasing DIVERGED / CRASH, not on the residual burn-down count).

### T4 — Oracle truth above the AST (`C390`, M)

**Why fifth:** Trace-v2 proves C ≡ Rust, not AST ≡ printed Japanese card text.
Wire `cards/refresh.py`'s Python wire-contract tests into CI (currently ungated)
so `decode_effect_field`'s silent `unknown action string` fallback cannot hide
a new action, and add text/FAQ-derived oracle tests for the high-lift AST
features named in T2.

### T5 — Ability identity cross-check (`C392`, M)

**Why last:** One ability is addressed by five namespaces (`unique_abilities`
index, Rust `card_no`+`ability_index`, C `rust_id`+`aidx`, flat_isa
`global_aidx`, `RB_GAINED_ABILITY_INDEX_BASE`). Emit an explicit `ability_id`
in the trace breadcrumb and assert in `trace_replay.c` that `(cid, aidx)` maps
to the card's declared ability index. Prevents attribution errors like the
`ab#16677` rust_id/ability_index mix-up.

---

## Mandatory Environment Rules

1. **All C builds/tests MUST run inside devkitPro MSYS2:**
   ```powershell
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && make -j6 all && bash tools/run_all_parallel.sh 4'
   ```
   Keep parallel workers at `4` (6+ can hit Cygwin fork exhaustion). Never run `make`/`cc` from bare PowerShell or Git Bash.
   C exes need `cygwin1.dll` (`C:\devkitPro\msys2\usr\bin` on `PATH`). MSYS2 `/tmp` = `C:\devkitPro\msys2\tmp`.
2. **After editing any `engine_c_wip/include/*.h`:** run `rm -rf /tmp/rb_test_cache` inside MSYS2 before running tests.
3. **Rust gate (full, unfiltered, never `cargo check`/`cargo build`):**
   ```powershell
   $env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
   cd engine; cargo test --tests
   ```
4. **Python:** `py -3` from PowerShell, `python3` inside MSYS2.
5. **Commit every green milestone.**

---

## RAM ladder — completed steps (do not redo)

- **Task 1 `rb_game_destroy()` — DONE** (`3db16540`, `2b12bdbe`): destructor frees all GameState-owned roots; `RB_MODMAP_BITS` 4 → 5 (31 keys, `need_heart` overflow in full matches); detached debut ability trees retired at match boundary. 32-match `match_soak` passes 32/32; inter-match heap growth +195 KB over 31 matches (flat from M30 onward, ~90% below the previous +1,850 KB). `RB_GAMESTATE_BYTES_PINNED` = `49672`.
- **Task 2 16 KB LRU / deck-only `cards.bin` — DONE** (`CDI_DISC_DATA`, `src/core/data.c`): packed offset tables (`s_card_str_tab`, `s_card_rec_tab`) + 3 open fds resident; 64-slot × 48 B record LRU, 12-slot × 768 B string ring, 16-slot × 384 B bytecode LRU; transient 16 KB scan buffer freed before return. `bash platforms/amiga/build_amiga.sh` builds cleanly.
- **Task 4 debug bloat — RE-SCOPED / DONE for console profiles:** `RB_PROFILE_EMBEDDED` → `RB_FEAT_STDIO=0` / `RB_FEAT_DEBUG_TRACE=0`; zero undefined `fprintf`/`getenv` in the Amiga ELF; `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0` already in `build_amiga.sh`. `flat_isa` must **not** be deleted (see T0); it is already excluded from console builds.

## Explicit Anti-Goals (Do Not Re-Propose)

- **No piecemeal Flat ISA lowering** (20 abilities at a time): saves 0 B RAM and 0 B `.text` until 1,143/1,143 are done, and duplicates the TCG rules engine.
- **No Rust-on-Saturn (`wasm2c`)**: Saturn uses native C.
- **No C test-harness meta-gate work** (`WIFSIGNALED` plumbing, `verdicts/*.json` schema churn, `EXPECTED_GAP` mass burn-down).
