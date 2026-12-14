#![allow(unused_unsafe)]
// Rabuka 3DS — interactive card game with direct framebuffer text rendering.
// Uses the 3DS shared system font (fontGetSystemFont) which includes full
// Japanese on JPN/USA/EUR consoles. No font files or extra libraries needed.
//
// RAM constraints (measured with --release on desktop, 3DS ARM11 ~10x slower):
//   sizeof(Ability) = 19968 bytes  // 20 KB each — dozens of Option<Box<...>> fields
//   sizeof(Card) = 504 bytes
//   2280 cards → ~1.1 MB
//   cards.bin: 2100 KB (MessagePack, 33% smaller than JSON)
//   abilities.json: 1453 KB on disk
//
// Loading strategy (abilities deferred to after deck selection):
//   1) Read cards.bin via rmp_serde + YieldReader → Vec<Card> (no abilities, ~2s)
//   2) Select two player decks → ~120 unique card_nos
//   3) Read abilities.json, build ability map, attach ONLY for deck cards
//      (~120 clones × 20KB = ~3MB instead of 33MB for all 1727)
//   4) Build game and play
// This avoids the 3DS watchdog (no extended JSON parsing) and saves ~30MB RAM.
//
// TEXT RENDERING:
// Renders text directly to RGB565 framebuffers using fontGetSystemFont().
// The system font texture sheets (A4 format, 8x8 tiled) are in shared memory
// and read via CPU-side tiled texture decoding. No GPU or extra libraries.
// ~7ms per frame at 268MHz (memset + half-scale glyph blit for 600 chars).
// See ctru_shim.c for detailed memory breakdown.

// Desktop mode uses none of these; suppress warnings
#![cfg_attr(not(feature = "3ds"), allow(unused_imports, dead_code))]

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use rabuka_engine::card::Card;
use rabuka_engine::deck_parser::DeckParser;

#[cfg(feature = "3ds")]
use rabuka_3ds::dprintln;
#[cfg(feature = "3ds")]
use rabuka_3ds::ffi::*;
#[cfg(feature = "3ds")]
use rabuka_3ds::game::play_step;
#[cfg(feature = "3ds")]
use rabuka_3ds::i18n;
#[cfg(feature = "3ds")]
use rabuka_3ds::lang::{tl, tl_fmt};
#[cfg(feature = "3ds")]
use rabuka_3ds::setup::setup_step;
#[cfg(feature = "3ds")]
use rabuka_3ds::steps::{step_name, SetupPhase, Step};
#[cfg(feature = "3ds")]
use rabuka_3ds::util::{ticks_to_ms, YieldReader};

/// Mini AI vs AI test: sets up game, runs 5 turns with random AI.
#[cfg(feature = "3ds")]
#[cfg(feature = "3ds")]
#[no_mangle]
pub unsafe extern "C" fn pthread_atfork(
    _prepare: Option<unsafe extern "C" fn()>,
    _parent: Option<unsafe extern "C" fn()>,
    _child: Option<unsafe extern "C" fn()>,
) -> i32 {
    0
}

/// Deck list order shared by the graphical setup and text mode:
/// case-insensitive by name (matches romfs deck file ordering).
#[cfg(feature = "3ds")]
fn sort_decks_by_name(mut decks: Vec<rabuka_engine::deck_parser::DeckList>) -> Vec<rabuka_engine::deck_parser::DeckList> {
    decks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    decks
}

#[cfg(feature = "3ds")]
fn boot_log(msg: &str) {
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open("sdmc:/rabuka_boot.log")
    {
        let _ = writeln!(f, "{}", msg);
        let _ = f.flush();
    }
}

#[cfg(feature = "3ds")]
fn main() {
    std::panic::set_hook(Box::new(|info| {
        unsafe {
            _3ds_clear_both();
        }

        let payload: String = if let Some(s) = info.payload().downcast_ref::<&str>() {
            format!("PANIC!\n{}\n", s)
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            format!("PANIC!\n{}\n", s)
        } else {
            "PANIC!\n(no message)\n".to_string()
        };
        let loc_str: String = info
            .location()
            .map(|l| format!("at {}:{}\n", l.file(), l.line()))
            .unwrap_or_default();

        unsafe {
            let debug = format!("{}{}\0", payload, loc_str);
            _3ds_debug_print(debug.as_ptr());
            let s = format!("{}\0", payload);
            _3ds_text_add_top(s.as_ptr());
            if !loc_str.is_empty() {
                let s = format!("{}\0", loc_str);
                _3ds_text_add_top(s.as_ptr());
            }
        }

        // A panic used to be indistinguishable from a hang: the hook parks in
        // the render loop below, so the boot trace simply stopped and the only
        // evidence was a still screen. Persist it instead — the next run reads
        // the cause straight out of the log.
        boot_log(&format!(
            "{} @ {}",
            payload.replace('\n', " | ").trim(),
            loc_str.replace('\n', " ").trim()
        ));

        loop {
            unsafe {
                _3ds_swap_buffers();
            }
        }
    }));
    unsafe {
        _3ds_init();
    }
    let _ = File::create("sdmc:/rabuka_boot.log");
    boot_log("init");
    // Boot OGG playback is deliberately deferred. The decoder thread competes
    // with the menu/main thread on ARM11 and made the title screen look like a
    // rendering problem. No sfx are wired yet, so there is nothing to gain by
    // decoding next_card.ogg during startup.
    boot_log("audio deferred");

    let t_i18n = unsafe { _3ds_system_tick() };
    i18n::init();
    boot_log(&format!(
        "i18n done {}ms",
        ticks_to_ms(unsafe { _3ds_system_tick() }.wrapping_sub(t_i18n))
    ));

    // Optional host-driven render isolation flags for emulator perf triage.
    // `from_str_radix` needs a radix in 2..=36 — passing 0 to mean "auto" is
    // `parse()` behaviour, and doing it here panicked on every boot, which the
    // panic hook turned into an infinite render loop that looked like a hang.
    // Accept both plain decimal and 0x-prefixed hex, and never panic on junk.
    if let Ok(mut f) = File::open("sdmc:/rabuka_render_flags.txt") {
        let mut s = String::new();
        if f.read_to_string(&mut s).is_ok() {
            let t = s.trim();
            let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => t.parse::<u32>().ok(),
            };
            match parsed {
                Some(flags) => {
                    boot_log(&format!("render flags 0x{:x}", flags));
                    unsafe { _3ds_debug_set_render_flags(flags); }
                }
                None => boot_log(&format!("render flags unparsable: {:?}", t)),
            }
        }
    }

    // Opt-in shared-flow text mode: create sdmc:/rabuka_textmode.txt to run
    // the exact DS game flow (engine menu/match runner over NitroTextUi)
    // instead of the graphical setup/board flow. This is the proof path
    // that DS and 3DS differ only in resolution/power (see
    // platforms/nitro_shared). Absent the file, nothing changes.
    if Path::new("sdmc:/rabuka_textmode.txt").exists() {
        boot_log("textmode: shared nitro flow");
        run_nitro_text_mode();
        unsafe {
            _3ds_exit();
        }
        return;
    }

    let mut _frame: u64 = 0;
    // Per-frame sampling. The window deliberately starts empty and is only
    // advanced for frames spent in the main menu: an earlier version started
    // the clock before the loop, so the first sample swallowed the whole card
    // load and reported a "7 FPS menu" that was really a slow boot.
    let mut perf_frames: u32 = 0;
    let mut perf_accum_ms: f64 = 0.0;
    // Phase breakdown, so a fixed per-frame stall can be attributed instead of
    // guessed at: input, step machine, and the render/swap call.
    let mut perf_input_ms: f64 = 0.0;
    let mut perf_step_ms: f64 = 0.0;
    let mut perf_swap_ms: f64 = 0.0;
    let mut step = Step::ReadCardsBin;
    boot_log("entering main loop");

    while unsafe { _3ds_main_loop() != 0 } {
        if _frame == 0 {
            boot_log("first main loop iteration");
        }
        let frame_t0 = unsafe { _3ds_system_tick() };
        unsafe {
            _3ds_scan_input();
        }
        let keys = unsafe { _3ds_keys_down() };
        let _held = unsafe { _3ds_keys_held() };
        let frame_t_input = unsafe { _3ds_system_tick() };
        // START exits everywhere except during gameplay (where it opens the menu)
        if keys & 0x00000008 != 0 && !matches!(step, Step::Play(..)) {
            break;
        }

        let _current_step = step_name(&step);
        _frame += 1;

        step = match step {
            Step::ReadCardsBin => {
                boot_log("read_cards start");
                let t0 = unsafe { _3ds_system_tick() };
                dprintln!("[1/2] Reading cards.bin...");
                let path = Path::new("romfs:/cards.bin");
                match File::open(path).and_then(|mut f| {
                    let mut v = Vec::new();
                    f.read_to_end(&mut v).map(|_| v)
                }) {
                    Ok(v) => {
                        let t1 = unsafe { _3ds_system_tick() };
                        boot_log(&format!("read_cards done {}B", v.len()));
                        dprintln!("  {} B ({} ms)", v.len(), ticks_to_ms(t1 - t0));
                        Step::ParseCards(v)
                    }
                    Err(e) => Step::Done(Err(format!("Read: {}", e))),
                }
            }
            Step::ParseCards(bytes) => {
                boot_log("parse_cards start");
                let t0 = unsafe { _3ds_system_tick() };
                dprintln!("[2/3] Deserializing cards...");
                let reader = YieldReader {
                    inner: std::io::Cursor::new(&bytes),
                    threshold: 8192,
                    counter: 0,
                };
                match rmp_serde::from_read::<_, HashMap<String, Card>>(reader) {
                    Ok(map) => {
                        let t1 = unsafe { _3ds_system_tick() };
                        let cards: Vec<_> = map.into_values().collect();
                        dprintln!("  {} cards ({} ms)", cards.len(), ticks_to_ms(t1 - t0));
                        drop(bytes);
                        // Load deck list and go to setup
                        let decks = match DeckParser::parse_all_decks_from_directory(Path::new(
                            "romfs:/decks/",
                        )) {
                            Ok(d) => sort_decks_by_name(d),
                            Err(e) => {
                                step = Step::Done(Err(format!("No decks: {}", e)));
                                continue;
                            }
                        };
                        if decks.is_empty() {
                            step = Step::Done(Err("No decks found!".into()));
                            continue;
                        }
                        boot_log(&format!("parse_cards done {} decks={}", cards.len(), decks.len()));
                        // Parse the English ability table here, while the boot
                        // path is already doing bulk work, instead of letting
                        // the first ability text draw pay for it mid-frame.
                        i18n::warm_abilities();
                        boot_log("warm done");
                        Step::Setup(Arc::new(cards), Arc::new(decks), SetupPhase::PickMode(0), true)
                    }
                    Err(e) => Step::Done(Err(format!("Parse: {}", e))),
                }
            }
            Step::Setup(ref cards, ref decks, ref phase, ref dirty) => {
                setup_step(cards, decks, phase, keys, *dirty)
            }
            Step::Play(p) => play_step(p, keys),
            Step::Done(ref r) => {
                unsafe {
                    _3ds_clear_both();
                }
                match r {
                    Ok(_) => unsafe {
                        _3ds_text_add_bot(format!("{}\n\0", tl("Done! Press START.")).as_ptr());
                    },
                    Err(e) => unsafe {
                        let s = format!("{}\n\0", tl_fmt("ERROR", &[("e", &format!("{}", e))]));
                        _3ds_text_add_bot(s.as_ptr());
                    },
                }
                if keys & 0x00000008 != 0 {
                    break;
                }
                Step::Done(match r {
                    Ok(_) => Ok(()),
                    Err(e) => Err(e.clone()),
                })
            }
        };
        let frame_t_step = unsafe { _3ds_system_tick() };
        unsafe {
            _3ds_swap_buffers();
        }
        let frame_t_swap = unsafe { _3ds_system_tick() };

        // Only frames rendered while the main menu is the active step count
        // toward the menu sample, so loading/setup work can never leak in.
        let in_main_menu = matches!(&step, Step::Setup(_, _, SetupPhase::PickMode(_), _));
        if in_main_menu {
            let frame_ms = ticks_to_ms(frame_t_swap.wrapping_sub(frame_t0));
            perf_frames += 1;
            perf_accum_ms += frame_ms;
            perf_input_ms += ticks_to_ms(frame_t_input.wrapping_sub(frame_t0));
            perf_step_ms += ticks_to_ms(frame_t_step.wrapping_sub(frame_t_input));
            perf_swap_ms += ticks_to_ms(frame_t_swap.wrapping_sub(frame_t_step));
            if perf_accum_ms >= 1000.0 {
                let fps = perf_frames as f64 * 1000.0 / perf_accum_ms;
                let avg_ms = perf_accum_ms / perf_frames as f64;
                let n = perf_frames as f64;
                let line = format!(
                    "MAIN_MENU fps={:.1} frame_ms={:.2} frames={} in={:.2} step={:.2} swap={:.2}\n",
                    fps, avg_ms, perf_frames,
                    perf_input_ms / n, perf_step_ms / n, perf_swap_ms / n
                );
                if let Ok(mut f) = File::create("sdmc:/rabuka_perf.log") {
                    let _ = f.write_all(line.as_bytes());
                    let _ = f.flush();
                }
                dprintln!("[PERF] {}", line.trim_end());
                perf_frames = 0;
                perf_accum_ms = 0.0;
                perf_input_ms = 0.0;
                perf_step_ms = 0.0;
                perf_swap_ms = 0.0;
            }
        } else {
            perf_frames = 0;
            perf_accum_ms = 0.0;
            perf_input_ms = 0.0;
            perf_step_ms = 0.0;
            perf_swap_ms = 0.0;
        }
    }
    unsafe {
        _3ds_exit();
    }
}


/// Shared DS/3DS text flow (see `nitro_ui`): loads the romfs decks, then
/// hands control to the engine's `run_embedded_game` — the identical entry
/// point the DS port calls, with this port's `NitroTextUi` adapter. Cards
/// come from the SAME shared blob loader the DS uses
/// (`rabuka_nitro_shared::load_deck_cards_from_blob` over the embedded
/// CARD_BLOB; the 3DS build enables `compact_card_data` for exactly this).
/// Difference vs DS at this point is only resolution (400×240/320×240 vs
/// 256×192) and power (the graphical flow's atlas/stereo/touch extras).
#[cfg(feature = "3ds")]
fn run_nitro_text_mode() {
    fn textmode_fail(msg: &str) -> ! {
        use rabuka_3ds::ui::colors::{COL_LIGHT, COL_PANEL};
        use rabuka_3ds::ui::text::SCALE_BODY;
        boot_log(&format!("textmode FAILED: {msg}"));
        loop {
            unsafe {
                _3ds_bot_clear();
                _3ds_bot_queue_rect(
                    0.0,
                    0.0,
                    rabuka_nitro_shared::PROFILE_3DS.bottom_w as f32,
                    rabuka_nitro_shared::PROFILE_3DS.bottom_h as f32,
                    COL_PANEL,
                );
                let s = format!("{}\0", msg);
                _3ds_bot_queue_text(6.0, 8.0, COL_LIGHT, SCALE_BODY, s.as_ptr());
                _3ds_swap_buffers();
                _3ds_scan_input();
                if _3ds_keys_down() & 0x0000_0008 != 0 {
                    break;
                }
            }
        }
        std::process::exit(1);
    }

    let decks = match DeckParser::parse_all_decks_from_directory(Path::new("romfs:/decks/")) {
        Ok(d) => d,
        Err(e) => textmode_fail(&format!("decks: {e}")),
    };
    let mut decks = sort_decks_by_name(decks);
    if decks.is_empty() {
        textmode_fail("No decks found!");
    }
    boot_log(&format!("textmode: {} decks", decks.len()));

    // Leak the deck tables so `cards_of` can return &'static slices (the
    // engine signature the DS port satisfies with its baked statics).
    let decks: &'static [rabuka_engine::deck_parser::DeckList] =
        Box::leak(decks.into_boxed_slice());
    let expanded: Vec<&'static [&'static str]> = decks
        .iter()
        .map(|d| {
            let mut v: Vec<&'static str> = Vec::new();
            for e in &d.entries {
                let no: &'static str = Box::leak(e.card_no.clone().into_boxed_str());
                for _ in 0..e.quantity.max(1) {
                    v.push(no);
                }
            }
            Box::leak(v.into_boxed_slice()) as &'static [&'static str]
        })
        .collect();
    let expanded: &'static [&'static [&'static str]] = Box::leak(expanded.into_boxed_slice());
    let deck_names: Vec<&str> = decks.iter().map(|d| d.name.as_str()).collect();

    let mut ui = rabuka_3ds::nitro_ui::NitroTextUi::new();
    rabuka_engine::game::platform_ui::run_embedded_game(
        &mut ui,
        &deck_names,
        |i| expanded[i],
        |a, b| rabuka_nitro_shared::load_deck_cards_from_blob(&[expanded[a], expanded[b]]),
    );
    boot_log("textmode: shared flow returned");
}

#[cfg(not(feature = "3ds"))]
fn main() {
    println!("Desktop mode - use: cargo run --bin harness");
}
