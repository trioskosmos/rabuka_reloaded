# Rabuka DS Port

Toolchain/build: `build_ds.bat` (Wonderful/BlocksDS, custom DS target).
Multiplayer test launcher: `test_ds_mp.bat` (two preconfigured melonDS
instances; LAN dialogs are manual — melonDS 1.1 has no auto-host config
or CLI, verified against upstream 1.1 source).

## 3DS → DS parity inventory

Complete feature list of the 3DS graphical port (`../3ds/src/setup.rs`,
`../3ds/src/game/`, `../3ds/src/ui/`) against this port. Status key:
**Done** = implemented, **Equivalent** = same function, different
presentation forced by hardware/shared flow, **Blocked** = cannot be
ported on DS hardware/SDK (evidence given), **Excluded** = user call.

### Setup & modes

| 3DS feature | DS status |
|---|---|
| Mode select (VS AI / Sandbox hotseat) | Done (shared flow) |
| AI vs AI watch mode | Done (shared flow) |
| Scenario Debug (DUO baton arrangement) | Done (shared Scenario mode) |
| Deck pick (own / P2 in hotseat) + touch rows | Done (setup lists, tap-to-row) |
| Deck-contents viewer (X preview) | Done (`show_deck_contents`) |
| Control guide screen | Done (Start ▸ Controls) |
| On-device test suite (`Testing` phase) | Done at DS scale (Start ▸ Self-Test: blob load, abilities, match build, executed actions; refused during link matches to protect lockstep RNG) |
| Rematch flow (language + mode/deck cursor memory) | Done: language picker auto-confirms after the first-ever pick — one-shot on the menu's entry frame, cancelled by any D-pad/tap that frame (the old per-frame queue confirmed the wrong language when Down was pressed on entry); mode/deck cursors restore to their last positions (shared flow always starts at index 0) |
| Loading/prewarm screen | Equivalent: match build is synchronous from the baked blob, no load wait to hide |
| QR Scan deck import (`QrScan`/`QrResult`) | **Blocked:** DS hardware has no camera (cameras are DSi/3DS-only); the 3DS path uses the ctru camera + quirc |
| PC Multiplayer (`MultiplayerPc*`, IP entry) | **Blocked + excluded:** installed dswifi is `libdswifi9_noip.a` only (no IP stack for sockets), and `pc_relay` speaks the 3DS RBKP wire format; user excluded PC-link experiments |

### Local multiplayer (UDS on 3DS / dswifi MP on DS)

| 3DS feature | DS status |
|---|---|
| Host creates network / client scans + selects host | Done (`open_link`: beacon host / scan+pick) |
| Hello handshake before proceeding | Done (`LINK_HELLO`/`LINK_HELLO_ACK`, mirrors 3DS hello) |
| Deck sync before match build | Done (setup-packet exchange; both sides must receive peer setup **and** setup-ack before either enters — no one-sided entry) |
| Action sync with retransmit + dedup + ack | Done (engine lockstep `send_reliable`/`recv_action`, seq+ack) |
| Waiting-for-opponent state (no frozen frame) | Done (periodic board redraw + top-screen indicator in wait spins) |
| Abort a stuck wait | Done (B via `poll_cancel`; DS transport wires the pad edge) |
| Chunked transport over small frames | Done (200B MP frames, START-flag resync so lost chunks don't chain-corrupt retransmits) |

### Gameplay presentation

| 3DS feature | DS status |
|---|---|
| Board with real card art (stage/live/hand zones) | Done (sprite fronts from `cards_fronts.bin`) |
| Card movement animation (`anim.rs` tweens) | Done (sprite slide tweens between zones, `BoardRenderer::tick_anim`) |
| Actionable highlighting | Done, thinner than 3DS borders by necessity: thin 1px-stroke gold corner ticks (mini L tiles baked in `board.rs`, not solid 8px squares); ticks mark the *selected* row's card only, and hand cards carry no ticks in normal play (fan overlap showed next-slot ticks through as gold dots — multi-select marks hand cards instead, selected ≠ cursor) |
| Empty/hidden slots | Done (transparent + `-`/`????` text, no panel blocks) |
| Opponent stage flipped 180° | Done (sprite h/v flip) |
| Waited-member indication | Done: true 90° rotation in software (`fronts::ensure_stage_rot` rotates the 40×56 master to 56×40, centred in the 64×64 canvas — no squeeze; HW affine measured not surviving oamUpdate) plus the `WAIT` label. Ours CCW, opponent CW (= 180+90 total from upright) |
| Hand overflow paging | Done (`board_snapshot` windows the hand around the first actionable card, `[n]` label; Select cycles the window manually so the tail is reachable with nothing actionable) |
| Card aspect / space use | Done: masters bake at native aspects (member 40×56 = 5:7, live 56×40 = 7:5, transparent padding only); every derivation is an aspect-preserved fit — stage slots 5×7 tiles pitch 6, live minis are full-card 22×16 fits, hand cards are full-card 23×32 fits (no crops/squeezes anywhere), grids fit the cell with live cards letterboxed landscape |
| Top-screen context dashboard | Done (setup detail panel + top action list in a 16px tilemap font, 12 lines; board lives on the touch screen). Gameplay top screen also shows the selected row's card art (preview sprite below the action list when it fits) and the board carries subtle flat zone tints behind the zone/hand labels. Detail screens keep the board visible (frozen) on the bottom screen with art + text column on top, like 3DS detail |
| Stereo 3D | N/A: DS hardware has no autostereoscopic display |

### Choices & input (see also the choice table in git history / code)

| 3DS feature | DS status |
|---|---|
| Main action list | Done (top tilemap screen, 8 rows visible at 16px; board ticks show the selected row's card) |
| Tap board card to execute its action | Done (jump + confirm) |
| Tap board card with several rows (deploy areas, baton pairings) | Done (repeated taps cycle rows, confirm past the last — DS counterpart of walking the baton sheet) |
| Two-tap zone deploy (tap hand card, then tap stage area) | Done (engine `set_action_zones` + board stage-zone rects; executes that card's row for the tapped area) |
| Ability text icons (hearts/blade/etc. as glyphs, not `heart01` text) | Done: top screen blits full-colour 16px icons for the whole token set (`tools/bake_ds_icons16.py` — hearts in their real colours, blade/energy/score/draw, and the trigger/position word icons legible at 16px; generated gold blade-hearts + orange heart_08). The old 8px tile icons dropped the word icons, so EN mode (JP labels suppressed) showed blank gaps where triggers belong. Bottom board keeps 8px silhouette tiles for hearts/stats (`tools/bake_ds_texticons.py`, uploaded into the free gap after the console solid tile — tile numbers are 10-bit) with JP word labels for triggers |
| Baton picker sheet (graphical pairings) | Done: tapping a hand card with baton variants opens a sheet (top-screen art preview + variant list with desc/area/[BATON] marks, tap or D-pad + A); non-baton multi-row cards still tap-cycle |
| Tap card to inspect (default tap) | Done (detail cache from render-time GameState; X/R row detail also works) |
| Image choice grid (`SelectCard` count=1) | Done (shared `choose_card_grid`; tap cell picks; dimmed = text box) |
| Multi-select (`SelectCard` count>1: mulligan, live-set) | Done: hand zone toggles on the live board (tap/D-pad hand cards, corner ticks = selected, auto-completes at count); other zones use an art-grid multi-select (paged cells, tap/D-pad toggles, dimmed = text box). B skips when allowed |
| `SelectTarget` / `SelectPosition` | Equivalent: text lists on the touch screen (tappable), not direct board-zone taps |
| `SelectHeartColor` / `SelectHeartType` | Done (mandatory text list, touch screen) |
| `SelectAutoAbility` (detailed queue list) | Done (shared detailed renderer) |
| `SelectLiveSuccess` | Done (card-backed list + R/X detail) |
| RPS / first-attacker choice | Done (action-list rows, as in shared flow) |
| Zone viewer / game log / perf stats (Start menu) | Done (DS Start menu mirrors the 3DS overlays) |
| Board overlay in grids (Select) | Done (`show_board_overlay`) |

### Platform

| 3DS feature | DS status |
|---|---|
| Audio (BGM streaming `next_card.ogg` via NDSP + tremor) | **Blocked on content pipeline:** the shipped `arm7_dswifi.elf` carries only the libnds sound-FIFO handlers (no tracker/BGM engine — `nm` shows `installSoundFIFO`/`soundCommandHandler`, nothing that decodes modules or streams audio), the installed SDK tree has no `dswifi_libxm7`/`dswifi_maxmod` core source to build one from, and tracker cores play MOD/XM-style modules only while the sole BGM asset is OGG audio with no tracker equivalent |
| Text-mode flow (`sdmc:/rabuka_textmode.txt`) | N/A: DS loader path is ROM/argv-based, no SD text-mode file |
| Persisted settings (language/cursor memory across boots) | **Blocked:** no save/SRAM API in the installed libnds (no `save.h` anywhere in the SDK include tree); DLDI file persistence needs a DLDI driver + ROM stub decision first. In-session memory works (rematch flow) |
| User deck loading (SD/DLDI deck files) | **Blocked:** full card DB does not fit DS RAM (baked decks only, 24 fixed at bake time); a loader restricted to the baked card universe plus a DLDI harness/format decision would be needed first |
| QR camera decode (quirc) | Blocked with QR Scan (no camera) |

## Board rendering notes

Highlights are thin corner ticks, not filled bars or solid squares
(see `board.rs` `frame`/`MINI_TICKS`): at 8px tile granularity a full
gold bar reads as a bezel covering the art and a solid 8x8 square
reads as a gold dab, which is exactly what the 3DS thin-border style
avoids — a 1px L stroke inside the tile is the DS equivalent. Hand
cards carry no ticks in normal play (fan overlap); multi-select owns
the hand markers there.

Perf overlay (Start ▸ Perf) shows frames + seconds, link tx/rx in
link matches, and heap used/free from picolibc `sbrk` (shim
`nds_heap_used/free`: __end__ → current break → __eheap_end).
