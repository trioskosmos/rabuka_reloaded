//! Bottom-screen baton picker.
//!
//! The engine already emits every legal play as its own `PlayMemberToStage`
//! action: one per occupied slot (single baton), two per pair (double baton:
//! each pair has two landing slots), plus ordinary/no-baton plays. The web UI
//! groups those actions by `available_areas` + `double_baton_pairs`; this
//! module does the same grouping from the actual actions and presents them on
//! the touch screen. No engine action or field is added.

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use rabuka_engine::game_setup::{self, Action, ActionParameters};
use rabuka_engine::game_state::GameState;
use rabuka_engine::player::Player;

use crate::ffi::*;
use crate::lang::{current_lang, tl};
use crate::net::route_authoritative_action;
use crate::ui::card_atlas::CardAtlas;
use crate::ui::colors::*;
use crate::ui::hint::render_hint_bar;
use crate::ui::text::{SCALE_BODY, SCALE_LARGE, SCALE_SMALL};
use crate::util::tl_area;

use crate::i18n::Lang;

const SCRIM: u32 = 0xE61A0E0A; // AABBGGRR: dark navy, mostly opaque
const AREA_NAMES: [&str; 3] = ["left", "center", "right"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Single,
    Double,
    Plain,
}

#[derive(Clone)]
struct Tile {
    action_index: usize,
    sources: Vec<usize>,
    placement: usize,
    cost: u8,
    label: String,
    disabled: bool,
    reason: Option<String>,
}

impl Tile {
    fn placeholder(placement: usize, reason: &str) -> Self {
        Self {
            action_index: usize::MAX,
            sources: Vec::new(),
            placement,
            cost: 0,
            label: tl("Not available").to_string(),
            disabled: true,
            reason: Some(reason.to_string()),
        }
    }
}

#[derive(Clone)]
pub struct BatonPicker {
    card_id: i16,
    card_name: String,
    singles: Vec<Tile>,
    doubles: Vec<Tile>,
    plain: Vec<Tile>,
    tab: Tab,
    cursor: usize,
    touch_latch: bool,
}

fn area_index(p: &ActionParameters) -> usize {
    if let Some(i) = p.stage_area_index {
        let i = i as usize;
        if i < 3 {
            return i;
        }
    }
    match p.stage_area.as_deref() {
        Some("left") => 0,
        Some("right") => 2,
        _ => 1,
    }
}

fn area_name(i: usize) -> &'static str {
    AREA_NAMES.get(i).copied().unwrap_or("center")
}

fn cost_label(cost: u8) -> String {
    if current_lang() == Lang::Japanese {
        format!("E{}", cost)
    } else {
        format!("E{}", cost)
    }
}

/// Stable C string pointers for atlas names. A queued card op keeps the
/// pointer until swap-buffers, so the backing CString must outlive this call.
fn atlas_ptr(name: &str) -> *const u8 {
    static CACHE: OnceLock<Mutex<HashMap<String, CString>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().unwrap_or_else(|e| e.into_inner());
    let c = map
        .entry(name.to_string())
        .or_insert_with(|| CString::new(name).unwrap_or_default());
    c.as_ptr() as *const u8
}

fn qbot(x: f32, y: f32, text: &str, color: u32, scale: f32) {
    unsafe {
        _3ds_bot_queue_text(
            x,
            y,
            color,
            scale,
            format!("{}\0", text).as_ptr(),
        );
    }
}

fn qtop(x: f32, y: f32, text: &str, color: u32, scale: f32) {
    unsafe {
        _3ds_top_queue_text(
            x,
            y,
            color,
            scale,
            format!("{}\0", text).as_ptr(),
        );
    }
}

impl BatonPicker {
    /// Build from the current action list. Returns None when this hand card
    /// has no play options the picker can represent.
    pub fn build(gs: &GameState, acts: &[Action], card_id: i16) -> Option<Self> {
        let mut card_name = String::new();
        let mut singles: Vec<Tile> = Vec::new();
        let mut doubles: Vec<Tile> = Vec::new();
        let mut plain: Vec<Tile> = Vec::new();
        let mut area_info: Option<Vec<(bool, u8, bool, Option<String>)>> = None;

        for (ai, act) in acts.iter().enumerate() {
            if act.action_type != game_setup::ActionType::PlayMemberToStage {
                continue;
            }
            let p = match act.parameters.as_ref() {
                Some(p) => p,
                None => continue,
            };
            if p.card_id != Some(card_id) || p.disabled.unwrap_or(false) {
                continue;
            }
            if card_name.is_empty() {
                card_name = p
                    .card_name
                    .clone()
                    .unwrap_or_else(|| act.display_desc(current_lang() == Lang::Japanese).to_string());
            }
            if area_info.is_none() {
                area_info = p.available_areas.as_ref().map(|areas| {
                    areas
                        .iter()
                        .map(|a| {
                            (
                                a.available,
                                a.cost,
                                a.is_baton_touch,
                                a.existing_member_name.as_ref().map(|n| n.to_string()),
                            )
                        })
                        .collect()
                });
            }
            let placement = area_index(p);
            let cost = p.final_cost.or(p.base_cost).unwrap_or(0);
            let tile = Tile {
                action_index: ai,
                sources: Vec::new(),
                placement,
                cost,
                label: tl_area(area_name(placement)).to_string(),
                disabled: false,
                reason: None,
            };
            match p.card_indices.as_ref().map(|v| v.len()) {
                Some(2) => {
                    let sources: Vec<usize> = p
                        .card_indices
                        .as_ref()
                        .map(|v| v.iter().take(2).map(|&x| x as usize).collect())
                        .unwrap_or_default();
                    doubles.push(Tile {
                        sources,
                        ..tile
                    });
                }
                _ if p.use_baton_touch == Some(true) => singles.push(tile),
                _ => plain.push(tile),
            }
        }

        if singles.is_empty() && doubles.is_empty() && plain.is_empty() {
            return None;
        }

        // Fill all three stage slots so the layout never jumps. Missing
        // singles carry a reason chip derived from engine area data.
        if !singles.is_empty() {
            for slot in 0..3 {
                if singles.iter().any(|t| t.placement == slot) {
                    continue;
                }
                let reason = match area_info.as_ref().and_then(|a| a.get(slot)) {
                    Some((true, _, false, _)) => tl("No Baton").to_string(),
                    Some((false, _, _, Some(_))) => "バトン不可".to_string(),
                    Some((false, cost, _, None)) if *cost > 0 => "E不足".to_string(),
                    _ => tl("Not available").to_string(),
                };
                singles.push(Tile::placeholder(slot, &reason));
            }
            singles.sort_by_key(|t| (t.placement, t.disabled));
        }

        // Pair-major order: three rows of up to three landings, matching the
        // web UI's double-baton grid. Missing landings show "--".
        if !doubles.is_empty() {
            doubles.sort_by_key(|t| {
                let mut pair = t.sources.clone();
                pair.sort_unstable();
                (pair, t.placement)
            });
            let mut padded: Vec<Tile> = Vec::new();
            let mut i = 0;
            while i < doubles.len() {
                let mut pair = doubles[i].sources.clone();
                pair.sort_unstable();
                let mut group: Vec<Option<Tile>> = vec![None, None, None];
                while i < doubles.len() {
                    let mut p = doubles[i].sources.clone();
                    p.sort_unstable();
                    if p != pair {
                        break;
                    }
                    let slot = doubles[i].placement.min(2);
                    group[slot] = Some(doubles[i].clone());
                    i += 1;
                }
                for (slot, tile) in group.into_iter().enumerate() {
                    padded.push(tile.unwrap_or_else(|| Tile::placeholder(slot, &tl("Not available"))));
                }
            }
            doubles = padded;
        }

        if !plain.is_empty() {
            plain.sort_by_key(|t| (t.cost, t.placement));
        }

        let tab = if !doubles.is_empty() {
            Tab::Double
        } else if !singles.is_empty() {
            Tab::Single
        } else {
            Tab::Plain
        };

        Some(Self {
            card_id,
            card_name,
            singles,
            doubles,
            plain,
            tab,
            cursor: 0,
            touch_latch: false,
        })
    }

    fn tiles(&self) -> &[Tile] {
        match self.tab {
            Tab::Single => &self.singles,
            Tab::Double => &self.doubles,
            Tab::Plain => &self.plain,
        }
    }

    fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.cursor = 0;
        }
    }

    fn tab_labels() -> [String; 3] {
        [tl("1 Member"), tl("2 Members"), tl("No Baton")]
    }

    fn tab_at(x: f32, y: f32) -> Option<Tab> {
        if !(40.0..62.0).contains(&y) {
            return None;
        }
        if (8.0..106.0).contains(&x) {
            Some(Tab::Single)
        } else if (108.0..210.0).contains(&x) {
            Some(Tab::Double)
        } else if (212.0..312.0).contains(&x) {
            Some(Tab::Plain)
        } else {
            None
        }
    }

    /// Hit-test one tile; index is in the current tab's flattened tile list.
    fn tile_at(&self, x: f32, y: f32) -> Option<usize> {
        let tiles = self.tiles();
        match self.tab {
            Tab::Single | Tab::Plain => {
                if !(74.0..142.0).contains(&y) {
                    return None;
                }
                (0..tiles.len().min(3)).find(|&i| {
                    let tx = 10.0 + i as f32 * 102.0;
                    (tx..tx + 96.0).contains(&x)
                })
            }
            Tab::Double => {
                if !(70.0..210.0).contains(&y) {
                    return None;
                }
                let row = ((y - 70.0) / 46.0) as usize;
                if row >= 3 {
                    return None;
                }
                (0..3).find(|&col| {
                    let tx = 112.0 + col as f32 * 68.0;
                    (tx..tx + 64.0).contains(&x)
                })
                .map(|col| row * 3 + col)
                .filter(|&i| i < tiles.len())
            }
        }
    }

    fn confirm_at(x: f32, y: f32) -> bool {
        (212.0..312.0).contains(&x) && (216.0..236.0).contains(&y)
    }

    fn summary(&self) -> String {
        let Some(tile) = self.tiles().get(self.cursor) else {
            return tl("Choose baton target").to_string();
        };
        if tile.disabled {
            return tile
                .reason
                .clone()
                .unwrap_or_else(|| tl("Not available").to_string());
        }
        let cost = cost_label(tile.cost);
        match self.tab {
            Tab::Double => {
                let src: Vec<&str> = tile
                    .sources
                    .iter()
                    .map(|&i| tl_area(area_name(i)))
                    .collect();
                format!("{} + {} -> {}  {}", src[0], src[1], tile.label, cost)
            }
            Tab::Single => format!("{} -> {}  {}", tl("1 Member"), tile.label, cost),
            Tab::Plain => format!("{} -> {}  {}", tl("No Baton"), tile.label, cost),
        }
    }
}

/// Build a picker when a hand card is tapped in the Main phase. Called from
/// play_step after input returns; `viewing_card` carries the tapped card id.
pub fn maybe_open(gs: &GameState, acts: &[Action], card_id: Option<i16>) -> Option<BatonPicker> {
    let cid = card_id?;
    BatonPicker::build(gs, acts, cid)
}

/// Picker key/touch input. Game actions are routed through the same net path
/// as every other 3DS action, so multiplayer stays in lockstep.
#[allow(clippy::too_many_arguments)]
pub fn handle_input(
    picker: &mut BatonPicker,
    gs: &mut GameState,
    acts: &[Action],
    keys: u32,
    is_multiplayer: bool,
    is_host: bool,
    waiting_for_opponent: &mut bool,
    pending_client_action: &mut Option<Vec<u8>>,
    next_action_seq: &mut u32,
    dirty: &mut bool,
    redraw: &mut bool,
) -> bool {
    let mut executed = false;
    if keys & 0x00000200 != 0 {
        picker.set_tab(Tab::Single);
        *redraw = true;
    }
    if keys & 0x00000100 != 0 {
        picker.set_tab(Tab::Double);
        *redraw = true;
    }
    let n = picker.tiles().len();
    if n > 0 {
        if keys & 0x00000040 != 0 {
            picker.cursor = picker.cursor.saturating_sub(3);
            *redraw = true;
        }
        if keys & 0x00000080 != 0 {
            picker.cursor = (picker.cursor + 3).min(n - 1);
            *redraw = true;
        }
        if keys & 0x00000020 != 0 {
            picker.cursor = picker.cursor.saturating_sub(1);
            *redraw = true;
        }
        if keys & 0x00000010 != 0 {
            picker.cursor = (picker.cursor + 1).min(n - 1);
            *redraw = true;
        }
    }

    let touching = unsafe { _3ds_touch_down() };
    if touching && !picker.touch_latch {
        let mut tx = 0u32;
        let mut ty = 0u32;
        unsafe { _3ds_touch_read(&mut tx, &mut ty) }
        let (x, y) = (tx as f32, ty as f32);
        if let Some(tab) = BatonPicker::tab_at(x, y) {
            picker.set_tab(tab);
            *redraw = true;
        } else if BatonPicker::confirm_at(x, y) {
            executed |= execute(picker, acts, gs, is_multiplayer, is_host,
                waiting_for_opponent, pending_client_action, next_action_seq, dirty, redraw);
        } else if let Some(i) = picker.tile_at(x, y) {
            picker.cursor = i;
            *redraw = true;
        }
    }
    picker.touch_latch = touching;

    if keys & 0x00000001 != 0 {
        executed |= execute(picker, acts, gs, is_multiplayer, is_host,
            waiting_for_opponent, pending_client_action, next_action_seq, dirty, redraw);
    }
    executed
}

#[allow(clippy::too_many_arguments)]
fn execute(
    picker: &mut BatonPicker,
    acts: &[Action],
    gs: &mut GameState,
    is_multiplayer: bool,
    is_host: bool,
    waiting_for_opponent: &mut bool,
    pending_client_action: &mut Option<Vec<u8>>,
    next_action_seq: &mut u32,
    dirty: &mut bool,
    _redraw: &mut bool,
) -> bool {
    let Some(tile) = picker.tiles().get(picker.cursor) else { return false };
    if tile.disabled || tile.action_index == usize::MAX {
        return false;
    }
    let action = acts[tile.action_index].clone();
    let _ = route_authoritative_action(
        gs,
        &action,
        is_multiplayer,
        is_host,
        waiting_for_opponent,
        pending_client_action,
        next_action_seq,
    );
    *dirty = true;
    true
}

/// Paint the touch sheet over the C-owned board.
pub fn render_sheet(gs: &GameState, ap: &Player, picker: &BatonPicker, atlas: &CardAtlas) {
    unsafe {
        _3ds_bot_clear();
        _3ds_bot_queue_set_overlay(1);
        _3ds_bot_queue_rect(0.0, 0.0, 320.0, 240.0, SCRIM);
        _3ds_bot_queue_rect(4.0, 6.0, 312.0, 228.0, COL_CARD_OPAQUE);
        _3ds_bot_queue_rect(4.0, 6.0, 312.0, 3.0, COL_GOLD);
    }
    qbot(10.0, 12.0, &tl("Baton Target"), COL_GOLD, SCALE_BODY);
    qbot(
        170.0,
        12.0,
        &format!("{}  E{}", picker.card_name, energy_count(ap)),
        COL_LIGHT,
        SCALE_SMALL,
    );

    let labels = BatonPicker::tab_labels();
    let tabs = [Tab::Single, Tab::Double, Tab::Plain];
    for (i, (tab, label)) in tabs.iter().zip(labels.iter()).enumerate() {
        let x = [8.0, 108.0, 212.0][i];
        let w = [98.0, 102.0, 100.0][i];
        let bg = if *tab == picker.tab {
            COL_HIGHLIGHT
        } else {
            COL_PANEL
        };
        unsafe {
            _3ds_bot_queue_rect(x, 40.0, w, 22.0, bg);
            _3ds_bot_queue_rect(x, 40.0, w, 1.0, COL_GOLD);
        }
        qbot(x + 6.0, 44.0, label, COL_LIGHT, SCALE_SMALL);
    }

    match picker.tab {
        Tab::Single | Tab::Plain => render_tiles(gs, ap, picker, atlas, 74.0, 96.0),
        Tab::Double => render_double_rows(gs, ap, picker, atlas),
    }

    // Footer: selected summary + confirm button.
    unsafe {
        _3ds_bot_queue_rect(6.0, 214.0, 200.0, 20.0, COL_PANEL);
        _3ds_bot_queue_rect(212.0, 216.0, 100.0, 20.0, COL_SEL);
        _3ds_bot_queue_rect(212.0, 216.0, 100.0, 2.0, COL_GOLD);
    }
    qbot(10.0, 218.0, &picker.summary(), COL_GOLD, SCALE_SMALL);
    qbot(236.0, 220.0, &tl("Confirm"), COL_LIGHT, SCALE_BODY);
}

fn energy_count(ap: &Player) -> usize {
    ap.energy_zone.active_count() as usize
}

fn render_tiles(
    gs: &GameState,
    ap: &Player,
    picker: &BatonPicker,
    atlas: &CardAtlas,
    y: f32,
    h: f32,
) {
    for (i, tile) in picker.tiles().iter().enumerate() {
        let x = 10.0 + i as f32 * 102.0;
        let selected = i == picker.cursor;
        unsafe {
            _3ds_bot_queue_rect(
                x,
                y,
                96.0,
                h,
                if selected { COL_HIGHLIGHT } else { COL_PANEL },
            );
            _3ds_bot_queue_rect(
                x,
                y,
                96.0,
                2.0,
                if selected { COL_GOLD } else { COL_MED },
            );
        }
        let cid = ap.stage.stage.get(tile.placement).copied().unwrap_or(-1);
        if !tile.disabled && cid != -1 {
            draw_thumb(gs, atlas, cid, x + 32.0, y + 8.0, 32.0, 44.0);
        }
        qbot(
            x + 6.0,
            y + 56.0,
            &tile.label,
            if tile.disabled { COL_MED } else { COL_LIGHT },
            SCALE_SMALL,
        );
        let cost = cost_label(tile.cost);
        qbot(
            x + 6.0,
            y + 72.0,
            if tile.disabled {
                tile.reason.as_deref().unwrap_or("--")
            } else {
                &cost
            },
            if tile.disabled { COL_MED } else { COL_GOLD },
            SCALE_SMALL,
        );
    }
}

fn render_double_rows(gs: &GameState, ap: &Player, picker: &BatonPicker, atlas: &CardAtlas) {
    for row in 0..3 {
        let y = 70.0 + row as f32 * 46.0;
        unsafe {
            _3ds_bot_queue_rect(4.0, y, 312.0, 42.0, COL_DIM);
        }
        let row_tiles = &picker.tiles()[row * 3..(row * 3 + 3).min(picker.tiles().len())];
        // Fewer than three stage members -> fewer pairs -> this row has no
        // tiles at all; indexing [0] panicked on the default Double tab.
        let Some(first) = row_tiles.first() else { continue };
        let sources: Vec<usize> = if first.disabled {
            Vec::new()
        } else {
            first.sources.clone()
        };
        if sources.len() == 2 {
            draw_thumb(gs, atlas, ap.stage.stage[sources[0]], 8.0, y + 2.0, 24.0, 32.0);
            draw_thumb(gs, atlas, ap.stage.stage[sources[1]], 38.0, y + 2.0, 24.0, 32.0);
        }
        let pair_label = if sources.len() == 2 {
            format!(
                "{}+{}",
                tl_area(area_name(sources[0])),
                tl_area(area_name(sources[1]))
            )
        } else {
            "--".to_string()
        };
        qbot(8.0, y + 34.0, &pair_label, COL_MED, SCALE_SMALL);
        let aqours = sources.len() == 2 && sources.iter().all(|&s| is_aqours(gs, ap, s));
        if aqours {
            qbot(8.0, y + 46.0, &tl("Aqours x2 bonus"), COL_GOLD, 0.45);
        }
        for (col, tile) in row_tiles.iter().enumerate() {
            let x = 112.0 + col as f32 * 68.0;
            let selected = picker.cursor == row * 3 + col;
            unsafe {
                _3ds_bot_queue_rect(
                    x,
                    y + 2.0,
                    64.0,
                    36.0,
                    if selected { COL_HIGHLIGHT } else { COL_PANEL },
                );
                _3ds_bot_queue_rect(
                    x,
                    y + 2.0,
                    64.0,
                    2.0,
                    if selected { COL_GOLD } else { COL_MED },
                );
            }
            qbot(
                x + 5.0,
                y + 7.0,
                &format!("-> {}", tile.label),
                if tile.disabled { COL_MED } else { COL_LIGHT },
                SCALE_SMALL,
            );
            let cost = cost_label(tile.cost);
            qbot(
                x + 5.0,
                y + 22.0,
                if tile.disabled {
                    tile.reason.as_deref().unwrap_or("--")
                } else {
                    &cost
                },
                if tile.disabled { COL_MED } else { COL_GOLD },
                SCALE_SMALL,
            );
        }
    }
}

fn is_aqours(gs: &GameState, ap: &Player, slot: usize) -> bool {
    let cid = ap.stage.stage.get(slot).copied().unwrap_or(-1);
    gs.card_database
        .get_card(cid)
        .map(|c| c.series.contains("Aqours"))
        .unwrap_or(false)
}

fn draw_thumb(gs: &GameState, atlas: &CardAtlas, cid: i16, x: f32, y: f32, w: f32, h: f32) {
    let Some(card_no) = gs.card_database.get_card(cid).map(|c| c.card_no.to_string()) else {
        return;
    };
    if let Some((an, idx)) = atlas.lookup(&card_no) {
        unsafe {
            _3ds_bot_queue_card(atlas_ptr(an), *idx as i32, x, y, w, h);
        }
    }
}

/// Top screen stays context-only: portrait, prompt and the chosen summary.
pub fn render_top_context(gs: &GameState, ap: &Player, picker: &BatonPicker, atlas: &CardAtlas) {
    unsafe {
        _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
        _3ds_top_queue_rect(0.0, 0.0, 400.0, 42.0, COL_PANEL);
        _3ds_top_queue_rect(0.0, 40.0, 400.0, 2.0, COL_GOLD);
    }
    qtop(8.0, 8.0, &tl("Baton Target"), COL_GOLD, SCALE_LARGE);
    qtop(
        8.0,
        26.0,
        &format!("{}  E{}", picker.card_name, energy_count(ap)),
        COL_LIGHT,
        SCALE_SMALL,
    );

    draw_thumb_top(gs, atlas, picker.card_id, 16.0, 56.0, 140.0, 154.0);

    unsafe {
        _3ds_top_queue_rect(170.0, 56.0, 222.0, 154.0, COL_PANEL);
        _3ds_top_queue_rect(170.0, 56.0, 222.0, 2.0, COL_GOLD);
    }
    qtop(180.0, 64.0, &tl("Choose baton target"), COL_LIGHT, SCALE_BODY);
    qtop(180.0, 92.0, &picker.summary(), COL_GOLD, SCALE_BODY);
    let ability = gs
        .card_database
        .get_card(picker.card_id)
        .map(|c| c.ability.lines().next().unwrap_or("").to_string())
        .unwrap_or_default();
    if !ability.is_empty() {
        qtop(180.0, 122.0, &ability, COL_MED, SCALE_SMALL);
    }
    qtop(
        180.0,
        170.0,
        &format!("L/R={}  A={}", tl("1 Member"), tl("Confirm")),
        COL_BLUE,
        SCALE_SMALL,
    );
    render_hint_bar("D-Pad=select  A=confirm  B/START=cancel");
}

fn draw_thumb_top(gs: &GameState, atlas: &CardAtlas, cid: i16, x: f32, y: f32, w: f32, h: f32) {
    let Some(card_no) = gs.card_database.get_card(cid).map(|c| c.card_no.to_string()) else {
        return;
    };
    if let Some((an, idx)) = atlas.lookup(&card_no) {
        unsafe {
            _3ds_top_queue_card(atlas_ptr(an), *idx as i32, x, y, w, h);
        }
    }
}
