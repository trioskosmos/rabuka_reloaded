#![cfg(feature = "3ds")]
// Per-SetupPhase handlers extracted from the bin's Step::Setup match arm.

// Setup state machine: one handler function per SetupPhase.
// Each handler returns the next Step. Bodies were moved from the former inline
// Step::Setup match arm in the bin.

use std::collections::HashMap;
use std::sync::Arc;

use rabuka_engine::card::{Card, CardDatabase};
use rabuka_engine::card_loader::CardLoader;
use rabuka_engine::deck_builder::DeckBuilder;
use rabuka_engine::deck_parser::{DeckEntry, DeckList, DeckParser};
use rabuka_engine::game_setup;
use rabuka_engine::game_state::{GameState, Phase, TurnPhase};
use rabuka_engine::player::Player;

use crate::dprintln;
use crate::ffi::*;
use crate::game::PlayState;
use crate::lang::{current_lang, set_lang, tl, tl_fmt};
use crate::pc_transport::PcMultiplayer;
use crate::net::{set_active_transport, clear_active_transport};
use crate::steps::{Overlay, SetupPhase, Step};
use crate::transport::{DeckSync, ActionSync, Transport, UdsTransport, PcTransport};
use crate::uds;
use crate::ui::card_atlas::CardAtlas;
use crate::ui::colors::*;
use crate::ui::grid::{card_grid_input, render_card_detail, render_card_grid, GridAction};
use crate::ui::hint::render_hint_bar_bot;
use crate::ui::text::{SCALE_BODY, SCALE_LARGE, SCALE_SMALL};
use crate::util::{base64_decode, looks_like_b64, ticks_to_ms};

const MODE_ROWS: [&str; 6] = [
    "VS AI",
    "Sandbox",
    "QR Scan",
    "Local MP",
    "PC Multiplayer",
    "Scenario Debug",
];

/// The PC-multiplayer connection, shared by EVERY PC handler.
///
/// It used to be declared `static mut` inside three functions
/// (`multiplayer_pc_host_wait`, `multiplayer_pc_client_connect`,
/// `multiplayer_pc_sync_deck`). Each function-body static is a distinct item,
/// so the connection made in one handler was invisible to the others and the
/// client deadlocked on "Receiving deck data..." forever.
static mut PC_MP: Option<PcMultiplayer> = None;

/// Shared top-screen dashboard for static setup screens. Deliberately avoids
/// inline texticons: the 3DS text parser is for ability text, not menu chrome.
/// Button prompts are plain letters — no badge textures.
fn render_top_menu(title: &str, subtitle: &str, selected: &str, hint: &str) {
    unsafe {
        _3ds_preload_card(b"icon_lltcg-back.png.t3x\0".as_ptr());
        _3ds_top_clear();
        _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
        _3ds_top_queue_rect(0.0, 0.0, 400.0, 34.0, COL_PANEL);
        _3ds_top_queue_rect(0.0, 34.0, 400.0, 2.0, COL_GOLD);
        _3ds_top_queue_text(
            12.0,
            5.0,
            COL_GOLD,
            SCALE_LARGE,
            format!("{}\0", title).as_ptr(),
        );
        _3ds_top_queue_text(
            12.0,
            44.0,
            COL_MED,
            SCALE_SMALL,
            format!("{}\0", subtitle).as_ptr(),
        );
        // Card back starts below the header rule and stays clear of the panel.
        _3ds_top_queue_card_selected(
            b"icon_lltcg-back.png.t3x\0".as_ptr(),
            0,
            282.0,
            42.0,
            100.0,
            128.0,
        );
        _3ds_top_queue_rect(12.0, 82.0, 260.0, 78.0, COL_PANEL);
        _3ds_top_queue_rect(12.0, 82.0, 260.0, 2.0, COL_HIGHLIGHT);
        _3ds_top_queue_text(
            22.0,
            88.0,
            COL_LIGHT,
            SCALE_SMALL,
            format!("{}\0", tl("NOW SELECTING")).as_ptr(),
        );
        _3ds_top_queue_text(
            22.0,
            112.0,
            COL_GOLD,
            SCALE_LARGE,
            format!("{}\0", selected).as_ptr(),
        );
        // Plain single-line hint, as it was originally. No badges, no letter
        // glyphs — just the control summary in one place.
        _3ds_top_queue_rect(12.0, 176.0, 370.0, 34.0, COL_PANEL);
        _3ds_top_queue_text(
            20.0,
            183.0,
            COL_MED,
            SCALE_SMALL,
            format!("{}\0", hint).as_ptr(),
        );
    }
}

fn mode_option_label(i: usize) -> String {
    tl(MODE_ROWS[i])
}

/// On-device test suite — runs QA checks in limited 3DS memory.
/// Accessed via "Run Tests" menu. Each test returns a result line.
fn run_on_device_tests(cards: Arc<Vec<Card>>, decks: Vec<DeckList>) -> Vec<String> {
    let mut r: Vec<String> = Vec::new();
    let t0 = unsafe { _3ds_system_tick() };
    r.push(format!("CARDS: {}", cards.len()));
    let mut cards_vec = (*cards).clone();
    CardLoader::attach_abilities(&mut cards_vec);
    let wa = cards_vec.iter().filter(|c| !c.abilities.is_empty()).count();
    r.push(if wa > 0 {
        format!("ABILITIES: {} (OK)", wa)
    } else {
        "ABILITIES: NONE (FAIL!)".into()
    });
    r.push(format!("DECKS: {}", decks.len()));
    if let Some(c) = cards.first() {
        let nl = c.name.chars().count();
        // Character-truncated: the name is UTF-8 (Japanese is 3 bytes per
        // char), so a byte slice at 20 panics inside a character.
        let short: String = c.name.chars().take(20).collect();
        r.push(format!("CARD[0]: {} ({}ch) OK", short, nl));
    } else {
        r.push("CARD[0]: NONE (FAIL!)".into());
    }
    let he = cards.iter().any(|c| {
        let cn: &str = &c.card_no;
        cn.contains("LL-E-005")
    });
    r.push(if he {
        "ENERGY: found (OK)".into()
    } else {
        "ENERGY: missing (FAIL!)".into()
    });
    if decks.len() >= 2 {
        match rabuka_engine::game_setup::test_ai_vs_ai(&cards_vec, &decks[0], &decks[1], 5) {
            Ok(n) => r.push(format!("AI PLAY: {} actions (OK)", n)),
            Err(e) => r.push(format!("AI PLAY: FAIL {}", e)),
        }
    } else {
        r.push("AI PLAY: skip (need 2 decks)".into());
    }
    let ms = ticks_to_ms(unsafe { _3ds_system_tick() } - t0);
    r.push(format!("TIME: {}ms", ms));
    r.push("=== DONE ===".into());
    r
}

fn pick_mode(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    n: usize,
    was_dirty: bool,
    cur: usize,
) -> Step {
    unsafe {
        let cur = cur.min(MODE_ROWS.len() - 1);
        if was_dirty {
            render_top_menu(
                &tl("SELECT MODE"),
                &tl("CHOOSE YOUR STAGE"),
                &mode_option_label(cur),
                &tl("UP/DOWN=move  A/TOUCH=start  B=quit"),
            );
            _3ds_bot_clear();
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 30.0, COL_PANEL);
            _3ds_bot_queue_text(
                10.0,
                6.0,
                COL_GOLD,
                SCALE_BODY,
                format!("{}\0", tl("SELECT MODE")).as_ptr(),
            );
            for (i, _) in MODE_ROWS.iter().enumerate() {
                let y = 34.0 + i as f32 * 32.0;
                let bg = if i == cur { COL_SEL } else { COL_DIM };
                _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, bg);
                if i == cur {
                    _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, COL_HIGHLIGHT);
                    _3ds_bot_queue_rect(10.0, y, 3.0, 30.0, COL_GOLD);
                }
                let color = if i == cur { COL_GOLD } else { COL_LIGHT };
                let label = mode_option_label(i);
                _3ds_bot_queue_text(
                    16.0,
                    y + 4.0,
                    color,
                    0.56f32,
                    format!("{}\0", label).as_ptr(),
                );
                _3ds_bot_queue_text(
                    292.0,
                    y + 4.0,
                    if i == cur { COL_GOLD } else { COL_MED },
                    SCALE_SMALL,
                    b">\0".as_ptr(),
                );
            }
            // Button prompts live on the top screen only. The touch screen
            // stays a clean selection surface instead of duplicating chrome.
        }
        // Touch input: tapping a row selects + activates it (like pressing A).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        _3ds_touch_read(&mut t_x, &mut t_y);
        let touch_press = keys & 0x00100000 != 0;
        let mut tapped: Option<usize> = None;
        if touch_press {
            if t_x >= 10 && t_x <= 310 {
                for i in 0..6usize {
                    let ry = 34u32 + (i as u32) * 32;
                    if t_y >= ry && t_y <= ry + 30 {
                        tapped = Some(i);
                        break;
                    }
                }
            }
        }
        let tap_cur = tapped.unwrap_or(cur);
        let confirm = keys & 0x00000001 != 0 || tapped.is_some();
        if keys & 0x00000200 != 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::ControlGuide(0),
                true,
            )
        } else if keys & 0x00000040 != 0 && cur > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickMode(cur - 1),
                true,
            )
        } else if keys & 0x00000080 != 0 && cur + 1 < 6 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickMode(cur + 1),
                true,
            )
        } else if keys & 0x00000100 != 0 {
            set_lang(current_lang().next());
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickMode(cur),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            Step::Done(Ok(()))
        } else if keys & 0x00000008 != 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickMode(cur),
                false,
            )
        } else if confirm {
            if tap_cur == 2 {
                // "QR Scan"
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::QrScan(0), true)
            } else if tap_cur == 3 {
                // "Local Multiplayer" — pick deck then connect
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerDeck(0),
                    true,
                )
            } else if tap_cur == 4 {
                // "PC Multiplayer"
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerPcPickMode(0),
                    true,
                )
            } else if tap_cur == 5 {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::ScenarioPick(0),
                    true,
                )
            } else if n == 0 {
                Step::Done(Err("No decks!".into()))
            } else {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::PickDeck(0, tap_cur == 0, false),
                    true,
                )
            }
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickMode(cur),
                false,
            )
        }
    }
}

fn pick_deck(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    n: usize,
    was_dirty: bool,
    cur: usize,
    vs_ai: bool,
    is_multiplayer: bool,
) -> Step {
    {
        if was_dirty {
            // Local-MP preview returns land here too: keep their header.
            let label = if is_multiplayer {
                tl("SELECT YOUR DECK")
            } else if !vs_ai {
                tl("P1 DECK")
            } else {
                tl("YOUR DECK")
            };
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        60.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!(
                            "{}\0",
                            tl_fmt("SELECT DECK", &[("label", &label)])
                        )
                        .as_ptr(),
                    );
                }
                // Top screen: selected deck context only. No per-deck image
                // preview here (SD atlas I/O was the old perf hit); X opens
                // DeckViewer for the full card list.
                let selected = if cur < n {
                    decks[cur].name.clone()
                } else {
                    tl("Not available")
                };
                render_top_menu(
                    &label,
                    &format!("DECK {}/{}", cur.saturating_add(1), n.max(1)),
                    &selected,
                    &tl("X=preview  A=confirm  B=back  UP/DOWN=select"),
                );
                // Show 6 decks max: 240px screen - 30px title - 20px help = 190px
                // 190 / 6 = ~32px per row at 0.70 scale (~21px glyph)
                let start = cur.saturating_sub(3).min(n.saturating_sub(6));
                let end = (start + 6).min(n);
                for i in start..end {
                    let y = 30.0 + (i - start) as f32 * 32.0;
                    let bg = if i == cur { COL_SEL } else { COL_DIM };
                    unsafe {
                        _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, bg);
                    }
                    if i == cur {
                        unsafe {
                            _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, COL_HIGHLIGHT);
                        }
                    }
                    let color = if i == cur { COL_GOLD } else { COL_LIGHT };
                    unsafe {
                        _3ds_bot_queue_text(
                            14.0,
                            y + 3.0,
                            color,
                            SCALE_BODY,
                            format!("{}\0", decks[i].name).as_ptr(),
                        );
                    }
                }
                render_hint_bar_bot(&tl("UP/DOWN=select  A=confirm  X=preview  B=back"));
        }
        // Touch input: tap a deck row moves the cursor there and selects it (like A).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        unsafe {
            _3ds_touch_read(&mut t_x, &mut t_y);
        }
        let touch_press = keys & 0x00100000 != 0;
        let mut tapped: Option<usize> = None;
        if touch_press && n > 0 {
            let start = cur.saturating_sub(3).min(n.saturating_sub(6));
            let end = (start + 6).min(n);
            if t_x >= 10 && t_x <= 310 {
                for i in start..end {
                    let row_y = (30.0 + (i - start) as f32 * 32.0) as u32;
                    if t_y >= row_y && t_y <= row_y + 30 {
                        tapped = Some(i);
                        break;
                    }
                }
            }
        }
        // X = preview deck contents
        if tapped.is_some() {
            // Confirm the tapped deck (same as pressing A on it).
            let tcur = tapped.unwrap();
            if is_multiplayer {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerPickRole(tcur, 0),
                    true,
                )
            } else if vs_ai {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::Loading(tcur, tcur, true),
                    true,
                )
            } else {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::PickDeck2(0, tcur, false),
                    true,
                )
            }
        } else if keys & 0x00000400 != 0 && cur < n {
            let card_db = std::sync::Arc::new(CardDatabase::load_or_create(cards.as_ref().clone()));
            let card_ids: Vec<i16> = DeckParser::deck_list_to_card_numbers(&decks[cur])
                .iter()
                .filter_map(|cn| card_db.get_card_id(cn))
                .collect();
            let deck_atlas = CardAtlas::shared();
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(
                    card_ids,
                    0,
                    0,
                    vs_ai,
                    is_multiplayer,
                    None,
                    card_db,
                    deck_atlas,
                    // B returns to THIS deck, not to the card offset.
                    cur,
                ),
                true,
            )
        } else if keys & 0x00000040 != 0 && cur > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck(cur - 1, vs_ai, is_multiplayer),
                true,
            )
        } else if keys & 0x00000080 != 0 && cur + 1 < n {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck(cur + 1, vs_ai, is_multiplayer),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            // B: back to the originating mode row (mode doubles as the
            // PickMode cursor: 0 = VS AI, 1 = Sandbox, 3 = Local MP).
            // The multiplayer branch matters for DeckViewer returns from
            // the Local-MP deck preview, which lands back here.
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(if is_multiplayer { 3 } else if vs_ai { 0 } else { 1 }), true)
        } else if keys & 0x00000001 != 0 {
            if is_multiplayer {
                // Local Multiplayer: go to role selection
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerPickRole(cur, 0),
                    true,
                )
            } else if vs_ai {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::Loading(cur, cur, true),
                    true,
                )
            } else {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::PickDeck2(0, cur, false),
                    true,
                )
            }
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck(cur, vs_ai, is_multiplayer),
                false,
            )
        }
    }
}

fn multiplayer_deck(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    n: usize,
    was_dirty: bool,
    cur: usize,
) -> Step {
    {
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    let deck_hdr = tl("SELECT YOUR DECK");
                    _3ds_bot_queue_text(
                        60.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", deck_hdr).as_ptr(),
                    );
                }
                let start = cur.saturating_sub(3).min(n.saturating_sub(6));
                let end = (start + 6).min(n);
                for i in start..end {
                    let y = 30.0 + (i - start) as f32 * 32.0;
                    let bg = if i == cur { COL_SEL } else { COL_DIM };
                    unsafe {
                        _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, bg);
                    }
                    if i == cur {
                        unsafe {
                            _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, COL_HIGHLIGHT);
                        }
                    }
                    let color = if i == cur { COL_GOLD } else { COL_LIGHT };
                    unsafe {
                        _3ds_bot_queue_text(
                            14.0,
                            y + 3.0,
                            color,
                            SCALE_BODY,
                            format!("{}\0", decks[i].name).as_ptr(),
                        );
                    }
                }
                render_hint_bar_bot(&tl("UP/DOWN=select  A=confirm  X=preview  B=back"));
        }
        // Touch input: tap a deck row selects it (like A).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        unsafe {
            _3ds_touch_read(&mut t_x, &mut t_y);
        }
        let touch_press = keys & 0x00100000 != 0;
        let mut tapped: Option<usize> = None;
        if touch_press && n > 0 {
            let start = cur.saturating_sub(3).min(n.saturating_sub(6));
            let end = (start + 6).min(n);
            if t_x >= 10 && t_x <= 310 {
                for i in start..end {
                    let row_y = (30.0 + (i - start) as f32 * 32.0) as u32;
                    if t_y >= row_y && t_y <= row_y + 30 {
                        tapped = Some(i);
                        break;
                    }
                }
            }
        }
        // X = preview deck contents (same viewer as the P1/P2 picks; its
        // back target returns to the P1 pick with is_multiplayer set, which
        // renders this same header and routes A back to role selection).
        if keys & 0x00000400 != 0 && cur < n {
            let card_db = std::sync::Arc::new(CardDatabase::load_or_create(cards.as_ref().clone()));
            let card_ids: Vec<i16> = DeckParser::deck_list_to_card_numbers(&decks[cur])
                .iter()
                .filter_map(|cn| card_db.get_card_id(cn))
                .collect();
            let deck_atlas = CardAtlas::shared();
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(card_ids, 0, 0, false, true, None, card_db, deck_atlas, cur),
                true,
            )
        } else if tapped.is_some() {
            // A = select deck, go to role selection with deck index
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(tapped.unwrap(), 0), // deck_idx=cur, role_cursor=0
                true,
            )
        } else if keys & 0x00000040 != 0 && cur > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerDeck(cur - 1),
                true,
            )
        } else if keys & 0x00000080 != 0 && cur + 1 < n {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerDeck(cur + 1),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            // B: back to Local Multiplayer (mode 3), not PC-MP (mode 4).
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(3), true)
        } else if keys & 0x00000001 != 0 {
            // A = select deck, go to role selection with deck index
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(cur, 0), // deck_idx=cur, role_cursor=0
                true,
            )
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerDeck(cur),
                false,
            )
        }
    }
}

fn pick_deck2(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    n: usize,
    was_dirty: bool,
    cur: usize,
    p1_idx: usize,
    vs_ai: bool,
) -> Step {
    {
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    let deck_hdr = tl("SELECT P2 DECK");
                    _3ds_bot_queue_text(
                        60.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", deck_hdr).as_ptr(),
                    );
                }
                let start = cur.saturating_sub(3).min(n.saturating_sub(6));
                let end = (start + 6).min(n);
                for i in start..end {
                    let y = 30.0 + (i - start) as f32 * 32.0;
                    let bg = if i == cur { COL_SEL } else { COL_DIM };
                    unsafe {
                        _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, bg);
                    }
                    if i == cur {
                        unsafe {
                            _3ds_bot_queue_rect(10.0, y, 300.0, 30.0, COL_HIGHLIGHT);
                        }
                    }
                    let color = if i == cur { COL_GOLD } else { COL_LIGHT };
                    unsafe {
                        _3ds_bot_queue_text(
                            14.0,
                            y + 3.0,
                            color,
                            SCALE_BODY,
                            format!("{}\0", decks[i].name).as_ptr(),
                        );
                    }
                }
                render_hint_bar_bot(&tl("X=preview  A=select  B=back  Y=same"));
        }
        // Touch input: tap a deck row selects it (like A).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        unsafe {
            _3ds_touch_read(&mut t_x, &mut t_y);
        }
        let touch_press = keys & 0x00100000 != 0;
        let mut tapped: Option<usize> = None;
        if touch_press && n > 0 {
            let start = cur.saturating_sub(3).min(n.saturating_sub(6));
            let end = (start + 6).min(n);
            if t_x >= 10 && t_x <= 310 {
                for i in start..end {
                    let row_y = (30.0 + (i - start) as f32 * 32.0) as u32;
                    if t_y >= row_y && t_y <= row_y + 30 {
                        tapped = Some(i);
                        break;
                    }
                }
            }
        }
        // X = preview deck contents
        if tapped.is_some() {
            // Confirm the tapped deck as P2 (same as pressing A).
            let tcur = tapped.unwrap();
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::Loading(p1_idx, tcur, false),
                true,
            )
        } else if keys & 0x00000400 != 0 && cur < n {
            let card_db = std::sync::Arc::new(CardDatabase::load_or_create(cards.as_ref().clone()));
            let card_ids: Vec<i16> = DeckParser::deck_list_to_card_numbers(&decks[cur])
                .iter()
                .filter_map(|cn| card_db.get_card_id(cn))
                .collect();
            let deck_atlas = CardAtlas::shared();
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(card_ids, 0, 0, false, false, None, card_db, deck_atlas, cur),
                true,
            )
        } else if keys & 0x00000040 != 0 && cur > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck2(cur - 1, p1_idx, vs_ai),
                true,
            )
        } else if keys & 0x00000080 != 0 && cur + 1 < n {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck2(cur + 1, p1_idx, vs_ai),
                true,
            )
        } else if keys & 0x00000001 != 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::Loading(p1_idx, cur, false),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            // B: back to the P1 pick (restores P1's cursor). The P2 pick
            // previously had no way back at all.
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck(p1_idx, vs_ai, false),
                true,
            )
        } else if keys & 0x00000800 != 0 {
            // Y: use P1's deck for P2 (the old B behavior, kept on a free key).
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::Loading(p1_idx, p1_idx, false),
                true,
            )
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::PickDeck2(cur, p1_idx, vs_ai),
                false,
            )
        }
    }
}

/// Prewarm the C atlas cache for every atlas in the two decks (plus the
/// card back) while still on the Loading screen, so phase changes and the
/// first board never hitch on SD read + decode + VRAM upload mid-swap.
/// Scoped to the cards actually in this game — never the full 2280-card DB
/// (that would blow the 64-sheet C cache and evict-purple everything).
fn prewarm_game_atlases(gs: &GameState, atlas: &CardAtlas) {
    use std::collections::HashSet;
    let mut seen: HashSet<&str> = HashSet::new();
    // All names come from `atlas` (or 'static), so one set lifetime works.
    macro_rules! preload {
        ($name:expr) => {{
            let name: &str = $name;
            if seen.insert(name) {
                let c = std::ffi::CString::new(name).unwrap_or_default();
                unsafe { _3ds_preload_card(c.as_ptr() as *const u8) };
            }
        }};
    }
    // Card back first: hidden live cards show it before anything else.
    preload!("icon_lltcg-back.png.t3x");
    for p in [&gs.player1, &gs.player2] {
        // Zones are distinct SmallVec sizes, so no shared slice — walk each.
        macro_rules! walk {
            ($zone:expr) => {
                for &cid in $zone.iter() {
                    if let Some(card) = gs.card_database.get_card(cid) {
                        if let Some((atl, _)) = atlas.lookup(&card.card_no) {
                            preload!(atl.as_str());
                        }
                    }
                }
            };
        }
        walk!(&p.main_deck.cards);
        walk!(&p.energy_deck.cards);
        walk!(&p.hand.cards);
        walk!(&p.waitroom.cards);
    }
}

fn loading(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    p1_idx: usize,
    p2_idx: usize,
    vs_ai: bool,
) -> Step {
    {
        let r = (|| -> Result<(GameState, Arc<CardAtlas>), String> {
            let mut cards_vec = (**cards).clone();
            CardLoader::attach_abilities(&mut cards_vec);
            let mut db = Arc::new(CardDatabase::load_or_create(cards_vec));
            let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
            let nums2 = if p1_idx == p2_idx {
                nums1.clone()
            } else {
                DeckParser::deck_list_to_card_numbers(&decks[p2_idx])
            };
            let mut pd1 = DeckBuilder::build_deck_from_database(&mut db, nums1)
                .map_err(|e| format!("Deck: {}", e))?;
            let mut pd2 = DeckBuilder::build_deck_from_database(&mut db, nums2)
                .map_err(|e| format!("Deck: {}", e))?;
            pd1.shuffle_main_deck();
            pd1.shuffle_energy_deck();
            pd2.shuffle_main_deck();
            pd2.shuffle_energy_deck();
            DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
            DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
            let mut p1 = Player::new("p1".into(), "P1".into(), true);
            p1.set_main_deck(pd1.main_deck);
            p1.set_energy_deck(pd1.energy_deck);
            let mut p2 = Player::new("p2".into(), "P2".into(), false);
            p2.set_main_deck(pd2.main_deck);
            p2.set_energy_deck(pd2.energy_deck);
            let mut gs = GameState::new(p1, p2, db);
            game_setup::setup_game(&mut gs);
            let atlas = CardAtlas::shared();
            prewarm_game_atlases(&gs, &atlas);
            Ok((gs, atlas))
        })();
        match r {
            Ok((gs, atlas)) => {
                unsafe {
                    _3ds_board_enable(true);
                }
                Step::Play(PlayState {
                    gs,
                    cur: 0,
                    acts_cache: Vec::new(),
                    dirty: true,
                    redraw: true,
                    atlas,
                    vs_ai,
                    ai_vs_ai: false,
                    detail_mode: false,
                    choice_subview: false,
                    choice_hint_detail: false,
                    text_page: 0,
                    choice_grid_offset: 0,
                    list_scroll: 0,
                    detail_scroll_y: 0.0f32,
                    hand_offset: 0,
                    hand_offset_p2: 0,
                    touch_tap_count: 0,
                    viewing_card: None,
                    zone_viewer: None,
                    zone_viewer_offset: 0,
                    was_touching: false,
                    is_multiplayer: false,
                    is_host: false,
                    waiting_for_opponent: false,
                    overlay: Overlay::None,
                    baton_picker: None,
                    pending_client_action: None,
                    last_client_action_seq: 0,
                    next_action_seq: 1,
                    dbg_tx_bytes: 0,
                    dbg_rx_bytes: 0,
                    cards: cards.clone(),
                    decks: decks.clone(),
                })
            }
            Err(e) => Step::Done(Err(e)),
        }
    }
}

fn testing(cards: &Arc<Vec<Card>>, decks: &Arc<Vec<DeckList>>, keys: u32) -> Step {
    {
        let results = run_on_device_tests(cards.clone(), (**decks).clone());
        unsafe {
            _3ds_bot_clear();
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
            _3ds_bot_queue_text(
                4.0,
                2.0,
                COL_GOLD,
                SCALE_BODY,
                format!("{}\0", tl("ON-DEVICE TESTS")).as_ptr(),
            );
            let mut ty = 24.0;
            for line in &results {
                if ty > 218.0 {
                    break;
                }
                _3ds_bot_queue_text(4.0, ty, COL_LIGHT, SCALE_SMALL, format!("{}\0", line).as_ptr());
                ty += 15.0;
            }
            _3ds_bot_queue_text(4.0, 224.0, COL_MED, SCALE_SMALL, format!("{}\0", tl("B/START=exit")).as_ptr());
        }
        // B joins START as an exit (B=back convention everywhere else).
        if keys & 0x00000008 != 0 || keys & 0x00000002 != 0 {
            Step::Done(Ok(()))
        } else {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::Testing, false)
        }
    }
}

/// Deterministic UI scenarios. These build a real GameState through the same
/// engine path as a normal match, then arrange a specific board so the sheet
/// under test is reachable in one tap. Save states in the emulator freeze at
/// the resulting Play step, which makes A/B comparisons cheap.
fn scenario_pick(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    _cur: usize,
) -> Step {
    let scenarios: [&str; 1] = ["DUO Baton (3+6)"];
    render_top_menu(
        &tl("Scenario Debug"),
        &tl("DETERMINISTIC GAME STATE"),
        &tl("DUO Baton (3+6)"),
        &tl("A=run  B/START=back"),
    );
    unsafe {
        _3ds_bot_clear();
        _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
        _3ds_bot_queue_rect(0.0, 0.0, 320.0, 32.0, COL_PANEL);
        _3ds_bot_queue_text(
            10.0,
            6.0,
            COL_GOLD,
            SCALE_BODY,
            format!("{}\0", tl("Scenario Debug")).as_ptr(),
        );
        for (i, label) in scenarios.iter().enumerate() {
            let y = 48.0 + i as f32 * 44.0;
            _3ds_bot_queue_rect(10.0, y, 300.0, 38.0, COL_HIGHLIGHT);
            _3ds_bot_queue_text(
                20.0,
                y + 9.0,
                COL_LIGHT,
                SCALE_BODY,
                format!("{}\0", tl(label)).as_ptr(),
            );
        }
        render_hint_bar_bot(&tl("A=run  B/START=back"));
    }
    let touch_run = keys & 0x00100000 != 0
        && unsafe {
            let mut tx = 0u32;
            let mut ty = 0u32;
            _3ds_touch_read(&mut tx, &mut ty);
            (10..310).contains(&tx) && (48..86).contains(&ty)
        };
    if keys & 0x00000001 != 0 || touch_run {
        scenario_duo(cards, decks)
    } else if keys & (0x00000002 | 0x00000008) != 0 {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(5), true)
    } else {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::ScenarioPick(0), false)
    }
}

/// Turn 3 / Main phase, p1 active, three baton-able stage members, 15 energy,
/// and the DUO card in hand. Costs 2/17/11 give three affordable pairs and
/// three affordable singles, so the picker shows the full 3+6 layout.
fn scenario_duo(cards: &Arc<Vec<Card>>, decks: &Arc<Vec<DeckList>>) -> Step {
    let r = (|| -> Result<(GameState, Arc<CardAtlas>), String> {
        let mut cards_vec = (**cards).clone();
        CardLoader::attach_abilities(&mut cards_vec);
        let mut db = Arc::new(CardDatabase::load_or_create(cards_vec));
        let nums = DeckParser::deck_list_to_card_numbers(&decks[0]);
        let mut pd1 = DeckBuilder::build_deck_from_database(&mut db, nums.clone())
            .map_err(|e| format!("Deck1: {}", e))?;
        let mut pd2 = DeckBuilder::build_deck_from_database(&mut db, nums)
            .map_err(|e| format!("Deck2: {}", e))?;
        DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
        DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
        let mut p1 = Player::new("p1".into(), "P1".into(), true);
        p1.set_main_deck(pd1.main_deck.clone());
        p1.set_energy_deck(pd1.energy_deck.clone());
        let mut p2 = Player::new("p2".into(), "P2".into(), false);
        p2.set_main_deck(pd2.main_deck);
        p2.set_energy_deck(pd2.energy_deck);
        let mut gs = GameState::new(p1, p2, db);
        game_setup::setup_game(&mut gs);

        let copy = |db: &mut Arc<CardDatabase>, no: &str| -> Result<i16, String> {
            let tid = db
                .get_card_id(no)
                .ok_or_else(|| format!("scenario card missing: {}", no))?;
            Ok(Arc::make_mut(db).create_copy(tid))
        };
        let duo = copy(&mut gs.card_database, "PL!S-pb2-000-DUO")?;
        let left = copy(&mut gs.card_database, "PL!-bp6-001-P")?;
        let center = copy(&mut gs.card_database, "PL!S-bp6-002-P")?;
        let right = copy(&mut gs.card_database, "PL!S-bp2-006-P")?;

        gs.ability_queue.clear();
        gs.current_phase = Phase::Main;
        gs.current_turn_phase = TurnPhase::FirstAttackerNormal;
        gs.turn_number = 3;
        {
            let p = &mut gs.player1;
            p.stage.stage = [left, center, right];
            p.stage.under_cards = Default::default();
            p.deployed_this_turn.clear();
            p.hand.cards.clear();
            p.hand.cards.push(duo);
            for &cid in pd1.main_deck.iter().take(4) {
                p.hand.cards.push(cid);
            }
            p.energy_zone.set_active_count(15);
        }
        gs.rule_log
            .push("[SCENARIO] DUO baton: 3 singles + 6 doubles".to_string());
        let atlas = CardAtlas::shared();
        prewarm_game_atlases(&gs, &atlas);
        Ok((gs, atlas))
    })();
    match r {
        Ok((gs, atlas)) => {
            unsafe {
                _3ds_board_enable(true);
            }
            Step::Play(PlayState {
                gs,
                cur: 0,
                acts_cache: Vec::new(),
                dirty: true,
                redraw: true,
                atlas,
                vs_ai: false,
                ai_vs_ai: false,
                detail_mode: false,
                choice_subview: false,
                choice_hint_detail: false,
                text_page: 0,
                choice_grid_offset: 0,
                list_scroll: 0,
                detail_scroll_y: 0.0,
                hand_offset: 0,
                hand_offset_p2: 0,
                touch_tap_count: 0,
                viewing_card: None,
                zone_viewer: None,
                zone_viewer_offset: 0,
                was_touching: false,
                is_multiplayer: false,
                is_host: false,
                waiting_for_opponent: false,
                overlay: Overlay::None,
                baton_picker: None,
                pending_client_action: None,
                last_client_action_seq: 0,
                next_action_seq: 1,
                dbg_tx_bytes: 0,
                dbg_rx_bytes: 0,
                cards: cards.clone(),
                decks: decks.clone(),
            })
        }
        Err(e) => Step::Done(Err(e)),
    }
}

fn qr_scan(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    ctx: usize,
) -> Step {
    {
        let mut qr_ctx = ctx;
        let mut qr_start_failed = false;
        if was_dirty && qr_ctx == 0 {
            let ptr = unsafe { _3ds_qr_start() };
            if ptr.is_null() {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        40.0,
                        100.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", tl("Camera init failed")).as_ptr(),
                    );
                    _3ds_bot_queue_text(40.0, 130.0, COL_MED, SCALE_SMALL, format!("{}\0", tl("B=back")).as_ptr());
                }
                qr_start_failed = true;
            } else {
                qr_ctx = ptr as usize;
                    unsafe {
                        _3ds_top_clear();
                        let qr_hdr = tl("QR SCAN");
                        _3ds_top_queue_text(
                            120.0,
                            8.0,
                            COL_GOLD,
                            SCALE_BODY,
                            format!("{}\0", qr_hdr).as_ptr(),
                        );
                        let qr_msg = tl("Point camera at deck QR code");
                        _3ds_top_queue_text(
                            40.0,
                            60.0,
                            COL_LIGHT,
                            SCALE_BODY,
                            format!("{}\0", qr_msg).as_ptr(),
                        );
                        let qr_auto = tl("Auto-detects when QR is visible");
                        _3ds_top_queue_text(
                            40.0,
                            85.0,
                            COL_MED,
                            SCALE_BODY,
                            format!("{}\0", qr_auto).as_ptr(),
                        );
                        let qr_cancel = tl("B=cancel");
                        _3ds_top_queue_text(
                            40.0,
                            220.0,
                            COL_MED,
                            SCALE_BODY,
                            format!("{}\0", qr_cancel).as_ptr(),
                        );
                    }
            }
        }
        if qr_start_failed {
            unsafe {
                _3ds_clear_both();
            }
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(2), true)
        } else if keys & 0x00000002 != 0 {
            if qr_ctx != 0 {
                unsafe {
                    _3ds_qr_free(qr_ctx as *mut u8);
                }
            }
            unsafe {
                _3ds_clear_both();
            }
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(2), true)
        } else {
            let mut buf = [0u8; 2048];
            let r = unsafe { _3ds_qr_poll(qr_ctx as *mut u8, buf.as_mut_ptr(), buf.len() as u32) };
            if r > 0 {
                dprintln!("[QR] poll r={}", r);
                if qr_ctx != 0 {
                    unsafe {
                        _3ds_qr_free(qr_ctx as *mut u8);
                    }
                }
                dprintln!("[QR] freed context");
                let text = String::from_utf8_lossy(&buf[..r as usize]).to_string();
                dprintln!("[QR] text len={} b64={}", text.len(), looks_like_b64(&text));
                // Try binary QR: base64-encoded binary index format
                let cards_read = if looks_like_b64(&text) {
                    dprintln!("[QR] b64 decode...");
                    if let Some(decoded) = base64_decode(&text) {
                        dprintln!("[QR] b64 ok len={} building sorted...", decoded.len());
                        if let Some(sorted) = CardAtlas::build_qr_sorted(&cards) {
                            dprintln!("[QR] sorted={} decode...", sorted.len());
                            let result = CardAtlas::decode_qr_binary(&sorted, &cards, &decoded);
                            dprintln!("[QR] decode={:?})", result.is_some());
                            result.unwrap_or_default()
                        } else {
                            dprintln!("[QR] sorted alloc FAILED");
                            Vec::new()
                        }
                    } else {
                        dprintln!("[QR] b64 decode FAILED");
                        Vec::new()
                    }
                } else {
                    dprintln!("[QR] not b64, text={}", text.chars().take(40).collect::<String>());
                    Vec::new()
                };
                dprintln!("[QR] cards_read={}", cards_read.len());
                let cards_read = if cards_read.is_empty() {
                    DeckParser::parse_deck_content(&text)
                } else {
                    cards_read
                };
                dprintln!("[QR] final={} entering QrResult/NotDeck", cards_read.len());
                if cards_read.is_empty() {
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::QrNotDeck(text, 90),
                        true,
                    )
                } else {
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::QrResult(cards_read),
                        true,
                    )
                }
            } else if r < 0 {
                if qr_ctx != 0 {
                    unsafe {
                        _3ds_qr_free(qr_ctx as *mut u8);
                    }
                }
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        40.0,
                        100.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", tl_fmt("Camera error", &[("e", &r.to_string())])).as_ptr(),
                    );
                    _3ds_bot_queue_text(40.0, 130.0, COL_MED, SCALE_SMALL, format!("{}\0", tl("B=back")).as_ptr());
                }
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(2), true)
            } else {
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::QrScan(qr_ctx),
                    false,
                )
            }
        }
    }
}

fn qr_result(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    cards_read: Vec<String>,
) -> Step {
    {
        dprintln!(
            "[QR] QrResult entered, {} cards, dirty={}",
            cards_read.len(),
            was_dirty
        );
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        120.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", tl("QR DECK")).as_ptr(),
                    );
                    _3ds_bot_queue_text(
                        160.0,
                        32.0,
                        COL_LIGHT,
                        SCALE_BODY,
                        format!("{}\0", tl_fmt("cards imported", &[("n", &cards_read.len().to_string())]))
                            .as_ptr(),
                    );
                    // Count unique cards
                    let mut counts: HashMap<String, u32> = HashMap::new();
                    for c in cards_read.iter() {
                        *counts.entry(c.clone()).or_insert(0) += 1;
                    }
                    let mut sorted: Vec<_> = counts.into_iter().collect();
                    sorted.sort_by(|a, b| a.0.cmp(&b.0));
                    let mut y = 55.0f32;
                    for (card_no, qty) in sorted.iter().take(15) {
                        _3ds_bot_queue_text(
                            20.0,
                            y,
                            COL_LIGHT,
                            SCALE_BODY,
                            format!("{} x {}\0", card_no, qty).as_ptr(),
                        );
                        y += 11.0;
                    }
                    _3ds_bot_queue_text(
                        20.0,
                        230.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", tl("A=use deck  B=discard")).as_ptr(),
                    );
                }
        }
        if keys & 0x00000002 != 0 {
            unsafe {
                _3ds_clear_both();
            }
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(2), true)
        } else if keys & 0x00000001 != 0 {
            // Build a DeckList from the scanned cards and add to decks list
            let entry_map = cards_read
                .iter()
                .fold(HashMap::<&str, u32>::new(), |mut m, c| {
                    *m.entry(c.as_str()).or_insert(0) += 1;
                    m
                });
            let entries: Vec<_> = entry_map
                .into_iter()
                .map(|(card_no, qty)| DeckEntry {
                    card_no: card_no.to_string(),
                    quantity: qty as u8,
                })
                .collect();
            let qr_deck = DeckList {
                name: "QR Scanned".to_string(),
                entries,
            };
            // QR adds one deck, so this is the one place the list is really
            // copied — build a fresh Arc rather than mutating the shared one.
            let mut new_decks = (**decks).clone();
            new_decks.push(qr_deck);
            unsafe {
                _3ds_clear_both();
            }
            Step::Setup(cards.clone(), Arc::new(new_decks), SetupPhase::PickMode(0), true)
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::QrResult(cards_read.clone()),
                false,
            )
        }
    }
}

fn qr_not_deck(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    scanned_text: String,
    frames_left: u32,
) -> Step {
    {
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        80.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", tl("NOT A DECK QR")).as_ptr(),
                    );
                    // Character-truncated: scanned QR text is arbitrary UTF-8
                    // and a byte slice at 40 panics inside a character.
                    let preview_owned: String = scanned_text.chars().take(40).collect();
                    let preview = if scanned_text.chars().count() > 40 {
                        preview_owned.as_str()
                    } else {
                        &scanned_text
                    };
                    _3ds_bot_queue_text(
                        20.0,
                        60.0,
                        COL_LIGHT,
                        SCALE_BODY,
                        format!("{}\0", preview).as_ptr(),
                    );
                    _3ds_bot_queue_text(
                        20.0,
                        220.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", tl("B=back")).as_ptr(),
                    );
                }
        }
        if keys & 0x00000002 != 0 {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(2), true)
        } else if frames_left > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::QrNotDeck(scanned_text, frames_left - 1),
                false,
            )
        } else {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::QrScan(0), true)
        }
    }
}

fn deck_viewer(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    card_ids: &Vec<i16>,
    mut offset: usize,
    mut scroll_px: usize,
    vs_ai: bool,
    is_multiplayer: bool,
    viewing_card: &mut Option<i16>,
    card_db: &Arc<CardDatabase>,
    atlas: &Arc<CardAtlas>,
    deck_idx: usize,
) -> Step {
    {
        // Detail scroll (Up/Down while a card is open); reset whenever no
        // card is open so each detail starts at the top.
        if viewing_card.is_none() {
            scroll_px = 0;
        } else if keys & 0x00000040 != 0 {
            scroll_px = scroll_px.saturating_sub(18);
        } else if keys & 0x00000080 != 0 {
            scroll_px += 18;
        }
        if was_dirty {
            unsafe {
                _3ds_bot_clear();
                _3ds_top_clear();
                _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
                _3ds_top_queue_text(
                    4.0,
                    4.0,
                    COL_GOLD,
                    SCALE_BODY,
                    format!("{}  ({})\0", tl("DECK PREVIEW"), tl("B=close, A/X=detail, U/D=scroll")).as_ptr(),
                );
            }
            if viewing_card.is_none() {
                render_card_grid(card_ids, offset, 5, 2, 28.0, card_db, atlas);
            } else {
                render_card_detail(viewing_card.unwrap(), card_db, atlas, scroll_px as f32, None);
            }
        }
        let action = card_grid_input(keys, &mut offset, viewing_card, card_ids, 5);
        match action {
            GridAction::CloseGrid => Step::Setup(
                cards.clone(),
                decks.clone(),
                // The deck the preview was opened from - `offset` is a CARD
                // index in its grid, not a deck index.
                SetupPhase::PickDeck(deck_idx, vs_ai, is_multiplayer),
                true,
            ),
            GridAction::CloseDetail => Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(
                    card_ids.clone(),
                    offset,
                    scroll_px,
                    vs_ai,
                    is_multiplayer,
                    *viewing_card,
                    card_db.clone(),
                    atlas.clone(),
                    deck_idx,
                ),
                true,
            ),
            GridAction::None => Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(
                    card_ids.clone(),
                    offset,
                    scroll_px,
                    vs_ai,
                    is_multiplayer,
                    *viewing_card,
                    card_db.clone(),
                    atlas.clone(),
                ),
                false,
            ),
            _ => Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::DeckViewer(
                    card_ids.clone(),
                    offset,
                    scroll_px,
                    vs_ai,
                    is_multiplayer,
                    *viewing_card,
                    card_db.clone(),
                    atlas.clone(),
                    deck_idx,
                ),
                true,
            ),
        }
    }
}

fn control_guide(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    page: usize,
) -> Step {
    {
        const GUIDE_PAGES: &[&str] = &[
            "=== MENU CONTROLS ===\n\n\
                                 UP/DOWN = Navigate items\n\
                                 A = Confirm / Select\n\
                                 B = Back / Cancel\n\
                                 X = Preview deck contents\n\
                                 L = Open this help guide\n\
                                 R = Toggle language",
            "=== IN-GAME CONTROLS ===\n\n\
                                 Touch = Select cards on board\n\
                                 L = Ability/hint overlay\n\
                                 X = Toggle card detail\n\
                                 R = Card detail (lists)\n\
                                 Y = Cards under stage member\n\
                                 B = Skip choice / back\n\
                                 START = In-game pause menu",
            "=== GAME MODES ===\n\n\
                                 VS AI: Play against the computer\n\
                                 Sandbox: Local 2-player hotseat\n\
                                 QR Scan: Import deck via QR code\n\
                                 Local MP: Play on local network",
            "=== CARD ZONES ===\n\n\
                                 Hand: Cards you can play\n\
                                 Energy: Powers member abilities\n\
                                 Stage: Active battle area\n\
                                 Success: Scored cards (win here)\n\
                                 Wait: Drawn-from-deck pile\n\
                                 Deck: Face-down draw pile",
        ];
        let total = GUIDE_PAGES.len();
        let page = page.min(total - 1);
        let guide_text = GUIDE_PAGES[page];
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_rect(10.0, 15.0, 300.0, 195.0, 0xE60A0E1Au32);
                    _3ds_bot_queue_rect(10.0, 15.0, 300.0, 2.0, COL_DIM);
                    _3ds_bot_queue_rect(10.0, 208.0, 300.0, 2.0, COL_DIM);
                    _3ds_bot_queue_rect(10.0, 15.0, 2.0, 195.0, COL_DIM);
                    _3ds_bot_queue_rect(308.0, 15.0, 2.0, 195.0, COL_DIM);
                    let mut y = 25.0f32;
                    for line in guide_text.split('\n') {
                        if line.starts_with("===") {
                            _3ds_bot_queue_text(
                                24.0,
                                y,
                                COL_GOLD,
                                SCALE_BODY,
                                format!("{}\0", line).as_ptr(),
                            );
                        } else if !line.is_empty() {
                            _3ds_bot_queue_text(
                                18.0,
                                y,
                                COL_LIGHT,
                                SCALE_BODY,
                                format!("{}\0", line).as_ptr(),
                            );
                        }
                        y += 16.0;
                    }
                    _3ds_bot_queue_text(
                        4.0,
                        215.0,
                        COL_MED,
                        SCALE_SMALL,
                        format!(
                            "{}\0",
                            tl_fmt(
                                "Page {p}/{t}  L/R=pages  B=back",
                                &[
                                    ("p", &(page + 1).to_string()),
                                    ("t", &total.to_string())
                                ]
                            )
                        )
                        .as_ptr(),
                    );
                }
        }
        if keys & 0x00000002 != 0 {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(0), true)
        } else if keys & 0x00000100 != 0 && page + 1 < total {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::ControlGuide(page + 1),
                true,
            )
        } else if keys & 0x00000200 != 0 && page > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::ControlGuide(page - 1),
                true,
            )
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::ControlGuide(page),
                false,
            )
        }
    }
}

fn multiplayer_pc_pick_mode(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    cur: usize,
) -> Step {
    let n = decks.len();
    if n == 0 {
        return Step::Done(Err("No decks!".into()));
    }

    if was_dirty {
        unsafe {
            _3ds_bot_clear();
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
            _3ds_bot_queue_text(
                80.0, 8.0, COL_GOLD, SCALE_BODY,
                format!("{}\0", tl("PC MULTIPLAYER")).as_ptr(),
            );
        }
        let labels = [
            format!("{} ({})", tl("Host"), tl("3DS hosts, PC connects")),
            format!("{} ({})", tl("Client"), tl("PC hosts, 3DS connects")),
        ];
        for (i, m) in labels.iter().enumerate() {
            let y = 60.0 + i as f32 * 64.0;
            let bg = if i == cur { COL_SEL } else { COL_DIM };
            unsafe {
                _3ds_bot_queue_rect(20.0, y, 280.0, 50.0, bg);
            }
            if i == cur {
                unsafe {
                    _3ds_bot_queue_rect(20.0, y, 280.0, 50.0, COL_HIGHLIGHT);
                }
            }
            let color = if i == cur { COL_GOLD } else { COL_LIGHT };
            unsafe {
                _3ds_bot_queue_text(30.0, y + 12.0, color, SCALE_BODY, format!("{}\0", m).as_ptr());
            }
        }
        render_hint_bar_bot(&tl("UP/DOWN=select  A=confirm  B=back"));
    }

    if keys & 0x00000002 != 0 {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerDeck(0), true)
    } else if keys & 0x00000040 != 0 && cur > 0 {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcPickMode(cur - 1), true)
    } else if keys & 0x00000080 != 0 && cur + 1 < 2 {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcPickMode(cur + 1), true)
    } else if keys & 0x00000001 != 0 {
        if cur == 0 {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcHostWait(0), true)
        } else {
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcClientConnect(0), true)
        }
    } else {
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcPickMode(cur), false)
    }
}

fn multiplayer_pc_host_wait(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    p1_idx: usize,
) -> Step {
    if was_dirty {
        let mut mp = PcMultiplayer::new();
        let _ = mp.init_host();
        unsafe { PC_MP = Some(mp); }

        unsafe {
            _3ds_bot_clear();
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
            _3ds_bot_queue_text(
                60.0, 8.0, COL_GOLD, SCALE_BODY,
                format!("{}\0", tl("PC HOST: Waiting for client...")).as_ptr(),
            );
            let ip = unsafe { std::ffi::CStr::from_ptr(_3ds_get_local_ip() as *const std::os::raw::c_char) }
                .to_string_lossy()
                .to_string();
            _3ds_bot_queue_text(
                30.0, 60.0, COL_LIGHT, SCALE_BODY,
                format!("{}\0", tl_fmt("Your IP: {ip}", &[("ip", &ip)])).as_ptr(),
            );
            _3ds_bot_queue_text(
                30.0, 100.0, COL_LIGHT, SCALE_BODY,
                format!(
                    "{}\0",
                    tl_fmt(
                        "Port: {port}",
                        &[("port", &crate::transport::PC_TRANSPORT_PORT.to_string())]
                    )
                )
                .as_ptr(),
            );
            _3ds_bot_queue_text(
                30.0, 230.0, COL_MED, SCALE_BODY,
                format!("{}\0", tl("B=cancel")).as_ptr(),
            );
        }
    }

    if keys & 0x00000002 != 0 {
        unsafe { if let Some(ref mut mp) = PC_MP { mp.shutdown(); } }
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcPickMode(0), true)
    } else {
        unsafe {
            if let Some(ref mut mp) = PC_MP {
                if mp.poll() && mp.is_connected() {
                    // Client connected, send deck sync
                    let seed = _3ds_system_tick() as u64;
                    let mut cards_vec = (**cards).clone();
                    CardLoader::attach_abilities(&mut cards_vec);
                    let db = CardDatabase::load_or_create(cards_vec);
                    let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
                    let to_ids = |nos: &Vec<String>| -> Vec<u16> {
                        nos.iter().filter_map(|no| db.get_card_id(no).map(|id| id as u16)).collect()
                    };
                    let sync = DeckSync {
                        seed,
                        p1_main_templates: to_ids(&nums1),
                        p1_energy_templates: Vec::new(),
                        p2_main_templates: to_ids(&nums1),
                        p2_energy_templates: Vec::new(),
                    };
                    let _ = mp.send_deck_sync(&sync);
                    let data = sync.to_bytes();
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerPcLoading(p1_idx, p1_idx, true, Some(data), seed),
                        true,
                    )
                } else {
                    Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcHostWait(p1_idx), false)
                }
            } else {
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcHostWait(p1_idx), false)
            }
        }
    }
}

fn multiplayer_pc_client_connect(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    p1_idx: usize,
) -> Step {
    if was_dirty {
        let mut mp = PcMultiplayer::new();
        unsafe { PC_MP = Some(mp); }

        unsafe {
            _3ds_bot_clear();
            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
            _3ds_bot_queue_text(
                60.0, 8.0, COL_GOLD, SCALE_BODY,
                format!("{}\0", tl("PC CLIENT: Enter PC IP")).as_ptr(),
            );
            _3ds_bot_queue_text(
                30.0, 230.0, COL_MED, SCALE_BODY,
                format!("{}\0", tl("L/R=cursor UP/DOWN=digit A=connect B=back")).as_ptr(),
            );
        }
    }

    if keys & 0x00000002 != 0 {
        unsafe { if let Some(ref mut mp) = PC_MP { mp.shutdown(); } }
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcPickMode(1), true)
    } else if keys & 0x00000001 != 0 {
        // A = connect
        unsafe {
            if let Some(ref mut mp) = PC_MP {
                let ip = mp.ip_str();
                match mp.init_client(&ip) {
                    Ok(()) => {
                        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcSyncDeck(p1_idx, 0, false), true)
                    }
                    Err(e) => {
                        _3ds_bot_clear();
                        _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                        _3ds_bot_queue_text(
                            30.0,
                            100.0,
                            0xFF0000FF,
                            SCALE_BODY,
                            format!(
                                "{}\0",
                                tl_fmt(
                                    "Connect failed: {e}",
                                    &[("e", &e.to_string())]
                                )
                            )
                            .as_ptr(),
                        );
                        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcClientConnect(p1_idx), true)
                    }
                }
            } else {
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcClientConnect(p1_idx), false)
            }
        }
    } else {
        // Edit IP
        unsafe {
            if let Some(ref mut mp) = PC_MP {
                let _ = mp.edit_ip(keys);
                // Redraw IP
                _3ds_bot_clear();
                _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                _3ds_bot_queue_text(60.0, 8.0, COL_GOLD, SCALE_BODY, format!("{}\0", tl("PC CLIENT: Enter PC IP")).as_ptr());
                let ip = mp.ip_str();
                let cursor = mp.ip_buffer.iter().position(|&b| b == 0).unwrap_or(15).min(mp.ip_buffer.len());
                let mut display = String::new();
                for (i, ch) in ip.chars().enumerate() {
                    if i == cursor { display.push('['); }
                    display.push(ch);
                    if i == cursor { display.push(']'); }
                }
                _3ds_bot_queue_text(30.0, 100.0, COL_GOLD, SCALE_LARGE, format!("{}\0", display).as_ptr());
                _3ds_bot_queue_text(30.0, 230.0, COL_MED, SCALE_BODY, format!("{}\0", tl("L/R=cursor UP/DOWN=digit A=connect B=back")).as_ptr());
            }
        }
        Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcClientConnect(p1_idx), false)
    }
}

fn multiplayer_pick_role(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    deck_idx: usize,
    cur: usize,
) -> Step {
    {
        if was_dirty {
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    let mp_hdr = tl("MULTIPLAYER");
                    _3ds_bot_queue_text(
                        80.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", mp_hdr).as_ptr(),
                    );
                }
                let host_label = tl("Host");
                let client_label = tl("Client");
                let labels = [
                    format!("{} ({})", host_label, tl("Host = create network")),
                    format!("{} ({})", client_label, tl("Client = join network")),
                ];
                for (i, m) in labels.iter().enumerate() {
                    let y = 60.0 + i as f32 * 64.0;
                    let bg = if i == cur { COL_SEL } else { COL_DIM };
                    unsafe {
                        _3ds_bot_queue_rect(20.0, y, 280.0, 50.0, bg);
                    }
                    if i == cur {
                        unsafe {
                            _3ds_bot_queue_rect(20.0, y, 280.0, 50.0, COL_HIGHLIGHT);
                        }
                    }
                    let color = if i == cur { COL_GOLD } else { COL_LIGHT };
                    unsafe {
                        _3ds_bot_queue_text(
                            30.0,
                            y + 12.0,
                            color,
                            SCALE_BODY,
                            format!("{}\0", m).as_ptr(),
                        );
                    }
                }
                render_hint_bar_bot(&tl("UP/DOWN=select  A=confirm  B=back"));
        }
        // Touch input: tap Host/Client row selects it (like A).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        unsafe {
            _3ds_touch_read(&mut t_x, &mut t_y);
        }
        let touch_press = keys & 0x00100000 != 0;
        let mut tapped: Option<usize> = None;
        if touch_press {
            if t_x >= 20 && t_x <= 300 {
                for i in 0..2usize {
                    let row_y = 60u32 + (i as u32) * 64;
                    if t_y >= row_y && t_y <= row_y + 50 {
                        tapped = Some(i);
                        break;
                    }
                }
            }
        }
        if let Some(t) = tapped {
            // A = select role
            if t == 0 {
                // Host
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerHostWait(deck_idx),
                    true,
                )
            } else {
                // Client
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerClientScan(deck_idx, 0),
                    true,
                )
            }
        } else if keys & 0x00000040 != 0 && cur > 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(deck_idx, cur - 1),
                true,
            )
        } else if keys & 0x00000080 != 0 && cur + 1 < 2 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(deck_idx, cur + 1),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            // B = back to PickMode
            Step::Setup(cards.clone(), decks.clone(), SetupPhase::PickMode(4), true)
        } else if keys & 0x00000001 != 0 {
            // A = select role
            // deck_idx is the deck index from MultiplayerDeck
            // cur is the role cursor (0=Host, 1=Client)
            if cur == 0 {
                // Host
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerHostWait(deck_idx),
                    true,
                )
            } else {
                // Client
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerClientScan(deck_idx, 0),
                    true,
                )
            }
        } else {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(deck_idx, cur),
                false,
            )
        }
    }
}

fn multiplayer_host_wait(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    p1_idx: usize,
) -> Step {
    {
        // Initialize UDS as host on first entry
        if was_dirty {
            let init_result = uds::uds_init(true);
            match init_result {
                Ok(()) => {
                        unsafe {
                            _3ds_bot_clear();
                            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                            _3ds_bot_queue_text(
                                60.0,
                                8.0,
                                COL_GOLD,
                                SCALE_BODY,
                                format!("{}\0", tl("HOST: Network created!")).as_ptr(),
                            );
                            let wait_msg = tl("Waiting for client...");
                            _3ds_bot_queue_text(
                                30.0,
                                100.0,
                                COL_LIGHT,
                                SCALE_BODY,
                                format!("{}\0", wait_msg).as_ptr(),
                            );
                            _3ds_bot_queue_text(
                                30.0,
                                230.0,
                                COL_MED,
                                SCALE_BODY,
                                format!("{}\0", tl("B=cancel")).as_ptr(),
                            );
                        }
                }
                Err(e) => {
                        unsafe {
                            _3ds_bot_clear();
                            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                            _3ds_bot_queue_text(
                                60.0,
                                8.0,
                                0xFF0000FF,
                                SCALE_BODY,
                                format!(
                                    "{}\0",
                                    tl_fmt("UDS INIT FAILED", &[("e", &e.to_string())])
                                )
                                .as_ptr(),
                            );
                        }
                }
            }
        }
        // Poll for client connection: try to receive a hello packet
        let mut hello = [0u8; 4];
        match uds::uds_recv(&mut hello) {
            Ok(n) if n > 0 => {
                // Client connected! Read client's deck index from hello packet.
                // The two consoles have INDEPENDENT deck lists, so a client
                // index can be out of range on the host: validate before the
                // phase that indexes `decks[p2_idx]` with it.
                let raw_p2_idx = if n >= 2 { hello[1] as usize } else { 0 };
                let p2_idx = if raw_p2_idx < decks.len() {
                    raw_p2_idx
                } else {
                    p1_idx
                };
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerSyncDeck(p1_idx, p2_idx, true),
                    true,
                )
            }
            _ => {
                if keys & 0x00000002 != 0 {
                    // B = cancel
                    uds::uds_exit();
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerPickRole(p1_idx, 0),
                        true,
                    )
                } else {
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerHostWait(p1_idx),
                        false,
                    )
                }
            }
        }
    }
}

fn multiplayer_client_scan(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    was_dirty: bool,
    p1_idx: usize,
    frames: u32,
) -> Step {
    {
        // B = back to role selection
        if keys & 0x00000002 != 0 {
            uds::uds_exit();
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerPickRole(p1_idx, 0),
                true,
            )
        } else {
            // A = force rescan now, or auto-rescan every ~3s (180 frames)
            let do_scan = was_dirty || keys & 0x00000001 != 0 || frames == 0;
            if do_scan {
                if was_dirty || keys & 0x00000001 != 0 {
                    let _ = uds::uds_init(false);
                }
                let hosts = uds::uds_scan_networks();
                if hosts.is_empty() {
                    // No hosts found — rescan after delay
                        unsafe {
                            _3ds_bot_clear();
                            _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                            _3ds_bot_queue_text(
                                80.0,
                                100.0,
                                COL_MED,
                                SCALE_LARGE,
                                format!("{}\0", tl("Scanning...")).as_ptr(),
                            );
                            _3ds_bot_queue_text(
                                80.0,
                                230.0,
                                COL_MED,
                                SCALE_BODY,
                                format!("{}\0", tl("A=refresh B=back")).as_ptr(),
                            );
                        }
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerClientScan(p1_idx, 180),
                        false,
                    )
                } else {
                    // Hosts found — go to selection
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerClientHostSelect(p1_idx, hosts, 0),
                        true,
                    )
                }
            } else {
                // Waiting for rescan timer — decrement and keep scanning text
                Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerClientScan(p1_idx, frames - 1),
                    false,
                )
            }
        }
    }
}

fn multiplayer_client_host_select(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    keys: u32,
    p1_idx: usize,
    hosts: &Vec<u16>,
    cursor: usize,
) -> Step {
    {
        let n = hosts.len();
        // Touch: tap a host row connects (same as A on it, like deck lists).
        let mut t_x: u32 = 0;
        let mut t_y: u32 = 0;
        unsafe {
            _3ds_touch_read(&mut t_x, &mut t_y);
        }
        let mut tapped: Option<usize> = None;
        if keys & 0x00100000 != 0 {
            for i in 0..n {
                let y = 50.0 + i as f32 * 32.0;
                if t_x >= 20 && t_x <= 300 && (t_y as f32) >= y && (t_y as f32) < y + 32.0 {
                    tapped = Some(i);
                    break;
                }
            }
        }
        if n == 0 {
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerClientScan(p1_idx, 0),
                true,
            )
        } else if keys & 0x00000002 != 0 {
            // B = back to scan
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerClientScan(p1_idx, 0),
                true,
            )
        } else if tapped.is_some() || keys & 0x00000001 != 0 {
            // A = connect to selected host (tap connects the tapped row)
            let selected = hosts[tapped.unwrap_or(cursor)];
            match uds::uds_connect_network(selected) {
                Ok(()) => {
                    let hello = [0xAAu8, (p1_idx & 0xFF) as u8];
                    let _ = uds::uds_send(&hello);
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerSyncDeck(p1_idx, 0, false),
                        true,
                    )
                }
                Err(_) => Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    SetupPhase::MultiplayerClientHostSelect(p1_idx, hosts.clone(), cursor),
                    true,
                ),
            }
        } else {
            // UP/DOWN to navigate
            let mut new_cursor = cursor;
            if keys & 0x00000040 != 0 && cursor > 0 {
                new_cursor = cursor - 1;
            }
            if keys & 0x00000080 != 0 && cursor + 1 < n {
                new_cursor = cursor + 1;
            }
            // Draw host list
                unsafe {
                    _3ds_bot_clear();
                    _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                    _3ds_bot_queue_text(
                        60.0,
                        8.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!("{}\0", tl("SELECT HOST")).as_ptr(),
                    );
                }
                for i in 0..n {
                    let y = 50.0 + i as f32 * 32.0;
                    let col = if i == new_cursor { COL_SEL } else { COL_LIGHT };
                    let prefix = "";
                    unsafe {
                        _3ds_bot_queue_text(
                            20.0,
                            y,
                            col,
                            SCALE_BODY,
                            format!(
                                "{}{}\0",
                                prefix,
                                tl_fmt("Host {n}", &[("n", &(i + 1).to_string())])
                            )
                            .as_ptr(),
                        );
                    }
                }
                unsafe {
                    _3ds_bot_queue_text(
                        20.0,
                        220.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", tl("UP/DOWN=move A=connect B=back")).as_ptr(),
                    );
                }
            Step::Setup(
                cards.clone(),
                decks.clone(),
                SetupPhase::MultiplayerClientHostSelect(p1_idx, hosts.clone(), new_cursor),
                false,
            )
        }
    }
}

fn multiplayer_sync_deck(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    was_dirty: bool,
    p1_idx: usize,
    p2_idx: usize,
    is_host: bool,
) -> Step {
    {
        if is_host {
            // Host: send template IDs so client calls create_copy in the same order → matching instance IDs.
            let seed = unsafe { _3ds_system_tick() } as u64;
            let r = (|| -> Result<Vec<u8>, String> {
                use rabuka_engine::card::CardDatabase;
                let mut cards_vec = (**cards).clone();
                CardLoader::attach_abilities(&mut cards_vec);
                let db = CardDatabase::load_or_create(cards_vec);
                let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
                let nums2 = if p1_idx == p2_idx {
                    nums1.clone()
                } else {
                    DeckParser::deck_list_to_card_numbers(&decks[p2_idx])
                };
                // Convert card_no strings to template IDs (same on both machines)
                let to_ids = |nos: &Vec<String>| -> Vec<u16> {
                    nos.iter()
                        .filter_map(|no| db.get_card_id(no).map(|id| id as u16))
                        .collect()
                };
                let sync = uds::DeckSync {
                    seed,
                    p1_main_templates: to_ids(&nums1),
                    p1_energy_templates: Vec::new(),
                    p2_main_templates: to_ids(&nums2),
                    p2_energy_templates: Vec::new(),
                };
                let data = sync.to_bytes();
                uds::uds_send(&data).map_err(|e| format!("Send: {}", e))?;
                Ok(data)
            })();
            match r {
                Ok(data) => Step::Setup(
                    cards.clone(),
                    decks.clone(),
                    // Pass the sync bytes to the host too so BOTH consoles build
                    // their GameState from the same templates + seed — identical
                    // start state is what lets action-only sync work (no full
                    // state transfers during gameplay).
                    SetupPhase::MultiplayerLoading(p1_idx, p2_idx, true, Some(data), seed),
                    true,
                ),
                Err(e) => {
                    uds::uds_exit();
                    Step::Done(Err(format!("Deck sync failed: {}", e)))
                }
            }
        } else {
            // Client: Receive deck order from host
            if was_dirty {
                    unsafe {
                        _3ds_bot_clear();
                        _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                        _3ds_bot_queue_text(
                            60.0,
                            8.0,
                            COL_GOLD,
                            SCALE_BODY,
                            format!("{}\0", tl("Receiving deck data...")).as_ptr(),
                        );
                    }
            }
            // Try to receive deck sync
            let mut recv_buf = [0u8; 4096];
            match uds::uds_recv(&mut recv_buf) {
                Ok(n) if n > 0 => {
                    if let Some(sync) = uds::DeckSync::from_bytes(&recv_buf[..n]) {
                        let sync_bytes = recv_buf[..n].to_vec();
                        Step::Setup(
                            cards.clone(),
                            decks.clone(),
                            SetupPhase::MultiplayerLoading(
                                p1_idx,
                                p2_idx,
                                false,
                                Some(sync_bytes),
                                sync.seed,
                            ),
                            true,
                        )
                    } else {
                        Step::Setup(
                            cards.clone(),
                            decks.clone(),
                            SetupPhase::MultiplayerSyncDeck(p1_idx, p2_idx, false),
                            false,
                        )
                    }
                }
                _ => {
                    // No data yet, keep waiting
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerSyncDeck(p1_idx, p2_idx, false),
                        false,
                    )
                }
            }
        }
    }
}

fn multiplayer_loading(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    p1_idx: usize,
    p2_idx: usize,
    is_host: bool,
    deck_sync_bytes: Option<Vec<u8>>,
    seed: u64,
) -> Step {
    {
        let r = (|| -> Result<(GameState, Arc<CardAtlas>), String> {
            let mut cards_vec = (**cards).clone();
            CardLoader::attach_abilities(&mut cards_vec);
            let mut db = Arc::new(CardDatabase::load_or_create(cards_vec));
            // If we have deck sync data from host, use it directly
            if let Some(ref sync_bytes) = deck_sync_bytes {
                let sync = uds::DeckSync::from_bytes(sync_bytes).ok_or("Invalid deck sync data")?;
                // Build decks from template IDs using create_copy in same order → matching instance IDs
                let build_from_templates =
                    |db: &mut Arc<CardDatabase>,
                     templates: &Vec<u16>|
                     -> Result<rabuka_engine::deck_builder::Deck, String> {
                        let mut deck = rabuka_engine::deck_builder::Deck {
                            main_deck: std::collections::VecDeque::new(),
                            energy_deck: std::collections::VecDeque::new(),
                        };
                        for &tid in templates {
                            let cid = Arc::make_mut(db).create_copy(tid as i16);
                            if let Some(card) = db.get_card(cid) {
                                match card.card_type {
                                    rabuka_engine::card::CardType::Energy => {
                                        deck.energy_deck.push_back(cid)
                                    }
                                    _ => deck.main_deck.push_back(cid),
                                }
                            }
                        }
                        Ok(deck)
                    };
                let mut pd1 = build_from_templates(&mut db, &sync.p1_main_templates)
                    .map_err(|e| format!("Deck1: {}", e))?;
                let mut pd2 = build_from_templates(&mut db, &sync.p2_main_templates)
                    .map_err(|e| format!("Deck2: {}", e))?;
                DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
                DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
                // Shuffle with same seed as host for identical deck order
                rabuka_engine::rng::seed(sync.seed as u32);
                pd1.shuffle_main_deck();
                pd1.shuffle_energy_deck();
                pd2.shuffle_main_deck();
                pd2.shuffle_energy_deck();
                let mut p1 = Player::new("p1".into(), "P1".into(), true);
                p1.set_main_deck(pd1.main_deck);
                p1.set_energy_deck(pd1.energy_deck);
                let mut p2 = Player::new("p2".into(), "P2".into(), false);
                p2.set_main_deck(pd2.main_deck);
                p2.set_energy_deck(pd2.energy_deck);
                let mut gs = GameState::new(p1, p2, db);
                game_setup::setup_game(&mut gs);
                let atlas = CardAtlas::shared();
                prewarm_game_atlases(&gs, &atlas);
                return Ok((gs, atlas));
            }
            // No deck sync: build from local files (host or non-multiplayer)
            let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
            let nums2 = if p1_idx == p2_idx {
                nums1.clone()
            } else {
                DeckParser::deck_list_to_card_numbers(&decks[p2_idx])
            };
            let mut pd1 = DeckBuilder::build_deck_from_database(&mut db, nums1)
                .map_err(|e| format!("Deck: {}", e))?;
            let mut pd2 = DeckBuilder::build_deck_from_database(&mut db, nums2)
                .map_err(|e| format!("Deck: {}", e))?;
            // Canonical order (build_match_state): default energy cards
            // join BEFORE the seeded shuffle, or host/guest RNG streams
            // and energy-deck orders diverge from the first draw.
            DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
            DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
            rabuka_engine::rng::seed(seed as u32);
            pd1.shuffle_main_deck();
            pd1.shuffle_energy_deck();
            pd2.shuffle_main_deck();
            pd2.shuffle_energy_deck();
            let mut p1 = Player::new("p1".into(), "P1".into(), true);
            p1.set_main_deck(pd1.main_deck);
            p1.set_energy_deck(pd1.energy_deck);
            let mut p2 = Player::new("p2".into(), "P2".into(), false);
            p2.set_main_deck(pd2.main_deck);
            p2.set_energy_deck(pd2.energy_deck);
            let mut gs = GameState::new(p1, p2, db);
            game_setup::setup_game(&mut gs);
            let atlas = CardAtlas::shared();
            prewarm_game_atlases(&gs, &atlas);
            Ok((gs, atlas))
        })();
        match r {
            Ok((gs, atlas)) => {
                unsafe {
                    _3ds_board_enable(true);
                }
                // Set up active transport for multiplayer
                let transport: Box<dyn Transport + Send> = if is_host {
                    Box::new(UdsTransport::new())
                } else {
                    Box::new(UdsTransport::new())
                };
                set_active_transport(transport);
                Step::Play(PlayState {
                    gs,
                    cur: 0,
                    acts_cache: Vec::new(),
                    dirty: true,
                    redraw: true,
                    atlas,
                    vs_ai: false,
                    ai_vs_ai: false,
                    detail_mode: false,
                    choice_subview: false,
                    choice_hint_detail: false,
                    text_page: 0,
                    choice_grid_offset: 0,
                    list_scroll: 0,
                    detail_scroll_y: 0.0f32,
                    hand_offset: 0,
                    hand_offset_p2: 0,
                    touch_tap_count: 0,
                    viewing_card: None,
                    zone_viewer: None,
                    zone_viewer_offset: 0,
                    was_touching: false,
                    is_multiplayer: true,
                    is_host,
                    waiting_for_opponent: !is_host,
                    overlay: Overlay::None,
                    baton_picker: None,
                    pending_client_action: None,
                    last_client_action_seq: 0,
                    next_action_seq: 1,
                    dbg_tx_bytes: 0,
                    dbg_rx_bytes: 0,
                    cards: cards.clone(),
                    decks: decks.clone(),
                })
            }
            Err(e) => Step::Done(Err(e)),
        }
    }
}

/// PC Multiplayer (Direct LAN) — Sync deck templates (both host and client)
fn multiplayer_pc_sync_deck(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    was_dirty: bool,
    p1_idx: usize,
    p2_idx: usize,
    is_host: bool,
) -> Step {
    if is_host {
        // Host already sent sync in MultiplayerPcHostWait, proceed to loading
        unsafe {
            if let Some(ref mut mp) = PC_MP {
                if mp.poll() {
                    let seed = _3ds_system_tick() as u64;
                    let mut cards_vec = (**cards).clone();
                    CardLoader::attach_abilities(&mut cards_vec);
                    let db = CardDatabase::load_or_create(cards_vec);
                    let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
                    let nums2 = if p1_idx == p2_idx { nums1.clone() } else { DeckParser::deck_list_to_card_numbers(&decks[p2_idx]) };
                    let to_ids = |nos: &Vec<String>| -> Vec<u16> {
                        nos.iter().filter_map(|no| db.get_card_id(no).map(|id| id as u16)).collect()
                    };
                    let sync = DeckSync {
                        seed,
                        p1_main_templates: to_ids(&nums1),
                        p1_energy_templates: Vec::new(),
                        p2_main_templates: to_ids(&nums2),
                        p2_energy_templates: Vec::new(),
                    };
                    let data = sync.to_bytes();
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerPcLoading(p1_idx, p2_idx, true, Some(data), seed),
                        true,
                    )
                } else {
                    Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, true), false)
                }
            } else {
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, true), false)
            }
        }
    } else {
        // Client: receive deck sync from PC
        if was_dirty {
            unsafe {
                _3ds_bot_clear();
                _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, COL_TOP_BG);
                _3ds_bot_queue_text(60.0, 8.0, COL_GOLD, SCALE_BODY, format!("{}\0", tl("Receiving deck data...")).as_ptr());
            }
        }
        unsafe {
            if let Some(ref mut mp) = PC_MP {
                if let Some(sync) = mp.recv_deck_sync() {
                    let sync_bytes = sync.to_bytes();
                    Step::Setup(
                        cards.clone(),
                        decks.clone(),
                        SetupPhase::MultiplayerPcLoading(p1_idx, p2_idx, false, Some(sync_bytes), sync.seed),
                        true,
                    )
                } else {
                    Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, false), false)
                }
            } else {
                Step::Setup(cards.clone(), decks.clone(), SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, false), false)
            }
        }
    }
}

/// PC Multiplayer — Load game state from deck sync (same as UDS loading)
fn multiplayer_pc_loading(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    p1_idx: usize,
    p2_idx: usize,
    is_host: bool,
    deck_sync_bytes: Option<Vec<u8>>,
    seed: u64,
) -> Step {
    let r = (|| -> Result<(GameState, Arc<CardAtlas>), String> {
        let mut cards_vec = (**cards).clone();
        CardLoader::attach_abilities(&mut cards_vec);
        let mut db = Arc::new(CardDatabase::load_or_create(cards_vec));
        if let Some(ref sync_bytes) = deck_sync_bytes {
            let sync = DeckSync::from_bytes(sync_bytes).ok_or("Invalid deck sync data")?;
            let build_from_templates = |db: &mut Arc<CardDatabase>, templates: &Vec<u16>| -> Result<rabuka_engine::deck_builder::Deck, String> {
                let mut deck = rabuka_engine::deck_builder::Deck { main_deck: std::collections::VecDeque::new(), energy_deck: std::collections::VecDeque::new() };
                for &tid in templates {
                    let cid = Arc::make_mut(db).create_copy(tid as i16);
                    if let Some(card) = db.get_card(cid) {
                        match card.card_type {
                            rabuka_engine::card::CardType::Energy => deck.energy_deck.push_back(cid),
                            _ => deck.main_deck.push_back(cid),
                        }
                    }
                }
                Ok(deck)
            };
            let mut pd1 = build_from_templates(&mut db, &sync.p1_main_templates).map_err(|e| format!("Deck1: {}", e))?;
            let mut pd2 = build_from_templates(&mut db, &sync.p2_main_templates).map_err(|e| format!("Deck2: {}", e))?;
            DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
            DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
            rabuka_engine::rng::seed(sync.seed as u32);
            pd1.shuffle_main_deck(); pd1.shuffle_energy_deck();
            pd2.shuffle_main_deck(); pd2.shuffle_energy_deck();
            let mut p1 = Player::new("p1".into(), "P1".into(), true);
            p1.set_main_deck(pd1.main_deck); p1.set_energy_deck(pd1.energy_deck);
            let mut p2 = Player::new("p2".into(), "P2".into(), false);
            p2.set_main_deck(pd2.main_deck); p2.set_energy_deck(pd2.energy_deck);
            let mut gs = GameState::new(p1, p2, db);
            game_setup::setup_game(&mut gs);
            let atlas = CardAtlas::shared();
            prewarm_game_atlases(&gs, &atlas);
            return Ok((gs, atlas));
        }
        let nums1 = DeckParser::deck_list_to_card_numbers(&decks[p1_idx]);
        let nums2 = if p1_idx == p2_idx { nums1.clone() } else { DeckParser::deck_list_to_card_numbers(&decks[p2_idx]) };
        let mut pd1 = DeckBuilder::build_deck_from_database(&mut db, nums1).map_err(|e| format!("Deck: {}", e))?;
        let mut pd2 = DeckBuilder::build_deck_from_database(&mut db, nums2).map_err(|e| format!("Deck: {}", e))?;
        // Canonical order (build_match_state): defaults before shuffle.
        DeckBuilder::add_default_energy_cards_from_database(&mut pd1, &mut db).ok();
        DeckBuilder::add_default_energy_cards_from_database(&mut pd2, &mut db).ok();
        rabuka_engine::rng::seed(seed as u32);
        pd1.shuffle_main_deck(); pd1.shuffle_energy_deck();
        pd2.shuffle_main_deck(); pd2.shuffle_energy_deck();
        let mut p1 = Player::new("p1".into(), "P1".into(), true);
        p1.set_main_deck(pd1.main_deck); p1.set_energy_deck(pd1.energy_deck);
        let mut p2 = Player::new("p2".into(), "P2".into(), false);
        p2.set_main_deck(pd2.main_deck); p2.set_energy_deck(pd2.energy_deck);
        let mut gs = GameState::new(p1, p2, db);
        game_setup::setup_game(&mut gs);
        let atlas = CardAtlas::shared();
        prewarm_game_atlases(&gs, &atlas);
        Ok((gs, atlas))
    })();
    match r {
        Ok((gs, atlas)) => {
            unsafe { _3ds_board_enable(true); }
            // Set up active transport for PC multiplayer
            let transport: Box<dyn Transport + Send> = Box::new(PcTransport::new());
            set_active_transport(transport);
            Step::Play(PlayState {
                gs,
                cur: 0,
                acts_cache: Vec::new(),
                dirty: true,
                redraw: true,
                atlas,
                vs_ai: false,
                ai_vs_ai: false,
                detail_mode: false,
                choice_subview: false,
                choice_hint_detail: false,
                text_page: 0,
                choice_grid_offset: 0,
                list_scroll: 0,
                detail_scroll_y: 0.0f32,
                hand_offset: 0,
                hand_offset_p2: 0,
                touch_tap_count: 0,
                viewing_card: None,
                zone_viewer: None,
                zone_viewer_offset: 0,
                was_touching: false,
                is_multiplayer: true,
                is_host,
                waiting_for_opponent: !is_host,
                overlay: Overlay::None,
                baton_picker: None,
                pending_client_action: None,
                last_client_action_seq: 0,
                next_action_seq: 1,
                dbg_tx_bytes: 0,
                dbg_rx_bytes: 0,
                cards: cards.clone(),
                decks: decks.clone(),
            })
        }
        Err(e) => Step::Done(Err(e)),
    }
}

/// Route one setup frame to the handler for the active SetupPhase.
pub fn setup_step(
    cards: &Arc<Vec<Card>>,
    decks: &Arc<Vec<DeckList>>,
    phase: &SetupPhase,
    keys: u32,
    dirty: bool,
) -> Step {
    let n = decks.len();
    let was_dirty = dirty;
    let new_step = match phase.clone() {
        SetupPhase::PickMode(cur) => pick_mode(cards, decks, keys, n, was_dirty, cur),
        SetupPhase::PickDeck(cur, vs_ai, is_multiplayer) => {
            pick_deck(cards, decks, keys, n, was_dirty, cur, vs_ai, is_multiplayer)
        }
        SetupPhase::MultiplayerDeck(cur) => multiplayer_deck(cards, decks, keys, n, was_dirty, cur),
        SetupPhase::PickDeck2(cur, p1_idx, vs_ai) => {
            pick_deck2(cards, decks, keys, n, was_dirty, cur, p1_idx, vs_ai)
        }
        SetupPhase::Loading(p1_idx, p2_idx, vs_ai) => loading(cards, decks, p1_idx, p2_idx, vs_ai),
        SetupPhase::Testing => testing(cards, decks, keys),
        SetupPhase::ScenarioPick(cur) => scenario_pick(cards, decks, keys, cur),
        SetupPhase::QrScan(ctx) => qr_scan(cards, decks, keys, was_dirty, ctx),
        SetupPhase::QrResult(cards_read) => qr_result(cards, decks, keys, was_dirty, cards_read),
        SetupPhase::QrNotDeck(scanned_text, frames_left) => {
            qr_not_deck(cards, decks, keys, was_dirty, scanned_text, frames_left)
        }
        SetupPhase::DeckViewer(
            ref card_ids,
            offset,
            scroll_px,
            vs_ai,
            is_multiplayer,
            ref mut viewing_card,
            ref card_db,
            ref atlas,
            deck_idx,
        ) => deck_viewer(
            cards,
            decks,
            keys,
            was_dirty,
            card_ids,
            offset,
            scroll_px,
            vs_ai,
            is_multiplayer,
            viewing_card,
            card_db,
            atlas,
            deck_idx,
        ),
        SetupPhase::ControlGuide(page) => control_guide(cards, decks, keys, was_dirty, page),
        SetupPhase::MultiplayerPickRole(deck_idx, cur) => {
            multiplayer_pick_role(cards, decks, keys, was_dirty, deck_idx, cur)
        }
        SetupPhase::MultiplayerHostWait(p1_idx) => {
            multiplayer_host_wait(cards, decks, keys, was_dirty, p1_idx)
        }
        SetupPhase::MultiplayerClientScan(p1_idx, frames) => {
            multiplayer_client_scan(cards, decks, keys, was_dirty, p1_idx, frames)
        }
        SetupPhase::MultiplayerClientHostSelect(p1_idx, ref hosts, cursor) => {
            multiplayer_client_host_select(cards, decks, keys, p1_idx, hosts, cursor)
        }
        SetupPhase::MultiplayerSyncDeck(p1_idx, p2_idx, is_host) => {
            multiplayer_sync_deck(cards, decks, was_dirty, p1_idx, p2_idx, is_host)
        }
        SetupPhase::MultiplayerLoading(p1_idx, p2_idx, is_host, deck_sync_bytes, seed) => {
            multiplayer_loading(cards, decks, p1_idx, p2_idx, is_host, deck_sync_bytes, seed)
        }
        // PC Multiplayer (Direct LAN)
        SetupPhase::MultiplayerPcPickMode(cur) => {
            multiplayer_pc_pick_mode(cards, decks, keys, was_dirty, cur)
        }
        SetupPhase::MultiplayerPcHostWait(p1_idx) => {
            multiplayer_pc_host_wait(cards, decks, keys, was_dirty, p1_idx)
        }
        SetupPhase::MultiplayerPcClientConnect(p1_idx) => {
            multiplayer_pc_client_connect(cards, decks, keys, was_dirty, p1_idx)
        }
        SetupPhase::MultiplayerPcSyncDeck(p1_idx, p2_idx, is_host) => {
            multiplayer_pc_sync_deck(cards, decks, was_dirty, p1_idx, p2_idx, is_host)
        }
        SetupPhase::MultiplayerPcLoading(p1_idx, p2_idx, is_host, deck_sync_bytes, seed) => {
            multiplayer_pc_loading(cards, decks, p1_idx, p2_idx, is_host, deck_sync_bytes, seed)
        }
    };
    new_step
}
