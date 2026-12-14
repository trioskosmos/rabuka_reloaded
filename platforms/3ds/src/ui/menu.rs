// Shared chrome for in-game menus.
//
// Every phase shows a list of choices — actions in the main phase, cards to
// discard, abilities to order, areas to deploy to — and each of those surfaces
// used to hand-roll its own text layout. That is why they drifted apart: one
// drew a selection box, another only recoloured the text, a third drew nothing
// at all.
//
// These primitives are the single definition of what a menu row looks like on
// the top screen. A surface should call `selection_row` behind the row it is
// about to draw, then draw its text starting at `MENU_TEXT_X` so the accent
// bar never overlaps a glyph.
//
// Layout contract (400x240 top screen):
//   x = 2    selection band starts (full bleed)
//   x = 2..5 gold accent, only on the selected row
//   x = 10   text origin — clears the accent with a 5 px gap
//   x = 396  selection band ends, leaving a 4 px right margin
//
// Rows are drawn as a background rect followed by text, so the caller must know
// the row's height *before* it draws the text. `row_height` converts a line
// count into that height.

use crate::ffi::_3ds_top_queue_rect;
use crate::ui::colors::*;

/// Left inset for menu text. Clears the 3 px accent bar plus a gap.
pub const MENU_TEXT_X: f32 = 10.0;

/// Right edge of the selection band.
pub const MENU_RIGHT: f32 = 396.0;

/// Width of the gold accent on the selected row.
const ACCENT_W: f32 = 3.0;

/// Hairline separating logical groups inside a list.
const RULE: u32 = 0x44FFFFFF;

/// Pixel height of `lines` rows at the given line height.
pub fn row_height(lines: usize, line_h: f32) -> f32 {
    lines as f32 * line_h
}

/// Background for the selected row: full-width band plus a gold left accent.
///
/// `y` is the top of the row, `h` its full height. Call this immediately before
/// drawing the row's text so the band sits behind it in the draw queue.
pub fn selection_row(y: f32, h: f32) {
    if h <= 0.0 {
        return;
    }
    unsafe {
        _3ds_top_queue_rect(2.0, y, MENU_RIGHT - 2.0, h, COL_SEL);
        _3ds_top_queue_rect(2.0, y, ACCENT_W, h, COL_GOLD);
    }
}

/// Hairline used to separate groups of rows.
pub fn section_rule(y: f32) {
    unsafe {
        _3ds_top_queue_rect(MENU_TEXT_X, y, MENU_RIGHT - MENU_TEXT_X - 6.0, 1.0, RULE);
    }
}

/// Draw `text` at the menu text origin. Returns the y of the next row.
pub fn label(text: &str, y: f32, color: u32, scale: f32, line_h: f32) -> f32 {
    crate::ui::text::render_text_with_icons(MENU_TEXT_X, y, text, color, scale);
    y + line_h
}
