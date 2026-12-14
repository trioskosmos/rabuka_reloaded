use alloc::string::String;

use crate::ffi;
use rabuka_engine::game::platform_ui::Lang;
use rabuka_nitro_shared::DS_PROFILE;

/// Console columns: 256 px screen / 8 px font tile (see `DS_PROFILE`).
/// The text console lives on the TOP screen now (board is on the bottom
/// touchscreen, as on 3DS); both screens are 256×192 so the grid is the same.
pub const COLS: usize = (DS_PROFILE.top_w / 8) as usize;
/// Console rows: 192 px screen / 8 px font tile.
pub const ROWS: usize = (DS_PROFILE.top_h / 8) as usize;

/// Text display on the TOP screen: a custom tilemap writer over the
/// BlocksDS text console's BG (font tiles + map from `consoleInit`).
/// The stock console is byte-oriented ASCII, which cannot render
/// Japanese; this writer maps each Unicode char to an ASCII font tile
/// or a baked JP glyph tile (tile base 128, same bake as the board
/// layer in `jp_font_gen`), so Japanese menu/action/header text
/// renders on top like 3DS.
///
/// Styling by line shape (engine menus: first line after clear =
/// title cyan, " >" cursor lines yellow, ".." more-lines dim, else
/// white) via main BG palette banks normalized in `nds_init`.
pub struct Display {
    cursor_x: usize,
    cursor_y: usize,
    /// True between clear() and the first println (that line is a title).
    expect_title: bool,
    /// textConsole tilemap (32x32 cells; visible 32x24).
    map: *mut u16,
    font_off: i32,
    /// Rows written since the last clear (dirty extent). `clear`
    /// blanks only these rows: rewriting the whole 32x24 map every
    /// frame spills past vblank on the single-buffered tilemap and
    /// shows up as flashing/tearing; menus touch a handful of rows.
    used_rows: usize,
    /// Current UI language (drives `{{icon|label}}` token rendering:
    /// JP labels render in JP mode, are skipped in EN mode).
    lang: Lang,
}

const PAL_WHITE: i32 = 0;
const PAL_CURSOR: i32 = 3;
const PAL_TITLE: i32 = 6;
const PAL_DIM: i32 = 7;
/// First tile holding baked JP glyphs in the text console char slot
/// (must match `nds_text_upload_jp` in nds_shim.c + board.rs).
const JP_TILE_BASE: i32 = 128;

impl Display {
    pub fn new() -> Self {
        // Upload baked JP glyphs into the text console char slot.
        unsafe {
            ffi::nds_text_upload_jp(
                crate::jp_font_gen::JP_TILES.0.as_ptr(),
                crate::jp_font_gen::JP_GLYPHS.len() as i32,
            );
            ffi::nds_text_upload_icons(
                crate::texticons_gen::ICON_TILES.0.as_ptr(),
                (crate::texticons_gen::ICON_TILES.0.len() / 32) as i32,
                crate::board::ICON_TILE_BASE,
            );
        }
        Display {
            cursor_x: 0,
            cursor_y: 0,
            expect_title: false,
            map: unsafe { ffi::nds_text_map() },
            font_off: unsafe { ffi::nds_text_font_offset() },
            used_rows: ROWS,
            lang: Lang::Japanese,
        }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    fn blank_row(&mut self, y: usize) {
        if self.map.is_null() {
            return;
        }
        for x in 0..COLS {
            unsafe {
                self.map
                    .add(y * COLS + x)
                    .write_volatile(self.font_off as u16);
            }
        }
    }

    pub fn clear(&mut self) {
        for y in 0..self.used_rows.min(ROWS) {
            self.blank_row(y);
        }
        self.used_rows = 0;
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.expect_title = true;
    }

    fn newline(&mut self) {
        self.cursor_x = 0;
        self.cursor_y += 1;
        if self.cursor_y >= ROWS {
            if !self.map.is_null() {
                unsafe {
                    core::ptr::copy(self.map.add(COLS), self.map, COLS * (ROWS - 1));
                }
                self.blank_row(ROWS - 1);
            }
            self.cursor_y = ROWS - 1;
            self.used_rows = ROWS;
        }
    }

    fn put_glyph(&mut self, ch: char, pal: i32) {
        let tile = match crate::board::jp_tile_index(ch) {
            Some(idx) => JP_TILE_BASE + idx as i32,
            None if (' '..='~').contains(&ch) => self.font_off + ch as i32 - 32,
            None => self.font_off,
        };
        self.put_tile(tile, pal);
    }

    fn put_tile(&mut self, tile: i32, pal: i32) {
        if self.cursor_x >= COLS {
            self.newline();
        }
        if !self.map.is_null() {
            unsafe {
                self.map
                    .add(self.cursor_y * COLS + self.cursor_x)
                    .write_volatile((tile | (pal << 12)) as u16);
            }
        }
        if self.cursor_y + 1 > self.used_rows {
            self.used_rows = self.cursor_y + 1;
        }
        self.cursor_x += 1;
    }

    fn write_text(&mut self, text: &str, pal: i32) {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '{' && chars.peek() == Some(&'{') {
                // {{icon|label}} token: render the label (like the
                // board text layer), except JP labels in EN mode —
                // the icon has no text glyph there and the label
                // would leak Japanese into the English UI.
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
                    self.put_tile(crate::board::ICON_TILE_BASE + off as i32, bank);
                    continue;
                }
                let show = self.lang == Lang::Japanese || label.chars().all(|c| c.is_ascii());
                if show {
                    for lc in label.chars() {
                        self.put_glyph(lc, pal);
                    }
                }
                continue;
            }
            if ch == '\n' {
                self.newline();
            } else {
                self.put_glyph(ch, pal);
            }
        }
    }

    pub fn print(&mut self, text: &str) {
        self.write_text(text, PAL_WHITE);
    }

    pub fn println(&mut self, text: &str) {
        // Style by line shape (engine menus: title first after clear,
        // " >" cursor prefix, ".." more-line). Japanese glyphs render
        // through the baked JP tiles.
        let pal = if self.expect_title && !text.is_empty() {
            PAL_TITLE
        } else if text.starts_with(" >") {
            PAL_CURSOR
        } else if text.starts_with("..") {
            PAL_DIM
        } else {
            PAL_WHITE
        };
        self.expect_title = false;
        self.write_text(text, pal);
        self.newline();
    }

    pub fn swap_buffers(&mut self) {
        unsafe { ffi::nds_wait_vblank() }
    }
}
