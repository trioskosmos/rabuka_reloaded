#![no_std]

//! Rabuka DS port library. Module map (one concern per file — start here
//! when editing):
//!
//! - `ffi`     — declarations for the BlocksDS C shim (`nds_shim.c`).
//! - `display` — top-screen 16px bitmap text (styled menus, icons).
//! - `board`   — bottom-screen graphical board on the touchscreen (tile
//!   boxes/labels drawn from the shared
//!   `rabuka_nitro_shared::board_snapshot`), mirroring the 3DS layout.
//! - `input`   — pad polling over the shared DS/3DS edge detector.
//! - `ui`      — `DsUi`, the engine `PlatformUi` adapter.
//! - `jp_font_gen` — generated 8×8 Japanese glyph tiles (tools/
//!   bake_ds_jp_font.py) for the board text layer; do not hand-edit.
//! - `decks_baked` — generated deck table (tools/bake_deck_cards.py; the
//!   24-deck menu prefix — do not hand-edit).
//!
//! The binary (`src/bin/rabuka_ds.rs`) is only init + panic + run.

extern crate alloc;

use alloc::alloc::handle_alloc_error;
use core::alloc::{GlobalAlloc, Layout};

pub mod ffi;

pub mod board;
pub mod decks_baked;
pub mod display;
pub mod fronts;
pub mod i18n;
pub mod input;
pub mod link;
pub mod jp_font_gen;
pub mod font16_gen;
pub mod icons16_gen;
pub mod texticons_gen;
pub mod names_en_gen;
pub mod ui;

// ── Allocator: BlocksDS picolibc malloc (stable, proper heap) ───
struct PicolibcAlloc;
unsafe impl GlobalAlloc for PicolibcAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = ffi::malloc(layout.size());
        if p.is_null() {
            handle_alloc_error(layout);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        if !ptr.is_null() {
            ffi::free(ptr);
        }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = ffi::realloc(ptr, new_size);
        if p.is_null() {
            handle_alloc_error(layout);
        }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = self.alloc(layout);
        if !p.is_null() {
            core::ptr::write_bytes(p, 0, layout.size());
        }
        p
    }
}
#[global_allocator]
static ALLOC: PicolibcAlloc = PicolibcAlloc;
