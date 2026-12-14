#![no_std]
#![no_main]

//! Rabuka DS entry point — init, panic screen, run the shared flow.
//! Everything else lives in the library modules (see `rabuka_ds` docs):
//! `ui` (PlatformUi adapter), `board` (bottom-screen graphics), `display`
//! (top console), `input`, `ffi`, plus `rabuka_nitro_shared` for the
//! profile/blob-loader/keys shared with the 3DS port.

extern crate alloc;

use alloc::ffi::CString;
use alloc::format;
use alloc::vec::Vec;

use rabuka_ds::decks_baked::DECKS;
use rabuka_ds::display::Display;
use rabuka_ds::ffi;
use rabuka_ds::input::Input;
use rabuka_ds::ui::DsUi;

use rabuka_engine::game::platform_ui;
use rabuka_engine::rng;
use rabuka_nitro_shared::load_deck_cards_from_blob;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let msg = format!("PANIC: {}", info);
    if let Ok(c) = CString::new(msg) {
        unsafe {
            ffi::nds_clear();
            // CString::as_ptr is *const c_char (i8 on this target); the
            // shim declares these as *const u8 — same bytes, same ABI.
            ffi::nds_nocash_log(c.as_ptr() as *const u8);
            ffi::nds_print(b"FROZEN - PANIC\n\0".as_ptr());
            ffi::nds_print(c.as_ptr() as *const u8);
            ffi::nds_set_backdrop_color(0x001F); // red top screen (main backdrop)
        }
    }
    loop {
        unsafe { ffi::nds_wait_vblank() }
    }
}

#[no_mangle]
pub extern "C" fn main(argc: i32, argv: *const *const u8) -> i32 {
    let _ = argc;
    let argv0: &str = if argv.is_null() {
        ""
    } else {
        let p = unsafe { argv.read() };
        if p.is_null() {
            ""
        } else {
            let mut len = 0usize;
            while unsafe { p.add(len).read() } != 0 {
                len += 1;
            }
            core::str::from_utf8(unsafe { core::slice::from_raw_parts(p, len) }).unwrap_or("")
        }
    };
    unsafe {
        ffi::nds_init();
    }

    let mut display = Display::new();
    let mut input = Input::new();
    init_rng();

    display.println("Rabuka DS - loading...");
    display.swap_buffers();

    let decks = DECKS;
    let deck_names: Vec<&str> = decks.iter().map(|d| d.name).collect();

    // Loop back to the mode/deck menus after each match (3DS graphical
    // flow returns to setup). One DsUi for the process lifetime:
    // `begin_setup` re-enters bottom-screen setup routing per match and
    // the picked UI language persists across matches.
    let mut ui = DsUi::new(&mut display, &mut input, argv0);
    loop {
        platform_ui::run_embedded_game(&mut ui, &deck_names, |i| decks[i].cards, |a, b| {
            load_deck_cards_from_blob(&[decks[a].cards, decks[b].cards])
        });
    }
}

fn init_rng() {
    let tick = unsafe { ffi::nds_get_tick() };
    rng::seed(if tick == 0 { 1 } else { tick as u32 });
}
