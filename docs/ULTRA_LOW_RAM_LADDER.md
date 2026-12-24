# Ultra-Low-RAM Hardware Ladder & Reality Check (2026-12-24)

> **Status:** Dated engineering assessment (2026-12-24). Companion to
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

---

## 2. The hardware ladder below CD-i (1 MB)

| Tier / System | CPU | RAM / VRAM | Media / XIP | Real-world card-game precedent | Loveca C-port reality |
|---|---|---|---|---|---|
| **Amiga 500** (512K+512K / Fast) | 68000 @ 7.1 MHz | 512 KB Chip + 512 KB+ Slow/Fast | Floppy (880 KB ADF) / HDF — **no XIP** | Many board/card games; crisp 640×256 2bpp (40 KB Chip) | **Built today** (`platforms/amiga/`). Strict 1 MB needs on-demand `cards.bin` + `DESC_TEXT=0`; stock 512 KB needs hunk overlays because `.text` alone is ~460 KB. |
| **Sega 32X** | Dual SH-2 @ 23 MHz | **256 KB SDRAM** + 256 KB VRAM | **4 MB Cart ROM (XIP)** | — | **Cleanest sub-1 MB stepping stone.** XIP removes `.text` + blobs from RAM; `sh-elf-gcc` + `m68k-elf-gcc` already installed; `ares`/PicoDrive need no external BIOS. |
| **Sega Genesis / Neo Geo** | 68000 @ 7.67 / 12 MHz | **64 KB WRAM** + 64 KB VRAM | **4 MB+ Cart ROM (XIP)** | Modular tile frames + cropped 4bpp portraits (~1 KB compressed) | **Stretch target.** Currently ~2.2× over 64 KB (`GameState` 43 KB + `.bss` 67 KB + stack). Needs match-local `uint8_t` IDs + pointer-free ROM IR + ordinal state. |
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
- Today's C engine (`GameState` 43 KB + `.bss` 67 KB + heap + stack ≈ 140 KB) **already boots and plays on CD-i and Amiga** because they have 1–2 MB RAM and a filesystem.
- Genesis has a hard **64 KB** ceiling and zero OS/libc. It is easier *for art/ROM XIP*, but **harder for the current C engine** until match-local IDs + ROM-resident pointer-free IR land.

### 6. Auto-generating card text from opcodes is not free
- Generating readable Japanese/English prose for 1,143 nuanced Loveca abilities is essentially what `src/ability/describe.c` already does — and `describe.c` alone costs **~66 KB of `.text`** on 68000. On 8-bit/16-bit, the practical approach is short iconographic summaries or compressed pre-baked strings in banked ROM.

### 7. 8-bit C toolchains (`cc65` / `sdcc`) cannot compile `engine_c_wip` as-is
- `engine_c_wip` relies on 32-bit/64-bit arithmetic, 32-bit pointers, deep call stacks (16–32 KB), and recursive walkers. A 6502 has a **256-byte hardware stack** and slow emulated software stack.
- Anything below **16/32-bit flat-address GCC targets** (68000 / SH-2 / ARM7 / MIPS) is not a profile flag on `engine_c_wip` — it would be a separate clean-room engine (or a stripped subset of Loveca).
