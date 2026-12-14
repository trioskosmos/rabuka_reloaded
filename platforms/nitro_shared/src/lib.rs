//! Shared front-end code for the Nintendo DS and Nintendo 3DS ports.
//!
//! The two machines are the same idea at different power levels — dual
//! screens, d-pad + A/B/Start/Select/L/R, touchscreen — so the ports share
//! everything that is not a consequence of resolution or CPU/RAM:
//!
//! - [`profile`] — the per-machine numbers (screen sizes, text menu sizing,
//!   card-art size). This is the ONLY place the ports are allowed to differ
//!   in layout terms; rendering code reads its geometry from here.
//! - [`card_no`] — canonical card-number folding (fullwidth → ASCII, case).
//!   The baked blob and deck lists disagree on width/case, so every lookup
//!   on either machine folds through this one function.
//! - [`blob`] — loading a deck's cards out of the engine's compact
//!   `card_binary` blob (no runtime JSON on either machine).
//! - [`keys`] — button masks + edge detection. The DS (libnds `keysHeld`)
//!   and 3DS (libctru HID) bit layouts for bits 0..=11 are identical —
//!   verified against `nds/input.h` and `3ds/services/hid.h` — so one
//!   `Button` enum and one edge detector serve both. (Touch differs:
//!   DS bit 12, 3DS bit 20. Touch stays platform-side.)
//! - [`board`] — the board snapshot (`board_snapshot`): zones, hidden-live
//!   rule, counts, actionable flags derived from `GameState` once, so
//!   renderers never re-derive zone semantics (DS bottom-screen tiles
//!   today; the 3DS graphical flow can adopt it incrementally).
//!
//! What deliberately does NOT live here: rendering and game flow. The DS
//! renders menus through the BlocksDS text console (top) and the board as
//! tiles + card fronts (bottom); the 3DS renders through its
//! citro2d/citro3d shim with a texture atlas and stereoscopic top screen.
//! Both are adapters over the engine's `platform_ui::PlatformUi` trait —
//! the menu/match-runner/language flow in the engine is the shared game
//! loop, and each port only supplies display + input (see
//! `platforms/ds/src/bin/rabuka_ds.rs` and `platforms/3ds/src/nitro_ui.rs`).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod blob;
pub mod board;
pub mod card_no;
pub mod keys;
pub mod profile;

pub use blob::load_deck_cards_from_blob;
pub use board::{
    live_set_hidden, snapshot as board_snapshot, snapshot_paged, NitroBoard, NitroCounts,
    NitroSlot,
};
pub use card_no::normalize_card_no;
pub use keys::{Button, EdgeKeys};
pub use profile::{NitroProfile, DS_PROFILE, PROFILE_3DS};
