# CD-i port feasibility (2026-12-24)

> **Status: dated feasibility assessment, NOT an active work order.** This record
> captures the CD-i hardware/RAM/emulator analysis of 2026-12-24. It is a
> re-assessment of the existing bare-metal skeleton in
> [`engine_c_wip/platforms/cdi/`](../engine_c_wip/platforms/cdi/build_cdi.sh).
> Note the tension with the canonical plan: [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md)
> §5.1 currently states "Intermediate C targets (CD-i, PS1) were deleted
> 2026-12-16; do not plan around them". That line has not been updated by this
> assessment; see §5 below.

**Verdict:** CD-i is genuinely doable and **CeDImu** makes debugging viable, **if**
you either target **2 MB (DVC)** with CD streaming or treat **stock 1 MB CD-i**
as the forcing function to build `RB_PROFILE_EMBEDDED` + CD streaming (which
also unlocks **stock 2 MB Saturn** and **PS1** at the same time).

---

## 1. Is CD-i actually possible? (Honest RAM math)

We already have a bare-metal skeleton in
[`engine_c_wip/platforms/cdi/`](../engine_c_wip/platforms/cdi/build_cdi.sh), and
`m68k-elf-gcc` 13.2.0 is already installed locally (`SCC68070` is 68000-compatible,
15.5 MHz).

The catch is that CD-i is a **disc console** (no cartridge ROM XIP), so
**everything** — program `.text`/`.rodata`, `.data`, `.bss`, `GameState`, heap,
stack, video framebuffer, and CD-RTOS — has to share RAM:

| Component | Current Size (m68k `-Os`) |
|---|---:|
| Engine `.text` + `.rodata` | ~750–900 KB |
| Engine tight `.bss` + `GameState` | ~170 KB |
| Match heap (live / peak) | ~180–286 KB |
| CD-RTOS + VDSC framebuffer + stack | ~100–150 KB |
| **Total (with CD streaming of card blobs)** | **~1.2 – 1.5 MB** |

- **Stock 1 MB CD-i (992 KB usable in [cdi.ld](../engine_c_wip/platforms/cdi/cdi.ld)):**
  **Does NOT fit today** — `.text` + `.rodata` alone eats ~80–90% of the whole 1 MB.
  To fit stock 1 MB you must:
  1. Do **Part 1 (`RB_PROFILE_EMBEDDED`)** to strip ~400–500 KB of `.text`/`.rodata`
     (compile out the 261 `getenv` + 539 `fprintf` sites, `describe.c`,
     `choice_renderer.c`, Japanese strings),
  2. **Stream cards/abilities from CD** (load only the ~120 deck cards + their
     ~40 abilities instead of all 3,006 cards / 1.6 MB blobs),
  3. Add `rb_game_destroy()` so heap stays bounded (~150 KB).
- **2 MB CD-i (with the 1 MB Digital Video Cartridge / DVC):** **Fits once CD
  streaming + `rb_game_destroy()` exist** (same 2 MB class as PS1 and stock Saturn
  without the 4 MB DRAM cart).

## 2. Emulators (good homebrew debugging exists)

- **CeDImu** (open-source C++, GitHub) — **best for homebrew development**. Built-in
  68070 CPU debugger, VDSC video-plane viewer, memory logs, and CD-RTOS syscall
  tracing.
- **MAME (`cdimono1` driver)** — gold-standard hardware accuracy (requires CD-i
  BIOS ROMs).
- **Same CDi (`same_cdi_libretro` in RetroArch)** — MAME's CD-i driver wrapped as a
  RetroArch core for quick `.chd`/`.iso` testing.

## 3. The practical catch

Unlike Saturn (Jo Engine), N64 (libdragon), PS1 (PSn00bSDK), or GameCube
(devkitPPC), CD-i has a **much thinner homebrew SDK**:

- The existing [`cdi_main.c`](../engine_c_wip/platforms/cdi/cdi_main.c) is only a
  bare-metal link/size test — a real bootable disc needs a **Green Book CD-i ISO**
  with an **OS-9 module header** and **CD-RTOS traps** (`_os_open`/`_os_read` for
  CD sectors, VDSC display-control `dc_exec` for text/video, `pt_coord` for
  controller/pointer).

---

## 4. What the existing skeleton actually contains (verified 2026-12-24)

Inventory of [`engine_c_wip/platforms/cdi/`](../engine_c_wip/platforms/cdi/), for
context when answering follow-up questions:

| File | Role |
|---|---|
| `build_cdi.sh` | Cross-build script (uses `m68k-linux-gnu-gcc`/`-size`/`-objcopy`, `-Os -ffreestanding -nostdlib -m68000`, `--gc-sections`; optional `host` arg sets `-DCDI_HOST`). Full engine `SRC` list minus `src/main.c`; links `crt0.o`, `cdi_lib.o`, `cdi_main.o` + `-lgcc`. |
| `cdi.ld` | 1 MB RAM map: `ORIGIN 0x8000`, `LENGTH 0xF8000` (992 KB). `.text`+`.rodata`+`.got`, `.data`, `.bss`, `__stack` at top of RAM (`0x100000`). |
| `cdi_main.c` | `cdi_main()` calls `rb_load_streaming("engine_c/src", cdi_read)` then runs a 100-turn AI-vs-AI smoke loop; `cdi_read` returns `NULL` on target (forces `rb_load_streaming -> rb_load`, revealing libc surface), PC `fopen` fallback under `CDI_HOST`. |
| `cdi_lib.c` | Minimal bare-metal libc: 4 KB bump-arena `malloc`/`free`(no-op)/`calloc`/`realloc`, mem/string ops, no-op stdio stubs, `rand`/`srand` routed to `rb_rand`/`rb_seed`. No CD-RTOS syscalls yet. |
| `crt0.S`, `link_test.sh`, `probe.sh`, `sizes.sh` | Startup / link/size probing helpers. |

Key gap vs. the analysis: `cdi_read` is a stub returning `NULL`, `cdi_lib.c` has
no `_os_open`/`_os_read`/`dc_exec`/`pt_coord` traps, and there is no Green Book /
OS-9 disc packaging — so the skeleton is a link/size test only, not a bootable
disc.

## 5. Relation to the canonical plan

- [C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) §5.1 marks CD-i (and PS1) as
  "deleted 2026-12-16; do not plan around them". This assessment reverses the
  feasibility question for CD-i specifically; the owner has not yet amended §5.1.
- The three prerequisites for stock 1 MB CD-i (`RB_PROFILE_EMBEDDED`, CD streaming,
  `rb_game_destroy()`) are the same work items that §5.3 identifies for dropping
  Saturn's 4 MB DRAM cart and that the PS1 target (§6, "#3") shares. `rb_game_destroy()`
  is also listed as a current Saturn pain point (§5.3 step 1 / SOAK ~1.6 MB).
- Relevant background measurements: `engine_c_wip/docs/RAM_AUDIT_2026-12-23.md`
  and `engine_c_wip/LOWRAM_PROFILE.md` (card blobs `cards.bin` 728 998 B +
  `abilities_strings.bin` 857 966 B ≈ 1.6 MB).

---

## 6. Comparison with the current Rust GBA port (2026-12-24)

The existing GBA port is the single best reality check on CD-i's RAM math, because
it already ships the **entire game** (menus, deck builder, RPS, mulligan, full
match) in **288 KB of RAM** (32 KB IWRAM + 256 KB EWRAM) while its ROM is ~29.5 MB
(`platforms/gba/output/rabuka_gba.gba` = 29,476,204 B). The crucial structural
difference: **GBA has 32 MB of cart ROM (XIP) but almost no RAM; CD-i has ~650 MB
of CD but only 1–2 MB of RAM.** On both, the 32 MB figure is *storage*, not RAM.

### 6.1 What actually fills the 29.5 MB ROM (measured)

Baked card art (`platforms/gba/baked/card_art/`, 10,413 files for 2,082 cards,
23,539,984 B on disk; generated `src/card_art_gen.rs` is 2,388,563 B of
`include_bytes!` glue) is ~95% of the ROM. Per-kind baked bytes:

| Kind | Format | Compressed bytes | Share |
|---|---|---:|---:|
| `tiles_*` (detail 96×144, 8bpp, zlib) | deflate-9 | 16,048,340 B | ~68% |
| `stage_*` (34×48 front) | BIOS LZ77 | 3,624,415 B | ~15% |
| `front_*` (24×32 hand front) | BIOS LZ77 | 1,624,184 B | ~7% |
| `wait_*` (32×24 waited front) | BIOS LZ77 | 1,563,932 B | ~7% |
| `live_*` (22×16 live front) | BIOS LZ77 | 678,256 B | ~3% |
| `master_pal.bin` (240 RGB15) | raw | 480 B | — |

Energy cards are generated by the engine and not baked. `tools/bake_card_art.py`
documents the compression tradeoff measured over 1,809 cards: raw 32.8 MB →
BIOS LZ77 25.9 MB → deflate-9 18.9 MB → zstd-19 18.3 MB. Dithered 8bpp art has
~6.41 bits/symbol order-0 entropy, so LZ77 alone barely compresses; deflate's
Huffman stage is what makes it pay. Bit-depth modes: 8bpp/240 colors ≈ 29.1 MB,
5bpp/32 colors ≈ 21 MB, 4bpp/16 colors ≈ 10.3 MB.

### 6.2 What the GBA port does with that data

- **Engine feature `gba`** = `no_std + bytecode_abilities + compact_all`
  (`engine/Cargo.toml:195`) — the *exact* class of compile-time flags CD-i's
  `RB_PROFILE_EMBEDDED` would need on the C side.
- **ROM-resident, RAM-frugal:** all card art and ability bytecode live in cart
  ROM; only the two selected decks' cards enter the runtime set. Detail art is
  inflated on demand (zlib via `miniz_oxide`, already linked for the ability VM)
  and cached; fronts use an in-tree pure-Rust `lz77_decompress_wram`.
- **Shared master palette** (240 colors, one 480 B blob) — per-card `pal_*.bin`
  files (985,905 B of byte-identical copies) were deleted; the runtime builds all
  16 OBJ palettes from `MASTER_PAL`.
- **Full front end:** sprite-object text renderer (`display.rs`, 16×16 sprites,
  capped at 128 OAM objects), separate Board/Action views, D-pad cursor, focused
  card detail with baked 8bpp art, hierarchical deck builder with 8 SRAM custom
  decks, shared Series→Rarity→Card ordering with the web exporter.
- **Runtime constraints are video, not ROM:** 96 KB VRAM (agb's 4bpp BG pool is
  1,022 tiles + 1,024 OBJ slots), OAM 128-object cap, and a baked font of 952
  glyphs (3,584 tiles = 114 KB) that had to be handled specially to avoid a VRAM
  exhaustion panic (`VRAM_BUDGET.md`).
- Status: boots and plays the full flow stable in mGBA; no audio, not hardware
  soak-tested, on-board card fronts and richer zone highlighting still open.

### 6.3 What more can be done on GBA

- **4bpp/16-color art** → ~10.3 MB (two-thirds cut), or 5bpp/32-color → ~21 MB,
  at some visual quality loss; the baker already supports both.
- **Bake only deck-reachable cards** instead of all 2,082 non-energy cards (the
  baker currently calls `all_non_energy_card_nos()` at full set — line 1026),
  or ship a fixed set of built-in decks and drop the deck builder's full corpus.
- **zstd-19** saves ~570 KB more but needs a ~40 KB `no_std` decoder and ~3.5×
  slower decode on the 16.78 MHz ARM7 — judged not worth it.
- **On-board card fronts** (currently only the focused detail view shows art),
  richer zone highlighting, audio, hardware soak testing.
- **Shared palette / glyph subsetting discipline** (as on Saturn's 1,089-glyph
  Japanese font) to keep VRAM bounded.

### 6.4 What this proves for CD-i

1. **The engine + full game logic fit in ~288 KB RAM.** CD-i's 1 MB is ~3.5×
   that. The CD-i problem is *not* gameplay RAM — it is the C build's ~750–900 KB
   `.text`/`.rodata` (debug/stdio/Japanese strings) plus the lack of a CD loader.
   `RB_PROFILE_EMBEDDED` is the lever that brings C down to GBA-like compactness.
2. **GBA already solves the "which cards are live" problem** — deck-local runtime
   set + on-demand inflate + shared master palette. Porting that *pattern* to CD-i
   (bounded cache + CD reads) is the same §5.3 Saturn CD-streaming work.
3. **CD-i's CD makes art essentially free** (~650 MB vs GBA's 32 MB ceiling): the
   entire 29.5 MB GBA bake fits on one CD ~20× over. So CD-i does *not* need GBA's
   aggressive 4bpp/quantization compromises to fit art on disc — it needs only
   enough RAM to cache the active decks' fronts + one decoded detail portrait, and
   a loading pause at turn boundaries. The binding constraint shifts from *storage*
   to *transfer latency + decode RAM*.

---

## 7. Peer-era disc consoles and their games: what we can learn

The CD-i was not loved, but it was part of a whole early-1990s wave of
**CD-ROM consoles with ~1–2 MB of RAM** where the disc held hundreds of MB and
RAM was the scarce resource. Those platforms shipped real, deep games — including
card/board/strategy titles — under constraints very close to CD-i's.

### 7.1 The peer set (hardware)

| Console | Year | CPU | RAM | Media | Notable |
|---|---|---|---|---|---|
| **Philips CD-i** | 1991 | SCC68070 (68000) 15.5 MHz | 1 MB (2 MB w/ DVC) | CD | OS-9/CD-RTOS; ~200 titles, mostly multimedia/FMV/educational |
| **Commodore CDTV** | 1991 | 68000 7.16 MHz | 1 MB | 1× CD | AmigaOS 1.3; same "multimedia appliance" market as CD-i, commercial failure |
| **Sega CD / Mega-CD** | 1991 | 68000 12.5 MHz | ~0.8 MB program + 0.25 MB VRAM + cache | 1× CD | 200+ titles; deep RPGs/adventures (`Sonic CD`, `Lunar`, `Snatcher`, `Popful Mail`) alongside FMV (`Night Trap`) |
| **Amiga CD32** | 1993 | 68020 14 MHz | 2 MB | 1× CD | Amiga ports, strong 2D library in Europe |
| **3DO** | 1993 | ARM60 12.5 MHz | 2 MB + 1 MB VRAM | 2× CD | `Myst`, `Alone in the Dark`, `Star Control II`, `Super SFII Turbo`, `Need for Speed`, `Gex`, `Return Fire`; long load times, FMV-heavy early library |
| **Neo Geo CD** | 1994 | 68000 12 MHz | 2 MB main (+ large VRAM) | 1× CD (2× CDZ) | Full arcade sprite ports (`KOF`, `Samurai Shodown`) with notorious inter-round loading on the 1× drive |
| **Sega Saturn** | 1994 | 2× SH-2 28 MHz | 2 MB work + 1.5 MB VRAM | 2× CD | **Culdcept** (1997), huge 2D arcade port library |
| **PlayStation 1** | 1994 | R3000A 33.9 MHz | 2 MB | 2× CD | Massive CD library, 2 MB-class streaming reference |

### 7.2 The games most relevant to a card/board game

- **Culdcept (Sega Saturn, 1997, Omiya Soft)** — the closest genre analogue: a
  Monopoly-meets-Magic:-The-Gathering board/card strategy game with a large card
  pool and ability text, running on a **2 MB** CD console. Direct precedent that a
  card game with hundreds of distinct cards and abilities is viable on a 2 MB
  early-90s disc machine.
- **Lunar: The Silver Star / Eternal Blue, Snatcher, Popful Mail (Sega CD)** —
  large illustrated RPGs/adventures on **68000 + <1 MB RAM + 1× CD**, streaming
  art, dialogue, and audio off the disc with loading between areas. Shows that
  turn/scene-based pacing hides 1× CD latency.
- **Neo Geo CD fighting/arcade ports** — large sprite sets streamed from a slow
  1× CD into 2 MB RAM, with explicit loading screens between rounds. The clearest
  demonstration that "preload current scene, swap at a boundary" works on hardware
  far tighter than CD-i's disc capacity.
- **3DO / CD-i / CDTV FMV titles** (`Night Trap`, `Mad Dog McCree`, `D`,
  `The Daedalus Encounter`) — the *cautionary* pattern: spending CD capacity on
  full-motion video at the expense of gameplay and interactive depth.

### 7.3 Lessons to apply

1. **Separate program from data, and load only the active set.** Every successful
   CD-era deep game (Culdcept, Lunar, Neo Geo CD ports) kept code + current match
   state in RAM and streamed the large asset pool from CD. GBA proves our engine
   logic needs ~288 KB; CD-i's 1 MB is ample once `.text`/`.rodata` is stripped.
2. **A turn-based card game is the *ideal* genre for CD streaming.** Loads happen
   at natural boundaries (match start preloads both decks, detail art fetched on
   focus change, ability bytecode from a compact IR blob) — never mid-animation.
   This is the same reasoning as Saturn §5.3.
3. **Budget for latency, not just bytes.** 1× CD ≈ 150–300 KB/s plus ~0.5–1 s
   seeks; a 14 KB detail portrait is cheap in bytes but costly in seek time. Use
   loading screens and synchronous fetches between turns, and a fixed-size LRU
   cache of the active decks' cards.
4. **CD capacity flips the compression tradeoff.** GBA must crush art to 4bpp/16
   colors to fit 32 MB; CD-i has ~650 MB and can keep full 8bpp/240-color art
   (the entire GBA bake ~20× over). Compression on CD-i buys *decode/RAM/cache*
   savings, not disc space — so prefer cheap-to-decode formats (LZ77/palette
   sharing) over max ratio (deflate/zstd) on a 15.5 MHz 68000.
5. **Bake/compress offline, decode cheaply at runtime, share palettes.** GBA's
   dual-codec design (zlib for the one detail card on demand, LZ77 for fronts) and
   single 240-color `MASTER_PAL` are directly reusable concepts; per-card palettes
   were pure waste (985 KB).
6. **The platform's failure was tooling/content, not hardware impossibility.**
   CD-i/CDTV/3DO are remembered poorly largely for thin SDKs, FMV-heavy libraries,
   and business models — not because 1–2 MB RAM couldn't run a card game. Culdcept
   on 2 MB Saturn is the counter-example. CeDImu supplies the debugger that CD-i
   homebrew historically lacked, which is what makes the port *practically*
   viable today.

---

## 8. Built and executed on an emulated 68000 (2026-12-24)

The skeleton in §4 is no longer link-only: it now **links cleanly and executes
the full 100-turn AI-vs-AI smoke match on an emulated SCC68070 (68000)**.

**Toolchain:** the in-tree `m68k-elf-gcc` 13.2.0
(`engine_c_wip/toolchains/m68k-gcc/m68k-elf/bin`) is used via a thin
`m68k-linux-gnu-{gcc,size,objcopy}` shim in `/tmp/m68k-shim` created by
`platforms/cdi/build_and_run.sh`. No download was needed for the compiler.

**Fixes required to make the skeleton link and run** (all in `cdi_lib.c`):
- Added the 13 missing libc symbols the current engine references: `getenv`,
  `qsort` (real heapsort — `card.c` pair-index and `game_setup.c` deck order
  are gameplay-critical), `strchr`/`strrchr`/`strpbrk`/`strncmp`/`strcpy`/
  `strcat`/`strncat`, `vsnprintf`, `fflush`, and newlib's `_impure_ptr`
  (reentrancy struct whose `_stderr` field at offset 12 is read by `fprintf`).
- Replaced the no-op `snprintf`/`vsnprintf` with a real compact formatter:
  `rb_load_streaming()` builds its CD paths via `snprintf("%s/cards.bin", dir)`,
  so with a no-op stub every read path was empty and no blob could load.
- Made `CDI_ARENA_SIZE` overridable (`#ifndef`, default 4 KB) for the runner.

**Measured 1 MB production build** (`cdi.ld`, 992 KB RAM, `-Os`, `--gc-sections`,
probe caps zeroed): **542,253 B `.text` + 64 B `.data` + 81,930 B `.bss` =
624,247 B**, fits with ~368 KB headroom for stack + CD-RTOS + framebuffer.

**RAM reduction — the .bss was 76% debug scratch.** The original build was
335,890 B `.bss`; `g_probe_dropped` (196,608 B) + `g_probe_keys` (49,152 B) +
their counters (8,192 B) in `vm.c` are pure audit scratch, already gated behind
`RB_PROBE_DROPPED_CAP` / `RB_PROBE_KEYS_CAP` with `0 = disabled`. Setting both to
0 cut `.bss` to **81,930 B** with zero gameplay change. The 542 KB `.text` is
~500 KB real 68000 code + ~42 KB tables (`RBKA_PAIR_INDEX_HASH` 19.7 KB,
`RBKA_CARD_ABILITY_PAIRS` 9.8 KB, `RBKA_PAIR_INDEX_ABILITY` 4.9 KB); the big
baked blobs (`RBKA_BYTECODE` 111.9 KB, `BYTECODE_C0..C3` 98.6 KB, string tables
56 KB) are **already GC'd out** on this target — they stream from
`gen_data.bin`/`bytecode.bin`. Further `.text` trimming is the deferred
`RB_PROFILE_EMBEDDED` work (261 `getenv` + 539 `fprintf` sites, `describe.c`
33 KB, Japanese strings); plausibly ~100–200 KB, not down to GBA's 288 KB.

**Execution proof:** `run_cdi_unicorn.py` loads the linked ELF at 0x8000 in
Unicorn's `UC_ARCH_M68K` (`UC_CPU_M68K_M68000`), hooks `cdi_read` to serve the
four real blobs (`cards.bin` 728,998 B, `abilities_strings.bin` 857,966 B,
`bytecode.bin` 111,868 B, `gen_data.bin` 40,158 B), and runs `crt0` →
`cdi_main`. Result: **4/4 blobs loaded, 100 `rb_turn` calls, 65,093,137 68000
instructions, `cdi_main` returned `winner=-1`** (100-turn cap reached, no
exception/fault) — the exact bare-metal 68000 image running the real engine.
Run with `bash platforms/cdi/build_and_run.sh --run` from `engine_c_wip`.

**What this does NOT yet do:** boot a Green Book CD-i disc and launch an OS-9
`.APP` under CD-RTOS. The runner proves the 68000 code and data path work;
disc packaging + CD-RTOS syscalls remain the next step. **Update 2026-12-24
(later this session):** licensed BIOS ROMs were supplied (`cdibios.zip` +
`cdimono1.zip`), Same CDi / MAME `cdimono1` boot with them, the OS-9/68000
`.APP` toolchain is now working (Microware C + `CDI.L`/`CDISYS.L`), and the one
remaining blocker is the exact Green Book disc-master byte layout. Full current
state, blocker analysis, and the guide/reference inventory are in
**[CDI_PLAYABLE_STATUS.md](CDI_PLAYABLE_STATUS.md)**.
