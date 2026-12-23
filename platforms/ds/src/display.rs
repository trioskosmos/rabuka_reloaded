//! Top-screen text: 16px glyphs in a Text4bpp tile BG (MODE_0 BG3,
//! the configuration that has always displayed on this port),
//! rendered from a VRAM glyph cache (GBA-style).
//!
//! History: the 8x8 console font was too small; a MODE_5/Bmp8
//! bitmap rewrite (16px font blitted to a bitmap BG) never
//! displayed text in any variant (bgInit, map-base flips in both
//! unit theories, direct registers) — abandoned. This writer goes
//! back to the proven tile path and gets the larger font from
//! 2x2-tile glyphs streamed into VRAM on demand:
//!
//! - Tile layout (VRAM_A char slot, 10-bit tile numbers): console
//!   font 0..~96 (space tile used for fills), icons fixed at
//!   128..128+280 (16px-tall 4bpp strips, bank 8 fixed palette),
//!   glyph cache after that (~154 slots x 4 tiles, LRU-evicted
//!   outside the current frame's pinned glyph set).
//! - Glyphs are prepacked 4bpp 2x2 tile blocks (font16_gen v2:
//!   Noto Sans CJK supersampled AA, 3 ink levels rendered by the
//!   shim's gradient banks 0 white / 3 gold / 6 cyan / 7 dim).
//!   ASCII advances its measured px width rounded up to tiles
//!   (1–2), CJK advances 2 tiles; icons advance cells*2 tiles.
//!   256px ⇒ 32 tile-columns ⇒ 16 columns of 16px glyphs, 12 lines.
//!
//! Presenting: print/println only RECORD logical lines;
//! swap_buffers waits for vblank, uploads any cache-missing
//! glyphs for changed lines, writes their map cells, and
//! republishes the snapshot. Idle frames write zero pixels and
//! upload nothing. (Same diff discipline as the bitmap attempt,
//! but on the tile path that demonstrably displays.)

use alloc::string::String;
use alloc::vec::Vec;

use crate::ffi;
use rabuka_engine::game::platform_ui::Lang;

/// Tile columns per row (256px / 8px).
pub const COLS: usize = 32;
/// 16px text lines per screen.
pub const ROWS: usize = 12;
/// First tile of the fixed icon region (after console font).
const ICON_TILE_BASE: i32 = 128;
/// Palette bank holding the fixed 16-colour icon palette (shim).
const ICON_BANK: i32 = 8;

/// Ink banks (shim-normalized tints; display.rs mirrors old names).
const INK_WHITE: i32 = 0;
const INK_CURSOR: i32 = 3;
const INK_TITLE: i32 = 6;
const INK_DIM: i32 = 7;

struct CacheEntry {
    key: u32,
    last: u32,
}

pub struct Display {
    /// BG3 tilemap (32x32 cells; visible 32x24).
    map: *mut u16,
    /// Console font space tile (blank cell fill).
    space_tile: i32,
    /// First tile of the glyph cache (after the fixed icons).
    glyph_base: i32,
    /// Glyph cache slots (each 4 tiles), LRU by `last`.
    cache: Vec<CacheEntry>,
    /// Monotonic frame counter for LRU stamps.
    frame_no: u32,
    /// True between clear() and the first println (that line is a title).
    expect_title: bool,
    /// Logical lines of the frame being recorded.
    lines: Vec<(String, i32)>,
    cur: String,
    cur_ink: i32,
    /// Logical lines currently on screen.
    presented: Vec<(String, i32)>,
    /// Current UI language (drives `{{icon|label}}` label fallback:
    /// JP labels render in JP mode, are skipped in EN mode).
    lang: Lang,
}

fn char_units(c: char) -> usize {
    if (c as u32) < 0x1100 {
        if (' '..='~').contains(&c) {
            let adv = crate::font16_gen::ASCII16_ADV[c as usize - 32] as usize;
            adv.div_ceil(8).max(1)
        } else {
            1
        }
    } else {
        2
    }
}

/// Width of one `{{...}}` token in halfwidth units (real icon
/// width when the icon exists, else the engine-style label estimate).
fn token_units(inner: &str) -> usize {
    if let Some((name, _)) = inner.split_once('|') {
        if let Some((_, cells)) = crate::icons16_gen::icon16_tiles(name) {
            return cells as usize * 2;
        }
    }
    let label = inner.rsplit('|').next().unwrap_or("");
    2usize.max(label.chars().map(char_units).sum())
}

/// Wrap `text` to `cols` halfwidth units using REAL glyph/icon
/// widths (the engine `wrap_text` estimates icon widths from
/// labels, which both underfills heart-heavy lines by ~3x and can
/// overflow on wide word icons). Used for DS-local detail/log
/// viewers; the renderer's safety-wrap covers the rest.
pub fn wrap_units(text: &str, cols: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut w = 0usize;
    for piece in text.split('\n') {
        let mut rest = piece;
        while !rest.is_empty() {
            let (unit, uw) = if let Some(after) = rest.strip_prefix("{{") {
                match after.find("}}") {
                    Some(close) => {
                        let inner = &after[..close];
                        (&rest[..close + 4], token_units(inner))
                    }
                    None => {
                        let ch = rest.chars().next().unwrap();
                        (&rest[..ch.len_utf8()], char_units(ch))
                    }
                }
            } else {
                let ch = rest.chars().next().unwrap();
                (&rest[..ch.len_utf8()], char_units(ch))
            };
            if w + uw > cols && !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
                w = 0;
            }
            cur.push_str(unit);
            w += uw;
            rest = &rest[unit.len()..];
        }
        if !cur.is_empty() {
            out.push(core::mem::take(&mut cur));
        }
        w = 0;
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

impl Display {
    pub fn new() -> Self {
        let icon_tiles = (crate::icons16_gen::ICON_TILES.0.len() / 32) as i32;
        let glyph_base = ICON_TILE_BASE + icon_tiles;
        let glyph_slots = ((1024 - glyph_base) / 4).max(0) as usize;
        // Fixed icon tiles upload once, at boot.
        unsafe {
            ffi::nds_text_upload_tiles(
                crate::icons16_gen::ICON_TILES.0.as_ptr(),
                icon_tiles,
                ICON_TILE_BASE,
            );
        }
        Display {
            map: unsafe { ffi::nds_text_map() },
            space_tile: unsafe { ffi::nds_text_font_offset() },
            glyph_base,
            cache: (0..glyph_slots)
                .map(|_| CacheEntry {
                    key: u32::MAX,
                    last: 0,
                })
                .collect(),
            frame_no: 0,
            expect_title: false,
            lines: Vec::new(),
            cur: String::new(),
            cur_ink: INK_WHITE,
            presented: alloc::vec![(String::new(), INK_WHITE)],
            lang: Lang::Japanese,
        }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        // Label fallbacks render differently per language: force a
        // full repaint of whatever lines are current next swap.
        self.presented.clear();
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.cur.clear();
        self.cur_ink = INK_WHITE;
        self.expect_title = true;
    }

    /// Commit the current partial line (println terminator and
    /// embedded '\n' alike; ink resets to body white after commit).
    fn newline(&mut self) {
        let line = core::mem::take(&mut self.cur);
        self.lines.push((line, self.cur_ink));
        self.cur_ink = INK_WHITE;
        if self.lines.len() > ROWS {
            self.lines.remove(0);
        }
    }

    fn cell(&self, x: i32, y: i32, tile: i32, pal: i32) {
        if x < 0 || y < 0 || x >= 32 || y >= 32 || self.map.is_null() {
            return;
        }
        unsafe {
            self.map
                .add((y * 32 + x) as usize)
                .write_volatile((tile | (pal << 12)) as u16);
        }
    }

    /// Blank one text line (2 tile rows) with the space tile.
    fn fill_line(&self, row: usize) {
        let y0 = row as i32 * 2;
        for x in 0..32 {
            self.cell(x, y0, self.space_tile, 0);
            self.cell(x, y0 + 1, self.space_tile, 0);
        }
    }

    /// Prepacked 128B 4bpp tile block for `ch`, if any (ASCII
    /// table for narrow, JP table otherwise; levels baked by
    /// tools/bake_ds_font16.py v2).
    fn glyph_tiles(ch: char) -> Option<&'static [u8]> {
        if (ch as u32) < 0x1100 {
            if (' '..='~').contains(&ch) {
                let idx = (ch as usize) - 32;
                Some(&crate::font16_gen::ASCII16_TILES.0[idx * 128..idx * 128 + 128])
            } else {
                None
            }
        } else {
            match crate::font16_gen::JP16_GLYPHS.binary_search_by(|(c, _)| c.cmp(&ch)) {
                Ok(i) => {
                    let mi = crate::font16_gen::JP16_GLYPHS[i].1 as usize;
                    Some(&crate::font16_gen::JP16_TILES.0[mi * 128..mi * 128 + 128])
                }
                Err(_) => None,
            }
        }
    }

    /// Ensure `ch`'s 2x2 tiles are in VRAM; returns their tile base.
    /// `pinned` = codepoints needed by the current frame (eviction
    /// avoids them; a frame fitting the cache never corrupts).
    fn ensure_glyph(&mut self, ch: char, pinned: &[u32]) -> i32 {
        let key = ch as u32;
        if let Some(i) = self.cache.iter().position(|e| e.key == key) {
            self.cache[i].last = self.frame_no;
            return self.glyph_base + (i as i32) * 4;
        }
        // Victim: first empty slot, else LRU outside the pinned
        // set, else LRU overall (only if the frame's distinct
        // glyphs exceed cache capacity — earliest cells degrade).
        let victim = self
            .cache
            .iter()
            .position(|e| e.key == u32::MAX)
            .or_else(|| {
                self.cache
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| !pinned.contains(&e.key))
                    .min_by_key(|(_, e)| e.last)
                    .map(|(i, _)| i)
            })
            .or_else(|| {
                self.cache
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, e)| e.last)
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        // Prepacked bake tiles upload verbatim (unknown glyphs
        // upload blank).
        static BLANK: [u8; 128] = [0u8; 128];
        let tiles = Self::glyph_tiles(ch).unwrap_or(&BLANK);
        let base = self.glyph_base + (victim as i32) * 4;
        unsafe { ffi::nds_text_upload_tiles(tiles.as_ptr(), 4, base) };
        self.cache[victim].key = key;
        self.cache[victim].last = self.frame_no;
        base
    }

    /// Advance (tile columns) for a glyph char.
    fn glyph_adv_tiles(ch: char) -> i32 {
        if (ch as u32) < 0x1100 {
            if (' '..='~').contains(&ch) {
                let adv = crate::font16_gen::ASCII16_ADV[ch as usize - 32] as i32;
                ((adv + 7) / 8).clamp(1, 2)
            } else {
                1
            }
        } else {
            2
        }
    }

    /// Draw one glyph at tile pen (x, tile_y); returns false when
    /// the pen wrapped past the last visible line (stop the line).
    fn draw_glyph(
        &mut self,
        ch: char,
        bank: i32,
        x: &mut i32,
        tile_y: &mut i32,
        pinned: &[u32],
    ) -> bool {
        let adv = Self::glyph_adv_tiles(ch);
        if *x + 2 > 32 {
            *x = 0;
            *tile_y += 2;
            if *tile_y >= 24 {
                return false;
            }
        }
        let base = self.ensure_glyph(ch, pinned);
        self.cell(*x, *tile_y, base, bank);
        self.cell(*x + 1, *tile_y, base + 1, bank);
        self.cell(*x, *tile_y + 1, base + 2, bank);
        self.cell(*x + 1, *tile_y + 1, base + 3, bank);
        *x += adv;
        true
    }

    /// Render one logical line into its row band (fill done by
    /// the caller). Safety-wraps at the right edge, spilling into
    /// the next band (the next line's repaint overwrites spill).
    fn render_line(&mut self, text: &str, bank: i32, row: usize, pinned: &[u32]) {
        let mut x: i32 = 0;
        let mut tile_y: i32 = row as i32 * 2;
        let mut chars = text.chars().peekable();
        'outer: while let Some(ch) = chars.next() {
            if ch == '{' && chars.peek() == Some(&'{') {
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
                if let Some((off, cells)) = crate::icons16_gen::icon16_tiles(&icon) {
                    let w_tiles = cells as i32 * 2;
                    if x + w_tiles > 32 {
                        x = 0;
                        tile_y += 2;
                        if tile_y >= 24 {
                            break 'outer;
                        }
                    }
                    for cx in 0..cells as i32 {
                        let base = ICON_TILE_BASE + off as i32 + cx * 4;
                        let ix = x + cx * 2;
                        self.cell(ix, tile_y, base, ICON_BANK);
                        self.cell(ix + 1, tile_y, base + 1, ICON_BANK);
                        self.cell(ix, tile_y + 1, base + 2, ICON_BANK);
                        self.cell(ix + 1, tile_y + 1, base + 3, ICON_BANK);
                    }
                    x += w_tiles;
                    continue;
                }
                // No baked icon: render the label (JP labels only in
                // JP mode — in EN mode an unknown token's JP label
                // would leak Japanese; known tokens all have icons).
                let show = self.lang == Lang::Japanese || label.chars().all(|c| c.is_ascii());
                if show {
                    for lc in label.chars() {
                        if !self.draw_glyph(lc, bank, &mut x, &mut tile_y, pinned) {
                            break 'outer;
                        }
                    }
                }
                continue;
            }
            if !self.draw_glyph(ch, bank, &mut x, &mut tile_y, pinned) {
                break;
            }
        }
    }

    /// Record text into the logical lines (no pixel work). '\n'
    /// commits lines exactly as the old writer's newline did.
    fn write_text(&mut self, text: &str) {
        for piece in text.split_inclusive('\n') {
            if let Some(body) = piece.strip_suffix('\n') {
                self.cur.push_str(body);
                self.newline();
            } else {
                self.cur.push_str(piece);
            }
        }
    }

    pub fn print(&mut self, text: &str) {
        self.cur_ink = INK_WHITE;
        self.write_text(text);
    }

    pub fn println(&mut self, text: &str) {
        // Style by line shape (engine menus: title first after clear,
        // " >" cursor prefix, ".." more-line), else body white.
        let ink = if self.expect_title && !text.is_empty() {
            INK_TITLE
        } else if text.starts_with(" >") {
            INK_CURSOR
        } else if text.starts_with("..") {
            INK_DIM
        } else {
            INK_WHITE
        };
        self.expect_title = false;
        self.cur_ink = ink;
        self.write_text(text);
        self.newline();
    }

    /// Logical content snapshot (committed lines + partial cur).
    fn snapshot(&self) -> Vec<(String, i32)> {
        let mut now = self.lines.clone();
        now.push((self.cur.clone(), self.cur_ink));
        now
    }

    /// True when recorded lines differ from what's on screen —
    /// ui.rs `wait_vblank` presents in that case (engine loops
    /// like select_action end iterations with wait_vblank and
    /// never call swap_buffers; recording-only printlns would
    /// otherwise never reach the screen).
    pub fn has_pending(&self) -> bool {
        self.snapshot() != self.presented
    }

    pub fn swap_buffers(&mut self) {
        unsafe { ffi::nds_wait_vblank() };
        let now = self.snapshot();
        if now != self.presented {
            self.frame_no = self.frame_no.wrapping_add(1);
            // Glyphs this frame needs (pin against eviction; the
            // superset includes tokenraw chars — harmless).
            let mut pinned: Vec<u32> = Vec::new();
            for (text, _) in &now {
                for ch in text.chars() {
                    pinned.push(ch as u32);
                }
            }
            let rows = now.len().max(self.presented.len()).min(ROWS);
            for row in 0..rows {
                if now.get(row) == self.presented.get(row) {
                    continue;
                }
                self.fill_line(row);
                if let Some((text, bank)) = now.get(row) {
                    // Clone the line out so render can borrow self.
                    let text = text.clone();
                    let bank = *bank;
                    self.render_line(&text, bank, row, &pinned);
                }
            }
            self.presented = now;
        }
    }
}
