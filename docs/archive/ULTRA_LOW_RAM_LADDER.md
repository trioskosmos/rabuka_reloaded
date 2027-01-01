# Ultra-Low-RAM Hardware Ladder & Reality Check (2026-12-24; Genesis update 2026-12-25)

> **Status:** Dated engineering assessment (2026-12-24) with a measured
> **2026-12-25 Genesis breakthrough** appended in §4. Companion to
> [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) (Parts 4–5),
> [ENGINE_STRATEGY.md](ENGINE_STRATEGY.md) (§8.5), and
> [RAM_AUDIT_2026-12-23.md](../engine_c_wip/docs/RAM_AUDIT_2026-12-23.md) (Addendum 7).

This document records the hardware ladder below **CD-i (~1 MB)** / **Amiga 500 (512 KB–1 MB)** —
from **Sega 32X (256 KB)** and **Sega Genesis (64 KB)** all the way down to **Game Boy / NES /
SG-1000 / ColecoVision / Vectrex / Atari 2600 / Magnavox Odyssey** — and explicitly calls out
**what is flawed in the naive "Loveca fits in 1–2 KB" reasoning** and **why we have not done those
rewrites in code yet**.

---

## 1. Current measured C-engine floor (2026-12-24, after Addendum 7 cuts)

Measured on real 68000 builds (`m68k-amiga-elf-gcc -Os -flto -DRB_PROFILE_EMBEDDED`) and
32-match `match_soak -DRB_HEAP_METER`:

| Component | Measured today | Notes |
|---|---:|---|
| `.text` + `.rodata` (with `DESC_TEXT=1`, `RULE_LOG=1`) | **645 KB** (586 KB `.text` + 59 KB `.rodata`) | Drops ~100–130 KB with `DESC_TEXT=0, RULE_LOG=0` |
| Static `.bss` + `.data` | **110.9 KB** (down from 171.3 KB on CD-i) | `GameState` is 43.2 KB; rest is `[4096]` static tables + caches |
| Runtime heap (32 soaked matches) | **409.8 KB total (~12.8 KB/match)** | Down **7.0×** from 2.85 MB after `CondValue` union + `AbilityEffect` shrink |
| Read-only data blobs | **1.74 MB** | `cards.bin` (729 KB) + `abilities_strings.bin` (858 KB) + `bytecode.bin` (112 KB) + `gen_data.bin` (40 KB) |
| Stack | **16–32 KB** | Recursive condition/effect walkers + choice resume |

> **2026-12-25 Genesis update:** the TIGHT + stack-diet + guard-band work below brings the
> Genesis build to **48,916 B static WRAM** (`.data` 132 B + `.bss` 48,784 B), a
> **1,024 B static frame budget** (max measured **872 B**), and a **512 B canary guard** on a
> 7,680 B `STACK_SIZE`; see **§6.6** for full measured verification.

---

## 2. The hardware ladder below CD-i (1 MB)

| Tier / System | CPU | RAM / VRAM | Media / XIP | Real-world card-game precedent | Loveca C-port reality |
|---|---|---|---|---|---|
| **Amiga 500** (512K+512K / Fast) | 68000 @ 7.1 MHz | 512 KB Chip + 512 KB+ Slow/Fast | Floppy (880 KB ADF) / HDF — **no XIP** | Many board/card games; crisp 640×256 2bpp (40 KB Chip) | **Built today** (`platforms/amiga/`). Strict 1 MB needs on-demand `cards.bin` + `DESC_TEXT=0`; stock 512 KB needs hunk overlays because `.text` alone is ~460 KB. |
| **Sega 32X** | Dual SH-2 @ 23 MHz | **256 KB SDRAM** + 256 KB VRAM | **4 MB Cart ROM (XIP)** | — | **Cleanest sub-1 MB stepping stone.** XIP removes `.text` + blobs from RAM; `sh-elf-gcc` + `m68k-elf-gcc` already installed; `ares`/PicoDrive need no external BIOS. |
| **Sega Genesis / Neo Geo** | 68000 @ 7.67 / 12 MHz | **64 KB WRAM** + 64 KB VRAM | **4 MB+ Cart ROM (XIP)** | Modular tile frames + cropped 4bpp portraits (~1 KB compressed) | **Interactive SGDK port builds & runs** — see §4–§6. Direct-ROM data + `RB_PROFILE_TIGHT` + ABI/stack diet bring static WRAM down to **48,916 B** (~48.9 KB). Note: `STACK_SIZE` in SGDK is **only the heap ceiling**, not a reserved stack — the initial interactive build left just **7,168 B** above `MEMORY_HIGH` and **8,016 B** of heap, so abilities overflowed the stack into live heap (§6 root cause and fix). |
| **SNES** | 65816 @ 3.58 MHz | 128 KB WRAM + 64 KB VRAM | 4–8 MB Cart ROM (XIP) | *DBZ: Super Saiya Densetsu* | **Poor C11 compiler target** (no upstream GCC/LLVM). |
| **Game Boy / GBC** | SM83 (8-bit) | 8 KB WRAM (+ 8–32 KB cart SRAM) | Banked ROM (1–4 MB) | *Pokémon TCG*, *Yu-Gi-Oh! DM1/DM2*, *BalatROM* | Full rules plausible **only** with cart SRAM + ground-up engine rewrite (not `engine_c_wip`). |
| **NES / Famicom** | 6502 @ 1.79 MHz | 2 KB WRAM (+ 8 KB cart WRAM) | Banked PRG/CHR ROM | *DBZ: Kyoushuu! Saiyajin* | Bare 2 KB cannot hold full Loveca rules; needs 8 KB cart WRAM + clean-room rewrite. |
| **SG-1000 / ColecoVision** | Z80 @ 3.58 MHz | 1 KB WRAM + 16 KB VRAM | 32–48 KB Cart ROM | *Ken Uston Blackjack/Poker* | 1 KB WRAM cannot hold full Loveca trigger/modifier state; stripped subset only. |
| **Vectrex** | 68A09 @ 1.5 MHz | 1 KB RAM | 32–64 KB Cart ROM | Vector CRT + color plastic overlays | Same 1 KB RAM ceiling as SG-1000; stripped wireframe Loveca subset only. |
| **Atari 2600 / Channel F / Studio II / Odyssey²** | 6507 / F8 / 1802 / 8048 | 64–256 **bytes** RAM | 2–32 KB banked ROM | *Casino*, *Video Blackjack*, *Las Vegas Blackjack!* | Assembly-only, extreme stripped-down Loveca toy at best (LFSR seed + bitmask decks). |
| **Magnavox Odyssey / Pong (AY-3-8500)** | None (diodes / fixed ASIC) | 0 bytes | Jumper cards + plastic overlays | Physical cards + CRT overlay | Hard physical wall — no CPU, no code execution. |

---

## 3. What is flawed in the naive "Loveca fits in 1–2 KB" reasoning — and why we don't do X in code yet

A naive bottom-up estimate ("144 cards × 2 B = 288 B, add stage buffs → 1–2 KB, compile effects to tiny bytecode opcodes, and port straight to Genesis / NES / GB") misses **seven real constraints** of this codebase:

### 1. Confusing *board state* (~1 KB) with *full Loveca rules state* (~4–8 KB minimum)
Board zones are tiny, but Loveca's **1,143 real abilities and Q&A rulings (Q1–Q363)** require substantial mid-resolution state:
- **Simultaneous trigger queue (`RbAbilityQueue`)**: measured **FULL at depth 12** in real soak matches, with `trigger_appeared_cards` measured **FULL at 16/16**, plus `trigger_moved_cards`, `sel_cards`, actor/owner/host, `use_limit` tracking, and parked continuation state for interactive choices (SelectCard, SelectHeartColor, SelectAutoAbility, SelectPosition, multi-step look-and-select + remainder ordering). Even aggressively packed, queue + active choice + continuations is **~2–4 KB alone**.
- **Turn/card-lifetime ledgers**: `gained_card_abilities` (cards granting new abilities at runtime), `replacement_effects`, `ability_invalidations`, `prohibition` / `delayed_prohibition`, Q353 standing heart recolour conversions, `performance_snapshots`, `opp_cause_fired` dedupe ring.
- **Consequence:** Full Loveca rules have an irreducible floor of **~4–8 KB**, not 1–2 KB. That rules out 1 KB machines (SG-1000, ColecoVision, Vectrex) and bare 2 KB NES for *full* rules without cart WRAM.

### 2. "Just use a bytecode VM" ignores that we *already* have one — and why we haven't replaced its AST yet
- We already compile all 1,143 abilities into `bytecode.bin` (**112 KB**, ~34 KB compressed).
- The bottleneck is **what the bytecode decodes into**: today it is a serialized tagged key-value AST referencing `abilities_strings.bin` (858 KB) and decoded into heap `AbilityEffect` / `Condition` trees dispatched via `strcmp`/`strstr`.
- **Why we haven't rewritten it into a flat, pointer-free numeric opcode VM (`OP_ADD_BLADE`, `OP_LOOK_TOP`) yet:**
  - The C engine still has **511 / 5,999** Trace-v2 divergences against Rust ([C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md)). Rewriting both the bytecode schema and all ~50 C effect/condition handlers *before* rules parity converges would mix IR-encoding bugs with rules bugs.
  - That is why the master plan orders **Trace-v2 parity burn-down first**, then **Part 4 shared typed IR** incrementally behind the differential oracle.

### 3. Code size (`.text`) is ~460–586 KB *because of architecture*, not because Loveca requires it
- Today's `.text` on 68000 is **~460–586 KB** — not from 1,143 per-card functions, and **not** because Loveca's rules irreducibly need 200+ KB, but because `engine_c_wip` is a 1-to-1 C port of a Rust AST-interpreter that:
  1. **Duplicates card filtering & queries** across `condition.c` (69 KB), `util.c` (30 KB), `cost.c` (26 KB), `move.c` (36 KB), `misc.c` (33 KB) — when ~90% of conditions are one primitive `QUERY(zone_or_event, filter, agg) <OP> <RHS>` and ~20+ effect actions are one primitive `MOVE(src, dst, filter, count, order)`.
  2. **Hand-rolls C-stack continuations** across `choice.c` (64 KB), `look.c` (22 KB), and `compound.c` (10 KB) (`rb_resume_with_choice_indices_impl` alone is 12.3 KB!). In a **suspendable stack/register bytecode VM**, `OP_SELECT` simply suspends a **2-byte `pc` + ~32-byte VM stack** and resumes the `switch (*pc++)` loop when the player answers — collapsing ~96 KB of continuation plumbing to ~4–6 KB.
- **Two distinct floors:**
  - **Incremental `engine_c_wip` refactor** (keeping C-stack continuations + current modules, replacing strings with enums): bottoms out around **~200–260 KB `.text`** — fine for Amiga 500 (1 MB), 32X, and Genesis (4 MB XIP ROM), still too big for 8-bit.
  - **Real orthogonal suspendable bytecode VM** (~25–30 opcodes: `QUERY`, `MOVE`, `ADD_MOD`, `SELECT`, `YELL`, `JMP_IF_FALSE`, ... compiled from `abilities.json`): **~30–45 KB `.text` + ~4–8 KB RAM** for full Loveca rules — fits inside a single 64 KB code bank even on 8-bit CPUs (with card tables/bytecode in banked ROM and 8 KB cart SRAM).
- **Why we haven't built the suspendable VM yet:** Path A (`engine_c_wip`) gets Dreamcast / Saturn / CD-i / Amiga 500 / 32X running *now* while Trace-v2 parity converges; Path B (the suspendable orthogonal VM) is the true clean unlock for Genesis (64 KB), stock 512 KB Amiga, and 8-bit targets.

### 4. "Strip parallel rarities" is already done and is not the `[4096]` bottleneck
- `abilities.json` already deduplicates all 3,006 cards down to 1,143 unique abilities.
- The reason static tables are `[4096]` wide is **global template IDs (0..2638) + runtime copy-pool IDs (2639..3425)** used directly as array indices. The real fix is **match-local instance IDs (`uint8_t`, 0..191)** — a 20× reduction, not a ~15% rarity strip.

### 5. "Genesis is easier than CD-i" is only true *after* the representation rewrite
- Historically the C engine (`GameState` 43 KB + `.bss` 67 KB + heap + stack ≈ 140 KB) **already booted and played on CD-i and Amiga** because they have 1–2 MB RAM and a filesystem.
- Genesis has a hard **64 KB** ceiling and zero OS/libc. It is easier *for art/ROM XIP*, but was **harder for the current C engine** until the data representation landed.
- **SUPERSEDED 2026-12-25 (see §4):** a direct-ROM data path (`RB_ROM_STRINGS`) + `RB_PROFILE_TIGHT` capacity diet got the *unmodified* engine architecture to fit 64 KB WRAM — no match-local `uint8_t` ID refactor and no pointer-free IR rewrite were required. The §3.4 representation argument still bounds the **8-bit** targets, not Genesis.

### 6. Auto-generating card text from opcodes is not free
- Generating readable Japanese/English prose for 1,143 nuanced Loveca abilities is essentially what `src/ability/describe.c` already does — and `describe.c` alone costs **~66 KB of `.text`** on 68000. On 8-bit/16-bit, the practical approach is short iconographic summaries or compressed pre-baked strings in banked ROM.

### 7. 8-bit C toolchains (`cc65` / `sdcc`) cannot compile `engine_c_wip` as-is
- `engine_c_wip` relies on 32-bit/64-bit arithmetic, 32-bit pointers, deep call stacks (16–32 KB), and recursive walkers. A 6502 has a **256-byte hardware stack** and slow emulated software stack.
- Anything below **16/32-bit flat-address GCC targets** (68000 / SH-2 / ARM7 / MIPS) is not a profile flag on `engine_c_wip` — it would be a separate clean-room engine (or a stripped subset of Loveca).
- **Clarification (2026-12-25):** this "16-bit thing" is **not a blocker for Genesis**. The 68000 *is* a 16/32-bit flat-address GCC target (`m68k-elf-gcc 13.2.0`, already in `engine_c_wip/toolchains/m68k-gcc/`), so Genesis lives on the supported tier. The real Genesis constraint was WRAM representation and static capacity reservations — solved in §4 — not the CPU/compiler tier. NES (6502 / `cc65`) and the 8-bit targets below it remain on the unsupported tier.

---

## 4. Genesis breakthrough (2026-12-25): direct-ROM data + TIGHT capacity diet

The 2026-12-24 assessment above called Genesis a "stretch target, ~2.2× over 64 KB." That was
closed in two committed waves without touching the host profile or doing a repo-wide ID refactor:

- `6442c0e4` — **direct-ROM data path (`RB_ROM_STRINGS`)**. `tools/gen_genesis_rom_data.py` emits
  NUL-terminated string/record blobs (`rom_card_strings.bin` 630 KB, `rom_abstr_strings.bin` 865 KB,
  `rom_card_recs.bin` 88 KB) plus `const uint32_t` offset arrays (`src/core/generated/gen_rom_strings.h`).
  `data.c` indexes ROM directly — no `malloc`'d pointer arrays, no parsing, no NUL-copy arenas. Reused
  the pre-baked card→ability runs (`gen_card_ab_cdi.h`) and `flat_isa` guards from `CDI_DISC_DATA`.
  Fixed `genesis_lib.c heap_init()` (it had `s_heap_brk = s_heap_end = limit`, giving `malloc` zero
  arena; now `s_heap_brk = start; s_heap_end = limit;`). Static `GameState g;`, 4 MB ROM window,
  real coalescing free-list allocator over `[__bss_end, __stack_top - 4096)`.
- `c6f68fa6` — **TIGHT-only capacity diet**. Host byte-identical (`sizeof(GameState) == 48992`, pinned);
  `RB_PROFILE_TIGHT` overrides sized to measured gate+soak peaks with headroom: `RB_MAX_ZONE` 128→80
  (largest bag 55, deck 60), `RB_QUEUE_DEPTH` 12→10 (max 8 live entries), `RB_ENTRY_PENDING_CAP`/`SEL_CAP`
  →4 (peak 2), `RB_USE_TRACK`→12 (peak 9), `RB_MAX_DEFERRED_COSTS`/`REPLACEMENT_EFFECTS`→4,
  `RB_MODS_TRACE_CAP`→16 (peak 14), plus earlier caps (`RB_MAX_HEARTS` 16, `RB_MAX_TEMP_EFFECTS` 16,
  `RB_MAX_PROHIBITIONS` 8, `RB_OPP_CAUSE_FIRED_CAP` 64, `RB_COPY_ALIAS_CAP` 256, `SEQ_KEEP_CAP` 16).

### Measured result (m68k-elf-gcc 13.2.0, `-Os -DRB_PROFILE_TIGHT -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0`)

| Section | Location | Size | WRAM cost |
|---|---|---:|---:|
| `.text` | cartridge ROM (XIP) | 668,068 B | **0** |
| `.romdata` (string/record blobs) | cartridge ROM (XIP) | 1,583,564 B | **0** |
| `.data` | copied ROM→WRAM | 52 B | 52 B |
| `.bss` (`GameState` 33,116 B + globals/caches) | WRAM, zeroed at boot | 44,112 B | 44,112 B |
| heap + stack | WRAM | — | ~19.9 KB free |

`.bss` went **105,712 → 50,780 → 44,112 B** (−61,600 B, −58%). Amiga `.bss` fell in step
(107,640 → 87,212 B). All canonical gates green on both commits: `build_genesis.sh` rc=0,
clean `build_amiga.sh` rc=0, MSYS2 sweep `228 PASSED, 5 pre-existing REDs`.

### What the ROM actually does (and what it does not) — superseded by §5
- `platforms/genesis/output/rabuka_genesis.md` (4 MB, padded + checksummed) originally booted into a
  deterministic 300-turn AI-vs-AI smoke match. That was replaced by the interactive SGDK + shared
  `console_shell` port in §5 below.

---

## 5. Interactive SGDK Genesis port, stack/ABI fixes, and shared console speedups (2026-12-25)

### SGDK foundation & interactive console shell (`52089c59`)
- Replaced the hand-rolled bare-metal startup/VDP/allocator with **SGDK** (`research/SGDK`): its
  `sega.s` boot, canonical `rom_header.c`, `md.ld`, VDP/font/joypad/VBlank/SRAM, and `MEM_alloc`.
- `platforms/genesis/genesis_main.c` is now a thin `RbConsolePlatform` adapter (~160 lines) driving
  the same shared `console_shell.c` + `match_runner.c` as Saturn, Dreamcast, CD-i, and Amiga
  (PVP / VS AI / SOAK mode menu, 10-deck selector, full interactive match loop).

### 68000 / SGDK ABI, allocator, and ability-table fixes
- **`strcmp` / `strlen` 32-bit ABI override (`genesis_lib.c`, `build_genesis.sh`):** SGDK's `libmd.a`
  compiles `strcmp` returning `s8` (only writing `d0.b`, leaving garbage in the upper 24 bits) and
  `strlen` returning `u16`. Standard C11 callers reading 32-bit `d0.l` saw nonzero garbage, causing
  `strcmp(key, "triggers") == 0` in `vm.c` to fail on every ability decode. Overrode `strcmp`,
  `strlen`, `strcpy`, `strncpy`, `strcat`, `strchr`, `memcpy`, `memset`, and `memcmp` with standard
  32-bit C11 implementations in `genesis_lib.c` (linked before `libmd.a` via
  `-Wl,--allow-multiple-definition`).
- **`vsnprintf` & `realloc` (`genesis_lib.c`):** added `-` (left-align), `.precision`, and `l`/`z`/`p`
  support to `vsnprintf` (fixing `%-2d` / `%-11.11s` `va_list` desync that printed `(null)` action
  rows), and fixed `realloc` to read SGDK's exact `u16` block header instead of truncating at 64 B.
- **Deferred heap packing & `STACK_SIZE = 0x1E00` (`build_genesis.sh`):** SGDK's `MEM_free` set
  `needPack = TRUE`, forcing O(N²) full-heap `MEM_pack()` on every subsequent `MEM_alloc`. Staging
  `memory.c` with `needPack` deferred to miss-only and `STACK_SIZE = 0x1E00` (7,680 B vs 2,560 B
  default) reduced allocator thrashing and lowered `MEMORY_HIGH` from `0xE0FFFA00` to
  `0xE0FFE200` — **raising the heap ceiling** from ~2.8 KB to ~8.0 KB. **Correction (§6):**
  `STACK_SIZE` does *not* reserve or protect stack memory in SGDK; at initial SP `0xE0FFFE00`
  it left only `0xE0FFFE00 - 0xE0FFE200 = 7,168 B` of stack *above* the heap ceiling, so ability
  call chains still crashed by growing into live heap (§6).
- **Card→ability table fix (`tools/gen_gen_data_bin.py`, `src/core/card.c`) — fixes both Genesis & CD-i:**
  `emit_card_ab_header` previously indexed `cards.bin`'s string table with `RBKA_CARD_ABILITY_PAIRS[2*k]`
  (which are `abilities_strings.bin` indices), leaving most cards with 0 abilities. Fixed to index
  `abilities_strings.bin` via `RBKA_STRINGS_OFFSETS` and emit unpacked `RBKA_CDI_CARD_AB_FIRST` +
  `RBKA_CDI_CARD_AB_COUNT` (**1,908 ability cards / 2,460 ability entries**, 100% of pairs).

### Stack-frame & WRAM diet (host byte-identical)
Measured `objdump -d rabuka_genesis.elf` stack frames before vs after under `RB_PROFILE_TIGHT`:

| Function | Before | After | How |
|---|---:|---:|---|
| `allocate_and_verdict` (`live.c`) | 24,908 B | **504 B** | Heap-allocate `backtrack_allocs` only on fallback |
| `activate_wait_members` (`phase.c`) | 16,448 B | **392 B** | `owned[RB_STAGE_SIZE + RB_MAX_ZONE]` vs `RB_MAX_CARD_IDS` |
| `rb_execute_modify_required_hearts` (`score.c`) | 13,292 B | **< 1,000 B** | 32-bit FNV-1a hash array instead of `seen[64][192]` |
| `match_main_options` (`match_runner.c`) | 12,536 B | **~200 B** | Transiently `malloc`/`free` `plays` and `offers` |
| `pay_cost_move_cards` (`cost.c`) | 11,992 B | **3,824 B** | 32-bit FNV-1a dedupe + ROM `const char *` groups + heap `gate_filter` |
| `rb_match_ai_step` / `advance` / `choose` | 5,632–5,956 B | **124–652 B** | Shared `rb_match_set_scratch(opts)` + 1-slot `advance` check |
| `rb_matching_*` / `eval_location` (`util.c`, `condition.c`) | 4,116–4,156 B | **< 1,000 B** | Shrunk `RbCardFilter`/`LocalCardFilter` + heap-allocated in TIGHT |
| `rb_drain_ability_queue` (`ability_queue.c`) | 3,216 B | **400 B** | Compact `RbDrainSeen` (`player_id[4]`, cap 32 in TIGHT) |
| `rb_move_take_cards_from_standard_zone` (`move.c`) | 3,592 B | **1,528 B** | Transiently heap-allocate `RbCardFilter` in TIGHT |

### Shared console UX & 68000 speedups
- **Abilities always visible on Page 1 (`match_runner.c`):** `match_main_options` now emits stage/discard
  `Ability` activations right after `Pass`, before hand `Play` rows, so large hands can no longer
  crowd out abilities across Genesis, CD-i, Dreamcast, Saturn, or Amiga.
- **Flicker-free & instant UI (`console_shell.c`, `genesis_main.c`):** `rb_match_execute_option`
  executes `&opts[sel]` directly without rebuilding `rb_match_options`; UP/DOWN calls
  `draw_options_only()`; mode/deck menus no longer clear the screen on cursor moves; Genesis uses a
  28-row DJB2 shadow hash to skip unchanged `VDP_drawText` writes.
- **Hot-path 68000 optimizations:** O(1) pre-baked `RBKA_ROM_AB_OFF` in ROM (`gen_genesis_rom_data.py`,
  `data.c`), XOR-fold `copy_alias_hash` (eliminates `__mulsi3` on every card lookup), `-O2` +
  `-DRB_FREED_EFFECT_RING=0`, and paced AI bursts (Genesis `1`, CD-i `2`, Dreamcast `16`).

### Measured final ROM (`-O2 -DRB_ROM_STRINGS -DRB_PROFILE_TIGHT -DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -DRB_FREED_EFFECT_RING=0`)

| Section | Location | Size | WRAM cost |
|---|---|---:|---:|
| `.text` + `.rodata` (code + ROM blobs) | cartridge ROM (XIP) | 2,573,876 B | **0** |
| `.data` | copied ROM→WRAM | 124 B | 124 B |
| `.bss` (`GameState` + `opts[24]` + globals) | WRAM, zeroed at boot | 49,716 B | 49,716 B |
| stack + heap gap between `_bend` and initial SP `0xE0FFFE00` | WRAM | — | **7,168 B above `MEMORY_HIGH` + 8,016 B below `MEMORY_HIGH`** |

Verification of `52089c59`: `build_genesis.sh` rc=0 (`4,194,304 B`), host C gate
`60 PASSED, 0 RED/INCONCLUSIVE`, `profile_smoke.sh` (`match_runner` + `console_shell` under TIGHT)
passed, and a host `RB_ROM_STRINGS + TIGHT` ability probe verified `KIDOU TEST` (Page-1 `Ability`
option) and `TOUJOU TEST` (debut choice prompt).

> **Correction (2026-12-25):** the "7.5 KB stack" label in the earlier table was misleading (the
> usable stack above `MEMORY_HIGH` was `0x1C00` = **7,168 B = 7.0 KiB**, not 7,680 B, and had no
> guard band), and **host-probe verification did not exercise real emulator ability stacks**.
> On hardware / in Mednafen, triggering an ability black-screened and then changed colour.
> Root cause, evidence, and the verified fix are in **§6** below.

---

## 6. Genesis ability crash: stack growing into SGDK's heap (2026-12-25)

### 6.1 Symptom and reproduction

With the interactive `52089c59` ROM (`STACK_SIZE=0x1E00`), entering any ability on Genesis caused
the emulator to **black-screen and then change colour** and hang. It was 100% reproducible without
any user input by driving `rb_match_ai_step` directly from the ROM in Mednafen (deck 0 vs deck 1,
seed `0x1234`): the **8th AI step on turn 1** faulted on the `move_cards` path.

Chain captured by `-finstrument-functions` + SRAM ring logging:

```
rb_effect_move_cards
  -> rb_move_execute_move_cards_ported
     -> rb_move_resolve_cards_from_source          (frame 2,088 B)
        -> rb_move_take_cards_from_standard_zone   (frame 1,528 B)
           -> move_build_standard_zone_filter      (frame 616 B)
```

At entry to `move_build_standard_zone_filter` (before its own frame, `memset(f, 0, 2072)`,
`strncpy`, `atoi`, or `rb_decode_card_by_index`/`malloc`), the stack pointer was measured at
**`0xE0FFDDA8`** — **1,112 bytes below `MEMORY_HIGH` (`0xE0FFE200`)**, already inside live heap.
Uninstrumented runs then faulted deterministically with **Illegal Instruction** (vector 4,
`PC = 0xC`) or **Line-1010 Emulator** (vector 10, `PC = 0xA`) at exception frame SP
`0xE0FFE98E`. Reported free heap collapsed from **6,814 B** before the step to **1,742 B** inside
the handler, `%fp` was `0`, and stack words above the frame had been zeroed.

### 6.2 Root cause: SGDK `STACK_SIZE` is a heap ceiling, not a stack allocation

SGDK (`research/SGDK/src/memory.c`, `inc/memory.h`, `src/boot/sega.s`) does **not** reserve a
stack block when you raise `STACK_SIZE`:

- Boot sets initial SP to `__stack - USER_STACK_LENGTH` = `0xE1000000 - 0x200` =
  **`0xE0FFFE00`**. The CPU stack grows **downward** from there.
- `memory.c` uses `MEMORY_HIGH` (`0xE1000000 - STACK_SIZE`) as the **top limit of its heap**
  (`heapEnd`). Nothing stops SP from crossing `MEMORY_HIGH` or `heapEnd`.
- With `.data` 124 B + `.bss` 49,716 B, `_bend` was at **`0xE0FFC2B0`** (`sizeof(GameState)` alone
  is 33,116 B; `static RbMatchOption opts[24]` is another 2,976 B). That put:
  - **Heap:** `_bend` `0xFFC2B0` .. `MEMORY_HIGH` `0xFFE200` = **8,016 B (7.83 KiB)**.
  - **Stack above heap ceiling:** `0xFFE200` .. `0xFFFE00` = **7,168 B (7.0 KiB)**, plus SGDK's
    512 B system/user stack above `0xFFFE00`.

Once an ability call chain uses more than 7 KiB, its frames overwrite the **highest live heap
blocks and SGDK's `u16` block headers**. Subsequent `memset`/`strncpy` into those "heap" filters or
`MEM_free`/`MEM_alloc` metadata writes scribble back over stack frames. Return addresses get
replaced by small heap-header sizes (`0xA`, `0xC`, `0x18`), which is why the CPU jumps to tiny PCs
like `0xA` or `0xC` and raises Illegal Instruction or Line-1010. Increasing `STACK_SIZE` from
SGDK's `0x0A00` to `0x1E00` in §5 actually *shrank* this headroom problem only in appearance: it
gave the heap more room to hold data that the stack then overwrote.

### 6.3 Why the screen goes black and then changes colour

This is SGDK's linked crash handler, not VDP text drawing from the engine:

- SGDK's `config.h` sets `LEGACY_ERROR_HANDLER 0`, so `sega.s` exception vectors resolve to
  **MD Debugger v2.6** (`MDDBG__ErrorHandler`, `_Bus_Error`, etc., local `t` symbols in `libmd.a`
  — normal `busErrorCB` overrides do not intercept them).
- `MDDBG__ErrorHandler_SetupVDP` reprograms VDP registers, writes VDP control `0x40000010`
  (CRAM write address 0) and data `0` — **setting backdrop colour 0 to black** — and clears VRAM
  nametables: **black screen**.
- `MDDBG__Error_InitConsole` / `MDDBG__Console_Write*` then draw its coloured debug console:
  **colour change**.
- It finishes in `MDDBG__Error_IdleLoop` (`nop; bra .`), which looks like a permanent hang.

### 6.4 Why *any* ability crashed: stack-frame & heap-churn audit

Auditing `objdump -d` of the linked non-instrumented ELF showed dozens of functions with multi-KB
frames (m68k `RbCardFilter` = **2,072 B** under `RB_PROFILE_TIGHT`; `AbilityEffect` = **488 B**;
`RbChoice` = **1,232 B**; `RbAbilityResolver` ≈ **2.2 KB**):

| Function (source) | Frame (B) | Main stack contributors |
|---|---:|---|
| `rb_resume_with_choice_indices_impl` (`choice.c`) | 6,132 | local `RbAbilityResolver self` (~2.2 KB) + `RbChoice saved_pending` (1,232 B) + inlined helpers |
| `look_filter_matches` (`look.c`) | 5,340 | stack `RbCardFilter f` (2,072 B) + `LookAbilityBranch branches[8]` (~2.2 KB) + char buffers + inlined `rb_card_matches_characters` |
| `rb_execute_modify_score` (`score.c`) | 4,816 | `RbCardFilter sf` (2,072 B) **plus duplicate `RbCardFilter tsf = sf`** (2,072 B) + `cand[80]`/`recv[80]` |
| `rb_resolver_handle_reveal_selection` (`choice.c`) | 3,976 | local `RbChoice` copies + inlined helpers |
| `rb_emit_auto_ability_choice` (`game_state_abilities.c`) | 3,916 | `RbChoice ch` (1,232 B) + local buffers / inlined copies |
| `pay_cost_move_cards` (`cost.c`) | 3,824 | inlined `cost_filter_desc` (`char parts[8][192]` = 1,536 B) + buffers + cost temporaries |
| `rb_move_prompt_fill_filtered` (`move.c`) | 3,224 | stack `RbCardFilter f` (2,072 B) + `groups[8][64]` (512 B) + `cards[80]`/`idxs[80]` |
| `rb_evaluate_success_zone_constant_modifiers` (`modifiers.c`) | 3,156 | filter locals + int arrays |
| `rb_constant_per_unit_units` (`util.c`) | 3,120 | stack `RbCardFilter f` (`util.c:3242`) + local arrays |
| `rb_effect_select_effect` (`draw.c`) | 3,052 | stack `RbCardFilter sf` (`draw.c:903`) + buffers |
| `distinct_character_compound` (`condition.c`) | 2,992 | local arrays / inlined matchers |
| `rb_move_resolve_cards_from_source` (`move.c`) | 2,088 | branch `RbCardFilter f` (`move.c:2109`) + `AbilityEffect committed = *e` (488 B) |
| `cost_filter_desc` (`cost.c`) | 1,656 | `char parts[8][192]` (1,536 B) though output is capped to 120 B |
| `rb_move_take_cards_from_standard_zone` (`move.c`) | 1,528 | `stage_groups[8][64]` (512 B) + three `int[80]` arrays (960 B) |
| `sc_card_matches_group` (`score.c`) | 1,924 | `gn/un[256]` + `names/nn/extra/en/buf[512]` + `tn[256]` |
| `rb_card_matches_characters` (`util.c`) | 1,548 | `card_names[1024]` + `buf[256]` + `norm_name[256]` — yet max real card-name CSV is **93 B** |

Engine-wide there were **36** local stack `RbCardFilter` declarations, **43** local `RbChoice`
declarations, **15** by-value `AbilityEffect x = *y` stack copies, and 10 local
`RbAbilityResolver` structs in `choice.c`. Almost every ability family (`modify_score`,
`pay_cost`, `move_cards`, `look_and_select`, constant modifiers, choice handlers) had a chain
capable of exceeding 7 KiB once outer executor, drain, and compound-sequential frames were added.

**Secondary heap churn on an 8 KB heap (fixed alongside the stack diet):**
1. **Impossible lazy `seen` mallocs:** `sc_apply_distinct` (`score.c`) allocated
   `96 * RB_MAX_ZONE = 7,680 B` once, and `rb_dedupe_by_normalized_name`,
   `rb_count_distinct_member_name_units`, `rb_filter_distinct`, `matching_ids_filtered`'s
   `excl_names`, and `rb_max_distinct_names` (`util.c`) each requested
   `256 * RB_MAX_ZONE = 20,480 B` via a lazy `static char (*seen)[256]` pointer.
   A 20 KB block can *never* fit in an 8 KB heap; 7.68 KB effectively never fits. Every call
   failed (`seen` stayed `NULL`, taking the OOM fallback), which made `MEM_alloc` run full-heap
   `pack()` on every subsequent miss — O(ability × heap) CPU thrashing.
2. **`Card.name` `strdup`/`free` on every card decode:** `rb_decode_card_by_index` duplicated
   `rb_card_string(name_idx)` onto the heap for every candidate card checked in every filter loop,
   then `rb_free_card` freed it immediately. Under `RB_ROM_STRINGS`, `rb_card_string` already
   returns a direct pointer into `rom_card_strings.bin` in cartridge ROM, so this heap traffic was
   pure churn and fragmentation.
3. Byte-wise `memcpy`/`memset` overrides in `genesis_lib.c` copied 2 KB struct zeroings one byte at
   a time on a 7.67 MHz 68000.

### 6.5 Fix strategy (implemented below; measured verification in §6.6)

- **Move heavy stack structs off the stack in `RB_PROFILE_TIGHT` without leaking on early exits:**
  a `RB_TIGHT_HEAP_VAR` helper using GCC's `__attribute__((cleanup(...)))` frees heap storage on
  *every* scope exit (`return`, `break`, `continue`, `goto`) while `#define f (*f_heap)` /
  `#undef` keeps non-TIGHT host code paths (and `sizeof(GameState)` layout pin) unchanged.
  Target the top stack filters, `RbChoice`/`RbAbilityResolver` locals, and by-value
  `AbilityEffect` copies first.
- **Size string buffers from measured database maxima** (not 512/1024 B defaults): max raw card
  name = 104 B (whitespace-stripped `rb_card_get_card_names` = **93 B**), max `characters` CSV =
  **72 B**, max `ability_filter_triggers` CSV = **44 B**, max `identities` = **68 B**.
- **Eliminate TIGHT `seen` heap allocations:** replace `char[256]`-per-entry `seen` tables with
  32-bit FNV-1a hash arrays (`uint32_t[RB_MAX_ZONE]` = 320 B), matching the existing
  `ScPerUnitFilter.seen` TIGHT precedent — no heap allocation, no `pack()` storms.
- **Zero-copy ROM `Card.name` under `RB_ROM_STRINGS`:** point `out->name` at `rb_card_string(...)`
  directly and skip freeing `name` in `rb_free_card` (all engine writers of `Card.name` go through
  `rb_decode_card_by_index`). Host non-TIGHT keeps `strdup`/`free` ownership.
- **Guard the stack–heap boundary:** lower SGDK's `heapEnd` by a guard band filled with a canary
  pattern and check it every yielded frame (`gen_yield_frame`) plus stack-pointer floor tracking,
  reporting violations to VDP + SRAM instead of dying silently. Rebalance `STACK_SIZE` using
  **measured** post-diet stack high-water rather than guesswork.
- **Build-time stack-frame budget check:** emit `-fstack-usage` during `build_genesis.sh` and fail
  the build on unexpected large static frames, and speed up `genesis_lib.c` `memcpy`/`memset` with
  word/long copies on even-aligned pointers.

### 6.6 Implemented measures and verified result (2026-12-25)

Every `RB_PROFILE_TIGHT` path is guarded by `RB_TIGHT_HEAP_VAR`, `RB_TIGHT_HEAP_COPY`,
`RB_TIGHT_HEAP_ARRAY`, and `RB_TIGHT_HEAP_2D` macros in `rabuka.h` that use GCC
`__attribute__((cleanup(...)))` to heap-allocate large locals and free them on *every* scope exit
(`return`, `break`, `continue`, `goto`), with `#define f (*f_heap)` / `#undef f` bridging non-TIGHT
host paths so `sizeof(GameState)` stays pinned at `RB_GAMESTATE_BYTES_PINNED = 48,992 B`.
By-value 488 B `AbilityEffect` returns were eliminated with `..._into(..., AbilityEffect *out)`
variants (`both_variant_into`, `clone_cost_into`, `apply_modify_cost_to_ability_cost_into`,
`clone_effect_into`). The conversions cover `misc.c`, `resolver.c`, `data.c`, `util.c`, `move.c`,
`move_missing.c`, `state.c`, `compound.c`, `choice.c`, `condition.c`, `rules.c`, `score.c`,
`ability_effects.c`, `game_state_core.c`, `modifiers.c`, and `match_runner.c`.

**Measured static frames (`-fstack-usage`, all 49 engine sources):**

| Metric | Before diet | After diet |
|---|---:|---:|
| Largest static frame | **6,132 B** (`rb_resume_with_choice_indices_impl`); 5,340 B `look_filter_matches`, 4,816 B `rb_execute_modify_score` | **872 B** (`eval_appearance_stage.isra`) |
| Build-time frame budget (`FRAME_LIMIT`) | none | **1,024 B** (hard fail on exceed) |

Top remaining frames (all dynamic/bounded, all ≤ 872 B):
`eval_appearance_stage.isra` 872, `eval_location.part.0` 836, `eval_comparison_inner` 828,
`rb_rules_execute_modify_cost` 824, `rb_resolver_handle_revealed_cards_selection` 796,
`rb_generate_action_candidates` 792, `rb_play_time_cost_hook` 776, `get_count_for_condition` 768,
`rb_execute_modify_score` / `rb_effect_reveal` / `rb_effect_draw_card` 756 B.

**Guard-band layout (staged `memory.c`, `sgdk_glue.h`):**

```
0xE1000000  RB_GEN_TOP           top of WRAM
0xE0FFFE00  boot SP              __stack - USER_STACK_LENGTH
0xE0FFE200  RB_GEN_STACK_CEIL    top of SGDK STACK_SIZE (0x1E00 = 7,680 B)
            [512 B canary band = 0xAA55AA55, RB_GEN_GUARD_SIZE = 0x0200]
0xE0FFE000  MEMORY_HIGH = RB_GEN_HEAP_TOP   heap ceiling
0xE0FFBF14  _bend                            ~7.4 KB live heap below canary
```

`rb_stack_canary_init()` fills the 512 B band with `0xAA55AA55`; `rb_stack_canary_check()` scans
it every yielded frame (`gen_yield_frame`), tracks min-SP / min-free, and on first violation writes
`0xBA` + hit count to SRAM bytes 6–7 and lights `! OVF` on VDP diag row 26 (`F:… M:… SP:… OK/OVF`).
`genesis_lib.c` `memcpy`/`memset` now widen even-aligned runs to `uint32_t`/`uint16_t`.

**Final ROM (`build_genesis.sh`, `-O2 -DRB_ROM_STRINGS -DRB_PROFILE_TIGHT
-DRB_FEAT_DESC_TEXT=0 -DRB_FEAT_RULE_LOG=0 -DRB_FREED_EFFECT_RING=0`):**

| Section | Size | WRAM cost |
|---|---:|---:|
| `.text` + `.rodata` (XIP cartridge ROM) | 2,588,644 B | **0** |
| `.data` | 132 B | 132 B |
| `.bss` | 48,784 B | 48,784 B |
| ROM image padded | 4,194,304 B, checksum `0x3D9A` | — |

**Verification (all green):**
- `build_genesis.sh` rc=0, `Stack frame audit: max=872 B, budget=1024 B`, checksum `0x3D9A`.
- **Mednafen 30-match auto-AI soak** on a diagnostic ROM built from the identical engine objects +
  staged `memory.o` + active per-step canary check: **`done=0x55`** (all 30 matches completed),
  `canary_bad=0x00`, `hits=0`, `min_free=924 B`, `min_sp=0xE0FFFB90` (>1.6 KB above the stack
  ceiling), exception marker `0x300=0x00` (no Illegal Instruction / Line-1010 / address error).
  SRAM byte mapping on 68000 is `b[2*k+1]` (SGDK `SRAM_writeByte` writes to odd SRAM bytes).
- Host C gates: `tools/profile_smoke.sh` **ALL 3 PROFILES × 3 SUITES PASSED**;
  `tools/run_all_parallel.sh 4` **60 PASSED, 0 RED/INCONCLUSIVE** (includes
  `RB_GAMESTATE_BYTES_PINNED` exact layout check).
- Remaining build warnings (`RB_SETUP_MAX_DOUBLE_BATON` redefinition, two `const`-discard) are
  pre-existing and non-fatal.

**Outcome:** the black-screen → colour-change crash is eliminated — ability activations no longer
overflow the stack into the heap, the canary guard never trips across a full soak, and ~1.6 KB of
stack headroom plus ~924 B of free heap remain at the worst measured point.

---

## 7. 2027-01-02 addendum — what the engine actually requires, and the real floor

This addendum corrects §1/§3.1 after a fresh audit of `engine_c_wip` (the
"32-bit ints, 64-bit masks, malloc, deep recursion, large flat address space"
sentence describes the current C port, not the rules). Measured on the 2027-01-02
tree (3,006 cards -> 1,143 unique abilities / 2,460 ability entries).

### 7.1 What genuinely needs more than a 16-bit flat machine

- **The card corpus is ~1.7 MB of read-only data**: `cards.bin` 729 KB,
  `abilities_strings.bin` 858 KB (24,520 strings, 596,107 chars, longest 362),
  ability bytecode 116 KB, `gen_data` 40 KB. It only needs to be *addressable*
  (banked ROM / far pointers) and can be XIP — it is not RAM.
- **Bit-width**: card ids run 0..3,005 (12 bits). The largest integer anywhere
  in `abilities.json` is 3,006. The only genuine wide-word needs are a dedupe /
  state hash and the 4,096-bit `deployed_this_turn` sets — and both are design
  choices, not rules requirements (see §7.2).
- **Max condition/effect nesting is 4** across the whole corpus — recursion
  depth is not a requirement.

### 7.2 What is implementation artefact (not required)

- **i64 decode in `src/ability/vm.c`**: every integer tag is read as `int64_t`
  because the Rust wire schema uses i64. Values are <= 3,006; i16/u16 suffices.
- **64-bit group-name frontier** in `src/ability/util.c:2515`
  (`unsigned long long frontier[1024]`) is a bitset over 64 names; the game has
  ~5 known groups — could be u16.
- **64-bit state** in `rabuka.h` / `core/game_state_loop.c` / `core/card.c`:
  `RbLcg { uint64_t state }` (a 16-bit LFSR would do), 64-bit FNV-1a state hash
  and card-pair fingerprint, and `deployed_this_turn[2][(RB_MAX_CARD_IDS+63)/64]`.
- **malloc/realloc**: ~70 files, ~400 call sites, because the port turned Rust
  `Vec`s into growable arrays; the TIGHT profile already pins measured peaks
  (queue 12/12, appeared 16/16, deck 60, energy 12) that a static arena or bump
  allocator can hold.
- **32-bit `int` everywhere**: 1,026 `int32_t` + 1,011 `uint32_t` uses against
  214 `int16_t` + 152 `uint16_t`. The data (counts <= 60, ids <= 3,006) fits
  16 bits.
- **`.text` size** (668 KB Genesis / 460-586 KB 68000) is the C port of an
  interpreter, not a floor; Path B's ~30-45 KB VM remains the target.

### 7.3 Corrected floor

§3.1's "irreducible ~4-8 KB" is the floor of *this* struct model (measured
queue/choice/continuation structs), not of the rules. A compact clean-room VM
working state over the 144 physical cards (2 x (60 deck + 12 energy deck)):

| State | Compact size |
|---|---:|
| 144 card slots x 2 B id | 288 B |
| per-card location/orientation (1 B each) | 144 B |
| deck order (2 x 60) | 120 B |
| turn/phase/seat/counters | ~24 B |
| active modifiers | ~64 B |
| gained abilities / invalidations / prohibitions | ~64 B |
| use-limit set (sparse or ~1,143-bit) | 8-144 B |
| ability queue 12 x 4 B | 48 B |
| event log 32 x ~8 B | 256 B |
| active choice + continuation | ~96 B |
| reveal/look pool <= 60 ids | 120 B |
| RNG + hash + loop detect | ~8 B |
| **Total** | **~1.2-1.4 KB** |

So a plausible target is **~1-2 KB working state** (bit-packed ids, derived
locations, sparse use-limits push it lower). That makes Game Boy (8 KB WRAM)
and NES with 8 KB cart WRAM comfortable; SNES (128 KB) already is. The 1 KB
machines (SG-1000, ColecoVision, Vectrex) stay marginal even at ~1 KB because
of the 256-byte hardware stack and VM overhead. The figure is an estimate, not
a measurement — nobody has built Path B yet.

### 7.4 SNES toolchain note

The SNES is not unbuildable in C: PVSnesLib uses `816-tcc` (a TinyCC 65816
port) + `816-opt` + WLA-DX; OpenSNES (2025) uses `cproc` + QBE; Calypsi ships
a 65816 `--target=SNES` ISO C99 compiler (hobby-free). There is still no
upstream GCC/LLVM 65816 backend (llvm-mos issue #32, with a fork in progress).
None of these can compile `engine_c_wip` as-is (32-bit ints, i64, malloc, deep
call stacks) — the Path B VM is the route for this tier.

### 7.5 Dead links in this doc

`RAM_AUDIT_2026-12-23.md` and `ENGINE_STRATEGY.md` referenced above no longer
exist in the tree.


