# Sega Saturn port

The C engine (`engine_c_wip`) on the Sega Saturn, built with
[Jo Engine](https://github.com/johannes-fetz/joengine) (SH-2, VDP2 text, SMPC pad,
CD-ROM). Text-only UI, the same match flow as the Dreamcast port.

The Rust engine was tried first through the wasm→C pipeline
(`platforms/wasm` → `wasm2c` → `sh-elf-gcc`): the generated program measured
**6.28 MB** against the Saturn's **~991 KB** program area, so the native C
engine -- which already targets 2 MB consoles (Jaguar, PS1-class) -- is the
port that fits.

## Requirements

- A [Jo Engine](https://github.com/johannes-fetz/joengine) checkout (bundles the
  `sh-elf` GCC toolchain, converters and emulators)
- [Ymir](https://github.com/ymir-emu/Ymir) with:
  - a Saturn IPL ROM in `roms\ipl`,
  - a **32 Mbit DRAM cartridge** (`[Cartridge] Type = 'DRAM'`): the card and
    ability-string blobs need more than the Saturn's 2 MB of work RAM.

## Build

```bat
build_saturn.bat
```

or directly:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File build_saturn.ps1
```

`JO_ENGINE_DIR` selects the Jo Engine checkout. The script bakes the subsetted
Japanese font (`build_saturn_font.py` → `cd/FONT.BIN` + `saturn_font_gen.h`),
syncs the engine sources into `<Jo Engine>\Projects\rabuka_saturn_c`, generates
the deck table from the canonical `platforms/shared/decks_baked.rs`, builds, and
copies `game.iso` / `game.bin` / `game.cue` to `output/`.

## Run

Ymir is installed at `C:\Emulators\Ymir\` (user profile with IPL ROM and DRAM
cartridge config at `%APPDATA%\StrikerX3\Ymir`), with a staged disc at
`C:\Emulators\Ymir\games\rabuka_reloaded\game.cue`. Double-click
`Ymir - Rabuka Reloaded` on the Desktop / Start Menu, or run:

```bat
C:\Emulators\Ymir\ymir-sdl3.exe -u -d C:\Emulators\Ymir\games\rabuka_reloaded\game.cue
```

To load a freshly built disc from this folder instead:

```bat
C:\Emulators\Ymir\ymir-sdl3.exe -u -d output\game.cue
```

Controls: **D-pad** move, **any face button** confirms on the deck menu,
**A** confirm / **B** skip in a match, **START** toggles AI takeover for P1.
Ymir's default bindings put Saturn A on `J` / `GamepadX@0` and keyboard `A` on
D-pad Left, so the installed profile (`%APPDATA%\StrikerX3\Ymir\Ymir.toml`)
remaps A to `A`/`Z`/`J`/`Return`/`GamepadA@0` and arrows/WASD to the D-pad.
The deck menu accepts any face button so it still confirms even if Ymir resets
its bindings to defaults on exit.

### Unattended verification

```powershell
# in <Jo Engine>\Projects\rabuka_saturn_c, after one build
make SATURN_AUTOPLAY=1
```

The AI drives both seats and progress is written to Saturn backup RAM
(`profile\state\bup-int.bin` in Ymir): `DECKS n n`, `START ok`, `BEAT t=.. ph=..`,
`RESULT w=.. t=..`. A full match on the SH-2 ends with a winner.

## Memory notes (2 MB work RAM)

| What | Where |
|---|---|
| Program, Jo Engine tables | high work RAM (`0x06004000`…) |
| wasm/engine heap | `jo_malloc`: 64 KB pool + high leftover + low work RAM (1 MB) + DRAM cart (4 MB) |
| card/ability blobs | DRAM cartridge |
| master stack | reserved ~36 KB (the free high zone is taken at boot so the stack can use it) |

Port-specific shims in `saturn_main.c`:

- Thin hardware driver over the shared console shell (`include/console_shell.h` /
  `src/game/console_shell.c`, shared with Dreamcast and future C ports) — owns
  PVP, VS AI, and SOAK modes, paginated deck/option menus, D-pad auto-repeat,
  and stall recovery,
- `malloc`/`free`/`realloc`/`calloc` over `jo_malloc` (newlib's `_sbrk` heap
  grows into Jo Engine's work area and the stack),
- `getenv` returns NULL (the engine's debug switches; newlib's envlock has no
  thread system here),
- `fprintf` is dropped (no console; the backup-RAM trace is the readable
  channel),
- Data loading via `rb_load_mem()` (builds contiguous NUL-terminated string
  arenas and immediately frees the raw `ABSTR.BIN` buffer). **`RB_ROM_STRINGS`
  is intentionally OFF**: raw `CARDS.BIN` and `ABSTR.BIN` are not
  NUL-terminated (`ABSTR.BIN` has 0 NUL bytes), which previously caused
  `pair_source_fingerprint()` to hash hundreds of MB on Turn 1 Active and broke
  all ability matching.

Engine profile (`makefile`): `RB_COMPACT_STATE`, probe tables off, one rules
pool, `RB_MODS_TRACE_TEXT=0`, `RB_FREED_EFFECT_RING=0`, `RB_SMALL_STACK` (the
16 KB stack array in the cost recalculator becomes static), `SATURN_JA_NAMES`,
`-Os`. Performance fast paths active in the engine: O(1) card-to-ability lookup
table (~9 KB) and 985-byte lazy per-ability property bitmask (`RB_ABFLAG_*`)
skipping irrelevant bytecode decodes in cost/constant/discard/auto scans.

Planned roadmap for Saturn next steps (CD-ROM streaming to drop the DRAM-cart
requirement): `docs/C_PORT_MASTER_PLAN.md` (§5.3 is the native-C Saturn path; Part 1
flag formalization into `-DRB_PROFILE_TIGHT` / `EMBEDDED` is deprioritized and only
needed if link-map / RAM measurements require it; no Rust-on-Saturn re-test).

## Japanese font

`saturn_font.c` renders UTF-8 on VDP2 NBG0 from a subsetted glyph set baked by
`build_saturn_font.py` from the shared whitelist `tools/font/used_chars.py` and
`tools/font/MPLUS1-Regular.ttf` (same source as the 3DS/GBA ports). ASCII is
8x8 (1 cell); Japanese is 16x16 (2x2 cells), giving 20 fullwidth characters per
line. `cd/FONT.BIN` (130 KB, 4068 cells) is uploaded to VRAM bank B0 at boot;
`PNCN0` points NBG0 at it. Card names, ability text, prompts and rule log are
rendered in Japanese where the engine provides them (`-DSATURN_JA_NAMES`).

## Limitations & Known Issues

- No audio yet.
- **Initial CD load time:** reading `CARDS.BIN` (729 KB) + `ABSTR.BIN` (858 KB) +
  `FONT.BIN` (131 KB) from 2× CD-ROM plus building the card-ability table takes
  several seconds at boot. Pre-baking NUL-terminated blobs and stripping unused
  URL/display strings from `CARDS.BIN` will cut this substantially.
- **SOAK memory growth (~1.6 MB):** `GameState` currently has no destructor
  (`rb_game_destroy()`), so re-initializing `GameState` between soak matches
  retains ~87 KB/match of heap allocations (`snapshots`, `pending_actions`,
  `keepalive`, etc.) until fixed in Part 3.
- Ymir may rewrite `Ymir.toml` on exit and reset its key/gamepad bindings; the
  deck menu accepts any face button so it never appears frozen because of that.
