# Rabuka 3DS Port

Toolchain/build guidance: [`../../engine/3DS_CROSS_COMPILE_GUIDE.md`](../../engine/3DS_CROSS_COMPILE_GUIDE.md)
(`build_3ds.bat` wraps it). This README is the source map: which file to
edit for what. The DS port (`../ds`) shares all non-rendering front-end
logic through [`../nitro_shared`](../nitro_shared) — resolution/power
differences live in `nitro_shared::profile`, nowhere else.

## Entry and top-level flow

| File | Owns |
|---|---|
| `src/bin/rabuka_3ds.rs` | `main`: panic hook, boot log, perf sampling, the `Step` loop. Also the opt-in shared-flow text mode (`sdmc:/rabuka_textmode.txt` → `run_nitro_text_mode`, same engine entry the DS port calls). |
| `src/steps.rs` | `Step` / `SetupPhase` / `Overlay` enums + `dprintln!`. Add a screen = add a phase here first. |
| `src/lib.rs` | Module list only. |

## Setup screens (mode/deck pickers, lobbies, QR)

| File | Owns |
|---|---|
| `src/setup.rs` | All `SetupPhase` rendering + input dispatch: mode pick, deck pick (×2), multiplayer/PC lobbies, QR scan result, deck viewer, control guide, test/scenario pickers. |
| `src/i18n.rs`, `src/lang.rs` | Locale tables (`romfs/locales/`), `tl()`/`tl_fmt()` lookups, engine `Lang` mapping. |

## Gameplay (`Step::Play`)

| File | Owns |
|---|---|
| `src/game/mod.rs` | `PlayState` + `play_step` dispatch (phase handling, AI steps, end-of-game). |
| `src/game/render.rs` | Board drawing: stage/live/hand zones, slot queues to the C board API, attack/performance presentation. |
| `src/game/input.rs` | Board navigation + touch input → actions. |
| `src/game/action_list.rs` | Bottom-screen action list rendering/selection. |
| `src/game/overlays.rs` | START menu, game log, perf stats, revealed-cards overlays. |
| `src/game/baton.rs` | Baton-touch picker overlay (input gate). |
| `src/game/anim.rs` | Card movement/tween animation state. |

## Drawing primitives (`src/ui/`)

`colors.rs` palette constants · `text.rs` text scales/caches ·
`grid.rs` slot geometry · `layers.rs` stereo depth layers ·
`stereo.rs` depth→eye-offset mapping · `card_atlas.rs` card_no→texture
atlas lookup (shared `normalize_card_no` from `nitro_shared`) ·
`menu.rs` shared menu helpers · `hint.rs` hint bar.

## Platform layer

| File | Owns |
|---|---|
| `src/ffi.rs` | Every `extern "C"` declaration for the shim. New C call = declare here once. |
| `src/ctru_shim.c` | C side: init/exit, frame swap, top/bot draw-op queues, board slot state, text, input wrappers, audio, UDS, QR camera. Rust queues ops; swap renders. |
| `src/decode.c`, `src/identify.c`, `src/quirc.*`, `src/version_db.c`, `src/fbi_*` | Vendored C helpers (QR decode, title/version DB, FBI capture task). Treat as frozen unless the feature they serve changes. |
| `src/net.rs`, `src/uds.rs`, `src/pc_transport.rs`, `src/transport.rs` | Multiplayer transports (local wireless UDS, PC-direct LAN) behind the engine `LinkTransport` trait. |
| `src/util.rs` | Small helpers: tick→ms, yielding reader for msgpack loads. |
| `src/nitro_ui.rs` | `PlatformUi` adapter for the shared text flow (the `rabuka_textmode.txt` path): bot-queue text lines + shared `EdgeKeys`. |

## Shared with the DS port (`../nitro_shared`)

Edit there, not per-port copies: machine profile (resolutions, menu
sizing, card-art size), card-number folding, compact-blob deck loading,
button masks/edge detection, and the board snapshot
(`board_snapshot`: zones/hidden-live/counts from `GameState`). The DS
top-screen board and this port's text mode both render from it.

## Assets and build inputs

- `romfs/` — decks, locales, `cards.bin` (bake output), card atlases
  (`romfs/cards_*.t3x` + `cards_manifest.json`), subset font.
- `scripts/convert_cards.py` — atlas + texticon conversion from
  `web_ui/img/cards_webp` (incremental; `RABUKA_CARD_RES` default 192).
- `scripts/build_font.py` — subset JP font rebuild on new characters.
- `build.rs` — compiles the C shim files and links libctru/citro2d.
- Regenerate `cards.bin`/atlases via `build_3ds.bat` steps 4–5; do not
  hand-edit generated romfs artifacts.
