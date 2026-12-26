# Next Work Handoff

Active step-by-step runbook for the C port (`engine_c_wip/`). Full rationale: [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md).

> **Active work (2026-12-26, HEAD `2b12bdbe`):** Trace-v2 Rust trace parity
> burn-down is still the active runbook task — `4,402 PASS / 593 DIVERGED /
> 410 PARTIAL / 594 SETUP_ONLY`, `CRASH 0` (net +159 PASS since `cfe94292`,
> unchanged by the RAM-ladder fixes below). Canonical corpus
> `traces_20261225_033515_38484`; top remaining clusters are now mostly
> `PD none` / `PD SelectCard` prompt diffs, `Z N deck` and `M heart` state
> mismatches (see [TRACE_V2_RECOMPUTE_AND_PRUNING.md §6](TRACE_V2_RECOMPUTE_AND_PRUNING.md)).
> **Genesis ROM rebuild is DONE** (`platforms/genesis/output/rabuka_genesis.bin`,
> 4,194,304 B, checksum `0x0C12`, stack frame audit `max=968 B / budget=1024 B`
> after moving oversized `RbChoice`/`int[RB_MAX_ZONE]` locals under
> `RB_PROFILE_TIGHT` heap macros).
> **RAM-ladder Task 1 is DONE** (`3db16540`, `2b12bdbe`): `RbModMap` 16 -> 32
> slots fixes the `FATAL: RbModMap full (cap 16)` abort in 32-match `match_soak`
> (`RB_GAMESTATE_BYTES_PINNED` = `49472`); detached debut ability trees are now
> retired at `rb_game_destroy`, cutting inter-match heap growth by ~90%
> (+195 KB over 31 matches, flat from M30 onward; was +1,850 KB / ~62 KB per
> match). `bash tools/run_all_parallel.sh 4 --only-soak` is green (2/2), full
> host C gate `60 PASSED, 0 RED`. The remaining RAM-ladder tasks below are the
> owner-set priorities.

---

## Mandatory Environment Rules

1. **All C builds/tests MUST run inside devkitPro MSYS2:**
   ```powershell
   C:/devkitPro/msys2/usr/bin/bash.exe -lc 'cd /c/Users/trios/OneDrive/Documents/rabuka_reloaded/engine_c_wip && make -j6 all && bash tools/run_all_parallel.sh 4'
   ```
   Keep parallel workers at `4` (6+ can hit Cygwin fork exhaustion). Never run `make`/`cc` from bare PowerShell or Git Bash.
2. **After editing any `engine_c_wip/include/*.h`:** run `rm -rf /tmp/rb_test_cache` inside MSYS2 before running tests.
3. **Rust gate (full, unfiltered, never `cargo check`/`cargo build`):**
   ```powershell
   $env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
   cd engine; cargo test --tests
   ```
4. **Python:** `py -3` from PowerShell, `python3` inside MSYS2.
5. **Commit every green milestone** (`228 PASSED, 5 pre-existing reds`).

---

## Next Tasks (In Order)

### Task 1: `rb_game_destroy(GameState *g)` (stops 409 KB heap leak) — DONE
- **Files:** `engine_c_wip/include/rabuka.h`, `src/core/game_state_core.c`, `src/engine.c`, `tests/test_harness_self.c`, `Makefile`.
- **Done (`3db16540`, `2b12bdbe`):** destructor frees all GameState-owned roots; `RB_MODMAP_BITS` 4 -> 5 (31 keys, `need_heart` overflow in full matches); `rb_play_member_ex` detaches prompt-open debut trees into a 48-slot registry retired by `rb_game_destroy`.
- **Verified:** 32-match `match_soak` passes 32/32 (`--only-soak` 2/2), tracker post-destroy heap grows +195 KB over 31 matches (flat from M30 onward, ~90% below the previous +1,850 KB), full host C gate `60 PASSED, 0 RED`, parity unchanged at `4,402 PASS`. Residual ~195 KB is bounded one-time caches (`rb_count_distinct_member_name_units` 32 KB + condition/clone pools), not per-match growth.

### Task 2: Replace 729 KB `cards.bin` RAM load with 16 KB LRU cache (or deck-only load)
- **File:** `engine_c_wip/src/core/data.c` (`rb_load_cdi` / `rb_card_record`).
- **Work:** Keep only the offset/length tables + open fd resident, backed by a 64-slot (16 KB) LRU record cache (mirroring GBA's deck-only card memory budget).
- **Done when:** `rb_load_cdi()` peak `malloc` drops from ~900 KB to **< 200 KB**, host sweep stays at baseline, and `bash platforms/amiga/build_amiga.sh` builds cleanly.

### Task 3: Match-local `uint8_t` card IDs + strip UI strings from `RbChoice`
- **Work:**
  - Map the ≤144 match cards to `uint8_t` `0..191` via `uint16_t match_template[192]`, shrinking zone arrays 4× and deleting `[4096]` static `.bss` tables (`g_card_alias_plus_one`, `g_ident_n`, `s_opp_cause_fired`, `s_str_cache`).
  - Remove `char description[512]` / `description_en[512]` / `description_ja[512]` from `RbChoice` in `GameState`; format choice text at the UI layer only.
- **Done when:** `.bss` drops from **110.9 KB → < 20 KB** and full C sweep stays at baseline.

### Task 4: Strip `.text` debug bloat & remove dual-engine `flat_isa`
- **Work:**
  - Gate `fprintf(stderr, ...)` and `getenv("RB_*")` debug logs behind `#ifdef RB_DEBUG_LOG`.
  - Add `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0` console profile (`platforms/amiga/build_amiga.sh`).
  - Delete `flat_isa.c` / `flat_isa_gen.{h,c}` / `rb_flat_isa.h` / `cards/compile_flat_isa.py` once no longer needed so only one C engine exists.
- **Done when:** Amiga ELF `.text + .rodata` drops from **645 KB → < 300 KB** and boots cleanly in WinUAE under 1 MB.
