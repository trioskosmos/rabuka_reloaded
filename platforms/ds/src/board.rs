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
//! Geometry (tile units, 32x24): stage slots are 5x7 tiles — the
//! portrait card's native 5:7 aspect at 40x56px — pitched 6 tiles
//! (x=1,7,13); the right info column starts at x=20 with live minis
//! in 3x2-tile cells (the landscape card's 22x16 fit), label/stat/
//! energy rows inside each player's 7-row band; hand slots are
//! 3x4 tiles (24x32 full-card fit) at pitch 3 on row 17. Cards are
//! never cropped or anamorphically squeezed (fronts.rs fits each
//! master aspect-preserved into its rect); sprite canvases are
//! larger than the slots with transparent padding, and placement
//! offsets centre the rect on the slot for upright, 180°-flipped
//! and 90°-rotated (waited) art alike. All zone data comes from
//! the shared `rabuka_nitro_shared::board_snapshot`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use rabuka_engine::card::CardType;
use rabuka_engine::game::platform_ui::card_stat_text;
use rabuka_engine::game_state::GameState;
use rabuka_nitro_shared::{normalize_card_no, snapshot_paged, NitroSlot};

use crate::ffi;
use crate::fronts::FrontsCache;

// Palette banks on the board text layer (nds_shim.c tints[], SUB palette).
const BANK_WHITE: i32 = 0;
const BANK_GRAY: i32 = 8;
const BANK_GOLD: i32 = 9;
const BANK_CYAN: i32 = 10;
const BANK_PINK: i32 = 11;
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

/// Icon/tick tiles live in the free gap after the console font's
/// solid tile (runtime base = solid+1, ~97) and before the JP base
/// (128): a DS text BG map entry is a 10-bit tile number, so nothing
/// may upload at tile >= 1024 — the old base (128 + JP count) put
/// icons past that and hardware wrapped them onto blank tiles.
/// Both consoles compute the same base from their own solid tile;
/// when the gap stops fitting, icons are skipped and labels render.
pub(crate) const ICON_GAP_END: i32 = JP_TILE_BASE;

/// Mini corner-tick tiles (1px L strokes in an 8x8 tile, index1=ink,
/// tinted per bank): TL, TR, BL, BR. Highlights framed with these
/// read as thin corner marks instead of solid 8x8 gold squares.
const MINI_TICKS: [[u8; 8]; 4] = [
    // top-left: top row cols 0-2, left col rows 0-2
    [0xE0, 0x80, 0x80, 0, 0, 0, 0, 0],
    // top-right: top row cols 5-7, right col rows 0-2
    [0x07, 0x01, 0x01, 0, 0, 0, 0, 0],
    // bottom-left: left col rows 5-7, bottom row cols 0-2
    [0, 0, 0, 0, 0, 0x80, 0x80, 0xE0],
    // bottom-right: right col rows 5-7, bottom row cols 5-7
    [0, 0, 0, 0, 0, 0x01, 0x01, 0x07],
];

const fn pack_mini_ticks() -> [u8; 128] {
    let mut out = [0u8; 128];
    let mut t = 0;
    while t < 4 {
        let mut r = 0;
        while r < 8 {
            let mut c = 0;
            while c < 8 {
                if (MINI_TICKS[t][r] >> (7 - c)) & 1 == 1 {
                    let byte = t * 32 + r * 4 + c / 2;
                    out[byte] |= if c % 2 == 0 { 1 } else { 1 << 4 };
                }
                c += 1;
            }
            r += 1;
        }
        t += 1;
    }
    out
}

const MINI_TICK_TILES: [u8; 128] = pack_mini_ticks();
/// Which mini tick: 0=TL 1=TR 2=BL 3=BR (see MINI_TICKS).
const TICK_TL: i32 = 0;
const TICK_TR: i32 = 1;
const TICK_BL: i32 = 2;
const TICK_BR: i32 = 3;

/// Baked Japanese glyph index for `ch` (table is codepoint-sorted),
/// or None for ASCII / glyphs missing from the bake.
pub(crate) fn jp_tile_index(ch: char) -> Option<u32> {
    crate::jp_font_gen::JP_GLYPHS
        .binary_search_by(|(c, _)| c.cmp(&ch))
        .ok()
        .map(|i| crate::jp_font_gen::JP_GLYPHS[i].1)
}

const COLS: i32 = 32;

/// Stage slot footprint: 5x7 tiles (the 40x56px portrait master at
/// native 5:7), pitch 6, x = 1,7,13 (ends x=18). The 64x64 sprite
/// canvas centres the art, so sprite origin = slot_px − (12, 4).
const STAGE_X: [i32; 3] = [1, 7, 13];
const STAGE_W: i32 = 5;
const STAGE_H: i32 = 7; // tiles
const STAGE_CANVAS_DX: i32 = 12; // (64-40)/2
const STAGE_CANVAS_DY: i32 = 4; // (64-56)/2

/// Live/success info column (x=20..32): 3-wide cells at pitch 3.
/// The 24x16 mini is centred in its 32x16 sprite (4px side margins),
/// so sprite origin = slot_px − (4, 0).
const LIVE_X: i32 = 20;
const LIVE_PITCH: i32 = 3;
const LIVE_CANVAS_DX: i32 = 4;

/// Hand row: slots 3x4 tiles (24x32 rect) at pitch 3 from x=1.
/// The rect is centred in the 64x64 hand sprite canvas, so sprite
/// origin = slot_px − (20, 16).
const HAND_Y: i32 = 17;
const HAND_CANVAS_DX: i32 = 20; // (64-24)/2
const HAND_CANVAS_DY: i32 = 16; // (64-32)/2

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
    /// Tile base for baked texticons (solid+1), or -1 when the free
    /// gap before the JP base does not fit them (labels render then).
    icon_base: i32,
    /// Tile base for the 4 mini corner-tick tiles (right after the
    /// icons), or -1 to fall back to solid-tile corner squares.
    tick_base: i32,
    /// Hand multi-select markers (ui.rs `select_cards_board` sets
    /// these per frame; empty/None in normal play, where hand cards
    /// carry no frame ticks — their fan overlap made next-slot ticks
    /// show through as gold dots on the previous card).
    multi_selected: Vec<String>,
    multi_cursor: Option<String>,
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
    /// Tilemap double buffer: maps A (base 31) / B (base 30) in
    /// VRAM_C. The renderer draws into the unscanned map; `present`
    /// (called in vblank from ui.rs) flips BG1 to it when dirty.
    /// Writing the scanned map during active display tore rows
    /// between the per-frame clear pass and the redraw pass.
    map_a: *mut u16,
    map_b: *mut u16,
    show_b: bool,
    /// Cell (not plain bool) so `cell(&self)` can mark it without
    /// rippling &mut through every text helper.
    map_dirty: core::cell::Cell<bool>,
}

impl BoardRenderer {
    pub fn new(argv0: &str) -> Self {
        let solid = unsafe { ffi::nds_board_solid_tile() };
        let font_off = unsafe { ffi::nds_board_font_offset() };
        // Texticons + mini ticks into the free gap after the solid
        // tile (see ICON_GAP_END). Upload only when both fit before
        // the JP base; otherwise renderers fall back to text labels /
        // solid squares.
        let icon_tiles = (crate::texticons_gen::ICON_TILES.0.len() / 32) as i32;
        let gap_base = solid + 1;
        let fits = gap_base + icon_tiles + 4 <= ICON_GAP_END;
        let (icon_base, tick_base) = if fits {
            (gap_base, gap_base + icon_tiles)
        } else {
            (-1, -1)
        };
        // Upload baked Japanese glyph tiles into the board font slot.
        unsafe {
            ffi::nds_board_upload_jp(
                crate::jp_font_gen::JP_TILES.0.as_ptr(),
                // Unique-tile count (deduped bake), NOT JP_GLYPHS.len().
                (crate::jp_font_gen::JP_TILES.0.len() / 32) as i32,
            );
            if icon_base >= 0 {
                ffi::nds_board_upload_icons(
                    crate::texticons_gen::ICON_TILES.0.as_ptr(),
                    icon_tiles,
                    icon_base,
                );
                ffi::nds_board_upload_icons(
                    MINI_TICK_TILES.as_ptr(),
                    4,
                    tick_base,
                );
            }
        }
        BoardRenderer {
            font_off,
            solid,
            icon_base,
            tick_base,
            multi_selected: Vec::new(),
            multi_cursor: None,
            fronts: FrontsCache::new(argv0),
            anims: Vec::new(),
            tap_slots: Vec::new(),
            zone_slots: Vec::new(),
            hand_offset: 0,
            hand_total: 0,
            lang: rabuka_engine::game::platform_ui::Lang::Japanese,
            map_a: unsafe { ffi::nds_board_map() },
            map_b: unsafe { ffi::nds_board_map_b() },
            show_b: false,
            map_dirty: core::cell::Cell::new(false),
        }
    }

    /// The tilemap currently being drawn into (never the scanned one).
    fn draw_map(&self) -> *mut u16 {
        if self.show_b {
            self.map_a
        } else {
            self.map_b
        }
    }

    /// Flip the bottom tilemap to the just-drawn buffer. Call in
    /// vblank (ui.rs swap/wait paths). No-op when nothing was drawn
    /// since the last present (map already shows the latest frame).
    pub fn present(&mut self) {
        if !self.map_dirty.get() {
            return;
        }
        self.show_b = !self.show_b;
        unsafe { ffi::nds_board_flip(self.show_b as i32) };
        self.map_dirty.set(false);
    }

    /// Flush deferred sprite-tile uploads (fronts.rs) — call in
    /// vblank after `present`, before the OAM push.
    pub fn flush_uploads(&mut self) {
        self.fronts.flush_uploads();
    }

    pub fn set_lang(&mut self, lang: rabuka_engine::game::platform_ui::Lang) {
        self.lang = lang;
    }

    /// Hand multi-select markers for the next `draw` (selected cards
    /// get 4 corner ticks, the cursor card 2 top ticks — distinct so
    /// the two never look alike). Cleared by the caller after the
    /// multi-select loop; empty in normal play.
    pub fn set_multi(&mut self, selected: &[String], cursor: Option<String>) {
        self.multi_selected.clear();
        self.multi_selected.extend(selected.iter().cloned());
        self.multi_cursor = cursor;
    }

    fn cell(&self, x: i32, y: i32, tile: i32, pal: i32) {
        if x < 0 || y < 0 || x >= 32 || y >= 32 {
            return;
        }
        let map = self.draw_map();
        if map.is_null() {
            return;
        }
        self.map_dirty.set(true);
        unsafe {
            map.add((y * 32 + x) as usize)
                .write_volatile((tile | (pal << 12)) as u16);
        }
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
            if y != HAND_Y {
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
    /// Blanks the DRAW map (unscanned); the scanned map keeps showing
    /// the previous frame until `present` flips in vblank.
    pub fn clear(&mut self) {
        self.tap_slots.clear();
        self.zone_slots.clear();
        // Freeze tweens (positions retained for the next placement);
        // the hide calls below take the sprites off-screen.
        for a in &mut self.anims {
            a.active = false;
        }
        let map = self.draw_map();
        if !map.is_null() {
            self.map_dirty.set(true);
            let blank = self.font_off as u16; // space tile, bank 0
            for i in 0..1024 {
                unsafe { map.add(i).write_volatile(blank) };
            }
        }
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
        self.show_top_preview_px(card_no, tx * 8, ty * 8)
    }

    /// Pixel-positioned variant (detail screens place the 64x64
    /// preview beside 16px text lines, not on the 8px tile grid).
    pub fn show_top_preview_px(&mut self, card_no: &str, px: i32, py: i32) -> bool {
        if self.fronts.ensure_top(card_no) {
            self.sprite_px(SPR_TOP, 0, px, py, false, false);
            true
        } else {
            false
        }
    }

    pub fn hide_top_preview(&self) {
        self.hide_sprite(SPR_TOP, 0);
    }

    fn fill(&self, x: i32, y: i32, w: i32, h: i32, pal: i32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.cell(xx, yy, self.solid, pal);
            }
        }
    }

    /// One thin corner tick (mini L tile, or a solid square when the
    /// tick tiles did not fit the gap — see `new`). `which` =
    /// TICK_TL/TR/BL/BR.
    fn tick(&self, x: i32, y: i32, which: i32, pal: i32) {
        if self.tick_base >= 0 {
            self.cell(x, y, self.tick_base + which, pal);
        } else {
            self.fill(x, y, 1, 1, pal);
        }
    }

    /// Actionable highlight: two thin gold corner ticks on the top
    /// edge only. (Was a full-width 8px gold bar, then solid 8x8
    /// corner squares — both read thick at tile granularity; 1px L
    /// strokes mark the slot the way 3DS's 2px borders do.)
    fn frame(&self, x: i32, y: i32, w: i32, _h: i32) {
        self.tick(x, y, TICK_TL, BANK_GOLD);
        self.tick(x + w - 1, y, TICK_TR, BANK_GOLD);
    }

    /// Four-corner frame (selected cells/cards in multi-select, so
    /// they read differently from the cursor's top-edge frame).
    fn frame4(&self, x: i32, y: i32, w: i32, h: i32) {
        self.frame(x, y, w, h);
        self.tick(x, y + h - 1, TICK_BL, BANK_GOLD);
        self.tick(x + w - 1, y + h - 1, TICK_BR, BANK_GOLD);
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
                // Skipped entirely when icons did not fit the gap
                // (icon_base < 0): the label renders as before.
                let hit = if self.icon_base >= 0 {
                    crate::texticons_gen::icon_tile(&icon)
                } else {
                    None
                };
                if let Some((off, bank)) = hit {
                    if cx < x + maxw && cx < COLS {
                        self.cell(cx, y, self.icon_base + off as i32, bank);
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
                // Waited rotation is applied in software
                // (fronts::ensure_stage_rot: ours CCW 90°, opponent
                // CW 90° = 180+90 total from upright) — the HW affine
                // path rendered unrotated in melonDS (rotation params
                // in the shared OAM shadow buffer do not survive to
                // oamUpdate). Art is CENTRED in the 64x64 canvas in
                // every orientation (rotated 56x40 centred too, no
                // squeeze), and a 180° flip of a centred canvas is
                // itself — so one origin serves upright, flipped and
                // rotated art: slot_px − canvas margins.
                let rot_code: u8 = if slot.waited {
                    if flip180 { 2 } else { 1 }
                } else {
                    0
                };
                if self.fronts.ensure_stage_rot(spr_idx, cn, rot_code) {
                    let flip = flip180 && rot_code == 0;
                    let px = x * 8 - STAGE_CANVAS_DX;
                    let py = y * 8 - STAGE_CANVAS_DY;
                    self.sprite_card_px(SPR_STAGE, spr_idx, px, py, flip, cn, -1);
                    if slot.actionable {
                        self.frame(x, y, STAGE_W, STAGE_H);
                    }
                    if slot.waited {
                        self.text(x, y + STAGE_H - 1, "WAIT", BANK_GOLD, STAGE_W);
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
        // No-art fallback: single type-color corner tick + text on
        // transparent (no bar, no panel block behind the text).
        self.tick(x, y, TICK_TL, bank);
        self.text(x + 1, y + 1, cn, BANK_WHITE, STAGE_W - 2);
        if slot.waited {
            self.text(x, y + 2, "WAIT", BANK_GOLD, STAGE_W);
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
                // Mini is centred in the 32x16 canvas (4px margins),
                // so a 180° flip lands in place — origin is the slot
                // shifted left by the centring margin, flip or not.
                self.sprite_card_px(SPR_LIVE, spr_idx, x * 8 - LIVE_CANVAS_DX, y * 8, flip180, cn, -1);
                if slot.actionable {
                    self.frame(x, y, LIVE_PITCH, 2);
                }
            }
            Some(cn) => {
                self.note_tap(x, y, LIVE_PITCH, 2, cn);
                self.hide_sprite(SPR_LIVE, spr_idx);
                {
                    self.tick(x, y, TICK_TL, BANK_PINK);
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
                // 24x32 rect centred in the 64x64 canvas: shift the
                // sprite origin by the centring margins so the rect
                // lands exactly on the slot.
                self.sprite_card_px(
                    SPR_HAND,
                    idx,
                    x * 8 - HAND_CANVAS_DX,
                    y * 8 - HAND_CANVAS_DY,
                    false,
                    cn,
                    -1,
                );
                // Normal play: NO frame ticks on hand cards. Sprites
                // fan at a 24px pitch under 32px art, so a tick at the
                // next slot's left edge showed through the overlap as
                // a gold dot on the previous card (the reported
                // "yellow dots"); the selected row already reads on
                // the top list + bottom action bar + top preview.
                // Multi-select only: selected = 4 corners, cursor =
                // top ticks (set_multi, see ui.rs).
                let cn_norm = normalize_card_no(cn);
                if self
                    .multi_selected
                    .iter()
                    .any(|s| normalize_card_no(s) == cn_norm)
                {
                    self.frame4(x, y, 3, 4);
                } else if self
                    .multi_cursor
                    .as_deref()
                    .map(normalize_card_no)
                    .as_deref()
                    == Some(cn_norm.as_str())
                {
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
        self.tick(x, y, TICK_TL, bank);
        if h > 1 && w > 2 {
            self.text(x + 1, y + 1, card_no, BANK_WHITE, w - 2);
        }
    }

    /// Choice-grid / deck-viewer cell with REAL card art: the card
    /// fit-preserved into the cell rect (full card, honest aspect —
    /// live cards landscape-letterboxed) on its hand-slot sprite,
    /// plus corner-tick markers on the text layer. Returns false
    /// when no art is available (caller falls back to text box).
    /// `slot` indexes the hand sprite slots (board hidden during grids).
    pub fn draw_grid_card(
        &mut self,
        slot: usize,
        card_no: &str,
        x: i32,
        y: i32,
        cols: i32,
        rows: i32,
        marker: u8,
    ) -> bool {
        let w = cols.clamp(2, COLS);
        let h = rows.clamp(2, 24);
        // Marker: 1 = cursor (two thin top corner ticks), 2 = selected
        // in a multi-select (four corner ticks, visually distinct from
        // the cursor), 0 = none. (Was a full-width bar on every cell.)
        match marker {
            1 => self.frame(x, y, w, h),
            2 => self.frame4(x, y, w, h),
            _ => {}
        }
        if slot < 10 && self.fronts.ensure_grid(slot, card_no, (w * 8) as usize, (h * 8) as usize) {
            // Art fit into the cell rect, centred in the 64x64
            // canvas: place the sprite so the cell rect aligns.
            let px = x * 8 + (w * 8 - 64) / 2;
            let py = y * 8 + (h * 8 - 64) / 2;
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

        // Zone labels on subtle flat panel tints (row 1 segments:
        // opponent stage width x1..19, info column x20..32).
        self.fill(1, 1, 18, 1, BANK_PANEL);
        self.fill(LIVE_X, 1, 12, 1, BANK_PANEL);
        self.text(1, 1, tr("OPP STAGE", "相手ステージ"), BANK_RED, 18);
        self.text(LIVE_X, 1, tr("SUCCESS", "成功"), BANK_PINK, 12);

        // Opponent stage band (y2..8, 7 rows), mirrored + flipped 180
        // like 3DS/GBA. Sprite indices: ours 0..2, opp 3..5.
        for i in 0..3 {
            let slot = b.you_stage[i];
            self.stage_slot(gs, STAGE_X[2 - i], 2, &slot, true, 3 + i);
        }
        // Info bands (7 rows = stage band): success minis, label,
        // live-set minis, stat, energy pips.
        self.info_band(gs, 2, &b.you_live, &b.you_live_set, &b.you, true, 0, lang);
        // Our stage band (y9..15) + info band.
        for i in 0..3 {
            self.zone_slots
                .push((STAGE_X[i], 9, STAGE_W, STAGE_H, (i + 1) as u8));
            let slot = b.me_stage[i];
            self.stage_slot(gs, STAGE_X[i], 9, &slot, false, i);
        }
        self.info_band(gs, 9, &b.me_live, &b.me_live_set, &b.me, false, 6, lang);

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
        self.fill(1, 16, 12, 1, BANK_PANEL);
        self.text(1, 16, &hand_lbl, BANK_WHITE, 12);
        let opp_counts = format!(
            "OPP H{} D{} E{} W{}",
            b.you.hand, b.you.main_deck, b.you.energy_deck, b.you.waitroom
        );
        self.text(13, 16, &opp_counts, BANK_GRAY, 19);

        // Hand fronts (full-card fits), pitch 3 from x=1, windowed at
        // the snapshot's offset so an actionable card is visible.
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
            self.hand_mini(x, HAND_Y, &slot, i);
        }

        // Selected-action bar (gold text on transparent, no full-width
        // panel strip behind it).
        let act_line = format!(">{}", action_line);
        self.text(1, 21, &act_line, BANK_GOLD, 30);

        // Our counts + success, then hints. (Energy pips now live in
        // the info bands — the two dedicated rows are gone.)
        let my_counts = format!(
            "YOU H{} D{} E{} W{} BL{}",
            b.me.hand, b.me.main_deck, b.me.energy_deck, b.me.waitroom, b.me.total_blades
        );
        self.text(1, 22, &my_counts, BANK_GRAY, 19);
        let lbl = if jp {
            format!("成功 {}", b.me.success)
        } else {
            format!("SUCCESS {}", b.me.success)
        };
        self.text(21, 22, &lbl, BANK_CYAN, 11);
        self.text(
            1,
            23,
            tr(
                "UP/DN:A B:back TAP:card SEL:hand",
                "上下:A決定 B戻る タップ:カード SEL:手札",
            ),
            BANK_GRAY,
            31,
        );
    }

    /// Right info-column band for one player (7 rows = stage band):
    /// success minis (public), label, live-set minis, first-set
    /// stat, energy pips (active/total capped to the 10 cells left
    /// of the column edge).
    fn info_band(
        &mut self,
        gs: &GameState,
        y: i32,
        success: &[NitroSlot; 3],
        live_set: &[NitroSlot; 3],
        counts: &rabuka_nitro_shared::NitroCounts,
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
            12,
        );
        // Stat line: need/score of the first visible set card.
        let first = live_set.iter().find(|s| s.card_no.is_some() && !s.hidden);
        if let Some(slot) = first {
            if let Some(cn) = slot.card_no {
                if let Some(card) = gs.card_database.get_card_by_no(cn) {
                    let stats = card_stat_text(card);
                    let stats = stats.trim();
                    if !stats.is_empty() {
                        self.text(LIVE_X, y + 5, stats, BANK_GRAY, 12);
                    }
                }
            }
        }
        // Energy pips: label + up to 10 cells (band's last row).
        self.text(LIVE_X, y + 6, "E", BANK_GREEN, 1);
        self.energy_pips(
            LIVE_X + 2,
            y + 6,
            counts.energy_active.min(10),
            counts.energy_total.min(10),
        );
    }
}
