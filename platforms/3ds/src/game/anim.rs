//! Animation speed preference for the 3DS play step.
//!
//! Session-scoped on purpose: 3DS save states capture RAM, so the choice
//! survives a save-state reload without needing an sdmc config file. Default
//! is `None` — the way this project's owner likes to play. Players who want
//! the staged card moves can cycle to Short or Full from the START menu.
//!
//! No sfx are wired here; this only carries the visual timing contract that
//! the play step and future card-move animations read.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::lang::tl;

pub const FULL: u8 = 0;
pub const SHORT: u8 = 1;
pub const NONE: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(NONE);

pub fn mode() -> u8 {
    MODE.load(Ordering::Relaxed)
}

pub fn cycle() -> u8 {
    let next = match mode() {
        FULL => SHORT,
        SHORT => NONE,
        _ => FULL,
    };
    MODE.store(next, Ordering::Relaxed);
    next
}

/// Duration in frames for a base (Full) duration. Short is ~1/3 speed;
/// None is zero, which every animation path must treat as "just happen".
pub fn frames(base: u32) -> u32 {
    match mode() {
        FULL => base,
        SHORT => (base / 3).max(1),
        _ => 0,
    }
}

pub fn enabled() -> bool {
    mode() != NONE
}

pub fn label() -> String {
    match mode() {
        FULL => tl("Full"),
        SHORT => tl("Short"),
        _ => tl("None"),
    }
}
