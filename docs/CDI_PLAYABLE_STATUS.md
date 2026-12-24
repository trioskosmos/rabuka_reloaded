# CD-i playable port — current state (2026-12-24, third session)

Dated snapshot. Goal: make the C engine (`engine_c_wip`) genuinely **playable by a
human in an emulator** on a Philips CD-i (Mono-I), using the user's BIOS. Companion
docs: [CDI_FEASIBILITY.md](CDI_FEASIBILITY.md) (RAM/feasibility history),
[docs/C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) (canonical C-port plan).

## 1. Bottom line — honest assessment

**The platform bring-up is essentially solved. The game-engine integration has
not started.** Put another way: every risky unknown that could have sunk the port
is now retired and verified on real standalone MAME (`cdimono1`, `-video none`,
zero GUI windows). What remains is substantial but *routine* C engineering on
this codebase, not a mystery.

Proven working (all in headless MAME, zero disc-mount errors):
- Green Book disc master (`master_cdi.py`) — 5 layout bugs fixed, `TRACK 01`.
- `.APP` boot from the Philips Home menu "PLAY CD-I" — reliable.
- A **hybrid OS-9 module**: newlib/GCC-built C11 code + Microware `xcc`-built
  bridge over the official CD-i C libraries, linked into one `.APP`. Zero custom
  syscall assembly. (This was the hard ABI question; it works.)
- Every OS-9 service the frontend needs: `/vid` + `/ptr` open, `srqcmem` VIDEO1
  framebuffer + SYSRAM, `malloc` heap, VBLANK event, `pt_coord` pointer/buttons,
  `/nvr` file write, `gettimeofday`.
- **Framebuffer display is live** — writing the framebuffer changes the rendered
  screen (proven: solid fill recoloured the entire display; top 20-line NTSC
  overscan band correct). One palette-index calibration left for multi-colour text.

Not started (the bulk of the remaining work):
- `CDI_DISC_DATA` on-demand card/string loading in `src/core/data.c` (to fit ~1.5 MB RAM).
- Compiling the full C engine + `match_runner.c` + `console_shell.c` + bridge into one `.APP`.
- `cdi_app_main.c` over `RbConsolePlatform` (UI, input, trace).
- Final disc master + headless AI-vs-AI full-match verification.

**On "should I find someone who actually did it":** nobody has ported this specific
engine to CD-i, so there is no turnkey expert who can hand over a finished result.
The CD-i-specific references (`cdi-debugcontrol`, `CDI_VID`, Green Book, CD-i
System Libraries Reference) all exist and we already used them to clear the
platform layer. The remaining work is codebase-specific engine integration that
cannot be outsourced without handing over this whole repo. So no hand-off is
needed — the risk has already been retired.

## 1b. There IS documentation — this is not breaking new ground

Correction to earlier framing: the CD-i side is **well documented**, and much of
the time spent was me reinventing documented solutions rather than reading them.
Everything needed is already on disk or publicly reachable:

| Source | Location | Covers |
|---|---|---|
| **CD-i Full Functional Specification (Green Book)** | `cdifan.github.io/icdia/docs/funcspec.html` | disc/PVD/filesystem/CD-RTOS, official |
| **CD-i System Libraries Technical Reference** | `engine_c_wip/research/games/cdi/cdi-docs/cdisys.md` (4,710 lines) | every `csd_devname`, `dc_*`, `pt_coord`, `srqcmem` call |
| **Working homebrew C source** | `engine_c_wip/research/games/cdi/cdi-debugcontrol/src/{main,video,graphics,input}.c` | complete proven video/CLUT/input setup — **should have been copied verbatim** |
| **OS-9 toolchain docs** | `engine_c_wip/research/games/cdi/m68k-os9-tools/{m68k-os9-gcc,m68k-os9-xcc,m68k-os9-l68,elf2mod,rof2elf}.md` | module build/link |
| **SDK headers + trap codes** | `cdi-sdk/OS9/CDI/DEFS/*.H`, `OS9/SRC/DEFS/funcs.a`, `event.a`, `sg_codes.h` | `I$SetStt`, `DC_*`, `PT_*`, `Ev$*` |
| **CeDImu disc parser** | `engine_c_wip/research/games/cdi/cedimu/CDI/CDIDisc.cpp` | filesystem layout |
| **Toolchain docs (upstream)** | `cdifan/toolchaincdi` v1.0.1 win64 | `m68k-os9-{gcc,xcc,l68}`, `elf2mod` |

What is *not* a single tidy tutorial: "C source → bootable disc → play in
emulator" end-to-end. But every individual piece is documented and proven by the
sources above. A CD-i homebrew developer following `cdi-debugcontrol` would
clear the platform layer in a fraction of the time. The only genuinely
project-specific integration is wiring the Rabuka C engine to those documented
APIs under ~1.5 MB RAM.

## 2. Exact paths / toolchain

- **Toolchain**: `cdifan/toolchaincdi` v1.0.1 win64 at
  `C:/Emulators/CDi/toolchaincdi-v1.0.1-win64/bin/`.
  - `m68k-os9-gcc.exe` = newlib/GCC 16.2.0 path (standard C11, `stdint.h`,
    `stdio.h`, `malloc`), standard stack-passed ABI, links `os9.ld` via
    `os9.specs`, `elf2mod` produces the OS-9 module.
  - `m68k-os9-xcc.exe` = Microware C mode (`-mos9call`, first arg `d0`, second
    `d1`), compiles against the official SDK headers/libs.
- **SDK**: `engine_c_wip/research/games/cdi/cdi-sdk/OS9/CDI/{DEFS,LIB}/`
  (`libcdi.a`, `libclib.a`, `libsys.a`, `oskfuncs.o`, `.H` headers).
- **GNU shim** for `xcc`: `C:/Users/trios/AppData/Local/Temp/cdi_gnu_shim/`
  (`gcc` execs `m68k-elfos9-gcc.exe -nostdinc`; `as` similar).
- **Emulator**: standalone MAME 0.289 at `C:/Emulators/CDi/MAME/mame.exe`,
  `cdimono1`, `-rompath C:/Emulators/CDi/MAME/roms`, `-video none -sound none
  -skip_gameinfo`. Lua via `-autoboot_script <path>`. NVRAM via
  `-nvram_directory <dir>` → `nvram/cdimono1/mk48t08` (8192 B battery RAM).
- **BIOS**: `C:/Emulators/CDi/MAME/roms/cdimono1.zip` (user's `cdibios.zip` +
  required servo ROM), plus `C:/Emulators/CDi/RetroArch-Win64/system/same_cdi/bios/`.
- **Board ID 3 = Mono-I** → MAME `cdimono1` / Same CDi is the correct target.

## 3. The hybrid-module recipe (the key breakthrough)

The clean, collision-free way to call official CD-i libraries from a newlib/GCC
engine without ABI mismatch:

1. **Bridge** (`engine_c_wip/platforms/cdi/cdi_bridge.{h,c}`) compiled with
   `m68k-os9-xcc` against Microware headers, calling `dc_*`, `pt_coord`,
   `srqcmem`, `_ev_*` directly — **no raw `trap #0` assembly**.
2. Boundary is **zero-argument functions + shared globals**
   `cdi_b_in[16]` / `cdi_b_out[16]`, so both calling conventions generate
   identical code (no args passed). The bridge never calls `open`/`malloc`/stdio
   from Microware's libc — the newlib side opens `/vid` and `/ptr` and passes the
   fds in `cdi_b_in[]`.
3. **Link**: extract only the needed Microware `.o` members from `libcdi.a` /
   `libclib.a` plus `oskfuncs.o` (from `libsys.a`, which supplies all absolute
   `equ` constants: `DC_*`, `PT_*`, `GC_*`, `SS_DC=0x56`, `SS_PT=0x59`,
   `I$SetStt=0x8e`, `F$Event=0x53`, `Ev$*`). Link with `m68k-elfos9-gcc.exe
   -specs=os9.specs`, then `elf2mod.exe -n <NAME> <elf> <out>`.
   - `-Wl,--defsym,__os9_stack=0x8000`, `-Wl,--defsym,__os9_heap=0x20000`
     control stack / module heap. Module `malloc` heap measured 32×32 KB = 1 MB.

Proven `BRTEST` trace (headless MAME):
```
O_RDONLY=0 O_WRONLY=1 O_RDWR=2 O_CREAT=512
module malloc 32KB blocks = 32
open /vid=3 /ptr=4
video_init rc=0 fb=0x60bf0 pstart=7680 lctA=1
in f=1 btn=00008000 x=569 y=332 rc=0      <- pt_coord real button + coords
srqcmem 32KB SYSRAM blocks = 40 first=00ef0ad0 evId=65536  <- 1.28 MB system RAM
nvr fd=5 vbl_ok=1                          <- /nvr write + VBLANK event OK
```

## 4. Proven disc / boot facts

- **5 bugs fixed in `master_cdi.py`** (diffed byte-for-byte against real
  `cdinterlink.bin`, ICDIA): `TRACK 01 MODE2/2352` (MAME requires TRACK 01 —
  `TRACK 02` alone boots an empty tray); PVD `+84` BE32 volume space size,
  `+130` BE16 block size=2048, `+136` BE32 path table size=10, `+144`=0, `+148`
  = LBN_PATH; `fnum=1` on all file directory records + sector subheaders,
  `fnum=0` + name byte `0x00` for both `.` and `..`, dir flags byte=0;
  per-LBN MSF headers on filler sectors; root size backpatched to exact unpadded
  length. Zero `Error reading input file` in MAME.
- **Boot**: CD-RTOS always boots to the Philips Home menu. A Button-1 click at
  frame ~1550 at the default pointer position hits "PLAY CD-I" and launches our
  `.APP`. Verified with `CDI_VID` (full red screen) and `BRTEST`.
- **Video geometry** (NTSC TV on `cdimono1`): `dc_setcmp(vp, 0)`, `lineSkip=20`,
  `pixelStart=7680`, `dc_intl(vp, 0)`, `gc_hide(vp)`. FCT count=10, `PRF_X2`,
  `srqcmem(108544, VIDEO1)`. Framebuffer displayed from `pixelStart` (top 20
  lines black overscan).
- **Video setup — SOLVED by copying `cdi-debugcontrol` verbatim**: the root
  cause of ~15 wasted iterations was initializing only Plane A and setting
  Plane B to `ICF_MIN`, leaving CD-RTOS's default cyan plane showing through.
  The documented `cdi-debugcontrol/src/{video,graphics,main}.c` initializes
  **both planes**: `cp_cbnk(0)` on lctA / `cp_cbnk(2)` on lctB at `2*i+2,0`,
  32 `cp_clut(i,...)` entries at `cl_row(i),cl_col(i)` in both LCTs, `cp_dadr`
  for both `paCursor` (VIDEO1) and `pbBackground` (VIDEO2), and
  `setIcf(ICF_MAX, ICF_MAX)`. `cdi_bridge.c` now transcribes this exactly.
  Verified in headless MAME: CLUT index 0..7 maps 1:1 to our 8 palette colors,
  and 8×8 text is crisp and legible. (Note: index 0 is color-key transparent,
  so Plane B must carry an opaque backdrop; `cdi-debugcontrol` fills it with
  its RLE background.)
- **RAM map** (`cdimono1`, ~1.5 MB discontiguous, managed by OS-9): writable
  `0x000000–0x07FFFF` (512 KB), `0x200000–0x27FFFF` (512 KB),
  `0x300000` (64 KB bank), `0x500000–0x57FFFF` (512 KB). `srqcmem` returned
  40×32 KB SYSRAM blocks.
- **NVRAM**: `/nvr/rabuka.trc` persists to `nvram/cdimono1/mk48t08` (8192 B),
  readable from the host — ideal for headless "RESULT w=.. t=.." verification.
- **Input**: `pt_coord("/ptr", &btn, &x, &y)` returns real button bits
  (`0x8000` = Button 1) and coordinates.

## 5. Remaining work (ordered)

1. **Finish video calibration** — nail the CLUT index→colour mapping so the 8×8
   font renders legible multi-colour text; restore clean `cdi_bridge.c` (remove
   any leftover diagnostics) and re-verify a text snapshot.
2. **`CDI_DISC_DATA` in `src/core/data.c`** (`#ifdef` guarded, host builds
   untouched): keep `cards.bin` + `abilities_strings.bin` open from `/cd/...`,
   load `lentab` + `g_card_off` (~12 KB) + all card record bytes (~88.5 KB)
   once for stable `g_card_data`; on-demand `rb_card_string`/`rb_get_string`
   reads from disc into a fixed-slot string ring cache (max string 759/635 B —
   do NOT truncate, `choice.c` uses `strstr`). Use `gen_data_rom.c` +
   `gen_data.c` + `bytecode_blob.c` (embedded tables/bytecode, NOT
   `gen_data_cdi.c`). Avoid `rb_load_streaming()`'s use-after-free (`g_card_data`
   points into the freed `buf`).
3. **Generate baked deck header** `cdi_decks.h` via
   `platforms/saturn/gen_saturn_decks.py` (`SAT_NUM_DECKS`, `k_sat_deck_ids`,
   `k_sat_deck_sizes`, `k_sat_deck_id_counts`, `k_sat_deck_names`).
4. **Compile full engine** with `m68k-os9-gcc` + Saturn low-RAM profile flags
   (`-DRB_COMPACT_STATE -DRB_PROBE_DROPPED_CAP=0 -DRB_PROBE_KEYS_CAP=0
   -DRB_RULES_STATE_POOL=1 -DRB_MODS_TRACE_TEXT=0 -DRB_FREED_EFFECT_RING=0
   -DRB_SMALL_STACK`), `-ffunction-sections -fdata-sections
   -Wl,--gc-sections`; `GameState g` and `opts[]` in static `.bss`; link the
   `xcc` bridge + Microware `.o` set.
5. **`cdi_app_main.c`** over `RbConsolePlatform` (48 cols, ASCII
   `use_ja_names=0`, 8×8 font `cdi_font8x8.h`, CLUT bank 0 palette, draw into
   `paCursor + pixelStart`, input deltas + `RB_BTN_ANY`, `now_ms` via
   `gettimeofday`, `-DCDI_AUTOPLAY` AI-vs-AI trace to `/nvr/rabuka.trc` +
   RAM magic buffer `RABUKA_TRC1` at `0x50010`).
6. **Master final disc** (`master_cdi.py`, `TRACK 01`) with `CDI_RABUKA` +
   `cards.bin` / `abstr.bin`; run headless MAME with `CDI_AUTOPLAY`, verify
   `RESULT w=.. t=..` via Lua RAM scan and/or `mk48t08`; capture interactive
   UI screenshots to verify legibility.
7. Update this doc + memory daily log with the working build/play recipe.

## 6. Out of scope / do not redo

- Do **not** re-propose Rust-on-Saturn (or Rust on CD-i) or touch any
  already-working port.
- Do **not** pop emulator GUI windows / steal desktop focus — `-video none` only.
- Bare-metal Unicorn proof (`build_cdi.sh` + `run_cdi_unicorn.py`) already
  validates the C engine's 68000 code/data path; keep as regression oracle.
- Feature gating (compile-time debug flags) remains deprioritized / on-demand;
  console low-RAM profile flags are the desired kind.
