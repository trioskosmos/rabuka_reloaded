# Next Work Handoff

Active step-by-step runbook for the C port (`engine_c_wip/`). Full rationale: [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md).

> **Active work (2026-12-26, HEAD `f757967b`):** Trace-v2 Rust trace parity
> burn-down is still the active runbook task — **`4,619 PASS / 375 DIVERGED /
> 411 PARTIAL / 594 SETUP_ONLY`, `CRASH 0`** on the regenerated canonical corpus
> `traces_20261226_ah` (Rust `6,532 passed, 0 failed`; `actions_fail=627`,
> `resyncs=1420`, `ar_mismatch=26`, `checks_ok=107`, `checks_fail=17`). Six
> green milestone commits since `1783415f` (`+29 PASS, 0 losses`, `+55` from
> `d20cd6a4`'s `4,564`): `55d7ee96` Q359 deck distinct-name choice pool (`+6`),
> `985bd7d1` capped optional `pay_energy` + `paid_energy` per-unit (`+7`),
> `a6c20c88` Rust draw per-unit `energy`/`discard` reservoir scaling (`+5`),
> `c87e80c5` post-move hand reprompt `filtered_indices` (`+5`), `bbfce1ce`
> clear choice state before any-number skip continuation (`+1`), and
> `f757967b` parent `group_names` inheritance on per-unit draw steps (`+5`,
> all 5 Chika `PL!S-pb2-010` traces). Top remaining clusters are `PD SelectCard:N`,
> `PD none`, `PD SelectAutoAbility:N`, `E N N`, `Z N deck`, and `M score N N`
> (see [TRACE_V2_RECOMPUTE_AND_PRUNING.md §6](TRACE_V2_RECOMPUTE_AND_PRUNING.md)).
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

### Task 2: Replace 729 KB `cards.bin` RAM load with 16 KB LRU cache (or deck-only load) — DONE (already landed)
- **File:** `engine_c_wip/src/core/data.c` (`rb_load_cdi` / `rb_card_record`).
- **Verified 2026-12-26:** `CDI_DISC_DATA` already keeps only packed offset tables (`s_card_str_tab`, `s_card_rec_tab`) + 3 open fds resident; card records stream through a 64-slot × 48 B LRU (`s_rec_cache`), strings through a 12-slot × 768 B ring, ability bytecode through a 16-slot × 384 B LRU (`s_bc_cache`). `rb_load_cdi()` uses a transient 16 KB scan buffer + growable offset table (~30 KB), both freed before return. `bash platforms/amiga/build_amiga.sh` builds cleanly.

### Task 3: Match-local `uint8_t` card IDs + strip UI strings from `RbChoice` — PARTIAL
- **Work:**
  - Map the ≤144 match cards to `uint8_t` `0..191` via `uint16_t match_template[192]`, shrinking zone arrays 4× and deleting `[4096]` static `.bss` tables (`g_card_alias_plus_one`, `g_ident_n`, `s_opp_cause_fired`, `s_str_cache`).
  - Remove `char description[512]` / `description_en[512]` / `description_ja[512]` from `RbChoice` in `GameState`; format choice text at the UI layer only.
- **Verified 2026-12-26:** `g_card_alias_plus_one`, `g_ident_n`, `s_str_cache`, and `s_score_current` are already gone from current sources. `5213051f` retired the last `[512]` static side table `s_opp_cause_fired[512]` (64 TIGHT) by migrating the opponent-cause dedupe onto `g->mods.opp_cause_fired_keys` (12,288 B host BSS, 1,028 B Amiga BSS saved; parity-neutral, gate 60 PASSED, soak 2/2). Amiga `.bss` is now **86,296 B** (33,116 B global `g`, 9,216 B `s_str_cache`, 6,144 B `s_bc_cache`, 5,632 B `opts`).
- **Remaining:** `RB_MAX_CARD_IDS 4096` in `include/rabuka.h:220` and `RbChoice` description buffers (host `RB_CHOICE_DESC_MAX 512`; 128 under EMBEDDED).

### Task 4: Strip `.text` debug bloat & remove dual-engine `flat_isa` — RE-SCOPED
- **Verified 2026-12-26:** debug `fprintf`/`getenv` are ALREADY folded out in both console profiles via `-DRB_PROFILE_EMBEDDED` -> `RB_FEAT_STDIO=0` / `RB_FEAT_DEBUG_TRACE=0` (`include/rb_features.h:205-235`); `m68k-amiga-elf-nm -u` shows **zero** undefined `fprintf`/`printf`/`getenv` in the Amiga ELF, and `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0` is already in `build_amiga.sh`.
- **Corrected:** `flat_isa` is NOT a redundant second engine — `src/core/generated/flat_isa_gen.h` lowers **all 1,143 abilities** and `rb_flat_isa_run` is the authoritative host executor (`game_state_abilities.c:4617`), already excluded from console builds via `RB_NO_FLAT_ISA` / `CDI_DISC_DATA` / `RB_ROM_STRINGS`. Deleting it would forfeit host parity; do not attempt.
- **Measured Amiga ELF:** `.text 595,540` + `.rodata 46,932` = **642,472 B** across 2,252 functions (top 40 = 28.8%); this is genuine gameplay code, not debug bloat. The `< 300 KB` target cannot be reached by debug stripping alone; it requires either ROM-backed/overlay execution or a data-driven ability rewrite (out of scope for the current RAM-ladder).
