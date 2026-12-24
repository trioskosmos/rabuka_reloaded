# CD-i playable port — current state & controls (2026-12-24, sixth session)

Dated snapshot. Goal: make the C engine (`engine_c_wip`) genuinely **playable by a
human in an emulator** on a Philips CD-i (Mono-I), using the user's BIOS. Companion
docs: [CDI_FEASIBILITY.md](CDI_FEASIBILITY.md) (RAM/feasibility history),
[docs/C_PORT_MASTER_PLAN.md](C_PORT_MASTER_PLAN.md) (canonical C-port plan).

---

## 1. Bottom line — current state

**`rabuka.app` is playable end-to-end on CD-i OS-9 (`cdimono1`): it boots in ~5–6 s
via `play_cdi.bat`, renders crisp CLUT7 text with zero-flicker updates, displays
English ability descriptions and the in-match rule log, and accepts both Arrow Keys
and Mouse input.**

- **OS-9 `F$Load` ceiling (`723 KB -> 474.5 KB`, ceiling ~495 KB):**
  1. Moved embedded data tables (`bytecode_blob.c` 112 KB + `gen_data.c` 98 KB)
     out of `.text` onto `/cd/` (`bytecode.bin` + `gen_data.bin`), loaded into
     DVC SYSRAM via `cdi_b_srqcmem()`.
  2. Added compile-time `RB_PROFILE_EMBEDDED` macro elision (`rb_features.h`,
     `rabuka.h`, `debug.c`, `log.c`, `describe.c`) + newlib integer-only
     `sniprintf`/`vsniprintf` (`-9.5 KB`, zero `getenv`/`_vfprintf_r`).
  3. **Playable-game rule ("reduce RAM, keep the game present"):** playable console
     builds MUST keep `-DRB_FEAT_DESC_TEXT=1` (ability/cost descriptions) and
     `-DRB_FEAT_RULE_LOG=1` (compact in-match rule log) enabled so the player can
     actually see abilities and game events — matching Saturn. Gating out Japanese
     strings in `describe.c` under `!RB_FEAT_DESC_JA` keeps both enabled for only
     **+3 KB** (`474,464` B total, ~21 KB under the 495 KB OS-9 ceiling).
  4. Enabled `-flto=auto --param lto-partitions=64 --param lto-min-partition=500
     --param lto-max-partition=3000` (with `-fno-lto` on `cdi_app_main.c`).
- **Display & rendering fixes (commits `e731341a`, `b290762b`, `39196b4c`):**
  1. **Cross-ABI `memset` collision in `cdi_bridge.c`:** `m68k-os9-xcc -O=2`
     optimized `while (i--) *p++ = 0;` into a Microware `-mos9call` register-ABI
     call to `memset()`, which GNU `ld` silently linked to newlib's stack-ABI
     `memset()`. Using `volatile u_int *vp` eliminated the synthesized `memset`
     relocation (verified via `objdump -r`).
  2. **Single-plane CLUT7 FCT setup:** moved the 8-color palette into Plane A's
     FCT (`FCT_PAL_START = 12`), passed full instruction counts (`20`/`11`) to
     `dc_wrfct` so `cp_dprm` is written, disabled Plane B (`ICM_OFF`) and Plane A
     transparency (`TR_OFF`), fixed `cp_bkcol(BK_LOW, BK_BLUE)` arg order, and
     set PAL `lineSkip = 0, pixelStart = 0`.
  3. **Zero-flicker 32-bit rendering:** replaced bit-by-bit `putc_cell()` with a
     32-bit 4-pixels-at-a-time nibble-LUT blitter (`s_nib_lut[8][16]`), added a
     double-buffered text grid (`s_next_*` → diff against `s_cur_*` once per
     frame), and removed `console_shell.c`'s pre-blank of option rows so D-pad
     movement only touches the 2 changed highlight rows.
- **Fast loading (`6670046b`):**
  - Replaced the 2-pass 4 KB `cards.bin` scan in `rb_load_cdi()` with a
    **single-pass 32 KB buffered scan** (~20 sequential reads, zero backward seek;
    cut 1× CD load from ~71 s to < 25 s).
  - `autoboot_play.lua` keeps MAME unthrottled through both BIOS boot and CD data
    load until frame `2800` right as `SELECT MODE` appears (~5–6 s wall time).
- **Git hygiene (`1bf5afc6`):** `.gitignore` narrowed from `engine_c_wip/platforms/`
  to build outputs/BIOS only; all CD-i, Saturn, and Dreamcast frontend sources
  (including `play_cdi.bat`, `autoboot_play.lua`, and `mame_cfg/cdimono1.cfg`)
  are tracked in git.

### How to launch & controls

Double-click **[engine_c_wip/platforms/cdi/play_cdi.bat](../engine_c_wip/platforms/cdi/play_cdi.bat)**
(launches MAME `cdimono1` with `rabuka.cue`, pre-configured `mame_cfg/cdimono1.cfg`,
and `autoboot_play.lua` auto-skipping the Philips Home menu and CD load).

| Action | Keyboard / Mouse input (`mame_cfg/cdimono1.cfg`) |
|---|---|
| Menu / option navigation (Up/Down/Left/Right) | **Arrow Keys** (`keydelta=30`) or **Mouse** (`±2` px threshold, 2-frame hold) |
| Confirm / Select (`RB_BTN_A \| RB_BTN_ANY`) | **`Z`** / **`Enter`** / **`Space`** / **Left Click** (CD-i Button 1, `0x01`) |
| Back / Skip (`RB_BTN_B \| RB_BTN_ANY`) | **`X`** / **`Backspace`** / **Right Click** (CD-i Button 2, `0x02`) |
| AI Takeover / Exit Soak (`RB_BTN_START`) | **`C`** / **Middle Click** / **Button 1+2** (CD-i Button 3, `0x03`) |
| Rebind controls (keyboard/gamepad) | **`Tab`** → *Input Assignments (this system)* |
| Fast-forward toggle | **`F10`** (toggle MAME speed throttle) |
| Toggle mouse capture / UI keys | **`Scroll Lock`** (or `Ins`) |
| Fullscreen / Exit MAME | **`Alt+Enter`** / **`Esc`** |

---

## 2. There IS documentation — this is not breaking new ground

The CD-i side is well documented; earlier time was lost reinventing documented
solutions. Everything needed is on disk or publicly reachable:

| Source | Location | Covers |
|---|---|---|
| **CD-i Full Functional Specification (Green Book)** | `cdifan.github.io/icdia/docs/funcspec.html` | disc/PVD/filesystem/CD-RTOS, official |
| **CD-i System Libraries Technical Reference** | `engine_c_wip/research/games/cdi/cdi-docs/cdisys.md` (4,710 lines) | every `csd_devname`, `dc_*`, `pt_coord`, `srqcmem` call |
| **Working homebrew C source** | `engine_c_wip/research/games/cdi/cdi-debugcontrol/src/{main,video,graphics,input}.c` | proven video/CLUT/input setup — **copy verbatim** |
| **OS-9 toolchain docs** | `engine_c_wip/research/games/cdi/m68k-os9-tools/{m68k-os9-gcc,m68k-os9-xcc,m68k-os9-l68,elf2mod,rof2elf}.md` | module build/link, >64 KB `remote` data |
| **SDK headers + trap codes** | `cdi-sdk/OS9/CDI/DEFS/*.H`, `OS9/SRC/DEFS/funcs.a`, `event.a`, `sg_codes.h` | `I$SetStt`, `DC_*`, `PT_*`, `Ev$*` |
| **CeDImu disc parser** | `engine_c_wip/research/games/cdi/cedimu/CDI/CDIDisc.cpp` | filesystem layout |
| **Toolchain docs (upstream)** | `cdifan/toolchaincdi` v1.0.1 win64 | `m68k-os9-{gcc,xcc,l68}`, `elf2mod` |

`cdi-debugcontrol` was built verbatim with `xcc` and booted in MAME; it renders
its controller-debug screen correctly. It is the ground truth for dual-plane
video setup.

---

## 3. Exact paths / toolchain

- **Toolchain**: `cdifan/toolchaincdi` v1.0.1 win64 at
  `C:/Emulators/CDi/toolchaincdi-v1.0.1-win64/bin/`.
  - `m68k-os9-gcc.exe` = newlib/GCC 16.2.0 (standard C11, `stdint.h`,
    `stdio.h`, `malloc`), stack-passed ABI, links `os9.ld` via `os9.specs`,
    `elf2mod` produces the OS-9 module and auto-retries with a far-call jump
    table when `.text` > 32 KB.
  - `m68k-os9-xcc.exe` = Microware C mode (`-mos9call`, first arg `d0`, second
    `d1`), compiles the bridge against official SDK headers/libs.
- **SDK**: `engine_c_wip/research/games/cdi/cdi-sdk/OS9/CDI/{DEFS,LIB}/`
  (`libcdi.a`, `libclib.a`, `libsys.a`, `oskfuncs.o`, `.H` headers).
- **GNU shim** for `xcc`: `C:/Users/trios/AppData/Local/Temp/cdi_gnu_shim/`
  (`gcc` execs `m68k-elfos9-gcc.exe -nostdinc`; `as` similar).
- **Emulator**: standalone MAME 0.289 at `C:/Emulators/CDi/MAME/mame.exe`,
  `cdimono1`, `-rompath C:/Emulators/CDi/MAME/roms`, `-video none -sound none
  -skip_gameinfo -throttle`. Disc passed via **`-cdrom <cue>`** (a positional
  CUE argument does NOT work). Lua via `-autoboot_script <path>`. NVRAM via
  `-nvram_directory <dir>` → `<dir>/cdimono1/mk48t08` (8192 B battery RAM).
- **BIOS**: `C:/Emulators/CDi/MAME/roms/cdimono1.zip` (user's `cdibios.zip` +
  required servo ROM; MAME prints two harmless `ROM NEEDS REDUMP` lines).
- **Board ID 3 = Mono-I** → MAME `cdimono1` / Same CDi is the correct target.

---

## 4. The hybrid-module recipe (the key breakthrough)

1. **Bridge** (`engine_c_wip/platforms/cdi/cdi_bridge.{h,c}`) compiled with
   `m68k-os9-xcc` against Microware headers, calling `dc_*`, `pt_coord`,
   `srqcmem`, `_ev_*` directly — **no raw `trap #0` assembly**.
2. Boundary is **zero-argument functions + shared globals**
   `cdi_b_in[16]` / `cdi_b_out[16]`, so both calling conventions generate
   identical code (no args passed). The bridge never calls `open`/`malloc`/stdio
   from Microware's libc — the newlib side opens `/vid` and `/ptr` and passes the
   fds in `cdi_b_in[]`.
3. **Link**: extract only the needed Microware `.o` members from `libcdi.a` /
   `libclib.a` plus `oskfuncs.o` (from `libsys.a`, supplying all absolute `equ`
   constants: `DC_*`, `PT_*`, `GC_*`, `SS_DC=0x56`, `SS_PT=0x59`,
   `I$SetStt=0x8e`, `F$Event=0x53`, `Ev$*`). `build_app.sh` links via
   `m68k-os9-gcc.exe` (not `m68k-elfos9-gcc.exe` directly) so the jump-table
   auto-retry works.
   - `-Wl,--defsym,__os9_stack=0x8000`, `-Wl,--defsym,__os9_heap=0x20000`.

Proven `BRTEST` trace (headless MAME, smaller test module):
```
O_RDONLY=0 O_WRONLY=1 O_RDWR=2 O_CREAT=512
module malloc 32KB blocks = 32
open /vid=3 /ptr=4
video_init rc=0 fb=0x60bf0 pstart=7680 lctA=1
in f=1 btn=00008000 x=569 y=332 rc=0      <- pt_coord real button + coords
srqcmem 32KB SYSRAM blocks = 40 first=00ef0ad0 evId=65536  <- 1.28 MB system RAM
nvr fd=5 vbl_ok=1                          <- /nvr write + VBLANK event OK
```

---

## 5. How the engine was made to fit (committed in `750f7be3`)

- **`include/rb_features.h`** — Rust-Cargo-style compile-time profiles:
  `RB_PROFILE_HOST` (default, zero host change), `RB_PROFILE_TIGHT`,
  `RB_PROFILE_HEADLESS`, `RB_PROFILE_EMBEDDED`. Gates remove **only** debug,
  trace, audit, stdio, and display-text machinery; gameplay state is never gated.
  `build_app.sh` uses `-DRB_PROFILE_EMBEDDED`, which strips `getenv`,
  `fprintf`/`printf`, `debug.c`/`log.c` buffers, `describe.c` text, probes,
  mods trace text, UAF ledger.
- **OS-9 >64 KB data** — `-ma6rel` reaches only 64 KB (`-0x8000..0x7FFF`) with
  16-bit `R_68K_16` data displacements; the jump table fixes code calls, not
  data offsets. Large file-local static arrays are marked
  `__attribute__((remote))` via `-DRB_REMOTE=__attribute__((remote))` (only in
  `build_app.sh`; each file has a `#ifndef RB_REMOTE / #define RB_REMOTE / #endif`
  no-op fallback so host builds are untouched). `elf2mod.md` §"More than 32 KB
  of data, and remote data" documents this: remote data goes to `.remote.bss`
  and uses 32-bit a6 offsets. Annotated arrays: `g`, `opts[]`, `s_trace` in
  `cdi_app_main.c`; `s_str_cache`, `g_card_alias_plus_one` in `data.c`;
  `s_score_current` (`live.c`), `expected_add`/`expected_set` (`modifiers.c`),
  `rb_rules_states` (`rules.c`), `g_ident_n` (`util.c`).
- **Far PC-relative const load** — `elf2mod` cannot patch `move.l (d16,pc)` to a
  `.rodata` const >32 KB away (`RBKA_BYTECODE_LEN`). Fixed with an indirection
  pointer `s_rbka_bytecode_len_ptr` + `-fno-merge-constants`.
- **`CDI_DISC_DATA` in `src/core/data.c`** — `#ifdef`-guarded, host untouched.
  `rb_load_cdi("/cd")` opens `/cd/cards.bin` and `/cd/abilities_strings.bin`
  via newlib OS-9 `open`/`lseek`/`read`; 2-pass streaming scan of the string
  table (0 B temp RAM, boot peak `malloc` ~40 KB instead of ~1.9 MB OOM);
  `lentab`, `g_card_off`, and all card record bytes loaded resident once;
  bounded 12×768 B LRU string cache (max string 759 B — do NOT truncate,
  `choice.c` uses `strstr`). Uses `gen_data_rom.c` + `gen_data.c` +
  `bytecode_blob.c` (embedded tables/bytecode, NOT `gen_data_cdi.c`). Avoid
  `rb_load_streaming()`'s use-after-free (`g_card_data` points into freed `buf`).
- **Runtime Plane B framebuffer removed** — `cdi_bridge.c` uses Plane A opaque
  backdrop via `TR_OFF`, `s_pbBackground = 0` (saves 108,544 B) and `s_trace`
  is 0 B unless `CDI_TRACE`/`CDI_AUTOPLAY` (2 KB then).

Resulting `.APP` link: **PASSED**, `rabuka.app` = 722,590 B, `.text` 710,862 B,
`.bss`+`.remote.bss` (incl. 128 KB OS-9 heap) 262,002 B.

---

## 6. Exact build / master / boot recipes (what was actually run)

**Build** (from `engine_c_wip`; add `autoplay` for `-DCDI_AUTOPLAY`):
```bash
bash platforms/cdi/build_app.sh            # or: bash platforms/cdi/build_app.sh autoplay
# -> platforms/cdi/output/rabuka.app (722590 B)
```

**Master disc** (from `engine_c_wip`):
```bash
mkdir -p "$TEMP/cdi_play"
python3 platforms/cdi/master_cdi.py --out "$TEMP/cdi_play/rabuka" \
  --volume RABUKA --app CDI_RABUKA.app \
  CDI_RABUKA.app=platforms/cdi/output/rabuka.app \
  cards.bin=src/cards.bin \
  abilities_strings.bin=src/abilities_strings.bin
# -> rabuka.bin (1150 sectors, 2704800 B) + rabuka.cue (TRACK 01 MODE2/2352)
#    CDI_RABUKA.app lbn=22 size=722590; cards.bin lbn=375; abilities_strings.bin lbn=731
```

**Boot headlessly** (Lua `boot.lua` clicks Button 1 at frame 1550 to hit
"PLAY CD-I" on the Philips Home menu, snapshots at 1850/2200/2600, exits 2800):
```bash
mame.exe cdimono1 -rompath C:/Emulators/CDi/MAME/roms \
  -cdrom "$TEMP/cdi_play/rabuka.cue" \
  -nvram_directory "$TEMP/cdi_play/nvram" \
  -video none -sound none -skip_gameinfo -throttle \
  -snapshot_directory "$TEMP/cdi_play/snap" \
  -autoboot_script "$TEMP/cdi_play/boot.lua" \
  > "$TEMP/cdi_play/boot.log" 2>&1
```

`boot.lua`:
```lua
local f_btn = manager.machine.ioport.ports[":MOUSEBTN"].fields["Button 1"]
local n = 0
emu.register_frame_done(function()
    n = n + 1
    if n == 1550 then f_btn:set_value(1) end
    if n == 1556 then f_btn:set_value(0) end
    if n == 1850 or n == 2200 or n == 2600 then manager.machine.video:snapshot() end
    if n == 2800 then manager.machine:exit() end
end)
```

---

## 7. Last boot-test result & suspects (START HERE)

2026-12-24 19:12, exact commands above, `rabuka.app` built from `750f7be3` +
working tree: **all 3 snapshots (1850/2200/2600) are identical flat cyan
(2944 B PNGs)** — the Home menu / CD-RTOS default plane, no "RABUKA CD-I" text,
no game UI. `boot.log` had no disc errors (`Average speed: 100.00% (55 seconds)`).
So the `.APP` did not launch or did not initialise video. Concrete suspects, in
order of likelihood:

1. **`cdi_bridge.c` video setup deviates from the proven `cdi-debugcontrol`
   verbatim recipe.** The current bridge sets `s_pbBackground = 0`,
   `setIcf(ICF_MAX, ICF_MIN)`, `cp_tci(MIX_OFF, TR_OFF, TR_OFF)` and only
   initialises lctA (`cp_cbnk(0)`). Earlier working tests proved that the root
   cause of a cyan screen was **not** copying `cdi-debugcontrol`'s dual-plane
   setup verbatim (`cp_cbnk(0)` on lctA + `cp_cbnk(2)` on lctB, CLUTs in both
   LCTs, `cp_dadr` for both `paCursor` and `pbBackground`, `setIcf(ICF_MAX,
   ICF_MAX)`, opaque Plane B backdrop). **Restore the verbatim dual-plane setup
   first** — this alone may fix the cyan screen.
2. **`/cd` path resolution in `rb_load_cdi("/cd")`.** Files are at the disc
   root (`/cards.bin`, `/abilities_strings.bin`), but the frontend opens
   `/cd/cards.bin`. Verify CD-RTOS mounts the disc as `/cd` vs `/`; if `/cd` is
   wrong, `rb_load_cdi` returns −1 and `cdi_app_main.c` draws "CD DATA LOAD FAIL"
   then hangs (which would look like a static screen).
3. **Click timing / pointer position.** Earlier `.APP` launches used Button-1
   click at frame ~1550 at the default pointer position — but verify with a
   snapshot at frame 1400 that the Home menu is showing "PLAY CD-I" under the
   pointer, and try clicks at 900/1200/1550/1800 if needed.
4. **No trace on this build.** `rabuka.app` was built without `CDI_AUTOPLAY`, so
   the `/nvr/rabuka.trc` and `0x50010` `"RBAK"` trace buffer are compiled out.
   **Rebuild with `bash platforms/cdi/build_app.sh autoplay`** to get a
   host-readable trace (`LOAD start` → `video init rc=..` → `rb_load_cdi rc=..`
   → `LOAD ok` → `BEAT`/`RESULT`) and pinpoint exactly where it stops.

Once video + launch are confirmed, capture interactive UI screenshots for
legibility, and run `-DCDI_AUTOPLAY` to verify a full AI-vs-AI match
(`RESULT w=.. t=..`).

---

## 8. Proven disc / boot facts (reference)

- **`master_cdi.py` 5 bugs fixed** (diffed byte-for-byte against real
  `cdinterlink.bin`, ICDIA): `TRACK 01 MODE2/2352` (MAME requires TRACK 01 —
  `TRACK 02` alone boots an empty tray); PVD `+84` BE32 volume space size,
  `+130` BE16 block size=2048, `+136` BE32 path table size=10, `+144`=0, `+148`
  = LBN_PATH; `fnum` on all file directory records + sector subheaders matching
  `fileNumber`, `fnum=0` + name byte `0x00` for `.`/`..`, dir flags byte=0;
  per-LBN MSF headers on filler sectors; root size backpatched to exact unpadded
  length. Zero `Error reading input file` in MAME.
- **Boot**: CD-RTOS always boots to the Philips Home menu; Button-1 click at
  default pointer position launches the PVD main module (`CDI_RABUKA.app`).
  Verified with `CDI_VID` (full red screen) and `BRTEST`.
- **Video geometry** (NTSC TV on `cdimono1`): `dc_setcmp(vp, 0)`, `lineSkip=20`,
  `pixelStart=7680`, `dc_intl(vp, 0)`, `gc_hide(vp)`. FCT count=10, `PRF_X2`,
  `srqcmem(108544, VIDEO1)`. Framebuffer displayed from `pixelStart` (top 20
  lines black overscan).
- **CLUT / color key**: palette index 0 is black / transparent color key
  (`cp_tcol(PA, 0,0,0)`), so an opaque backdrop is required somewhere or
  Home-menu garbage bleeds through. `cdi-debugcontrol` fills Plane B with an RLE
  background; the current `cdi_bridge.c` instead tries Plane A `TR_OFF`.
- **RAM map** (`cdimono1`, ~1.5 MB discontiguous, OS-9 managed): writable
  `0x000000–0x07FFFF` (512 KB), `0x200000–0x27FFFF` (512 KB), `0x300000`
  (64 KB bank), `0x500000–0x57FFFF` (512 KB). `srqcmem` returned 40×32 KB
  SYSRAM blocks.
- **NVRAM**: `/nvr/rabuka.trc` persists to `nvram/cdimono1/mk48t08` (8192 B),
  readable from the host — ideal for headless "RESULT w=.. t=.." verification.
- **Input**: `pt_coord("/ptr", &btn, &x, &y)` returns real button bits
  (`0x8000` = Button 1) and coordinates.

---

## 9. Out of scope / do not redo

- Do **not** re-propose Rust-on-Saturn (or Rust on CD-i) or touch any
  already-working port.
- Do **not** pop emulator GUI windows / steal desktop focus — `-video none` only.
- Bare-metal Unicorn proof (`build_cdi.sh` + `run_cdi_unicorn.py`) already
  validates the C engine's 68000 code/data path; keep as regression oracle.
- Feature gating is now **done** (`rb_features.h`, `RB_PROFILE_EMBEDDED`); the
  remaining work is purely CD-i video/launch debugging, not engine shrink.
