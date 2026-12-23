# DS port handoff — known issues & fix plans

## 2026-12-16 top-screen postmortem (read before touching display.rs)

The MODE_5/BG2 bitmap top screen (items 2–3 below, flicker item
(a)) NEVER displayed text in any variant — bgInit, map-base flips
at both unit theories, direct registers. Abandoned entirely.
Current top = MODE_0 BG3 tilemap (the pre-existing working path)
with 16px glyphs from a VRAM tile cache (GBA-style), icons as
fixed 4bpp tile strips in bank 8, logical-line diff presenting.
Two bugs were found en route: (1) DISPCNT bit4 = Tile OBJ Mapping
— clearing it crushed all sprite art (GBATEK); (2) choice lists
never appeared after the record-only presenter landed because
`select_action` ends iterations with `wait_vblank` and never
calls `swap_buffers` — presenting now also happens from
`DsUi::wait_vblank` when lines are pending. Font is Noto Sans
CJK JP supersampled AA (3 ink levels over gradient banks); the
public DS-BIOS TTF is Latin-only (cmap checked: 0 JP glyphs).
GBATEK notes: bitmap screen-base unit is 16KB (SDK example code
right, its comment + bgGetGfxPtr's 8KB wrong); BGxCNT size code
1 = 256x256 bitmap, extended select = bit7, color depth = bit2.

## 2026-12-16 session — aspect / font / icons / detail-board overhaul

User report: cards not at native aspect, weird scaling, text icons
not displayed, font too small, board disappears in detail screens.
All addressed in code; ROM rebuilt (7.64MB, 2026-12-16), engine
suite 6103 passed. Visual melonDS confirmation still owed (GUI
automation unavailable in-session; see VERIFY.md). NOTE: the main
tree's engine did not compile at session start (concurrent WIP:
`HashSet::new()` on the PspHasher alias); fixed minimally to
`HashSet::default()` in engine/src/ability/condition/state.rs:

1. **Native card aspect everywhere.** Bake masters now member
   40x56 (5:7) / live 56x40 (7:5), fit-preserved with transparent
   index-0 padding (`tools/bake_ds_card_art.py` fit_front; live
   cover-crop band and PAD_RGB bars gone). Every display derivation
   in `fronts.rs` is an aspect fit into its rect: stage 40x56 in
   64x64 canvas (waited = true 90° rotation, no 48->32 squeeze),
   hand full-card fit 24x32 (was top-crop / 48->32 squeeze), live
   mini = full master fit 22x16 (was left-half crop), top preview
   aspect fit (was x-only 2x stretch), choice grids fit the cell
   (live stays landscape). Board layout reworked in tile units:
   stage slots 5x7 pitch 6, info column x=20 (minis 3x2), hand row
   17, energy pips in the info bands (dedicated rows dropped).
2. **Text icons actually show.** Root cause of the EN-mode blanks:
   trigger/position tokens (`jidou`, `live_start`, `center`…)
   had NO DS icon (dropped as unreadable 8px word art) and their JP
   labels are suppressed in EN mode, leaving gaps. Top screen now
   blits full-colour 16px icons for the whole token set
   (`tools/bake_ds_icons16.py` -> `icons16_gen.rs`, incl. generated
   gold blade hearts / orange heart_08), like GBA's 16px icons and
   3DS's textured ones. Bottom board keeps 8px silhouette tiles
   for hearts/stats (trigger words stay JP labels there).
3. **Bigger font.** SUPERSEDED by the top-screen postmortem above: the
   MODE_5 Bmp8 bitmap variant was abandoned (it never displayed text in
   any variant). The shipped top screen is MODE_0 BG3 tilemap with 16px
   glyphs from a VRAM tile cache (`tools/bake_ds_font16.py` ->
   `font16_gen.rs`, rasterized from the GBA Yoster font at 14px into
   16px cells; JP charset = the 8px board font's). Trade-off: 12
   lines/screen (was 24), action list shows 8 rows (was 16).
   Bottom board/setup lists stay 8px tiles.
4. **Board stays in detail screens (3DS parity).** Detail/log/
   self-test/controls/perf loops no longer clear the board: the
   bottom board picture freezes behind the top-screen text
   (`clear_top_screen`), and the card art moves to the top screen
   as the preview sprite beside a 23-unit text column (3DS detail
   layout). `draw_detail_art` (board replacement) deleted.

## 2026-12-16 follow-up — wrap maths + flicker

User follow-up: "do you have the maths so it line wraps properly
or whatever the 3ds does, and the icons are the actual icons
right? also there is so much flickering".

1. **Wrap maths (3DS-style, port-accurate).** Engine
   `wrap_text`/`one_line` charged tokens by label length (heart
   token = 7–8 columns for a 2-column glyph; `leftside` = 2 for a
   9-column glyph → mid-row safety wraps). Now
   `PlatformUi::icon_token_cols` (engine/src/game/platform_ui.rs)
   supplies per-port token widths — default = old label estimate
   (zero change other ports), DS overrides with
   ceil(icon_px/8) from icons16 (hearts 2, live_start 11,
   leftside 9). All selection sites (menu.rs, choice_renderer,
   trait-default viewers) route through `wrap_text_with`/
   `one_line_with`. Pinned by engine/tests platform_wrap_tests
   (4 tests). Corpus audit: 32 distinct token names, 13,018
   occurrences, 0 lookup misses; baked icons visually diffed
   against the source PNGs (faithful; magenta in the probe is
   index-0 transparency).
2. **Flicker.** Three causes fixed: (a) top text repainted the
   whole bitmap during active scanout every frame — now
   double-buffered (two 64KB Bmp8 buffers in VRAM_A, flip in
   vblank via bgSetMapBase, flip skipped when logical lines are
   unchanged); (b) hand sprites re-uploaded 40KB/frame during
   scanout — now upload-on-change only (cross-context key
   invalidation for grid reuse); (c) OAM pushed mid-scanout —
   swap_buffers/wait_vblank now wait first, then tick+push OAM
   inside vblank. Visual confirmation still owed (VERIFY.md).

Suite state at close: 6139 passed, 1 failed — q199 deploy test
("ayumu debut must offer position choice"), in the concurrent
session's placement refactor (engine/src/ability/effects/move/
placement.rs area, which also needed the deck-branch
Option alignment to compile). Unrelated to wrap/DS changes
(deck branch untouched by that test's Stage destination).
DS ROM rebuilt clean with all of the above.

### Flicker round 2 (user: still seeing flickering)

Remaining causes after round 1, all now fixed in code:
- **Bottom tilemap was single-buffered**: board.draw() blanked
  the scanned map (1024 cells) then redrew it during active
  display — rows the beam passed between passes flashed blank.
  Now double-buffered like the top screen: maps at VRAM_C bases
  31 (A) / 30 (B) (screen-base field is 5 bits, B cannot be at
  64KB), flip via bgSetMapBase(boardConsole.bgId) in vblank from
  `BoardRenderer::present` (ui.rs swap/wait paths), dirty-gated.
- **Sprite tile uploads during active display** tore the sprite
  being drawn on every card change. `slot_write` now queues
  (kind, addr, bytes) in FrontsCache.pending (32KB spill flush);
  `flush_uploads` writes them in vblank after the map flips.
Suite re-run under the new gate (`cargo test --tests`): **299 +
5842 passed, 0 failed** (concurrent session landed the q199 fix
meanwhile; llcg_bridge split out as its own root). melonDS
window-capture attempts still only grabbed the window behind
(foreground lock) — visual flicker check remains owed in
VERIFY.md terms.

### Top screen blank after bitmap rewrite (fixed same day)

User report: regular menus show nothing on top, detail shows only
card art. Root cause: bitmap screen-base unit is **8KB**
(libnds `bgGetGfxPtr`: `BG_GFX + 0x2000 * map_base`; tutorial
comment: "bitmap base 8 is at offset 64KB"), so buffer B flips
with `bgSetMapBase(2, 8)` — but the SDK `bg_bmp_8bit` example
*code* flips to 4 (+32KB, mid-buffer) contradicting its own
comment, and round 1 copied the code. The +64KB buffer was never
displayed; top showed buffer A's navy middle while sprites
(preview) still drew. Fixed in `nds_top_flip` (base 8) + a boot
nocash log of BG2CNT/mapbase. Text-BG bases (30/31, 2KB units)
were correct. Lesson: trust `bgGetGfxPtr`-style shipping code
over example snippets when they disagree.

### Pink top screen after the base-8 flip (rewritten)

Base-8 build: top screen sometimes solid pink. Pink = palette[0]
(master magenta reserve) as backdrop showing through transparent
index-0 pixels — a displayed buffer containing zero bytes,
reachable via the flip-skip/used-rows bookkeeping (rows a buffer
had never been cleared into, flipped-to-display stale). Rather
than patch the flip a third time, the top presenter was
REWRITTEN (display.rs): single buffer at map base 0, no flipping
anywhere, print/println record logical lines only, and
swap_buffers (in vblank) repaints exactly the lines that changed
vs the presented snapshot (word-wise navy fill + glyph blits).
The buffer then only ever holds navy/ink — index 0 can never be
displayed, under either map-base unit theory, and idle frames
write zero pixels. Bottom tilemap flip (text bases, verified
working on screen) unchanged. Boot log now also dumps DISPCNT.

Follow-up same day ("isn't there supposed to be text on the top
screen"): symptom pattern (black pre-palette-upload, magenta
post-upload, sprites fine) = BG2 showing backdrop, i.e. BG2
never actually displayed in ANY bitmap variant (bgInit, flips at
both disputed units, direct registers). Abandoned MODE_5/BG2
entirely. Final form: top screen back on the proven MODE_0 BG3
tile path (consoleInit + palette normalization restored in the
shim), 16px glyphs via a GBA-style VRAM tile cache (2x2 tiles
per glyph, LRU with current-frame pinning, icons fixed at tile
128 in bank 8's fixed 16-colour palette; tools/bake_ds_icons16.py
v2), same logical-line diff presenting (record lines, repaint
changed rows in vblank, idle frames write nothing). GBATEK
notes for the record: bitmap screen-base unit is 16KB, DISPCNT
bit4 = Tile OBJ Mapping (clearing it crushed sprite art in one
intermediate build — fixed).

## Resolution (2026-12-15 session — all items addressed in code)

ROM rebuilt (`output/rabuka_ds.nds`, ndstool + NitroFS stamp), engine
suite 6106 passed. Visual confirmation still owed per VERIFY.md.

1. **Small ability text** — glyph size is hardware-fixed; detail
   screens now spend the full 24-row console: title+stats on one line,
   no blank separator, 20 body lines visible (was 8). Same bump for
   cached detail, list detail, game log, self-test, controls.
2. **E / heart01 texticons** — root cause found beyond the stale-ROM
   suspect: DS text BG tile numbers are 10 bits (0..1023), and icons
   uploaded at tile ~1126 wrapped onto blank tiles; JP glyphs past
   tile 1023 wrapped too. Fixes: `bake_ds_jp_font.py` now bakes the
   DS-used charset only (872 chars → 858 unique tiles, base 128 fits);
   icons + mini ticks upload into the free gap after the console
   solid tile (~97..127, runtime base from the shim, fit-guarded with
   label fallback); blade/energy/score/draw glyphs added (energy was
   the reported "E"); token aliases normalized (`{{E}}`,
   `{{heart_01}}`, `{{icon_heart_01.png}}`, `{{heart01}}`); DS engine
   stat text (`feature = "ds"`) now emits icon tokens like GBA.
   Triggers/positions keep JP word labels by design.
3. **Thick borders** — corner markers are now 1px-stroke L tiles
   (baked in board.rs `MINI_TICKS`), not solid 8x8 squares; detail
   frame is 4 corner ticks instead of a gold perimeter.
4. **Hand crop/dots** — crop was already fixed; dots were next-slot
   ticks showing through the fan overlap: hand cards carry NO frame
   ticks in normal play now (multi-select marks them instead).
5. **Bare top screen** — selected row's card art preview shows on the
   top screen below the action list when it fits (hidden when the
   list fills the screen); subtle flat zone tints behind zone/hand
   labels on the board. Setup preview moved to bottom-right (23,5 →
   24,16), fixing item 17's overlap too.
6. **Rematch race** — auto-confirm is one-shot on the language menu's
   entry frame; any D-pad press or tap that frame cancels it (taps
   now enqueue before the auto-confirm check).
7. **Affine waited rotation** — offsets re-derived: rotation is about
   the sprite center, art center sits 8px above it, so origin =
   slot−(8,8) (x∓8 by side, y−8 both). The old y was unshifted (8px
   low). Visual check vs VERIFY.md still owed.
8. **Baton descriptions** — row descs now accumulate from both flushed
   windows AND `set_selected_action` (cursor row each frame), with
   resize-preserving growth; unvisited rows keep zone/[BATON] labels.
9. **Multi-select markers** — selected = 4 corner ticks, cursor = top
   ticks, on both the art grid (new flag bit 2 through
   `draw_card_image`) and board-hand multi-select (`set_multi`),
   previously indistinguishable.
10. **Perf RAM** — Start ▸ Perf now shows heap used/free KB from
    picolibc `sbrk` (shim `nds_heap_used/free`; libnds provides
    `sbrk`, picolibc's `_sbrk` does not exist here).
11. Hand paging — already done (Select / HAND label tap); unchanged.
12–16. **Still blocked, evidence re-verified this session**: no
    `save.h` anywhere in the installed libnds include tree (11);
    `arm7_dswifi.elf` has only sound-FIFO handlers and the installed
    tree ships no libxm7/maxmod core source, sole BGM is OGG (14);
    QR = no camera hardware (15); PC-link = no-IP dswifi + excluded
    (16). Deck loading (12) remains bounded by the same RAM/DLDI
    decision as recorded in README.
17. Setup preview overlap — fixed with item 5's move to (24,16).

### Addendum — in-emulator verification (2026-12-15, melonDS driven directly)

Verified on screen (screenshots in the session): hand portraits full
and dot-free, heart/blade/energy/score glyphs in stats AND ability
body, detail body text present, top-screen selected-card preview
(mulligan + main), WAIT label full text, thin gold corner ticks on
stage cards, setup preview clear of the panel text.

- **Hand strips root cause (item 4, corrected):** not (only) fan
  ticks. `tools/bake_ds_card_art.py` emitted a live front for EVERY
  card, so `is_live_card()` (live-index presence) was always true and
  every hand card took the live-squeeze path, displaying as vertical
  strips. Bake now emits live fronts only for live-type cards
  (368 vs 2082); `cards_fronts.bin` regenerated (2.38 MB). Members
  take the portrait path again. Defensive extras kept: per-slot
  cached sprite image re-uploaded each frame, stack-staged VRAM
  copy for hand slots.
- **Waited rotation (item 7):** HW affine never took effect in
  melonDS (rotation params in the shared OAM shadow buffer do not
  survive to oamUpdate — verified by pattern-fill experiments).
  Rotation is now applied in software at write time
  (`fronts::ensure_stage_rot`: 90° rotate + width downscale,
  centered in the slot canvas). Opponent waited card verified
  rotated/shrunk with full WAIT label on screen.
- **WAIT truncation:** the label rendered "WA" (maxw=2). Fixed to
  full-width "WAIT" at slot x.
- **Preview threshold:** raised to <=16 flushed rows (preview at
  ty=16 fills rows 16-23 exactly); verified in main phase.
- **Stat icons:** `feature="ds"` heart/stat variants emit tokens
  (verified glyphs in detail header). Note: a stale worktree rlib
  once masked this — touch the file if cargo seems to ignore edits.
- **Build note:** the main tree's engine is currently uncommitted
  concurrent-session WIP that does not compile (handlers.rs), so
  the shipped `output/rabuka_ds.nds` was built in a worktree at
  ac6cd04e + these exact platforms/ds sources + the platform_ui
  change, then copied into place. Rebuild from the main tree once
  the concurrent engine work lands (same sources, same ROM).
  Engine suite in the worktree: 6106 passed.
- **Baton descriptions (item 8, completed in code):** engine now
  exposes `PlatformUi::set_action_descriptions` (menu.rs computes
  all rows' first-line descriptions once per selection); DS stores
  them into `row_descs`, so baton-sheet variants show real
  descriptions even for rows never scrolled into view. Visible-
  window capture remains as fallback for empty descs.
- **Perf heap (item 10):** free-space initially read 0K via the
  `__eheap_end` linker symbol; switched to libnds' own
  `fake_heap_start/end` bounds (the ones `sbrk` actually uses).
  Verified on screen: ~370K used / ~304K free.
- **Rematch race (item 6) / tap paths:** fixes are in code
  (one-shot auto-confirm cancelled by same-frame D-pad/tap; tap
  queueing). Exact entry-frame timing and melonDS mouse-touch
  injection could not be driven reliably by automation (key/touch
  posts are not frame-aligned), so these two remain code-verified
  only — worth a quick manual check in VERIFY.md terms.

The original per-item diagnosis follows for history.

Written 2026-12-15 after user report that the listed issues are still
present. Read this first in a new session. State of the tree at
writing: commits `529fb8f6` (DS parity), `b27b2404` (cards regen),
`ac6cd04e` (hand art fix) on branch `feat/3ds-ui-motion`; DS ROM
builds clean; engine suite 6106 passed. Working tree clean except
root `README.md` (concurrent session's, not ours).

**First step for every visual item below: close the running melonDS
instances and relaunch via `test_ds_mp.bat`.** Instances opened
earlier in the session still have pre-texticon ROMs in memory, which
explains at least part of the reports. Recheck each item on the
current ROM before changing code.

## User-reported issues (verbatim themes)

### 1. Ability text too small
- **Diagnosis:** DS font is an 8x8 tile font on a 256px screen; detail
  text already wraps at the full 32 columns. There is no larger glyph
  set in the pipeline. This is a hardware-font limit, not a missed flag.
- **Fix options for the next window:** (a) accept (documented
  limitation); (b) spend top-screen rows better — detail screen
  currently spends rows on title + stats + blank + body; trimming the
  blank line and shrinking header duplication gains ~2 body lines;
  (c) render ability text on the bottom board layer instead of the top
  console (same glyph size, no gain — do not bother).
- **Verify:** open any card detail (X on a highlighted card) and judge.

### 2. Texticons still show "E" / "heart01" in ability text
- **Expected current behavior:** heart tokens (`{{heart_01.png|heart01}}`
  etc.) render as colored heart glyphs on BOTH screens (board text and
  top display), via `tools/bake_ds_texticons.py` →
  `src/texticons_gen.rs`, uploaded after JP glyphs
  (`ICON_TILE_BASE = 128 + JP_GLYPHS.len()`). `icon_energy` deliberately
  keeps its 1-char label `E`; blade/score/triggers keep word labels
  (their 8px silhouettes were unreadable blobs — see bake output).
- **If still broken on a fresh ROM, check in order:**
  1. `JP_GLYPHS.len()` vs JP_TILES size/32 (998): if they disagree,
     icons upload at the wrong base and land on wrong tiles. The bake
     script computes base from the .rs file size; board/display use
     `JP_GLYPHS.len()`. They must match.
  2. Token capture in `board.rs::text` / `display.rs::write_text`:
     icon name is collected before `|`; table keys include `.png`.
  3. Which renderer shows the text: detail screen = `display.rs`
     (top), action bar/descs = `board.rs` (bottom). Both wired.
  4. Splash a known heart-cost card detail and screenshot it.
- **Fix if icons desired for blade/energy too:** add them back to
  `ICON_MAP` in the bake script (silhouettes exist, they were dropped
  for readability — user call).

### 3. Highlights/borders still too thick
- Current state: actionable = 2 gold corner tiles (top corners);
  grid cursor = 2 top corner tiles; fallback type markers = 1 tile;
  no panel fills; no cursor band fill. Everything is 8px-tile bound.
- **Next window:** screenshot a live board + grid + setup menu,
  identify exactly which elements the user means (likely candidates:
  the 8px gold corner squares themselves, the gold selected-action
  bar text, setup cursor gold text), then thin further: single-tile
  markers, or drop slot ticks entirely for hand cards (selected-only
  tick already restricts to one card in the action list).

### 4. Hand cards don't appear in full; yellow dots
- **Was:** hand sprites cropped to left 24px (member right quarter
  cut, live art half cut, transparent column at right).
- **Fixed in `ac6cd04e`:** full 32px member art; live art squeezed
  48→32 sampled per-pixel in `fronts.rs::ensure_hand`; sprites fan at
  the 24px pitch.
- **If dots persist on fresh ROM:** screenshot the hand row. Suspects
  if still dotted: corner ticks of the *next* slot showing through
  the fan overlap, or stale sprite tiles from a previous occupant
  (slot_write rewrites all 1024 bytes, so this should not happen).

### 5. "Most of the design is not present"
- DS top screen in gameplay is a plain text console (action list);
  3DS has a rich dashboard/board split. DS layout is inverted
  (board bottom/touch, list top) which is forced by hardware, but the
  top screen is bare: no selected-card preview during the action list.
- **Fix candidates:** show the selected row's card art on the top
  screen during the action list (reuse `show_top_preview`, place it
  in rows below the list or top-right when the list is short);
  subtle zone panel tinting on the board (flat color blocks, no
  borders) to separate stage/hand/live areas; header styling.
  Needs user visual direction via screenshots — do not guess blind.

## Other known gaps (from audits, not yet addressed)

6. **Rematch language auto-confirm race:** after the first language
   pick, `poll_input` queues A every frame while the language menu
   shows. Pressing Down on the entry frame moves the cursor, then
   the queued A confirms the *wrong* (one-down) language. Fix:
   only auto-confirm on the first poll of that menu appearance, or
   suppress auto-confirm for that appearance once any D-pad press
   is seen. (`ui.rs` `poll_input` rematch block + `last_title`.)
7. **Affine waited rotation unverified:** offsets (±8px) and angle
   signs were derived on paper (art center vs sprite center), never
   seen. Check our-side and opponent waited cards on a live board;
   adjust offsets if the rotated art sits off-slot.
8. **Baton sheet:** descriptions only captured for rows that have
   scrolled into view (off-screen variants show zone/[BATON]
   fallbacks); sheet opens via tap on the card or Y on its row only.
9. **Multi-select grid (non-hand zones):** selected cells have no
   visual marker besides the names line on the top screen; cursor
   corners are the only cell-level indicator.
10. **Perf overlay:** frames/seconds + link tx/rx (link matches
    only). No heap/RAM readout exists to show on DS.
11. **Hand paging:** Select key or tapping the `HAND n` label;
    resets whenever the action list changes. No swipe/drag paging.
12. **Deck loading (user decks):** blocked — full card DB doesn't
    fit DS RAM (baked decks only); needs a DLDI harness + format
    decision. See README blocked row.
13. **Persisted settings:** blocked — no save/SRAM API in installed
    libnds (no `save.h` in SDK tree); DLDI file persistence needs
    driver/stub decisions. In-session memory works (rematch flow).
14. **Audio:** blocked — shipped `arm7_dswifi.elf` has no sound
    symbols (`nm` verified); SDK combined cores play tracker
    modules only and the sole BGM asset is OGG audio.
15. **QR scan:** blocked — DS hardware has no camera.
16. **PC multiplayer:** blocked/excluded — `libdswifi9_noip.a` only
    (no IP stack); `pc_relay` is 3DS wire format. User excluded it.
17. **Setup top preview sprite** overlaps text on the right at
    small window sizes (cosmetic, pre-existing).

## Verification owed (user-run, checklist in VERIFY.md)

Deploy animation, corner ticks, live aspect, tap routing/cycling,
two-tap zone deploy, baton sheet, board multi-select (hand + grid),
hand paging, heart icons, waited rotation, rematch memory,
dimmed grid cells, choice lists on touch screen, perf LINK line.
