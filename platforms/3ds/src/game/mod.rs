#![cfg(feature = "3ds")]
// Play state machine (Phase C): the Step::Play handler, moved from the former
// inline bin handler. PlayState replaces the old 32-field tuple.

pub(crate) mod anim;
mod baton;
mod action_list;
mod input;
mod overlays;
mod render;

use std::sync::Arc;

use rabuka_engine::card::Card;
use rabuka_engine::deck_parser::DeckList;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::{GameResult, GameState, Phase};
use rabuka_engine::player::Player;

use crate::dprintln;
use crate::ffi::*;
use crate::lang::tl;
use crate::net::mp_can_act;
use crate::steps::{Overlay, SetupPhase, Step};
use crate::ui::card_atlas::CardAtlas;
use crate::ui::colors::*;
use crate::ui::text::*;
use crate::util::heart_color_index;

/// Full gameplay state carried by `Step::Play`.
#[derive(Clone)]
pub struct PlayState {
    pub gs: GameState,
    pub cur: usize,
    pub acts_cache: Vec<game_setup::Action>,
    pub dirty: bool,
    pub redraw: bool,
    pub atlas: Arc<CardAtlas>,
    pub vs_ai: bool,
    pub ai_vs_ai: bool,
    pub detail_mode: bool,
    pub choice_subview: bool,
    pub choice_hint_detail: bool,
    pub text_page: usize,
    pub choice_grid_offset: usize,
    pub list_scroll: usize,
    pub detail_scroll_y: f32,
    pub hand_offset: usize,
    pub hand_offset_p2: usize,
    pub touch_tap_count: u32,
    pub viewing_card: Option<i16>,
    pub zone_viewer: Option<(String, Vec<i16>)>,
    pub zone_viewer_offset: usize,
    pub was_touching: bool,
    pub is_multiplayer: bool,
    pub is_host: bool,
    pub waiting_for_opponent: bool,
    pub overlay: Overlay,
    /// Active bottom-screen baton sheet (paired with Overlay::BatonPicker).
    pub baton_picker: Option<baton::BatonPicker>,
    pub pending_client_action: Option<Vec<u8>>,
    pub last_client_action_seq: u32,
    pub next_action_seq: u32,
    pub dbg_tx_bytes: u32,
    pub dbg_rx_bytes: u32,
    /// Deck-select data retained so the START menu / game-over screen can
    /// quit back to the mode-select menu without reloading from ROM.
    pub cards: Arc<Vec<Card>>,
    pub decks: Arc<Vec<DeckList>>,
}

fn compute_live_need(player: &Player, gs: &GameState) -> Vec<u32> {
    // Engine source of truth: effective need per live card via
    // stats_pipeline::effective_need_heart (set-then-additive per color).
    // Covers committed live-zone cards plus, during the live-set phase, the
    // currently selected hand cards (not in the live zone yet).
    let mut cids: Vec<i16> = Vec::new();
    for &cid in &player.live_card_zone.cards {
        if cid != -1 {
            cids.push(cid);
        }
    }
    if matches!(
        gs.current_phase,
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker
    ) && gs.active_player().id == player.id
    {
        for &hi in &gs.live_card_selected_indices {
            let hi = hi as usize;
            if hi < player.hand.cards.len() {
                let cid = player.hand.cards[hi];
                if cid != -1 {
                    cids.push(cid);
                }
            }
        }
    }
    let mut nh = vec![0u32; 8];
    for &cid in &cids {
        if let Some(card) = gs.card_database.get_card(cid) {
            let eff = rabuka_engine::core::stats_pipeline::effective_need_heart(
                card.need_heart.as_ref(),
                cid,
                &gs.mods.need_heart_modifiers,
            );
            if let Some(e) = eff {
                for (color, count) in &e.hearts {
                    if let Some(idx) = heart_color_index(color) {
                        nh[idx] += *count as u32;
                    }
                }
            }
        }
    }
    nh
}

/// Sum the stage total-heart counts (8 colors) for a player, taken from the
/// engine at the appropriate time: Stage::get_available_hearts funnels through
/// stats_pipeline::stage_hearts (printed base -> heart_copy -> color
/// multiplier collapse -> heart_override set -> additive modifiers).
/// Single source of truth — no local re-implementation.
fn compute_total_hearts(player: &Player, gs: &GameState) -> Vec<u32> {
    let owned = player.stage.get_available_hearts(
        &gs.card_database,
        &gs.mods.heart_override,
        &gs.mods.heart_modifiers,
        &gs.mods.heart_color_multiplier,
        &gs.mods.heart_copy,
    );
    let mut hearts = vec![0u32; 8];
    for (color, count) in &owned.hearts {
        if let Some(idx) = heart_color_index(color) {
            hearts[idx] += *count as u32;
        }
    }
    hearts
}

/// Hoisted player lookup (was an inner fn of play_step; shared by render.rs).
#[inline(always)]
fn pref<'a>(gs: &'a GameState, idx: usize) -> &'a Player {
    if idx == 0 {
        &gs.player1
    } else {
        &gs.player2
    }
}

/// Whether `cid` is a stage member that has member/energy cards stacked
/// beneath it on either player's stage.
pub(crate) fn has_under_cards(gs: &GameState, cid: i16) -> bool {
    (0..2).any(|pi| {
        let st = &pref(gs, pi).stage;
        (0..3).any(|slot| st.stage[slot] == cid && !st.under_cards[slot].is_empty())
    })
}

/// The under-cards (member/energy) stacked beneath the stage member `cid`,
/// plus which player's stage it was found on. `None` if `cid` isn't a stage
/// member or has nothing stacked beneath it.
pub(crate) fn under_cards_of(gs: &GameState, cid: i16) -> Option<(usize, Vec<i16>)> {
    (0..2).find_map(|pi| {
        let st = &pref(gs, pi).stage;
        (0..3).find_map(|slot| {
            if st.stage[slot] == cid && !st.under_cards[slot].is_empty() {
                Some((pi, st.under_cards[slot].to_vec()))
            } else {
                None
            }
        })
    })
}

#[allow(unused_assignments)] // display_pos snapshot may be recomputed by the render guard
pub fn play_step(p: PlayState, keys: u32) -> Step {
    let PlayState {
        mut gs,
        mut cur,
        mut acts_cache,
        mut dirty,
        mut redraw,
        ref atlas,
        ref vs_ai,
        ref ai_vs_ai,
        mut detail_mode,
        mut choice_subview,
        mut choice_hint_detail,
        mut text_page,
        mut choice_grid_offset,
        mut list_scroll,
        mut detail_scroll_y,
        mut hand_offset,
        mut hand_offset_p2,
        mut touch_tap_count,
        mut viewing_card,
        mut zone_viewer,
        mut zone_viewer_offset,
        mut was_touching,
        is_multiplayer,
        is_host,
        mut waiting_for_opponent,
        mut overlay,
        mut baton_picker,
        mut pending_client_action,
        mut last_client_action_seq,
        mut next_action_seq,
        mut dbg_tx_bytes,
        mut dbg_rx_bytes,
        cards,
        decks,
    } = p;
    // Web server pattern: use player_idx (0 or 1) for perspective.
    // No long-lived borrows on gs — look up inline.
    let my_player_idx: usize = if is_multiplayer {
        if is_host {
            0
        } else {
            1
        }
    } else {
        0
    };
    let _my_id: i32 = my_player_idx as i32;
    // General check: do the current choice actions have card images?
    // ChoiceOption actions with card_id → image grid. Otherwise → text fallback.
    // Image mode is the default for SelectCard prompts (board-highlight picker).
    let mut has_image_choice = gs.has_pending_choice()
        && matches!(
            gs.get_pending_choice(),
            Some(rabuka_engine::ability::types::Choice::SelectCard { .. })
        );
    let mut has_text_choice = gs.has_pending_choice()
        && acts_cache
            .iter()
            .any(|a| a.action_type == game_setup::ActionType::ChoiceOption);
    // Build display order from current acts_cache for navigation.
    // This will be rebuilt after acts_cache regeneration if dirty/redraw.
    let mut display_order: Vec<usize> = {
        let mut order: Vec<usize> = Vec::new();
        for (i, act) in acts_cache.iter().enumerate() {
            if act.action_type == game_setup::ActionType::Pass {
                order.push(i);
                break;
            }
        }
        for (i, act) in acts_cache.iter().enumerate() {
            if act.action_type == game_setup::ActionType::UseAbility {
                order.push(i);
            }
        }
        for (i, act) in acts_cache.iter().enumerate() {
            if act.action_type != game_setup::ActionType::Pass
                && act.action_type != game_setup::ActionType::UseAbility
            {
                order.push(i);
            }
        }
        order
    };
    let mut display_pos = display_order.iter().position(|&fi| fi == cur).unwrap_or(0);

    // Input handling (suppressed when overlay is active)
    let mut quit_to_menu = false;
    overlays::overlay_input(
        &mut overlay,
        &gs,
        keys,
        is_host,
        &mut redraw,
        &mut quit_to_menu,
    );
    let out = input::handle_input(
        &mut gs,
        &mut acts_cache,
        keys,
        &display_order,
        cur,
        detail_mode,
        choice_subview,
        choice_hint_detail,
        text_page,
        choice_grid_offset,
        detail_scroll_y,
        hand_offset,
        hand_offset_p2,
        touch_tap_count,
        viewing_card,
        zone_viewer,
        zone_viewer_offset,
        was_touching,
        waiting_for_opponent,
        overlay,
        pending_client_action,
        last_client_action_seq,
        next_action_seq,
        dbg_tx_bytes,
        dbg_rx_bytes,
        dirty,
        redraw,
        display_pos,
        has_image_choice,
        is_multiplayer,
        is_host,
        vs_ai,
        ai_vs_ai,
        my_player_idx,
        quit_to_menu,
    );
    if out.quit_to_menu {
        return Step::Setup(cards, decks.clone(), SetupPhase::PickMode(0), true);
    }
    cur = out.cur;
    detail_mode = out.detail_mode;
    choice_subview = out.choice_subview;
    choice_hint_detail = out.choice_hint_detail;
    text_page = out.text_page;
    choice_grid_offset = out.choice_grid_offset;
    detail_scroll_y = out.detail_scroll_y;
    hand_offset = out.hand_offset;
    hand_offset_p2 = out.hand_offset_p2;
    touch_tap_count = out.touch_tap_count;
    viewing_card = out.viewing_card;
    zone_viewer = out.zone_viewer;
    zone_viewer_offset = out.zone_viewer_offset;
    was_touching = out.was_touching;
    waiting_for_opponent = out.waiting_for_opponent;
    overlay = out.overlay;
    pending_client_action = out.pending_client_action;
    last_client_action_seq = out.last_client_action_seq;
    next_action_seq = out.next_action_seq;
    dbg_tx_bytes = out.dbg_tx_bytes;
    dbg_rx_bytes = out.dbg_rx_bytes;
    dirty = out.dirty;
    redraw = out.redraw;
    // Bottom-screen baton picker. Overlay::BatonPicker is an input gate:
    // handle_input has already skipped its normal keys/touch this frame.
    let mut picker_just_opened = false;
    if overlay == Overlay::BatonPicker {
        if baton_picker.is_none() {
            baton_picker = baton::maybe_open(&gs, &acts_cache, viewing_card);
            picker_just_opened = baton_picker.is_some();
            if baton_picker.is_none() {
                overlay = Overlay::None;
            }
        }
        if let (Some(pk), false) = (baton_picker.as_mut(), picker_just_opened) {
            let executed = baton::handle_input(
                pk,
                &mut gs,
                &acts_cache,
                keys,
                is_multiplayer,
                is_host,
                &mut waiting_for_opponent,
                &mut pending_client_action,
                &mut next_action_seq,
                &mut dirty,
                &mut redraw,
            );
            if executed {
                overlay = Overlay::None;
            }
        }
    }
    if overlay != Overlay::BatonPicker && baton_picker.is_some() {
        baton_picker = None;
        unsafe {
            _3ds_bot_queue_set_overlay(0);
        }
        redraw = true;
    }

    // display_pos is only meaningful when the render guard below doesn't
    // recompute it from the freshly rebuilt display_order.
    if !(dirty || redraw) {
        display_pos = out.display_pos;
    }

    if dirty || redraw {
        if dirty {
            acts_cache = game_setup::generate_possible_actions(&gs);
            choice_grid_offset = 0;
            list_scroll = 0;
        }

        // Rebuild display order from freshly generated acts_cache.
        display_order = {
            let mut order: Vec<usize> = Vec::new();
            for (i, act) in acts_cache.iter().enumerate() {
                if act.action_type == game_setup::ActionType::Pass {
                    order.push(i);
                    break;
                }
            }
            for (i, act) in acts_cache.iter().enumerate() {
                if act.action_type == game_setup::ActionType::UseAbility {
                    order.push(i);
                }
            }
            for (i, act) in acts_cache.iter().enumerate() {
                if act.action_type != game_setup::ActionType::Pass
                    && act.action_type != game_setup::ActionType::UseAbility
                {
                    order.push(i);
                }
            }
            order
        };
        // When viewing a specific card, filter to actions linked to that card
        if let Some(vcid) = viewing_card {
            display_order.retain(|&fi| {
                acts_cache[fi].parameters.as_ref().and_then(|p| p.card_id) == Some(vcid)
            });
            if !display_order.contains(&cur) {
                cur = display_order.first().copied().unwrap_or(0);
            }
        }
        display_pos = display_order.iter().position(|&fi| fi == cur).unwrap_or(0);

        // Recompute the choice-mode flags off the freshly regenerated
        // acts_cache + pending choice. The flags computed earlier in the frame
        // reflect the pre-input state; after a choice is confirmed the pending
        // choice (and thus the mode) changes, so render must use the new values
        // on the very same frame instead of leaving a stale mode on screen until
        // the player presses a key to force a redraw.
        has_image_choice = gs.has_pending_choice()
            && matches!(
                gs.get_pending_choice(),
                Some(rabuka_engine::ability::types::Choice::SelectCard { .. })
            );
        has_text_choice = gs.has_pending_choice()
            && acts_cache
                .iter()
                .any(|a| a.action_type == game_setup::ActionType::ChoiceOption);

        // Debug: dump acts_cache when there's a pending choice
        if dirty && gs.has_pending_choice() {
            dprintln!(
                "[CHOICE] acts_cache={} display_order={} choice_img={}",
                acts_cache.len(),
                display_order.len(),
                has_image_choice
            );
            for (i, act) in acts_cache.iter().enumerate() {
                let cid = act
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_id)
                    .unwrap_or(-1);
                let cn = act
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_no.clone())
                    .unwrap_or_default();
                dprintln!("  [{}] {:?} cid={} cn={}", i, act.action_type, cid, cn);
            }
        }

        let ap = gs.active_player();

        // Helper closures (shared by both modes)
        let _card_no = |cid: i16| -> Option<String> {
            gs.card_database
                .get_card(cid)
                .map(|c| c.card_no.to_string())
        };
        let is_tapped = |cid: i16| -> bool {
            gs.mods.orientation_modifiers.get(&cid).map(|o| o.as_str()) == Some("wait")
        };
        let set_slot = |slot_fn: unsafe extern "C" fn(i32, bool, *const u8, i32, bool, bool),
                        slot_i: i32,
                        cid: i16,
                        landscape: bool,
                        tapped: bool|
         -> Option<String> {
            if cid == -1 {
                unsafe {
                    slot_fn(slot_i, false, std::ptr::null(), 0, false, false);
                }
                return None;
            }
            let cn = gs
                .card_database
                .get_card(cid)
                .map(|c| c.card_no.to_string());
            if let Some(ref no) = cn {
                if let Some((ref atl, idx)) = atlas.lookup(no) {
                    let c_str = std::ffi::CString::new(atl.as_bytes()).unwrap_or_default();
                    unsafe {
                        slot_fn(
                            slot_i,
                            true,
                            c_str.as_ptr() as *const u8,
                            *idx as i32,
                            landscape,
                            tapped,
                        );
                    }
                    return Some(no.clone());
                }
            }
            unsafe {
                slot_fn(slot_i, false, std::ptr::null(), 0, false, false);
            }
            cn
        };
        macro_rules! fill_player_board {
            ($pb:expr,
                         $stage_fn:ident, $live_fn:ident,
                         $energy_fn:ident, $ecount_fn:ident,
                         $hand_fn:ident, $hcount_fn:ident,
                         $util_fn:ident,
                         $hoff:expr) => {{
                let pb = $pb;
                let st = &pb.stage.stage;
                for i in 0..3 {
                    let cid = st[i];
                    let tapped = if cid != -1 { is_tapped(cid) } else { false };
                    set_slot($stage_fn, i as i32, cid, false, tapped);
                }
                let lc = &pb.live_card_zone.cards;
                // Live set cards are face-down (card back) until the live
                // performance phase. You can see a card is there, not which.
                let live_hidden = !matches!(
                    gs.current_phase,
                    Phase::FirstAttackerPerformance
                        | Phase::SecondAttackerPerformance
                        | Phase::LiveVictoryDetermination
                );
                for i in 0..3.min(lc.len()) {
                    let cid = lc[i];
                    if cid == -1 {
                        unsafe {
                            $live_fn(i as i32, false, std::ptr::null(), 0, false, false);
                        }
                        continue;
                    }
                    if live_hidden {
                        // Show the card back so presence is visible but not identity.
                        // Pass tapped=true so the C renderer rotates it 90° to fill
                        // the landscape live slot.
                        let back =
                            std::ffi::CString::new("icon_lltcg-back.png.t3x").unwrap_or_default();
                        unsafe {
                            $live_fn(i as i32, true, back.as_ptr() as *const u8, 0, true, true);
                        }
                    } else {
                        let tapped = if cid != -1 { is_tapped(cid) } else { false };
                        set_slot($live_fn, i as i32, cid, true, tapped);
                    }
                }
                for i in lc.len()..3 {
                    unsafe {
                        $live_fn(i as i32, false, std::ptr::null(), 0, false, false);
                    }
                }
                let ec = &pb.energy_zone.cards;
                let ecount = ec.len().min(30);
                let e_active = pb.energy_zone.active_count();
                unsafe {
                    $ecount_fn(ecount as i32);
                }
                for (i, cid) in ec.iter().enumerate().take(30) {
                    // Energy cards: tapped if position >= active_count (front = active)
                    let tapped = i >= e_active as usize;
                    set_slot($energy_fn, i as i32, *cid, false, tapped);
                }
                let hc = &pb.hand.cards;
                let vis = visible_hand_slots();
                unsafe {
                    $hcount_fn(vis as i32);
                    _3ds_board_set_hand_scroll_info(vis as i32, $hoff as i32, hc.len() as i32);
                }
                for i in 0..vis {
                    let idx = $hoff + i;
                    if idx < hc.len() {
                        set_slot($hand_fn, i as i32, hc[idx], false, false);
                    } else {
                        unsafe {
                            $hand_fn(i as i32, false, std::ptr::null(), 0, false, false);
                        }
                    }
                }
                unsafe {
                    $util_fn(
                        pb.main_deck.cards.len() as i32,
                        pb.energy_deck.cards.len() as i32,
                        pb.waitroom.cards.len() as i32,
                        pb.success_live_card_zone.cards.len() as i32,
                    );
                }
            }};
        }
        fill_player_board!(
            pref(&gs, my_player_idx),
            _3ds_board_set_stage,
            _3ds_board_set_live,
            _3ds_board_set_energy,
            _3ds_board_set_energy_count,
            _3ds_board_set_hand,
            _3ds_board_set_hand_count,
            _3ds_board_set_utility,
            hand_offset
        );
        if is_multiplayer {
            // Hide opponent's hand in multiplayer
            unsafe {
                _3ds_board_set_opp_hand_count(0);
                for i in 0..visible_hand_slots() as i32 {
                    _3ds_board_set_opp_hand(i, false, std::ptr::null(), 0, false, false);
                }
            }
            // Show opponent stage/live/energy normally
            fill_player_board!(
                pref(&gs, 1 - my_player_idx),
                _3ds_board_set_opp_stage,
                _3ds_board_set_opp_live,
                _3ds_board_set_opp_energy,
                _3ds_board_set_opp_energy_count,
                _3ds_board_set_opp_hand,
                _3ds_board_set_opp_hand_count,
                _3ds_board_set_opp_utility,
                hand_offset_p2
            );
            // Re-clear opp hand after fill
            unsafe {
                _3ds_board_set_opp_hand_count(0);
            }
        } else {
            fill_player_board!(
                pref(&gs, 1 - my_player_idx),
                _3ds_board_set_opp_stage,
                _3ds_board_set_opp_live,
                _3ds_board_set_opp_energy,
                _3ds_board_set_opp_energy_count,
                _3ds_board_set_opp_hand,
                _3ds_board_set_opp_hand_count,
                _3ds_board_set_opp_utility,
                hand_offset_p2
            );
            // Hide AI opponent's hand — shouldn't be visible to player
            unsafe {
                _3ds_board_set_opp_hand_count(0);
            }
            // Hide opponent's live cards until they perform
            if !gs.opponent_has_performed(my_player_idx) {
                unsafe {
                    for i in 0..3i32 {
                        _3ds_board_set_opp_live(i, false, std::ptr::null(), 0, false, false);
                    }
                }
            }
        }

        // Set per-card live stats on the C board
        {
            let set_live_stats = |player: &Player, gs: &GameState, is_opp: bool| {
                for (i, &cid) in player.live_card_zone.cards.iter().enumerate().take(3) {
                    if cid == -1 || cid == 0 {
                        continue;
                    }
                    if let Some(card) = gs.card_database.get_card(cid) {
                        let stats = compute_card_stats(card, cid, gs);
                        // Opponent: hide score and need hearts
                        let stat_line = if is_opp {
                            String::new()
                        } else {
                            card_stat_line(
                                stats.total_blade,
                                &stats.heart_str,
                                stats.score,
                                stats.cost.into(),
                                stats.is_tapped,
                                card.card_type.as_card_str(),
                                &stats.need_heart_str,
                            )
                        };
                        let c_line =
                            std::ffi::CString::new(stat_line.as_bytes()).unwrap_or_default();
                        unsafe {
                            if is_opp {
                                _3ds_board_set_opp_live_stats(
                                    i as i32,
                                    stats.score,
                                    c_line.as_ptr() as *const u8,
                                );
                            } else {
                                _3ds_board_set_live_stats(
                                    i as i32,
                                    stats.score,
                                    c_line.as_ptr() as *const u8,
                                );
                            }
                        }
                    }
                }
            };
            set_live_stats(pref(&gs, my_player_idx), &gs, false);
            set_live_stats(pref(&gs, 1 - my_player_idx), &gs, true);
        }

        // Compute and set need hearts text for bottom screen live zone.
        // Slot 0 = perspective (own) section, slot 1 = opponent section —
        // the C board draws each slot in its own section.
        {
            // Own need hearts — always shown (updates live during live-set
            // selection via compute_live_need).
            let mine_nh = compute_live_need(pref(&gs, my_player_idx), &gs);
            unsafe {
                _3ds_set_need_hearts(
                    0, mine_nh[0], mine_nh[1], mine_nh[2], mine_nh[3], mine_nh[4], mine_nh[5],
                    mine_nh[6], mine_nh[7],
                );
            }
            // Opponent need hearts — hidden until performed
            if gs.opponent_has_performed(my_player_idx) {
                let opp_nh = compute_live_need(pref(&gs, 1 - my_player_idx), &gs);
                unsafe {
                    _3ds_set_need_hearts(
                        1, opp_nh[0], opp_nh[1], opp_nh[2], opp_nh[3], opp_nh[4], opp_nh[5],
                        opp_nh[6], opp_nh[7],
                    );
                }
            } else {
                unsafe {
                    _3ds_set_need_hearts(1, 0, 0, 0, 0, 0, 0, 0, 0);
                }
            }
        }

        let (new_text_page, new_list_scroll) = render::render_board(
            &gs,
            ap,
            cur,
            &acts_cache,
            &display_order,
            display_pos,
            detail_mode,
            choice_subview,
            choice_hint_detail,
            text_page,
            choice_grid_offset,
            list_scroll,
            detail_scroll_y,
            viewing_card,
            &zone_viewer,
            zone_viewer_offset,
            my_player_idx,
            has_image_choice,
            has_text_choice,
            is_multiplayer,
            is_host,
            vs_ai,
            ai_vs_ai,
            atlas,
        );
        text_page = new_text_page;
        list_scroll = new_list_scroll;

        // Baton sheet paints last: top becomes context-only, bottom overlays
        // the C-owned board through the OP_CARD-enabled bottom queue.
        if let (Some(pk), Some(cur_player)) = (baton_picker.as_ref(), Some(ap)) {
            baton::render_top_context(&gs, cur_player, pk, atlas);
            baton::render_sheet(&gs, cur_player, pk, atlas);
        } else {
            unsafe {
                _3ds_bot_queue_set_overlay(0);
            }
        }

        // Multiplayer debug overlay (last thing drawn, never cleared)
        if zone_viewer.is_none() && is_multiplayer {
            let my_id = if is_host { 0 } else { 1 };
            let can_act = mp_can_act(&gs, my_id);
            unsafe {
                _3ds_top_queue_text(
                    4.0,
                    203.0,
                    0xFFFFFF00,
                    SCALE_BODY,
                    format!(
                        "MP|tx={} rx={} ap={} my={} can={} wait={} phase={} acts={}\0",
                        dbg_tx_bytes,
                        dbg_rx_bytes,
                        gs.active_player().id.as_str(),
                        if is_host { "HST" } else { "CLT" },
                        if can_act { "Y" } else { "N" },
                        if waiting_for_opponent { "W" } else { "A" },
                        gs.current_phase,
                        acts_cache.len(),
                    )
                    .as_ptr(),
                );
            }
        }

        // ===== OVERLAY SYSTEM (START menu, game log, perf stats, revealed cards) =====
        if zone_viewer.is_none() {
            overlays::render_overlay(&gs, overlay, is_host, atlas);
        }

        // Game over: full-screen winner panel drawn LAST so nothing else
        // (board render clears the queue first, overlays paint over it)
        // can wipe or cover it.
        if gs.game_result != GameResult::Ongoing {
            let winner = match gs.game_result {
                GameResult::FirstAttackerWins => {
                    if gs.player1.is_first_attacker {
                        "P1"
                    } else {
                        "P2"
                    }
                }
                GameResult::SecondAttackerWins => {
                    if gs.player1.is_first_attacker {
                        "P2"
                    } else {
                        "P1"
                    }
                }
                _ => "Draw",
            };
            unsafe {
                _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
                let wins_text = tl("Score");
                _3ds_top_queue_text(
                    4.0,
                    100.0,
                    COL_GOLD,
                    1.2f32,
                    format!("{} wins!\0", winner).as_ptr(),
                );
                _3ds_top_queue_text(
                    4.0,
                    140.0,
                    COL_LIGHT,
                    SCALE_BODY,
                    format!(
                        "{}: {} vs {}\0",
                        wins_text,
                        gs.player1.success_live_card_zone.cards.len(),
                        gs.player2.success_live_card_zone.cards.len()
                    )
                    .as_ptr(),
                );
                _3ds_top_queue_text(
                    4.0,
                    170.0,
                    COL_MED,
                    SCALE_SMALL,
                    format!("{}\0", tl("Press A/B/START for menu")).as_ptr(),
                );
            }
        }

        dirty = false;
        redraw = false;
    }
    Step::Play(PlayState {
        gs,
        cur,
        acts_cache,
        dirty,
        redraw,
        atlas: atlas.clone(),
        vs_ai: *vs_ai,
        ai_vs_ai: *ai_vs_ai,
        detail_mode,
        choice_subview,
        choice_hint_detail,
        text_page,
        choice_grid_offset,
        list_scroll,
        detail_scroll_y,
        hand_offset,
        hand_offset_p2,
        touch_tap_count,
        viewing_card,
        zone_viewer,
        zone_viewer_offset,
        was_touching,
        is_multiplayer,
        is_host,
        waiting_for_opponent,
        overlay,
        baton_picker,
        pending_client_action,
        last_client_action_seq,
        next_action_seq,
        dbg_tx_bytes,
        dbg_rx_bytes,
        cards,
        decks,
    })
}

/// Locate a card's zone slot (zone, index, is-opponent) for board rendering.
fn find_card_zone_slot(gs: &GameState, cid: i16, my_player_idx: usize) -> Option<(i32, i32, bool)> {
    for (pi, p) in [&gs.player1, &gs.player2].iter().enumerate() {
        let opp = pi != my_player_idx;
        if let Some(idx) = p.stage.stage.iter().position(|&id| id == cid) {
            return Some((1, idx as i32, opp));
        }
        if let Some(idx) = p.hand.cards.iter().position(|&id| id == cid) {
            return Some((3, idx as i32, opp));
        }
        if let Some(idx) = p
            .success_live_card_zone
            .cards
            .iter()
            .position(|&id| id == cid)
        {
            return Some((0, idx as i32, opp));
        }
        if let Some(idx) = p.energy_zone.cards.iter().position(|&id| id == cid) {
            return Some((2, idx as i32, opp));
        }
    }
    None
}

fn visible_hand_slots() -> usize {
    let hand_h = unsafe { _3ds_board_get_zone_h(3) as f32 };
    let card_h = (hand_h - 4.0).max(1.0);
    let hsw = card_h * 0.711;
    let stride = hsw + 1.0;
    let count = ((316.0 - hsw) / stride) as usize + 1;
    count.max(1).min(15)
}
