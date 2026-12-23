#![cfg(feature = "3ds")]

// Shared Step/SetupPhase/Overlay types plus debug macros used by both the bin
// and setup.rs. Moved here from src/bin/rabuka_3ds.rs during the Phase B refactor.

use std::sync::Arc;

use rabuka_engine::card::{Card, CardDatabase};
use rabuka_engine::deck_parser::DeckList;

#[allow(unused_imports)] // needed for the _3ds_* names in the dprintln!/tprintln! bodies
use crate::ffi::*;
use crate::game::PlayState;
use crate::ui::card_atlas::CardAtlas;

// dprintln! — game output on BOTTOM screen (action list).
// Also sends to debug console via svcOutputDebugString (3dslink).
#[macro_export]
macro_rules! dprintln {
    ($($arg:tt)*) => {{
        let msg = format!($($arg)*);
        let s = format!("{}\n\0", msg);
        unsafe { _3ds_debug_print(s.as_ptr()); }
        unsafe { _3ds_text_add_bot(s.as_ptr()); }
    }};
}

#[derive(Clone)]
pub enum SetupPhase {
    PickMode(usize), // cursor: 0=sandbox, 1=vsAI, 2=AIvsAI, 3=tests, 4=localMP
    PickDeck(usize, bool, bool), // cursor, vs_ai flag, is_multiplayer
    PickDeck2(usize, usize, bool), // cursor, p1_idx, vs_ai
    Loading(usize, usize, bool), // p1_idx, p2_idx, vs_ai
    Testing,         // On-device test suite
    ScenarioPick(usize), // Deterministic UI test scenarios (DUO picker etc.)
    // Multiplayer lobby phases (UDS local wireless)
    MultiplayerDeck(usize), // cursor, selecting deck for multiplayer
    MultiplayerPickRole(usize, usize), // deck_idx, role_cursor (0=Host, 1=Client)
    MultiplayerHostWait(usize), // p1_idx: host waiting for client to connect
    MultiplayerClientScan(usize, u32), // p1_idx, frames_until_rescan
    MultiplayerClientHostSelect(usize, Vec<u16>, usize), // p1_idx, host_node_ids, cursor
    MultiplayerSyncDeck(usize, usize, bool), // p1_idx, p2_idx, is_host
    MultiplayerLoading(usize, usize, bool, Option<Vec<u8>>, u64), // p1_idx, p2_idx, is_host, deck_sync_bytes, seed
    // Multiplayer lobby phases (PC direct LAN)
    MultiplayerPcPickMode(usize), // cursor: 0=Host, 1=Client
    MultiplayerPcHostWait(usize), // p1_idx: host waiting for PC client
    MultiplayerPcClientConnect(usize), // p1_idx: client editing IP and connecting
    MultiplayerPcSyncDeck(usize, usize, bool), // p1_idx, p2_idx, is_host
    MultiplayerPcLoading(usize, usize, bool, Option<Vec<u8>>, u64), // p1_idx, p2_idx, is_host, deck_sync_bytes, seed
    QrScan(usize),          // QR code scanning (usize = context pointer, 0=not started)
    QrResult(Vec<String>),  // QR scan result, user can confirm
    QrNotDeck(String, u32), // QR scanned but not a valid deck, shows decoded text, countdown frames
    ControlGuide(usize),    // Help/control guide overlay (usize = page index)
    DeckViewer(
        Vec<i16>,          // card_ids (resolved to i16, same as zone_viewer)
        usize,             // cursor
        usize,             // detail scroll (px, 0 = top; Up/Down in detail)
        bool,              // vs_ai
        bool,              // is_multiplayer
        Option<i16>,       // viewing_card (same as zone_viewer)
        Arc<CardDatabase>, // card_db
        Arc<CardAtlas>,  // atlas (shared one-time manifest parse)
        usize,             // deck index the preview was opened from (B returns here)
    ),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Overlay {
    None,
    /// Bottom-screen baton picker is active. Acts as an input gate: the
    /// normal play-step handler skips its keys/touch while this is set.
    BatonPicker,
    StartMenu(usize),
    GameLog(usize, usize), // offset (from end), cursor
    PerfStats(Option<usize>, PerfTab, usize, usize), // snapshot idx, tab, cursor, summary cursor
    RevealedCards(bool, usize, Option<i16>), // show_self, flat cursor, viewing card id
}

/// Which panel is shown for a selected performance snapshot.
#[derive(Clone, Copy, PartialEq)]
pub enum PerfTab {
    Overview,
    Live,
    Hearts,
    Yell,
    Contributions,
    Triggered,
}

#[derive(Clone)]
pub enum Step {
    ReadCardsBin,
    ParseCards(Vec<u8>),
    // The deck list is shared behind an Arc: it holds every deck in the game
    // (1267 of them), and a plain Vec here made each returned Step deep-clone
    // the whole list. Because the setup screens rebuild their Step every frame,
    // that clone alone cost ~116 ms per frame — an 8 FPS menu.
    Setup(Arc<Vec<Card>>, Arc<Vec<DeckList>>, SetupPhase, bool),
    Play(PlayState),
    Done(Result<(), String>),
}

pub fn step_name(s: &Step) -> &'static str {
    match s {
        Step::ReadCardsBin => "ReadCards",
        Step::ParseCards(_) => "ParseCards",
        Step::Setup(_, _, _, _) => "Setup",
        Step::Play(_) => "Play",
        Step::Done(_) => "Done",
    }
}
