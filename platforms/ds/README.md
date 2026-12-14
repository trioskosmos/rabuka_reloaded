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
| Rematch flow (language + mode/deck cursor memory) | Done: language picker auto-confirms after the first-ever pick; mode/deck cursors restore to their last positions (shared flow always starts at index 0) |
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
| Actionable highlighting | Done, thinner than 3DS borders by necessity: gold corner ticks (8px tiles can't draw 2px borders); ticks mark the *selected* row's card only |
| Empty/hidden slots | Done (transparent + `-`/`????` text, no panel blocks) |
| Opponent stage flipped 180° | Done (sprite h/v flip) |
| Waited-member indication | Done: affine 90° rotation in the shim (`nds_sprite_set` rot path, stage slots own affine indices 0–5; ours +90°, opponent −90° = 180+90 total, 0x180 shrink to fit the slot pitch) plus the `WAIT` label |
| Hand overflow paging | Done (`board_snapshot` windows the hand around the first actionable card, `[n]` label; Select cycles the window manually so the tail is reachable with nothing actionable) |
| Live cards at native aspect everywhere | Done (landscape live crop in hand slots and choice grids) |
| Top-screen context dashboard | Done (setup detail panel + top action list; board lives on the touch screen) |
| Stereo 3D | N/A: DS hardware has no autostereoscopic display |

### Choices & input (see also the choice table in git history / code)

| 3DS feature | DS status |
|---|---|
| Main action list (16 rows here vs 9-row engine cap) | Done (top console; board ticks show the selected row's card) |
| Tap board card to execute its action | Done (jump + confirm) |
| Tap board card with several rows (deploy areas, baton pairings) | Done (repeated taps cycle rows, confirm past the last — DS counterpart of walking the baton sheet) |
| Two-tap zone deploy (tap hand card, then tap stage area) | Done (engine `set_action_zones` + board stage-zone rects; executes that card's row for the tapped area) |
| Ability text icons (hearts/blade/etc. as glyphs, not `heart01` text) | Done (baked silhouette tiles, `tools/bake_ds_texticons.py`, both screens; trigger/blade/energy/score keep readable labels — 8px silhouettes of those read worse than their words) |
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
| Audio (BGM streaming `next_card.ogg` via NDSP + tremor) | **Blocked on content pipeline:** `nm` on shipped `arm7_dswifi.elf` shows no sound symbols; SDK combined targets (`dswifi_maxmod`, `dswifi_libxm7`) play tracker modules only, and the sole BGM asset is OGG audio with no tracker equivalent |
| Text-mode flow (`sdmc:/rabuka_textmode.txt`) | N/A: DS loader path is ROM/argv-based, no SD text-mode file |
| Persisted settings (language/cursor memory across boots) | **Blocked:** no save/SRAM API in the installed libnds (no `save.h` anywhere in the SDK include tree); DLDI file persistence needs a DLDI driver + ROM stub decision first. In-session memory works (rematch flow) |
| User deck loading (SD/DLDI deck files) | **Blocked:** full card DB does not fit DS RAM (baked decks only, 24 fixed at bake time); a loader restricted to the baked card universe plus a DLDI harness/format decision would be needed first |
| QR camera decode (quirc) | Blocked with QR Scan (no camera) |

## Board rendering notes

Highlights are corner ticks, not filled bars (see `board.rs` `frame`):
at 8px tile granularity a full gold bar reads as a bezel covering the
art, which is exactly what the 3DS thin-border style avoids.
