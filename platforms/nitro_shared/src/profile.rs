//! Per-machine geometry and power budget.
//!
//! DS and 3DS share the game flow; they differ in resolution and/fundamental
//! power. Everything layout-related a port needs — how many menu columns fit,
//! how many rows are visible, whether card art exists at all — is declared
//! here once, derived from the physical screens:
//!
//! - DS: 256×192 per screen. Top screen text is a 16px bitmap font
//!   (12 lines; see platforms/ds/src/display.rs), bottom board text
//!   stays 8×8 tiles. Columns are halfwidth units (CJK glyph = 2 ⇒
//!   8px/unit ⇒ 32 fits the width at either font size). A menu page
//!   is title + rows + optional ".. N more" line, so
//!   `option_rows = 10` leaves the page inside the 12-line screen.
//! - 3DS: 400×240 top (800×240 stereo pair), 320×240 bottom touch. The
//!   shared text flow (`nitro_ui`) draws on the bottom screen at
//!   `SCALE_BODY` (0.52 → ~15.6 px/line, ~7.8 px per halfwidth column):
//!   320 px fits ~40 halfwidth columns and ~13 menu rows (title + rows +
//!   more-line ≤ 15 lines ≈ 234 px). The graphical 3DS flow does not use
//!   these two numbers; it lays out in pixels in `game/render.rs`.

/// One machine's fixed parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NitroProfile {
    /// Short machine name, for boot-log/debug lines.
    pub name: &'static str,
    /// Top (main) screen resolution in pixels.
    pub top_w: u32,
    pub top_h: u32,
    /// Bottom (touch) screen resolution in pixels.
    pub bottom_w: u32,
    pub bottom_h: u32,
    /// Menu line width in half-width columns (a CJK glyph is 2), fed to the
    /// engine's `PlatformUi::option_cols`.
    pub option_cols: usize,
    /// Menu rows visible at once, fed to `PlatformUi::option_rows`.
    pub option_rows: usize,
    /// Card-art edge length in pixels the port renders (stage fronts).
    /// DS = 40 (8bpp tile fronts, GBA-style bake); 3DS builds its atlas
    /// at this size (`RABUKA_CARD_RES`, default 192, ETC1 textures).
    pub card_image_px: u32,
    /// Main RAM in MiB (budget class, not an exact usable figure): DS 4 MiB
    /// ARM9 main RAM; 3DS 128 MiB FCRAM. Drives the engine feature choice
    /// (compact on DS, full fidelity on 3DS) more than any single constant.
    pub ram_mb: u32,
    /// Whether the bottom screen is a touchscreen the UI can rely on.
    pub has_touch: bool,
    /// Whether the top screen has a (glasses-free) stereo pair.
    pub has_top_stereo: bool,
}

/// Nintendo DS (ARM946E-S @ 67 MHz, 4 MiB main RAM).
pub const DS_PROFILE: NitroProfile = NitroProfile {
    name: "ds",
    top_w: 256,
    top_h: 192,
    bottom_w: 256,
    bottom_h: 192,
    option_cols: 32,
    option_rows: 10,
    card_image_px: 40,
    ram_mb: 4,
    has_touch: true,
    has_top_stereo: false,
};

/// Nintendo 3DS (ARM11 MPCore @ 268 MHz, 128 MiB FCRAM). New 3DS raises the
/// clock to 800 MHz; the port does not depend on it.
pub const PROFILE_3DS: NitroProfile = NitroProfile {
    name: "3ds",
    top_w: 400,
    top_h: 240,
    bottom_w: 320,
    bottom_h: 240,
    option_cols: 40,
    option_rows: 13,
    card_image_px: 192,
    ram_mb: 128,
    has_touch: true,
    has_top_stereo: true,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ds_text_grid_matches_console() {
        // 256px wide at 8px per halfwidth unit: 32 columns. The top
        // bitmap font is 16px tall ⇒ 12 lines; a full menu page
        // (title + rows + more-line) must fit those 12 lines.
        assert_eq!(DS_PROFILE.option_cols, 32);
        assert!(DS_PROFILE.option_rows + 2 <= 12);
        assert_eq!(DS_PROFILE.card_image_px, 40);
    }

    #[test]
    fn three_ds_text_flow_fits_bottom_screen() {
        // Text flow draws at ~15.6 px/line on a 240 px bottom screen:
        // title + rows + more-line must stay on screen.
        assert!(PROFILE_3DS.option_rows + 2 <= 15);
        // 40 halfwidth columns at ~7.8 px each fit the 320 px bottom screen.
        assert!(PROFILE_3DS.option_cols * 8 <= 320);
        assert!(PROFILE_3DS.card_image_px > 0);
        assert!(PROFILE_3DS.has_top_stereo);
    }

    #[test]
    fn power_gap_is_the_documented_one() {
        assert!(PROFILE_3DS.ram_mb >= DS_PROFILE.ram_mb * 16);
        assert!(PROFILE_3DS.top_w > DS_PROFILE.top_w);
    }
}
