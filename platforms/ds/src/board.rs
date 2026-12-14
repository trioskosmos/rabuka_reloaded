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

use rabuka_engine::card::CardType;
use rabuka_engine::game::platform_ui::card_stat_text;
use rabuka_engine::game_state::GameState;
use rabuka_nitro_shared::{board_snapshot, NitroSlot};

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

pub struct BoardRenderer {
    font_off: i32,
    solid: i32,
    fronts: FrontsCache,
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
            )
        }
        BoardRenderer {
            font_off: unsafe { ffi::nds_board_font_offset() },
            solid: unsafe { ffi::nds_board_solid_tile() },
            fronts: FrontsCache::new(argv0),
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
            )
        }
    }

    fn hide_sprite(&self, kind: i32, idx: usize) {
        self.sprite(kind, idx, 0, 0, false, true);
    }

    /// Clear the text layer (transparent field) and hide all sprites.
    pub fn clear(&self) {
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

    /// Actionable highlight: gold TOP bar only (1 tile row), like the
    /// live minis. A full perimeter at 8px tile granularity would cover
    /// half the art width (stage 4 tiles wide, hand 3) — the text layer
    /// sits ABOVE the sprites, so perimeter tiles hide art edges.
    /// (3DS draws 2px borders; DS tiles can't go thinner than 8px.)
    fn frame(&self, x: i32, y: i32, w: i32, _h: i32) {
        self.fill(x, y, w, 1, BANK_GOLD);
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
            // Highlight band only as wide as the text (+1 margin each
            // side), not the full row — full-width bands read as bezels.
            let tw = text.chars().count() as i32 + 2;
            self.fill(0, row, tw.min(COLS), 1, BANK_PANEL);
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
                            }
                        }
                    }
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
                // No perimeter bezel: panel fill + dash already read as
                // an empty slot; a 1-tile gray frame just eats navy gap.
                self.fill(x, y, STAGE_W, STAGE_H, BANK_PANEL);
                self.text(x + 1, y + 1, "-", BANK_GRAY, STAGE_W - 2);
            }
            Some(_) if slot.hidden => {
                self.hide_sprite(SPR_STAGE, spr_idx);
                self.fill(x, y, STAGE_W, STAGE_H, BANK_PANEL);
                self.text(x + 1, y + 2, "????", BANK_GRAY, STAGE_W - 2);
            }
            Some(cn) => {
                if self.fronts.ensure_stage(spr_idx, cn) {
                    // Flipped: art sits in the sprite's TOP 48px, so vflip
                    // would drop it 16px below the slot — shift up 2 tiles.
                    let sy = if flip180 { y - 2 } else { y };
                    self.sprite(SPR_STAGE, spr_idx, x, sy, flip180, false);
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
        self.fill(x, y, STAGE_W, STAGE_H, BANK_PANEL);
        // Top bar only (no perimeter bezel eating the slot).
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
                self.fill(x, y, LIVE_PITCH, 2, BANK_PANEL);
                self.text(x + 1, y + 1, "-", BANK_GRAY, 1);
            }
            Some(_) if slot.hidden => {
                self.hide_sprite(SPR_LIVE, spr_idx);
                self.fill(x, y, LIVE_PITCH, 2, BANK_PANEL);
                self.text(x, y + 1, "???", BANK_GRAY, 3);
            }
            Some(cn) if self.fronts.ensure_live(spr_idx, cn) => {
                // Flipped: 24px art in a 32px sprite mirrors to the right
                // half — shift left 1 tile so it lands in the slot.
                let sx = if flip180 { x - 1 } else { x };
                self.sprite(SPR_LIVE, spr_idx, sx, y, flip180, false);
                if slot.actionable {
                    self.fill(x, y, LIVE_PITCH, 1, BANK_GOLD);
                }
            }
            Some(cn) => {
                self.hide_sprite(SPR_LIVE, spr_idx);
                {
                    self.fill(x, y, LIVE_PITCH, 2, BANK_PANEL);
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
                self.fill(x, y, 3, 4, BANK_PANEL);
            }
            Some(cn) if self.fronts.ensure_hand(idx, cn) => {
                self.sprite(SPR_HAND, idx, x, y, false, false);
                if slot.actionable {
                    self.frame(x, y, 3, 4);
                }
            }
            Some(cn) => {
                self.hide_sprite(SPR_HAND, idx);
                {
                    self.fill(x, y, 3, 4, BANK_PANEL);
                    self.fill(x, y, 3, 1, BANK_CYAN);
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
        self.fill(x, y, w, h, BANK_PANEL);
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
        let bank = if gold { BANK_GOLD } else { BANK_CYAN };
        // Top bar only, NO panel fill and no side/bottom bezel: BG1
        // sits above sprites, so opaque fills/borders paint over the
        // art (same trap as the old full-perimeter frames). The sprite
        // is centered, so the top bar sits in the centering margin
        // above the art and never covers it.
        self.fill(x, y, w, 1, bank);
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
    ) {
        use rabuka_engine::game::platform_ui::Lang;
        self.lang = lang;
        let jp = lang == Lang::Japanese;
        let tr = |en: &'static str, jp_s: &'static str| if jp { jp_s } else { en };
        let b = board_snapshot(gs, actionable);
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

        // Selected-action bar.
        self.fill(0, 19, COLS, 1, BANK_PANEL);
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
                "UP/DN move  A ok  B back  L/R detail  TAP=ok",
                "上下:移動 A:決定 B:戻る L/R/X:詳細",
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
