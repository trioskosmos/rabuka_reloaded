# Next Work Handoff — Step-by-Step Execution Guide (2026-12-24)

> **Status:** Active step-by-step runbook (written 2026-12-24). Designed so any agent can pick up a
> single task, follow exact file paths and commands, verify cleanly, and stop without guessing.
> Background & rationale: [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md),
> [ULTRA_LOW_RAM_LADDER.md](ULTRA_LOW_RAM_LADDER.md),
> [RAM_AUDIT_2026-12-23.md](../engine_c_wip/docs/RAM_AUDIT_2026-12-23.md).

---

## 0. Mandatory Environment Rules (DO NOT SKIP)

1. **C commands (`make`, `cc`, `gcc`, `bash tools/...`) MUST run inside devkitPro MSYS2:**
   ```powershell
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && <CMD>'
   ```
   Never run `make`/`cc` directly from PowerShell or Git Bash. Never pass `> 6` workers to `run_all_parallel.sh`.
2. **Rust tests MUST set `CARGO_TARGET_DIR` to Temp and NEVER run `cargo check` or `cargo build`:**
   ```powershell
   $env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
   cd engine; cargo test --tests
   ```
3. **Python:** always `py -3` from PowerShell, `python3` inside MSYS2.
4. **Never weaken or `#[ignore]` a failing test.** Never filter failing console output with `Select-String`; redirect to a file and read it.
5. **After any `include/*.h` edit in `engine_c_wip`:** run `rm -rf /tmp/rb_test_cache` before running C tests so cached `.exe`s don't link against stale struct offsets.

### Baseline numbers (2026-12-24)
- Full Rust suite: `6,529 passed, 0 failed`
- Full C parallel sweep (`bash tools/run_all_parallel.sh 6`): `228 PASSED` (5 pre-existing Trace-v2/Q213 reds: `parity_integration`, `parity_integration_extra`, `parity_jidou_watch`, `parity_small_clusters`, `parity_wave1b`)
- `match_soak` 32-match heap peak (`-DRB_HEAP_METER`): **409,760 B** (~12.8 KB/match, 32/32 PASSED)
- Amiga 500 ELF (`platforms/amiga/output/rabuka.elf`): `.text` 586 KB, `.rodata` 59 KB, `.bss` **110.9 KB**, Hunk `rabuka.exe` = 805 KB

---

## Track 1 — Finish Amiga 500 Playable & Fit Under 1 MB (START HERE)

Every task in Track 1 is self-contained, low-risk, and also shrinks **Saturn** (drops 4 MB DRAM cart) and **CD-i**. Do 1A → 1B → 1C in order.

### Task 1A: Add `rb_game_destroy(GameState *g)` (stops multi-match heap leak)
- **Why:** `match_soak` currently grows ~12.8 KB/match (409 KB over 32 matches) because `GameState` has no destructor.
- **Files to edit:**
  1. `engine_c_wip/include/rabuka.h` — declare `void rb_game_destroy(GameState *g);` next to `rb_game_init`.
  2. `engine_c_wip/src/core/game_state_core.c` — implement `rb_game_destroy(GameState *g)`:
     - Free `g->snapshots` (`rb_free(g->snapshots); g->snapshots = NULL; g->n_snapshots = g->cap_snapshots = 0;`).
     - Free `g->rule_log` (if non-NULL, `rb_free(g->rule_log); g->rule_log = NULL; g->n_rule_log = 0;`).
     - Release `g->queue`: for each entry `0..RB_QUEUE_DEPTH-1`, free `pending_actions[j]` via `rb_effect_free`; free `resume_eff`, `resume_parent`, `deferred_effect` (guarding against double-free if already in a keepalive ring — check `rb_effect_free` / keepalive cleanup in `src/ability/ability_queue.c` and `src/core/alloc.c` first!).
     - Release `g->activation_keepalive[]`, `g->entry_keepalive[]`, `g->cont_keepalive[]` (zero slots after freeing).
     - Release `g->gained_card_abilities[i][j]` via `rb_free_ability`.
     - Release `g->delayed_gained_effects[i].effect` via `rb_effect_free`.
     - Call `rb_rules_reset(g)` (in `src/ability/effects/rules.c`) and `rb_all_blade_timing_clear(g)` (in `src/ability/effects/state.c`).
  3. `engine_c_wip/src/game/console_shell.c` — call `rb_game_destroy(g)` before starting a new match / rematch / next soak iteration.
  4. `engine_c_wip/tests/test_match_soak.c` — call `rb_game_destroy(&g)` after each of the 32 matches.
- **Verification (must ALL pass):**
  ```powershell
  C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && rm -rf /tmp/rb_test_cache && make -j6 all && bash tools/run_all_parallel.sh 6'
  ```
  Then measure `match_soak` with `-DRB_HEAP_METER`:
  - **Done when:** 32-match `match_soak` passes 32/32 with 0 crashes/double-frees AND `[HEAP_PEAK]` is **< 50 KB** (flat across all 32 matches instead of 409 KB).

### Task 1B: Stream `cards.bin` on demand in `rb_load_cdi()` (saves ~700 KB RAM)
- **Why:** `rb_load_cdi()` in `engine_c_wip/src/core/data.c` currently allocates and loads the entire **729 KB** `cards.bin` record blob into RAM at boot. During any match, only the ≤144 cards in the two decks are ever read.
- **Files to inspect & edit:**
  1. Read `engine_c_wip/src/core/data.c` lines 90–490 (`cdi_cached_string` and `rb_load_cdi`).
  2. Keep `g_card_off[g_num_cards]` (`uint32_t`, ~12 KB) and `lentab` (`uint8_t`, ~3 KB) resident, plus the open `s_cards_fd`.
  3. Replace the 729 KB resident `g_card_data` allocation with a bounded **64-slot (or 128-slot) LRU card-record cache** (each card record is ≤256 B → 64 × 256 B = **16 KB**!) inside `rb_card_record(uint32_t id)` under `#ifdef CDI_DISC_DATA`.
  4. Check all callers of `rb_card_record()` to make sure none hold two returned pointers across >64 calls without copying fields (most callers immediately unpack into a local `Card` struct via `rb_get_card`).
- **Verification:**
  - Host build + `bash tools/run_all_parallel.sh 6` (host doesn't define `CDI_DISC_DATA`, must stay identical).
  - Amiga build: `bash platforms/amiga/build_amiga.sh` must compile & link cleanly.
  - **Done when:** `rb_load_cdi()` peak `malloc` drops from ~900 KB to **< 200 KB** (`bytecode.bin` 112 KB + `gen_data.bin` 40 KB + 16 KB record cache + 15 KB offset tables).

### Task 1C: Build ultra-tight Amiga 500 binary & verify boot in WinUAE
- **Files:** `engine_c_wip/platforms/amiga/build_amiga.sh`, `engine_c_wip/platforms/amiga/play_amiga.bat`.
- **Steps:**
  1. Add a `tiny` build option in `build_amiga.sh` that sets `-DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0` (cuts `.text + .rodata` from ~645 KB → ~500 KB).
  2. Run `bash platforms/amiga/build_amiga.sh autoplay` (and `tiny`).
  3. Launch `platforms/amiga/play_amiga.bat` (or `winuae-gdb.exe` with `-s chipmem_size=1 -s bogomem_size=2 -s fastmem_size=0` for strict 1 MB A500 once Task 1B lands!).
  4. **Done when:** WinUAE boots `DH0:rabuka.exe` under AROS, prints `RABUKA AMIGA boot` + `RABUKA AMIGA load ok`, renders the 640×256 Hires menu/board, and steps a match in `AMIGA_AUTOPLAY` without OOM or Guru Meditation.

---

## Track 2 — Trace-v2 Rust-vs-C Parity Burn-Down

Do this before Track 3 so the differential oracle is rock-solid.
- **Run command (~90 s, no Rust rebuild needed):**
  ```powershell
  py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c --trace-dir C:\Users\trios\AppData\Local\Temp\rb_trace_parity\traces_det_a --limit 0 --out C:\Users\trios\AppData\Local\Temp\rb_trace_parity\v18_run
  ```
- **Workflow per cluster:**
  1. Read `v18_run\report.md` and pick the largest divergence cluster.
  2. Compare the failing C handler against the Rust oracle in `engine/src/`.
  3. Fix the C engine (never weaken tests), re-run `--skip-cargo --build-c`, confirm `DIVERGED` count drops with 0 regressions.
  4. Update the progression line in `docs/C_PORT_MASTER_PLAN.md`.

---

## Track 3 — Shared Rust + C Orthogonal Suspendable Bytecode VM

> **GOLDEN RULE:** Design, compile, and prove the flat VM **in Rust FIRST** (against all 6,529 Rust tests).
> **NEVER** invent a C-only bytecode ISA. Once Rust passes 100%, port the ~500-line VM loop to C.

This is the architecture that shrinks `.text` from ~500 KB → **~30–45 KB** and match RAM to **~4–8 KB**, unlocking **Sega Genesis (64 KB)**, **stock 512 KB Amiga 500**, and **8-bit GB/NES (with cart SRAM)** while also shrinking/speeding up Rust on GBA/DS/Dreamcast/Web.

### Phase 3A: Freeze the minimal orthogonal ISA (~25–30 opcodes)
Write `docs/FLAT_VM_ISA.md` specifying:
- **VM state (per executing ability, ~40 bytes total):**
  - `uint16_t pc` (offset into const ROM bytecode)
  - `int16_t stack[16]`, `uint8_t sp`
  - `uint8_t actor, host_cid` (match-local `uint8_t` card IDs `0..191`)
  - `uint8_t selected[16], n_selected` (filled when resuming from `OP_SELECT`)
- **Core orthogonal opcodes:**
  - Control: `OP_RET`, `OP_JMP`, `OP_JMP_IF_FALSE`, `OP_JMP_IF_TRUE`, `OP_PUSH_I16`, `OP_CMP`
  - Query (replaces ~90% of `condition.c` + `dynamic_count.c`): `OP_QUERY(zone_enum, filter_id, agg_enum)` → pushes `int16_t` count/sum/max/min/distinct
  - Choice (replaces 96 KB of `choice.c`/`look.c`/`compound.c` continuations!): `OP_SELECT_CARDS(zone, filter_id, min, max, flags)` → **suspends VM (returns `VM_YIELD`)**; caller answers with chosen indices and re-enters `vm_step()` at `pc`! Same for `OP_SELECT_HEART`, `OP_SELECT_POS`, `OP_SELECT_OPT`.
  - Mutations: `OP_MOVE(src, dst, count, flags)`, `OP_ADD_MOD(target, stat, amount, duration)`, `OP_SET_STATE(target, state)`, `OP_DRAW(who, n)`, `OP_YELL(who, n)`, `OP_REVEAL(src, n)`, `OP_GRANT_AB`, `OP_REG_RULE`.
- **Match-local IDs (`uint8_t`, 0..191):** every card in a match gets an index `0..143` (+ reserve `144..191`), with a tiny `uint16_t match_template[192]` table mapping back to ROM `cards.bin`.

### Phase 3B: Incremental compiler in `cards/compile_abilities.py`
- Add a second pass that lowers supported abilities from `cards/abilities.json` into flat opcodes (`flat_bytecode.bin`), emitting a `0xFFFF` sentinel ("not yet lowered, fall back to old AST") for unsupported ones.
- Start with the easiest slice (~200–300 abilities): simple `gain_resource`, `draw_card`, `move_cards` with 0–1 simple `location`/`group` condition.

> **DONE + REDONE (2026-12-24, see `docs/FLAT_VM_ISA.md` §8 — READ THIS FIRST):**
> Phase 3A ISA frozen; Phase 3B `cards/compile_flat_vm.py` proved 1,143/1,143
> lossless ordinal decode + 6,529/6,529 Rust tests green under `--features flat_vm`.
> Phase 3C **bridge abandoned and disabled** (checkpoint `24f3d7c7`): the parallel
> opcode/payload encoding in `cards/lower_flat_opcodes.py` + AST-rebuilding
> `engine_c_wip/src/ability/flat_vm.c` kept `rb_execute_effect_ex` reachable
> (zero `.text` reduction) and produced repeated divergence / 73 RED timeouts.
> Full C sweep back at baseline 228 PASSED / 5 pre-existing reds. **Do not resume
> the bridge.**
>
> **§8 CLEAN-ROOM REDO LANDED (checkpoint `36803d53`):** single authoritative
> compiler `cards/compile_flat_isa.py`, single native C executor
> `engine_c_wip/src/ability/flat_isa.c` (no `AbilityEffect`/`Condition`/AST
> reconstruction), `(cid, local aidx)` → global index at `pca_resolve_entry`,
> `0xFFFF` fallback. **37 / 1,143** lowered (draw/blade/score), full C sweep
> `228 PASSED / 5 pre-existing reds`. Next: expand native primitive families by
> blocker histogram (`docs/FLAT_VM_ISA.md` §8 implementation status). The correct next work is §8's single-authoritative-representation
> path: compiler emits typed numeric opcodes with relative jumps directly, C VM
> executes native primitives over `GameState` (no `AbilityEffect`/`Condition`
> reconstruction, no `rb_execute_effect_ex`), cut the cord per module and measure
> `.text`, plus match-local `uint8_t` IDs for RAM. Commit every green milestone.

### Phase 3C: Rust dual-verification executor (`engine/src/ability/flat_vm.rs`)
- Implement the ~500-line `flat_vm.rs` executor in Rust.
- Run `cargo test --tests` (all 6,529 tests) with lowered abilities executing on `flat_vm.rs` and assert **0 failures**.
- Expand lowering coverage one family at a time (conditions → moves → `OP_SELECT` suspend/resume → modifiers → triggers → edge cases) until **1,143 / 1,143 abilities** run on `flat_vm.rs` with all 6,529 Rust tests green.

### Phase 3D: Port the ~500-line `flat_vm.c` to `engine_c_wip` + Genesis (64 KB)
- Port `flat_vm.rs` 1-to-1 to `engine_c_wip/src/ability/flat_vm.c` with match-local `uint8_t` IDs (`0..191`).
- Verify against Rust using Trace-v2 (`run_rust_trace_parity.py`).
- Build and verify:
  1. **Sega 32X (256 KB SDRAM, `sh-elf-gcc` + `ares`)**
  2. **Stock 512 KB Amiga 500 (`m68k-amiga-elf-gcc` + `winuae-gdb.exe`)**
  3. **Sega Genesis (64 KB WRAM, `m68k-elf-gcc` + `platforms/genesis/genesis.ld`)**
