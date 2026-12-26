# C Port Master Plan

Canonical, minimal plan for shrinking the C engine (`engine_c_wip/`) to fit low-RAM consoles (Amiga 500 512 KB–1 MB, CD-i 1 MB, Saturn, Genesis 64 KB RAM / 4 MB ROM) while keeping full Rust parity.

> **Active work order:** [NEXT_WORK_HANDOFF.md](NEXT_WORK_HANDOFF.md) holds the
> biggest-targets-first sequence and current measured status. The §1 baseline
> below is the 2026-12-25 starting point; §3 is the ordered RAM-reduction plan.

---

## 1. Current Baseline (2026-12-25)

- **Rust oracle:** `6,529 passed, 0 failed` (`CARGO_TARGET_DIR=C:/Users/trios/AppData/Local/Temp/rabuka_target cargo test --tests`).
- **C parallel sweep:** 62 C-only suites (173 redundant `test_parity_*` / `test_ability_coverage_*` Rust ports pruned 2026-12-25; Trace-v2 is the behavioral gate), via `bash tools/run_all_parallel.sh 6` in devkitPro MSYS2.
- **Trace-v2 corpus (v26b):** 5,999 traces — `4,243 PASS / 753 DIVERGED / 409 PARTIAL / 594 SETUP_ONLY` (`M btype`, `PF`, `REV`, `fire_idx` with `card_no@rid`, `activate_idx`, `SelectPosition` channel translation, and `R recalc` for direct `recalculate_constants()` calls). `ops_skipped = 0`, `actions_ok = 28,630`. The `594 SETUP_ONLY` are pure fixture/JSON tests with zero `A`/`R`/`AR`/`CHECK`/`X` ops. See `docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md`.
- **Measured Amiga ELF (`platforms/amiga/output/rabuka.elf`):**
  - `.text` **586 KB**, `.rodata` **59 KB** (total **645 KB**)
  - `.bss` **110.9 KB** (`GameState` 43.2 KB + `[4096]` static tables ~35 KB + misc)
  - Runtime heap: `cards.bin` **729 KB** loaded whole into RAM + **409 KB** 32-match heap leak (`match_soak`).

---

## 2. Why GBA Rust Fits in 256 KB RAM (The Actual Blueprint)

A match of Love Live! OCG only has **144 card instances** (2 × 60 main + 2 × 12 energy). Its true runtime state is a few kilobytes.

The Rust engine **already runs all 1,143 abilities on GBA (256 KB EWRAM)** *without* rewriting abilities into a new VM, because GBA does five things the C port does not yet do:
1. **XIP from ROM:** `.text`, `abilities.bin` (112 KB), and the string table live in cart ROM (0 B RAM). One ability is decoded on demand and immediately freed.
2. **Deck-only cards (`compact_card_data` + `compact_cards`):** only the ~30–50 distinct cards in the two active decks are loaded into RAM, with all display text stripped (~15 KB vs 729 KB).
3. **Zero log buffers (`LOG_BOUND_RULE = 0`, `LOG_BOUND_STRUCTURED = 0`):** drops ~116 KB of log RAM.
4. **No `[4096]` static `.bss` arrays and no `char[512]` UI strings inside `GameState` / `Choice`.**
5. **Automatic `Drop`:** zero multi-match heap leaks, zero AST keepalive rings.

---

## 3. Ordered Work Plan

Execute in order. Every step deletes bloat and produces an immediate, measured RAM or `.text` drop while keeping all 1,143 abilities working:

### Step 1 — Kill the 1.1 MB heap hogs
1. **`rb_game_destroy(GameState *g)`:** free snapshots, rule log, queue clones, keepalive rings, gained abilities, and reset rules/blade timing. Target: `match_soak` 32-match heap peak **409 KB → <50 KB**.
2. **Deck-only / 16 KB LRU `cards.bin`:** stop malloc'ing all 729 KB of `cards.bin` in `rb_load_cdi()`; keep offset index + 64-slot LRU cache (or load only the two decks' ≤144 cards, matching GBA). Target: **729 KB → <20 KB RAM**.

### Step 2 — Crush `.bss` and `GameState` (`110.9 KB → ~10–15 KB`)
1. **Match-local `uint8_t` card IDs (`0..191` + `uint16_t match_template[192]`):**
   - Shrink every zone array (`deck`, `hand`, `discard`, `energy`, `stage`, `under_member`, `selected_cards`, `moved_this_turn`) 4× (`int` → `uint8_t`).
   - Delete or shrink every `[4096]` static table (`g_card_alias_plus_one` → bake canonical IDs at compile time; `g_ident_n` → `[192]`; `s_opp_cause_fired` → compact ring; `s_str_cache` → remove; `rb_rules_states` → 1 active state).
2. **Zero UI strings inside `RbChoice` / `RbQueueEntry`:** remove embedded `char description[512]` / `description_en[512]` / `description_ja[512]` / `filter_group[64]` from engine state; store numeric enums + ROM IDs and format text only at the UI boundary.
   - *Result:* `.bss + heap` drops below **~40 KB**, fitting **Genesis (64 KB RAM, 4 MB ROM XIP)** with all 1,143 abilities intact.

### Step 3 — Shrink `.text` for RAM-loaded consoles (Amiga 500 / CD-i, `645 KB → ~200–250 KB`)
1. Gate all `fprintf(stderr, ...)` and `getenv("RB_*")` debug logging behind `#ifdef RB_DEBUG_LOG`.
2. Build console targets with `-Os -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -ffunction-sections -fdata-sections -Wl,--gc-sections`.
3. **Do NOT delete `flat_isa` as a RAM saving:** it is already compiled out of
   all console builds (`RB_NO_FLAT_ISA` / `CDI_DISC_DATA` / `RB_ROM_STRINGS`),
   so deleting it only changes host parity (138 lowered abilities out of 1,143;
   1,005 sentinels fall through to the AST executor). Instead replace
   string-keyed `extra_k[]`/`extra_v[]` `strcmp` lookups in the one C engine
   with `uint8_t` enums. The real host/console split is tracked as C388 in
   `COMPLAINTS.md` and addressed by `--no-flat-isa` parity verification.

### Step 4 — Trace-v2 Parity Burn-Down
Run `py -3 engine_c_wip/tools/run_rust_trace_parity.py --skip-cargo --build-c --trace-dir C:\Users\trios\AppData\Local\Temp\rb_trace_parity\traces_det_a --limit 0 --out C:\Users\trios\AppData\Local\Temp\rb_trace_parity\run_latest` and burn down the largest `DIVERGED` clusters against Rust.

---

## 4. Explicit Anti-Goals (Do Not Re-Propose)

- **No piecemeal Flat ISA lowering (20 abilities at a time):** saves 0 bytes of RAM and 0 bytes of `.text` until 1,143/1,143 are done, and duplicates the entire TCG rules engine.
- **No Rust-on-Saturn (`wasm2c` spike permanently withdrawn):** Saturn uses native C.
- **No C test-harness meta-gate/maintenance work** (`WIFSIGNALED` plumbing, `verdicts/*.json` schema churn, `EXPECTED_GAP` mass burn-down).

---

## 5. General Code Health / Maintenance Debt (Non-Priority)

Recurring patterns observed across `engine_c_wip/src/` (and a few upstream parser quirks) to clean up opportunistically during maintenance:

1. **Linear `extra_k[]`/`extra_v[]` `strcmp` scans & duplicated helpers:** `s_eff_extra` (`state.c`), `draw_extra` (`draw.c`), `eff_extra` (`misc.c`), `cmf_extra` (`move.c`), `look_extra` (`look.c`), and `choice_eff_extra` (`choice.c`) are 6 copies of the same linear string-map scan, repeatedly parsing `"true"`/`"1"` booleans and bilingual strings (`"purple"` vs `"紫ブレード"`).
2. **Unconditional card decode + `snprintf` for disabled logs:** handlers (e.g. `state.c:rb_effect_set_blade_type`) decode full `Card` structs just to format `rule_log` strings, and hundreds of `fprintf(stderr, ...)` / `getenv("RB_*")` debug blocks compile into release builds.
3. **Oversized `RB_MAX_ZONE` (512) stack/heap scratch buffers:** functions declare `int zids[RB_MAX_ZONE]` (2 KB each) even when scanning 3-slot zones (`stage`, `success`), and `draw.c:941` permanently leaks a 48 KB static `unit_names[RB_MAX_ZONE][96]` allocation for a zone capped at 3 cards.
4. **String-tagged runtime dispatch:** temporary-effect expiry checks `strncmp(effect_type, "set_blade_type:", 15)` (`util.c:3643`) and choice reprompts inspect English `description` substrings (`CHOICE_COST_REPROMPT_TAG`) even where numeric enums already exist.
5. **Global mutable selection/resume side-channels:** `g->selected_cards[]`, `g->queue.resume_mode`, and `keepalive` rings substitute for per-entry state, making nested/interleaved triggers fragile and requiring deep-cloning `AbilityEffect` trees.
6. **Upstream parser text/alias bloat (`abilities.json`):** `sequential` steps duplicate the full Japanese `text` on every child node, and fields mix aliases (`"discard"`/`"waitroom"`, `"energy"`/`"energy_zone"`, `"purple"`/`"黄ブレード"`). Normalizing at compile time removes runtime alias checks in both engines.

