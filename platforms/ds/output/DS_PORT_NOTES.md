# Rabuka DS Port — Rebuild Notes

This document records the complete history of the Nintendo DS port, the problems
with the original implementation, the debugging that led to its deletion, and the
working toolchain/approach that replaced it.

---

## 1. The original port (deleted)

The first DS port lived in `platforms/ds/` and used:

- **devkitPro devkitARM** (`C:/devkitPro/devkitARM`) + **calico** linker specs
  (`ds9-large.specs`).
- A handwritten C shim (`nds_shim.c`) wrapping **libnds** (video, console, keys).
- A **custom Rust global allocator** (`DsAllocator`) backed by newlib `malloc`
  via `ds_malloc/free/realloc`, with a custom `_sbrk` that grew a `_brk` pointer
  capped at `0x02400000`.
- Engine build with the `ds` feature (`no_std` + `compact_cards` +
  `compact_card_data` + `compact_state`).
- `serde_json` runtime parsing of `decks.json`.

It compiled and booted far enough to render menus, but **always crashed before
reaching the Main phase** of a game.

### Symptoms observed

1. **Hardware fault** (`FLAG=0x02` data abort) with `PC=0x020d61a8`,
   `R0=0x0000001c`, deep stack. Disassembly showed the fault inside **newlib
   malloc's free-list walk** dereferencing a corrupt node (`ldr r1,[r4]` where
   `r4≈0x1c`) — classic heap free-list corruption.
2. A redzone-canary allocator (added to catch the corrupting write) reported
   `HEAP OVRUN sz=0x12` (18 bytes) during boot.
3. `ds_heap_used()` always read **0** — the custom `_sbrk`/`_brk` was never
   actually driving the malloc in use. The heap setup was not what the code
   believed, i.e. the C heap was unreliable.

### Debugging detours

- A host-side repro (`hf_temp/repro_ds/`) proved the **engine load path
  completes cleanly** under a standard allocator — the game code itself was not
  the culprit.
- The host canary allocator used for that test was itself buggy (misaligned
  canary writes, `format!`-inside-allocator recursion), producing false alarms.
- Conclusion: the instability was in the **DS memory layer** (a broken
  C-heap/malloc interaction), not the game logic.

## 2. Decision: delete and rebuild

The DS port was deleted (`platforms/ds`, `output_ds`, `build_ds.bat`) and rebuilt
from scratch on a **modern, supported toolchain** rather than patching the old
one.

### Research material cloned under `research/ds_rust/`

- **`nds-rs`** (BlueTheDuck) — Rust safe wrapper over libnds for BlocksDS.
  Primary reference for the build recipe (target JSON, `build-std`, linker
  specs).
- **`libnds-rs`** (oxcabe), **`libnds-rust-bindings`** (STBoyden) — additional
  bindings for reference.
- Existing C homebrew under `research/ds_homebrew/` (devkitPro libnds).

## 3. Toolchain: Wonderful + BlocksDS

Installed manually (this machine's MSYS2 is devkitPro's Cygwin-based fork, so the
Windows bootstrap wasn't drivable headless):

- **Wonderful toolchain** at `/opt/wonderful`
  (`wf-pacman` bootstrap → `wf-tools`, `toolchain-gcc-arm-none-eabi-*`).
- **BlocksDS SDK** cloned to `/opt/wonderful/thirdparty/blocksds`, built and
  installed to `/opt/wonderful/thirdparty/blocksds/core`:
  - `libs/libnds` (libnds9.a, headers), `libs/maxmod`
  - `sys/crts` (ds_arm9/ds_arm7 specs + linker scripts)
  - `sys/arm7` ARM7 cores (`arm7_minimal.elf` etc.), installed as
    `sys/default_arm7/arm7.elf`
  - `tools/bin2c`, `tools/grit`
  - Notes: `tools/dlditool` had an `addr_t` clash with MSYS2 headers (renamed to
    `wd_addr_t`); `ndstool` needed `libiconv-devel`; the DS's own `ndstool` is
    packed with devkitPro's `ndstool.exe`.
- **Key difference vs old port**: BlocksDS uses **picolibc**, a modern newlib
  fork with a *correct* `_sbrk`/heap setup. The Rust global allocator simply
  wraps `malloc/free/realloc` (the same pattern `nds-rs` uses). No custom
  allocator, no canary scheme, no fragile C-heap workarounds.

## 4. The new `platforms/ds`

Minimal, self-contained crate (no bindgen, no libc crate, no serde at runtime):

```
platforms/ds/
  Cargo.toml                 # deps: rabuka_engine (ds feature), log
  build.rs                   # compiles nds_shim.c, links shim + libnds9
  .cargo/config.toml         # target json, nightly build-std, linker
  .cargo/armv5te-nintendo-ds-newlibeabi.json
  src/nds_shim.c             # tiny C shim: init, printf, clear, keys, vblank,
                             #   gettimeofday stub (no real DS clock)
  src/bin/rabuka_ds.rs       # no_std/no_main, allocator, panic handler, main
```

### Target JSON highlights

- `cpu: arm946e-s`, `+soft-float,+strict-align,+atomics-32`
- `max-atomic-width: 32`, `min-atomic-width: 8`, `atomic-cas: true` — required so
  the nightly rustc reports `target_has_atomic="ptr"` (enables `alloc::sync::Arc`,
  needed by the engine's `serde` dependency).
- `late-link-args`: `-lc -lgcc -specs=<ds_arm9.specs>` (Windows path form).
- Build with `cargo +nightly build --release -Zjson-target-spec` (build-std via
  `.cargo/config.toml`).

### Why no crashes now

- **Stable heap**: BlocksDS picolibc `malloc` is the global allocator.
- **No runtime JSON**: decks are baked into the ROM (the `bake` step), so the
  boot path does no parsing.
- **Proper crt0/linker scripts** from BlocksDS specs.

## 5. Status

- `cargo +nightly build --release -Zjson-target-spec` succeeds.
- `platforms/ds/output/rabuka.nds` packs the ARM9 ELF + ARM7 core; boots in
  **melonDS 1.1** (process stays alive, no crash) — the current build is a
  "hello world + frame counter" smoke test.
- Next: wire the real game — baked deck loading (`card_binary` blob),
  `platform_ui::PlatformUi` (display/input), and the main loop matching the
  3DS/PSP ports (with `reset_loop_detection` per action).

## 7. 3DS-parity rebuild (2026-12-14): shared crate, board art, NitroFS

Goal: copy the shipped 3DS design onto DS (differences only resolution/
power), borrowing GBA tile-layout ideas where DS power runs out.

- **Shared crate** `platforms/nitro_shared` (`rabuka_nitro_shared`):
  `profile` (DS_PROFILE/PROFILE_3DS geometry+power), `card_no`
  (`normalize_card_no`), `blob` (deck-card blob loader), `keys`
  (Button/EdgeKeys; DS/3DS bit layouts verified identical), `board`
  (snapshot: zones, hidden-live rule, counts incl. energy active/total
  and total blades). Host tests: 9/9 pass. Both ports consume it; the
  3DS also gained an opt-in text mode (`sdmc:/rabuka_textmode.txt`)
  running the same shared flow as DS.
- **Screen roles match shipped 3DS exactly** (verified against
  `ctru_shim.c` bot target + Azahar match screenshot, not docs):
  gameplay header/action text on TOP, graphical board on BOTTOM.
  Setup/main menus are the exception: 3DS `setup.rs` draws choice lists
  on the BOTTOM screen with detail/header on top, so DS does the same
  (`ui.rs` setup_phase: engine text → bottom board text layer until
  first `render_board`; title + selected line duplicated to the top
  console as the detail header; cursor row = panel band + gold text).
  X mirrors the 3DS graphical preview button (shared trait
  `just_pressed_x` → card/deck detail in list menus, card grids and
  the action list; DS + 3DS textmode wire it). The setup detail panel
  also draws real art on the TOP screen: one main-engine 64x64 OBJ
  sprite (VRAM_B, kind 3) showing the selected deck's first card,
  upscaled from the stage front (the 3DS `render_top_menu` card
  slot). After a match the bin loops back into `run_embedded_game`,
  whose `PlatformUi::begin_setup` hook re-enters bottom-screen setup
  routing (previously post-match menus rendered on top until reboot).
- **Deck contents + choice grids**: L/R on a deck row opens a paged
  5x2 grid of the deck's cards with real sprite art (shared engine
  hook `PlatformUi::show_list_detail`, default = text viewer; DS
  override renders deck contents like 3DS DeckViewer). Choice-grid
  cells (`draw_card_image`) likewise show sprite art in bordered
  cells (hand slots, board hidden during grids), text box fallback.
- **Language picker + strict separation**: the shared flow now opens
  with `select_language` (`PlatformUi::set_ui_lang` hook; DS stores
  it, JP default, persists across looped matches). Every DS chrome
  string (setup panel, hints, deck viewer, Start menu zones/log,
  board labels) resolves in the picked language only. EN card names
  come from a baked table (`tools/bake_ds_names.py` →
  `names_en_gen.rs`, source: 3DS `romfs/locales/names.json`); EN
  ability texts from a compressed NitroFS table
  (`tools/bake_ds_ability_en.py` → `ability_en.bin`, DSAB format,
  on-disk binary search in `i18n.rs`). Untranslated abilities show
  an EN placeholder, never JP text. Engine rule-log body text stays
  JP in EN mode (same as 3DS graphical EN, which translates only
  `[[markers]]`).
- **Modes**: shared menu mirrors 3DS graphical names — VS AI /
  Sandbox (local 2P hotseat) / AI vs AI / Scenario Debug (the
  deterministic DUO-baton arrangement ported from 3DS
  `scenario_duo`, driven hotseat via `run_match_state`).
  QR Scan / Local MP / PC Multiplayer are deferred on SDK evidence:
  this BlocksDS build ships only libnds7/9 + libmm archives (no wifi
  archive at all) and no wifi/socket/wireless API headers anywhere
  in its include tree (checked arm9+arm7 listings); its camera.h is
  the DSi Aptina camera FIFO/I2C API, unusable from a DS-mode ROM
  (and absent in melonDS DS mode). DS<->DS wireless would need a
  wifi-capable SDK or a hand-ported ARM7 wireless driver — revisit
  only then. DS multiplayer today is Sandbox hotseat (verified:
  both players alternate on one shared state).
- **Touch navigation**: taps queue synthetic presses — in setup
  lists a tap routes the cursor to the tapped row then confirms
  (3DS touch rows); elsewhere tap = A. Modal viewers treat tap as A.
- **Hand window**: the shared snapshot now returns the full hand
  plus `hand_offset` (window starts two before the first actionable
  card), so playable cards are never windowed off-screen; the DS
  label shows the offset when the hand overflows.
- **Start menu from Main**: engine `select_action` now routes Start
  to `open_start_menu` (previously reachable only from choice
  grids); DS adds a Perf item (frames + timer seconds).
- **Card art (GBA-style bake)**: `tools/bake_ds_card_art.py` emits
  `cards_fronts.bin` (DSF1: shared GBA master palette + per-card zlib
  8bpp tile fronts; stage 32x48 = 4x6 tiles, live 48x16 = 6x2), packed
  into NitroFS by ndstool `-d platforms/ds/baked`. Loader
  (`fronts::FrontsCache`) binary-searches the index, inflates with
  miniz_oxide, and uploads palette + tiles. Byte path verified on
  device (FNV-1a of inflated data matches host exactly).
- **NitroFS marker**: devkitPro ndstool does NOT write the `NitroFS!`
  string libnds checks after the FAT when falling back to
  cartridge-command reads (the melonDS path, where `argv[0]` is empty).
  `tools/patch_nitrofs_magic.py` stamps it into the FAT padding after
  packing; `build_ds.bat` now runs it automatically.
- **Cart reads**: CPU/DMA reads of the 0x08000000 cartridge window
  return open-bus garbage under melonDS direct boot (measured halfword
  at A = 0xFE08+(A>>1)). Real data only flows through libnds NitroFS
  cartridge commands. A manual DMA ROM-window reader remains as a
  fallback for loaders where NitroFS init cannot open the ROM file;
  it is not expected to work under melonDS direct boot.
- **Fronts display path**: BG 8bpp palette banking proved unreliable
  in this SDK/melonDS stack (melonDS ignores the BG palette-bank bits
  for 256-color BGs without extended palettes, so bank 1 read the text
  palettes — confirmed in melonDS `GPU2D_Soft.cpp`). Fronts were pivoted
  to sub-engine OBJ sprites in VRAM_D (GBA approach; sprite palette
  bank 0 at 0x05000600, fixed slot per board position; stage 32x64
  sprites with 32x48 art, opponent flip shifted -16px to compensate
  the 64px canvas; live minis written at sprite stride 4 with a
  transparent 4th column; hand crops leave the 4th column transparent
  so 32px sprites on a 24px pitch don't overpaint neighbours).
  Verified rendering in melonDS (2026-12-14): stage/hand art
  recognizable, shadow OAM == hardware OAM readback.
  Root cause of the long invisibility: the engine Main loop
  (`menu.rs::select_action`) ends iterations with `wait_vblank()`, not
  `swap_buffers()` — and the OAM push lived only in `swap_buffers`, so
  sprite shadow state never reached hardware during battle.
  `DsUi::wait_vblank` now pushes OAM too. (Related trap: multiple
  stale melonDS processes accumulate if not killed — screenshots then
  silently come from old ROMs; `ds_drive.ps1` runs must kill prior
  instances first.)
- **No tile-thick bezels**: slot frames are text-layer solid tiles
  (8px minimum) drawn OVER the sprites, so a full perimeter covered
  half the art width. Actionable highlight is now a gold TOP bar only
  (like live minis); empty slots are panel fill + dash, no perimeter.
  (3DS draws 2px borders; DS tiles cannot go thinner.)
- **Board overlay / Start menu / detail art**: Select in a choice
  grid shows the live board (`show_board_overlay` override); Start
  opens a stats + game-log + zone-contents menu (`open_start_menu`
  override; zones render as the same 5x2 art grid, hidden live sets
  stay faceless). Card/action detail (`show_detail_screen` /
  `show_card_detail` overrides) draws the card's stage front on the
  bottom board under top-console header/body text — previously both
  hooks were text-only defaults and Select/Start were dead in grids.
- **Japanese text**: DS defaults to Japanese (like 3DS). Both screens
  render it via the baked 8x8 JP glyph subset (872 glyphs over 858
  tiles, `tools/bake_ds_jp_font.py` → `jp_font_gen.rs`, tile 128): bottom
  board layer in VRAM_C, and the TOP console through a custom
  tilemap writer (`display.rs`) over the BlocksDS text console BG
  with the same glyphs uploaded into its char slot (palette banks
  0/3/6/7 normalized in `nds_init`). 11 glyphs are missing from both
  source fonts (blank). 8px kanji is crude by hardware necessity
  (GBA uses 16px glyphs).
- **Layout (space use)**: stage pitch 5 (x=1,6,11); info column at
  x=16 with 4-wide mini cells (pitch 4, art 3 tiles + transparent
  4th sprite column) — no wasted cols 17-19. Header columns no
  longer overlap (score 20..27, action count 28..31). All slot
  frames are top-bar only, including the text fallbacks (no
  perimeter bezels anywhere).
- **Shared vs per-port**: engine flow + `nitro_shared` (snapshot,
  profile, keys, blob, card_no) are shared; per-port code is only the
  renderer (DS tile board/sprites vs 3DS citro board) and setup
  presentation (DS bottom-text setup routing vs 3DS `setup.rs`).
  DS verification drives use background `PostMessage` keys +
  `PrintWindow` captures only — never foreground-stealing taps.

## 6. Build & run (this machine)

```bash
export PATH="/opt/wonderful/bin:/opt/wonderful/toolchain/gcc-arm-none-eabi/bin:$PATH"
export BLOCKSDS=/opt/wonderful/thirdparty/blocksds/core
export WONDERFUL_TOOLCHAIN=/opt/wonderful
cd platforms/ds
cargo +nightly build --release -Zjson-target-spec
# pack ROM:
"C:/devkitPro/tools/bin/ndstool.exe" -c ../ds/output/rabuka.nds \
  -9 C:/rust_targets/armv5te-nintendo-ds-newlibeabi/release/rabuka_ds.elf \
  -7 /opt/wonderful/thirdparty/blocksds/core/sys/default_arm7/arm7.elf
```
