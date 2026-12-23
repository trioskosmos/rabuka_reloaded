# rabuka_nitro_shared — shared DS/3DS front-end logic

The Nintendo DS and Nintendo 3DS ports share one front-end crate because
the machines are the same idea at different power levels: dual screens,
d-pad + A/B/Start/Select/L/R, touchscreen. Everything that is not a
consequence of resolution or CPU/RAM lives here once; everything that is
lives in `profile.rs` as numbers, not code paths.

## What is shared

| Module | What | Why it is shared |
|---|---|---|
| `profile` | `DS_PROFILE` / `PROFILE_3DS`: screen sizes, menu cols/rows, card-art size, RAM class | The only sanctioned difference between the ports. DS: 256×192×2, 32×24 text, 40 px card fronts, 4 MiB. 3DS: 400×240 + 320×240, atlas art at 192 px, stereo top, 128 MiB. |
| `card_no` | `normalize_card_no` (fullwidth→ASCII, case fold, ー→-) | Blob numbers (raw `cards.json`), deck lists (ASCII), and QR codes all disagree; every lookup on both machines folds through this. Superset of the old DS and 3DS folds. |
| `blob` | `load_deck_cards_from_blob(&[&[&str]])` | Deck unions decoded from the engine's embedded `CARD_BLOB` + bytecode abilities. No runtime JSON on either machine. Both builds enable the engine's `compact_card_data` for this. |
| `keys` | `Button`, `EdgeKeys`, raw mask bits 0–11 | DS libnds and 3DS libctru HID use identical bit layouts for the common buttons (verified in the installed headers). One edge detector serves both. Touch differs (DS bit 12, 3DS bit 20) and stays platform-side. |
| `board` | `board_snapshot(GameState, actionable)` → zones/counts/hidden-live | The one derivation of "what the board shows" (active-player flip, face-down live-set until performance, waited flags, actionable highlight). DS renders it as top-screen tiles; renderers must not re-derive zone semantics. |

## What is deliberately not shared

Rendering and the graphical flow. The DS renders text through the BlocksDS
text console and card fronts as sprites from the baked
`cards_fronts.bin` (`platforms/ds/src/display.rs`, `board.rs`,
`fronts.rs`). The 3DS graphical flow
(citro2d queues, card-texture atlas, stereoscopic top screen, touch,
UDS/QR multiplayer) is 3DS-power spend and stays in `platforms/3ds`.
Both ports are adapters over the engine's `platform_ui::PlatformUi`
trait, and the engine's menu/match-runner/language flow is the shared
game loop:

- DS: `platforms/ds/src/bin/rabuka_ds.rs` — always the shared flow.
- 3DS: graphical flow by default; create `sdmc:/rabuka_textmode.txt`
  to run the identical shared flow through `platforms/3ds/src/nitro_ui.rs`
  (bot-queue text on the bottom screen, shared `EdgeKeys`).

## Engine features

This crate depends on the engine with `default-features = false` and no
features of its own. Each port selects the engine feature set on its own
dependency (unification does the rest) — that choice is part of the
power difference:

- DS (`rabuka_ds`): `ds` = no_std + compact_cards + compact_card_data +
  compact_state.
- 3DS (`rabuka_3ds`): full fidelity + `compact_card_data` (so the blob
  loader exists there too). The graphical flow still loads `cards.bin`
  itself; enabling the blob only adds the embedded table.

Forwarding features `ds` / `p3ds` exist so the crate can be tested
standalone on a host:

```
cargo test --manifest-path platforms/nitro_shared/Cargo.toml --features ds
```
