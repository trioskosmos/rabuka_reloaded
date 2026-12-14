//! Bottom-screen graphical board for the DS port.
//!
//! Mirrors the 3DS placement: the board lives on the bottom (sub/touch)
//! screen, gameplay header/action text on the top (main) screen console.
//! Setup/main menus are the exception — like 3DS `setup.rs`, their choice
//! lists live on this bottom layer (see `setup_line` + `ui.rs`
//! setup_phase routing). Two layers on the sub engine, like the GBA board:
//!
//! - Card fronts as OBJ sprites (8bpp, VRAM_D): real card art — 32x48
//!   stage fronts baked by `tools/bake_ds_card_art.py` into NitroFS,
//!   loaded into fixed sprite slots by `fronts::FrontsCache` (shared
//!   master palette, zlib like GBA). Sprites sit BELOW the text layer.
//! - Text layer (4bpp console font tiles in VRAM_C, BG1, on top):
//!   labels, frames, fills. Solid tiles are palette-bank tints; glyph
//!   tiles tint per bank. Bank indices MUST stay in sync with
//!   `nds_shim.c`.
//!
//! Geometry mirrors the GBA board (itself the 3DS board adapted to a
//! tile screen): stage fronts 4x6 tiles pitch 5, live/success minis
//! (4-wide cells) in the right info column at x=16, hand fronts pitch
//! 3. All zone data comes from the shared
//! `rabuka_nitro_shared::board_snapshot`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rabuka_engine::card::CardType;
use rabuka_engine::game::platform_ui::card_stat_text;
use rabuka_engine::game_state::GameState;
use rabuka_nitro_shared::{snapshot_paged, NitroSlot};

use crate::ffi;
use crate::fronts::FrontsCache;

// Palette banks on the board text layer (nds_shim.c tints[], SUB palette).
const BANK_WHITE: i32 = 0;
const BANK_GRAY: i32 = 8;
const BANK_GOLD: i32 = 9;
const BANK_CYAN: i32 = 10;
const BANK_PINK: i32 = 11;
const BANK_NAVY: i32 = 12;
const BANK_PANEL: i32 = 13;
const BANK_GREEN: i32 = 14;
const BANK_RED: i32 = 15;
/// Sprite kinds for `nds_sprite_set` (see nds_shim.c slots).
const SPR_STAGE: i32 = 0;
const SPR_LIVE: i32 = 1;
const SPR_HAND: i32 = 2;
/// Main-engine top-screen preview sprite (see nds_shim.c kind 3).
const SPR_TOP: i32 = 3;

/// First VRAM_C char tile holding baked Japanese glyphs (must match
/// `nds_board_upload_jp` in nds_shim.c). Console font + solid tile
/// occupy tiles below this.
const JP_TILE_BASE: i32 = 128;

/// First tile holding baked texticon glyphs (hearts etc., see
/// `texticons_gen`): right after the JP glyphs in the same slot.
/// Both consoles (board SUB + top MAIN) use this base.
pub(crate) const ICON_TILE_BASE: i32 =
    JP_TILE_BASE + crate::jp_font_gen::JP_GLYPHS.len() as i32;

/// Baked Japanese glyph index for `ch` (table is codepoint-sorted),
/// or None for ASCII / glyphs missing from the bake.
pub(crate) fn jp_tile_index(ch: char) -> Option<u32> {
    crate::jp_font_gen::JP_GLYPHS
        .binary_search_by(|(c, _)| c.cmp(&ch))
        .ok()
        .map(|i| crate::jp_font_gen::JP_GLYPHS[i].1)
}

const COLS: i32 = 32;

/// Stage front footprint: 4x6 tiles (32x48 px art), pitch 5 (1-tile
/// gaps), x = 1,6,11 — tight enough that the info column can start
/// at 16 with only col 15 as a gap.
const STAGE_X: [i32; 3] = [1, 6, 11];
const STAGE_W: i32 = 4;
const STAGE_H: i32 = 6; // tiles

/// Live/success info column: 4-wide cells at x, x+4, x+8 (ends x+12).
/// The mini art is 3 tiles wide inside its 32px (4-tile) sprite; the
/// 4th sprite column is transparent, so pitch 4 costs no overpaint.
const LIVE_X: i32 = 16;
const LIVE_PITCH: i32 = 4;

/// One animated board sprite (3DS `anim.rs` movement tweens, DS
/// edition): pixel position eases toward the slot target at a fixed
/// step per vblank tick (`tick_anim`, driven from `DsUi::wait_vblank`).
/// When a slot's card changes, the sprite starts from wherever that
/// card was last drawn (e.g. hand -> stage on deploy).
struct AnimSprite {
    kind: i32,
    idx: usize,
    card: String,
    cur_x: i32,
    cur_y: i32,
    tgt_x: i32,
    tgt_y: i32,
    flip: bool,
    /// Affine code for the shim: -1 none, 0 = +90deg, 1 = -90deg
    /// (stage waited cards only).
    rot: i32,
    active: bool,
}

pub struct BoardRenderer {
    font_off: i32,
    solid: i32,
    fronts: FrontsCache,
    anims: Vec<AnimSprite>,
    /// Visible slot rects (tile x,y,w,h + card_no) from the last
    /// `draw`, for touchscreen tap routing in `ui.rs` (tap a card =
    /// jump to its action row). Cleared with the board.
    tap_slots: Vec<(i32, i32, i32, i32, String)>,
    /// Our stage-area rects (tile x,y,w,h + zone 1/2/3) from the last
    /// `draw`, recorded occupied or not, for two-tap zone deployment
    /// (tap a hand card, then tap the area to play it into).
    zone_slots: Vec<(i32, i32, i32, i32, u8)>,
    /// Hand window offset of the last `draw` (snapshot), so a tap on
    /// a visible hand slot maps back to its zone index.
    hand_offset: usize,
    /// Active hand size at the last `draw` (manual paging math).
    hand_total: usize,
    /// Current UI language (set by `draw`); drives `{{icon|label}}`
    /// token rendering in `text` (JP labels skipped in EN mode).
    lang: rabuka_engine::game::platform_ui::Lang,
}

impl BoardRenderer {
    pub fn new(argv0: &str) -> Self {
        // Upload baked Japanese glyph tiles into the board font slot.
        unsafe {
            ffi::nds_board_upload_jp(
                crate::jp_font_gen::JP_TILES.0.as_ptr(),
                crate::jp_font_gen::JP_GLYPHS.len() as i32,
            );
            ffi::nds_board_upload_icons(
                crate::texticons_gen::ICON_TILES.0.as_ptr(),
                (crate::texticons_gen::ICON_TILES.0.len() / 32) as i32,
                ICON_TILE_BASE,
            );
        }
        BoardRenderer {
            font_off: unsafe { ffi::nds_board_font_offset() },
            solid: unsafe { ffi::nds_board_solid_tile() },
            fronts: FrontsCache::new(argv0),
            anims: Vec::new(),
            tap_slots: Vec::new(),
            zone_slots: Vec::new(),
            hand_offset: 0,
            hand_total: 0,
            lang: rabuka_engine::game::platform_ui::Lang::Japanese,
        }
    }

    pub fn set_lang(&mut self, lang: rabuka_engine::game::platform_ui::Lang) {
        self.lang = lang;
    }

    fn cell(&self, x: i32, y: i32, tile: i32, pal: i32) {
        unsafe { ffi::nds_board_cell(x, y, tile, pal) }
    }

    fn sprite(&self, kind: i32, idx: usize, x: i32, y: i32, flip: bool, hide: bool) {
        self.sprite_px(kind, idx, x * 8, y * 8, flip, hide);
    }

    fn sprite_px(&self, kind: i32, idx: usize, px: i32, py: i32, flip: bool, hide: bool) {
        unsafe {
            ffi::nds_sprite_set(
                kind,
                idx as i32,
                px,
                py,
                flip as i32,
                flip as i32,
                hide as i32,
                -1,
            )
        }
    }

    fn hide_sprite(&self, kind: i32, idx: usize) {
        self.sprite(kind, idx, 0, 0, false, true);
    }

    /// Place a board-zone sprite showing `card_no` at pixel (px, py),
    /// registering its animation target. Same card in the slot keeps
    /// its current (possibly mid-tween) position; a new card starts
    /// from wherever that card was last drawn, else at the target.
    fn sprite_card_px(&mut self, kind: i32, idx: usize, px: i32, py: i32, flip: bool, card_no: &str, rot: i32) {
        let found = self.anims.iter().position(|a| a.kind == kind && a.idx == idx);
        match found {
            Some(i) if self.anims[i].card == card_no => {
                let a = &mut self.anims[i];
                a.tgt_x = px;
                a.tgt_y = py;
                a.flip = flip;
                a.rot = rot;
                a.active = true;
            }
            Some(i) => {
                let from = self
                    .anims
                    .iter()
                    .find(|o| o.card == card_no && (o.kind != kind || o.idx != idx))
                    .map(|o| (o.cur_x, o.cur_y));
                let a = &mut self.anims[i];
                a.card = String::from(card_no);
                let (fx, fy) = from.unwrap_or((px, py));
                a.cur_x = fx;
                a.cur_y = fy;
                a.tgt_x = px;
                a.tgt_y = py;
                a.flip = flip;
                a.rot = rot;
                a.active = true;
            }
            None => {
                self.anims.push(AnimSprite {
                    kind,
                    idx,
                    card: String::from(card_no),
                    cur_x: px,
                    cur_y: py,
                    tgt_x: px,
                    tgt_y: py,
                    flip,
                    rot,
                    active: true,
                });
            }
        }
        let i = self.anims.iter().position(|a| a.kind == kind && a.idx == idx).unwrap();
        let a = &self.anims[i];
        unsafe {
            ffi::nds_sprite_set(kind, idx as i32, a.cur_x, a.cur_y, flip as i32, flip as i32, 0, a.rot);
        }
    }

    /// Advance all active sprite tweens one step (called per vblank
    /// from `DsUi::wait_vblank`). Finished tweens stay parked at
    /// their target until the next placement.
    pub fn tick_anim(&mut self) {
        for a in &mut self.anims {
            if !a.active {
                continue;
            }
            let dx = a.tgt_x - a.cur_x;
            let dy = a.tgt_y - a.cur_y;
            if dx == 0 && dy == 0 {
                continue;
            }
            a.cur_x += dx.clamp(-4, 4);
            a.cur_y += dy.clamp(-4, 4);
            unsafe {
                ffi::nds_sprite_set(
                    a.kind,
                    a.idx as i32,
                    a.cur_x,
                    a.cur_y,
                    a.flip as i32,
                    a.flip as i32,
                    0,
                    a.rot,
                );
            }
        }
    }

    fn note_tap(&mut self, x: i32, y: i32, w: i32, h: i32, card_no: &str) {
        self.tap_slots.push((x, y, w, h, String::from(card_no)));
    }

    /// Hand window offset used by the last `draw`.
    pub fn hand_offset(&self) -> usize {
        self.hand_offset
    }

    /// Active hand size at the last `draw`.
    pub fn hand_total(&self) -> usize {
        self.hand_total
    }

    /// Distinct card numbers currently in tap slots (detail-cache
    /// population in `ui.rs`).
    pub fn tap_card_nos(&self) -> Vec<String> {
        self.tap_slots.iter().map(|s| s.4.clone()).collect()
    }

    /// Zone index of the hand card under bottom-screen pixel
    /// (px, py) from the last `draw` (visible window + offset), for
    /// board-hand multi-select toggling.
    pub fn tap_hand_zone_index(&self, px: i32, py: i32) -> Option<usize> {
        let (tx, ty) = (px / 8, py / 8);
        let mut visible = 0usize;
        for &(x, y, w, h, _) in &self.tap_slots {
            if y != 15 {
                continue;
            }
            if tx >= x && tx < x + w && ty >= y && ty < y + h {
                return Some(self.hand_offset + visible);
            }
            visible += 1;
        }
        None
    }

    /// Our stage zone (1=left, 2=center, 3=right) under bottom-screen
    /// pixel (px, py) from the last `draw`, occupied or not.
    pub fn stage_zone_at(&self, px: i32, py: i32) -> Option<u8> {
        let (tx, ty) = (px / 8, py / 8);
        self.zone_slots
            .iter()
            .find(|&&(x, y, w, h, _)| tx >= x && tx < x + w && ty >= y && ty < y + h)
            .map(|s| s.4)
    }

    /// Card under bottom-screen pixel (px, py) from the last `draw`,
    /// for tap routing (see `tap_slots`).
    pub fn tap_slot_at(&self, px: i32, py: i32) -> Option<String> {
        let (tx, ty) = (px / 8, py / 8);
        self.tap_slots
            .iter()
            .find(|&&(x, y, w, h, _)| tx >= x && tx < x + w && ty >= y && ty < y + h)
            .map(|s| s.4.clone())
    }

    /// Clear the text layer (transparent field) and hide all sprites.
    pub fn clear(&mut self) {
        self.tap_slots.clear();
        self.zone_slots.clear();
        // Freeze tweens (positions retained for the next placement);
        // the hide calls below take the sprites off-screen.
        for a in &mut self.anims {
            a.active = false;
        }
        unsafe { ffi::nds_board_clear(BANK_NAVY) }
        for i in 0..6 {
            self.hide_sprite(SPR_STAGE, i);
        }
        for i in 0..12 {
            self.hide_sprite(SPR_LIVE, i);
        }
        for i in 0..10 {
            self.hide_sprite(SPR_HAND, i);
        }
        self.hide_sprite(SPR_TOP, 0);
    }

    /// Show the top-screen preview sprite (64x64, upscaled stage front)
    /// at tile (tx, ty) on the MAIN screen. Used by the setup detail
    /// panel (3DS `render_top_menu` card-back slot). Returns false when
    /// no art is available for `card_no`.
    pub fn show_top_preview(&mut self, card_no: &str, tx: i32, ty: i32) -> bool {
        if self.fronts.ensure_top(card_no) {
            self.sprite(SPR_TOP, 0, tx, ty, false, false);
            true
        } else {
            false
        }
    }

    pub fn hide_top_preview(&self) {
        self.hide_sprite(SPR_TOP, 0);
    }

    /// Detail-screen art on the bottom board: stage front centered with
    /// a frame drawn OUTSIDE the sprite footprint (text layer sits
    /// above sprites, so any fill over the art would cover it).
    /// Returns false when no art (caller falls back to a text box).
    pub fn draw_detail_art(&mut self, card_no: &str) -> bool {
        self.clear();
        if !self.fronts.ensure_stage(0, card_no) {
            return false;
        }
        // Sprite cols 14..17, rows 2..7 (32x48 art).
        self.sprite(SPR_STAGE, 0, 14, 2, false, false);
        let bank = BANK_GOLD;
        self.fill(13, 1, 6, 1, bank);
        self.fill(13, 8, 6, 1, bank);
        self.fill(13, 2, 1, 6, bank);
        self.fill(18, 2, 1, 6, bank);
        self.text(10, 9, card_no, BANK_CYAN, 12);
        true
    }

    fn fill(&self, x: i32, y: i32, w: i32, h: i32, pal: i32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.cell(xx, yy, self.solid, pal);
            }
        }
    }

    /// Actionable highlight: two gold corner ticks on the top edge
    /// only. (Was a full-width 8px gold bar — at tile granularity that
    /// read as a giant bezel over the art; corner ticks mark the slot
    /// without covering it. 3DS borders are 2px for the same reason.)
    fn frame(&self, x: i32, y: i32, w: i32, _h: i32) {
        self.fill(x, y, 1, 1, BANK_GOLD);
        self.fill(x + w - 1, y, 1, 1, BANK_GOLD);
    }

    /// One setup-menu text line on the bottom screen (3DS setup lists
    /// live on the bottom screen; see `ui.rs` setup_phase routing).
    /// Row 0 = title (cyan). Cursor rows (`> …`) get a highlight band:
    /// panel-color fill + gold glyphs (3DS selected row = highlight
    /// rect + gold bar + light text). Fill and glyphs share this one
    /// tilemap, so the band must be a mid-tone the gold text reads on
    /// (navy text on gold fill is invisible: glyph-cell backgrounds
    /// fall through to the navy backdrop, same color as the glyphs).
    pub fn setup_line(&self, row: i32, text: &str) {
        if row > 0 && text.trim_start().starts_with('>') {
            // Gold text only (no fill band): the ">" marker + gold
            // glyphs already read as the cursor; a filled band behind
            // every cursor row was visual noise at tile size.
            self.text(1, row, text, BANK_GOLD, 30);
            return;
        }
        let bank = if row == 0 { BANK_CYAN } else { BANK_WHITE };
        self.text(1, row, text, bank, 30);
    }

    fn glyph(&self, x: i32, y: i32, ch: char, pal: i32) {
        let tile = if let Some(idx) = jp_tile_index(ch) {
            JP_TILE_BASE + idx as i32
        } else if (' '..='~').contains(&ch) {
            self.font_off + (ch as i32 - 32)
        } else {
            self.font_off // space for anything the font can't draw
        };
        self.cell(x, y, tile, pal);
    }

    /// Write ASCII text (maxw cols). `{{icon|label}}` tokens render as
    /// their label, other non-ASCII drops to a space — the console font
    /// is ASCII-only, so card numbers/stats/counts are the safe content.
    fn text(&self, x: i32, y: i32, s: &str, pal: i32, maxw: i32) {
        let mut cx = x;
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if cx >= x + maxw || cx >= COLS {
                break;
            }
            if c == '{' && chars.peek() == Some(&'{') {
                chars.next();
                let mut label = String::new();
                let mut icon = String::new();
                let mut in_label = false;
                loop {
                    match chars.next() {
                        None => break,
                        Some('|') => in_label = true,
                        Some('}') => {
                            if chars.peek() == Some(&'}') {
                                chars.next();
                            }
                            break;
                        }
                        Some(c2) => {
                            if in_label {
                                label.push(c2);
                            } else {
                                icon.push(c2);
                            }
                        }
                    }
                }
                // Baked icon (hearts etc.): one tinted glyph cell
                // instead of the label text ("heart01" meant nothing).
                if let Some((off, bank)) = crate::texticons_gen::icon_tile(&icon) {
                    if cx < x + maxw && cx < COLS {
                        self.cell(cx, y, ICON_TILE_BASE + off as i32, bank);
                        cx += 1;
                    }
                    continue;
                }
                // EN mode: JP token labels are skipped (icon has no
                // text glyph); ASCII labels (E, BLADE, ...) render.
                let show = self.lang == rabuka_engine::game::platform_ui::Lang::Japanese
                    || label.chars().all(|c| c.is_ascii());
                if show {
                    for lc in label.chars() {
                        if cx >= x + maxw || cx >= COLS {
                            break;
                        }
                        self.glyph(cx, y, lc, pal);
                        cx += 1;
                    }
                }
                continue;
            }
            self.glyph(cx, y, c, pal);
            cx += 1;
        }
    }

    fn type_bank(&self, gs: &GameState, cn: &str) -> i32 {
        match gs.card_database.get_card_by_no(cn).map(|c| &c.card_type) {
            Some(CardType::Member) => BANK_CYAN,
            Some(CardType::Live) => BANK_PINK,
            Some(CardType::Energy) => BANK_GREEN,
            None => BANK_GRAY,
        }
    }

    fn stage_slot(&mut self, gs: &GameState, x: i32, y: i32, slot: &NitroSlot, flip180: bool, spr_idx: usize) {
        let bank = if slot.actionable {
            BANK_GOLD
        } else if let Some(cn) = slot.card_no {
            self.type_bank(gs, cn)
        } else {
            BANK_GRAY
        };
        match slot.card_no {
            None => {
                self.hide_sprite(SPR_STAGE, spr_idx);
                // Transparent slot (navy backdrop) + dash: no panel
                // fill — solid 4x6 blocks made empty zones look like
                // part of the board furniture.
                self.text(x + 1, y + 1, "-", BANK_GRAY, STAGE_W - 2);
            }
            Some(_) if slot.hidden => {
                self.hide_sprite(SPR_STAGE, spr_idx);
                self.text(x + 1, y + 2, "????", BANK_GRAY, STAGE_W - 2);
            }
            Some(cn) => {
                self.note_tap(x, y, STAGE_W, STAGE_H, cn);
                if self.fronts.ensure_stage(spr_idx, cn) {
                    // Waited: affine-rotate 90deg about the sprite center
                    // (art occupies the top 48px, so offset x by 8px to
                    // re-center the rotated art on the slot; flips are
                    // ignored under rotoscale, opponent waited uses the
                    // -90deg code = 180+90 total at the unflipped y).
                    // Otherwise flipped: art in the TOP 48px, so vflip
                    // would drop it 16px below the slot — shift up 2 tiles.
                    let (px, py, flip, rot) = if slot.waited {
                        if flip180 {
                            (x * 8 + 8, y * 8, false, 1)
                        } else {
                            (x * 8 - 8, y * 8, false, 0)
                        }
                    } else {
                        let sy = if flip180 { y - 2 } else { y };
                        (x * 8, sy * 8, flip180, -1)
                    };
                    self.sprite_card_px(SPR_STAGE, spr_idx, px, py, flip, cn, rot);
                    if slot.actionable {
                        self.frame(x, y, STAGE_W, STAGE_H);
                    }
                    if slot.waited {
                        self.text(x + 1, y + STAGE_H - 1, "WAIT", BANK_GOLD, STAGE_W - 2);
                    }
                } else {
                    self.hide_sprite(SPR_STAGE, spr_idx);
                    self.text_stage_fallback(gs, x, y, cn, slot, bank);
                }
            }
        }
    }

    fn text_stage_fallback(
        &self,
        gs: &GameState,
        x: i32,
        y: i32,
        cn: &str,
        slot: &NitroSlot,
        bank: i32,
    ) {
        // No-art fallback: type-color top strip + text on transparent
        // (no panel block behind the text).
        self.fill(x, y, STAGE_W, 1, bank);
        self.text(x + 1, y + 1, cn, BANK_WHITE, STAGE_W - 2);
        if slot.waited {
            self.text(x + 1, y + 2, "WAIT", BANK_GOLD, STAGE_W - 2);
        } else if let Some(card) = gs.card_database.get_card_by_no(cn) {
            let stats = card_stat_text(card);
            let stats = stats.trim();
            if !stats.is_empty() {
                self.text(x + 1, y + 2, stats, BANK_GRAY, STAGE_W - 2);
            }
        }
    }

    /// One live-zone mini (3-wide crop of the live front in a 4-wide
    /// cell), side-by-side in the info column like GBA's live rows.
    fn live_mini(&mut self, x: i32, y: i32, slot: &NitroSlot, flip180: bool, spr_idx: usize) {
        match slot.card_no {
            None => {
                self.hide_sprite(SPR_LIVE, spr_idx);
                self.text(x + 1, y + 1, "-", BANK_GRAY, 1);
            }
            Some(_) if slot.hidden => {
                self.hide_sprite(SPR_LIVE, spr_idx);
                self.text(x, y + 1, "???", BANK_GRAY, 3);
            }
            Some(cn) if self.fronts.ensure_live(spr_idx, cn) => {
                self.note_tap(x, y, LIVE_PITCH, 2, cn);
                // Flipped: 24px art in a 32px sprite mirrors to the right
                // half — shift left 1 tile so it lands in the slot.
                let sx = if flip180 { x - 1 } else { x };
                self.sprite_card_px(SPR_LIVE, spr_idx, sx * 8, y * 8, flip180, cn, -1);
                if slot.actionable {
                    self.frame(x, y, LIVE_PITCH, 2);
                }
            }
            Some(cn) => {
                self.note_tap(x, y, LIVE_PITCH, 2, cn);
                self.hide_sprite(SPR_LIVE, spr_idx);
                {
                    self.fill(x, y, LIVE_PITCH, 1, BANK_PINK);
                    let tail: String = cn
                        .chars()
                        .rev()
                        .take(3)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    self.text(x, y + 1, &tail, BANK_WHITE, 3);
                }
            },
        }
    }

    /// Energy pips row: filled green for active, panel for waited
    /// (VISUAL_DESIGN energy strip, 1 cell per card, cap 12).
    fn energy_pips(&self, x: i32, y: i32, active: usize, total: usize) {
        for i in 0..total.min(12) {
            let bank = if i < active { BANK_GREEN } else { BANK_PANEL };
            self.cell(x + i as i32, y, self.solid, bank);
        }
    }

    fn hand_mini(&mut self, x: i32, y: i32, slot: &NitroSlot, idx: usize) {
        match slot.card_no {
            None => {
                self.hide_sprite(SPR_HAND, idx);
            }
            Some(cn) if self.fronts.ensure_hand(idx, cn) => {
                self.note_tap(x, y, 3, 4, cn);
                self.sprite_card_px(SPR_HAND, idx, x * 8, y * 8, false, cn, -1);
                if slot.actionable {
                    self.frame(x, y, 3, 4);
                }
            }
            Some(cn) => {
                self.note_tap(x, y, 3, 4, cn);
                self.hide_sprite(SPR_HAND, idx);
                {
                    let tail: String = cn.chars().rev().take(3).collect::<String>().chars().rev().collect();
                    self.text(x, y + 1, &tail, BANK_WHITE, 3);
                }
            },
        }
    }

    /// Card placeholder for choice grids (`PlatformUi::draw_card_image`):
    /// a panel text box with the card number (grid coordinates are
    /// text-space; battle-board art lives in `stage_slot`). Top bar
    /// only — no perimeter bezel.
    pub fn draw_card_box(&self, x: i32, y: i32, cols: i32, rows: i32, card_no: &str, gold: bool) {
        let w = cols.clamp(2, COLS);
        let h = rows.clamp(2, 24);
        let bank = if gold { BANK_GOLD } else { BANK_CYAN };
        self.fill(x, y, w, 1, bank);
        if h > 1 && w > 2 {
            self.text(x + 1, y + 1, card_no, BANK_WHITE, w - 2);
        }
    }

    /// Choice-grid / deck-viewer cell with REAL card art: bordered panel
    /// backing (text layer, above sprites so the frame stays crisp) plus
    /// the card's 32x32 hand-slot sprite at the cell origin. Returns
    /// false when no art is available (caller falls back to text box).
    /// `slot` indexes the hand sprite slots (board hidden during grids).
    pub fn draw_grid_card(
        &mut self,
        slot: usize,
        card_no: &str,
        x: i32,
        y: i32,
        cols: i32,
        rows: i32,
        gold: bool,
    ) -> bool {
        let w = cols.clamp(2, COLS);
        let h = rows.clamp(2, 24);
        // Cursor marker only: four gold corner ticks on the selected
        // cell, nothing on the others. (Was a full-width bar on every
        // cell — a row of bezels across the whole grid. BG1 sits above
        // sprites, so corner ticks in the cell margins never cover art.)
        if gold {
            self.fill(x, y, 1, 1, BANK_GOLD);
            self.fill(x + w - 1, y, 1, 1, BANK_GOLD);
            if h > 1 {
                self.fill(x, y + h - 1, 1, 1, BANK_GOLD);
                self.fill(x + w - 1, y + h - 1, 1, 1, BANK_GOLD);
            }
        }
        if slot < 10 && self.fronts.ensure_hand(slot, card_no) {
            // Center the 32x32 art in the cell (choice cells are 5x6).
            let px = x * 8 + (w * 8 - 32) / 2;
            let py = y * 8 + (h * 8 - 32) / 2;
            self.sprite_px(SPR_HAND, slot, px, py, false, false);
            true
        } else {
            if h > 1 && w > 2 {
                self.text(x + 1, y + 1, card_no, BANK_WHITE, w - 2);
            }
            false
        }
    }

    /// Draw the full board frame (GBA-mirrored geometry with DS art).
    /// All chrome text follows `lang` (no cross-language leakage);
    /// counts/stat codes (H/D/E/W/BL) are shared abbreviations.
    pub fn draw(
        &mut self,
        gs: &GameState,
        actionable: &[String],
        action_line: &str,
        action_index: usize,
        action_total: usize,
        lang: rabuka_engine::game::platform_ui::Lang,
        hand_offset_override: Option<usize>,
    ) {
        use rabuka_engine::game::platform_ui::Lang;
        self.lang = lang;
        let jp = lang == Lang::Japanese;
        let tr = |en: &'static str, jp_s: &'static str| if jp { jp_s } else { en };
        let b = snapshot_paged(gs, actionable, hand_offset_override);
        self.hand_total = b.me.hand;
        self.clear();

        // Header: turn/phase (snapshot), own blades, live score, action
        // count. Non-overlapping columns: header 1..14, BL 15..19,
        // score 20..27, action count 28..31.
        self.text(1, 0, &b.header, BANK_GOLD, 14);
        let bl = format!("BL{}", b.me.total_blades);
        self.text(15, 0, &bl, BANK_GRAY, 5);
        let score = if jp {
            format!("ライブ{}-{}", b.me.success, b.you.success)
        } else {
            format!("LIVE {}-{}", b.me.success, b.you.success)
        };
        self.text(20, 0, &score, BANK_WHITE, 8);
        let act = format!("{}/{}", action_index + 1, action_total);
        self.text(28, 0, &act, BANK_GRAY, 4);

        // Zone labels.
        self.text(1, 1, tr("OPP STAGE", "相手ステージ"), BANK_RED, 12);
        self.text(LIVE_X, 1, tr("SUCCESS", "成功"), BANK_PINK, 9);

        // Opponent stage (y2..7), mirrored + flipped 180 like 3DS/GBA.
        // Sprite indices: ours 0..2, opp 3..5.
        for i in 0..3 {
            let slot = b.you_stage[i];
            self.stage_slot(gs, STAGE_X[2 - i], 2, &slot, true, 3 + i);
        }
        // Info column bands: success minis, label, live-set minis, stat.
        self.info_band(gs, 2, &b.you_live, &b.you_live_set, true, 0, lang);
        // Our stage (y8..13) + info band.
        for i in 0..3 {
            self.zone_slots
                .push((STAGE_X[i], 8, STAGE_W, STAGE_H, (i + 1) as u8));
            let slot = b.me_stage[i];
            self.stage_slot(gs, STAGE_X[i], 8, &slot, false, i);
        }
        self.info_band(gs, 8, &b.me_live, &b.me_live_set, false, 6, lang);

        // Hand label (with window offset when the hand overflows) +
        // opponent counts.
        let hand_lbl = if b.hand_more {
            if jp {
                format!("手札 {} [{}]", b.me.hand, b.hand_offset + 1)
            } else {
                format!("HAND {} [{}]", b.me.hand, b.hand_offset + 1)
            }
        } else if jp {
            format!("手札 {}", b.me.hand)
        } else {
            format!("HAND {}", b.me.hand)
        };
        self.text(1, 14, &hand_lbl, BANK_WHITE, 12);
        let opp_counts = format!(
            "OPP H{} D{} E{} W{}",
            b.you.hand, b.you.main_deck, b.you.energy_deck, b.you.waitroom
        );
        self.text(13, 14, &opp_counts, BANK_GRAY, 19);

        // Hand fronts (crops), pitch 3 from x=1, windowed at the
        // snapshot's offset so an actionable card is always visible.
        self.hand_offset = b.hand_offset;
        for (i, slot) in b
            .hand
            .iter()
            .skip(b.hand_offset)
            .take(rabuka_nitro_shared::board::HAND_VISIBLE)
            .enumerate()
        {
            let x = 1 + (i as i32) * 3;
            let slot = *slot;
            self.hand_mini(x, 15, &slot, i);
        }

        // Selected-action bar (gold text on transparent, no full-width
        // panel strip behind it).
        let act_line = format!(">{}", action_line);
        self.text(1, 19, &act_line, BANK_GOLD, 30);

        // Our counts + success, then hints.
        let my_counts = format!(
            "YOU H{} D{} E{} W{} BL{}",
            b.me.hand, b.me.main_deck, b.me.energy_deck, b.me.waitroom, b.me.total_blades
        );
        self.text(1, 20, &my_counts, BANK_GRAY, 19);
        let lbl = if jp {
            format!("成功 {}", b.me.success)
        } else {
            format!("SUCCESS {}", b.me.success)
        };
        self.text(21, 20, &lbl, BANK_CYAN, 11);
        self.text(
            1,
            21,
            tr(
                "UP/DN:A B:back TAP:card SEL:hand",
                "上下:A決定 B戻る タップ:カード SEL:手札",
            ),
            BANK_GRAY,
            31,
        );

        self.text(1, 22, tr("OPP E", "相手E"), BANK_GRAY, 6);
        self.energy_pips(7, 22, b.you.energy_active, b.you.energy_total);
        self.text(1, 23, tr("YOU E", "自分E"), BANK_GRAY, 6);
        self.energy_pips(7, 23, b.me.energy_active, b.me.energy_total);
    }

    /// Right info-column band for one player (6 rows = stage band):
    /// success minis (public), label, live-set minis, first-set stat.
    fn info_band(
        &mut self,
        gs: &GameState,
        y: i32,
        success: &[NitroSlot; 3],
        live_set: &[NitroSlot; 3],
        flip180: bool,
        spr_base: usize,
        lang: rabuka_engine::game::platform_ui::Lang,
    ) {
        for i in 0..3 {
            let s = success[i];
            self.live_mini(LIVE_X + (i as i32) * LIVE_PITCH, y, &s, flip180, spr_base + i);
            let l = live_set[i];
            self.live_mini(LIVE_X + (i as i32) * LIVE_PITCH, y + 3, &l, flip180, spr_base + 3 + i);
        }
        self.text(
            LIVE_X,
            y + 2,
            if lang == rabuka_engine::game::platform_ui::Lang::Japanese {
                "ライブセット"
            } else {
                "LIVE SET"
            },
            BANK_PINK,
            9,
        );
        // Stat line: need/score of the first visible set card (ASCII).
        let first = live_set.iter().find(|s| s.card_no.is_some() && !s.hidden);
        if let Some(slot) = first {
            if let Some(cn) = slot.card_no {
                if let Some(card) = gs.card_database.get_card_by_no(cn) {
                    let stats = card_stat_text(card);
                    let stats = stats.trim();
                    if !stats.is_empty() {
                        self.text(LIVE_X, y + 5, stats, BANK_GRAY, 11);
                    }
                }
            }
        }
    }
}
