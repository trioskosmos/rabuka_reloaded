//! 3DS adapter over the engine's shared `PlatformUi` flow — the same flow
//! the DS port drives (`platform_ui::run_embedded_game`: mode select, deck
//! select, shared match loop, L/R detail viewers, language picker).
//!
//! The default 3DS experience remains the graphical setup/board flow in
//! `setup.rs`/`game/`; this adapter exists so the DS and 3DS ports provably
//! run the identical game loop, with only resolution/power differences:
//! text is queued on the bottom screen through the same bot-queue the
//! graphical menus use, buttons come through the shared
//! `rabuka_nitro_shared::EdgeKeys` detector (3DS HID and DS libnds share
//! the bit layout), and menu sizing comes from `PROFILE_3DS`.
//!
//! Activated by the presence of `sdmc:/rabuka_textmode.txt` (the graphical
//! flow is untouched when the file is absent). HOME/apt exit is honoured
//! in `poll_input` (the engine flow has no main-loop hook of its own).

#[cfg(feature = "3ds")]
use rabuka_engine::game::platform_ui::PlatformUi;
#[cfg(feature = "3ds")]
use rabuka_nitro_shared::{Button, EdgeKeys, PROFILE_3DS};

/// Text-mode UI state: shared edge detector + current text row.
pub struct NitroTextUi {
    #[cfg(feature = "3ds")]
    edges: EdgeKeys,
    #[cfg(feature = "3ds")]
    row: u32,
    #[cfg(feature = "3ds")]
    lang: rabuka_engine::game::platform_ui::Lang,
}

impl NitroTextUi {
    pub fn new() -> Self {
        NitroTextUi {
            #[cfg(feature = "3ds")]
            edges: EdgeKeys::new(),
            #[cfg(feature = "3ds")]
            row: 0,
            #[cfg(feature = "3ds")]
            lang: rabuka_engine::game::platform_ui::Lang::Japanese,
        }
    }
}

impl Default for NitroTextUi {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "3ds")]
impl PlatformUi for NitroTextUi {
    fn clear_screen(&mut self) {
        use crate::ffi::*;
        use crate::ui::colors::{COL_PANEL, COL_TOP_BG};
        unsafe {
            _3ds_top_clear();
            _3ds_bot_clear();
            // Backgrounds: top gets a plain field, bottom the panel tone
            // the setup menus use, so text mode reads as the same app.
            _3ds_top_queue_rect(0.0, 0.0, PROFILE_3DS.top_w as f32, PROFILE_3DS.top_h as f32, COL_TOP_BG);
            _3ds_bot_queue_rect(0.0, 0.0, PROFILE_3DS.bottom_w as f32, PROFILE_3DS.bottom_h as f32, COL_PANEL);
        }
        self.row = 0;
    }

    fn println(&mut self, text: &str) {
        use crate::ffi::*;
        use crate::ui::colors::COL_LIGHT;
        use crate::ui::text::SCALE_BODY;
        // SCALE_BODY (0.52) → ~15.6 px glyph height; 16 px rows × 15 lines
        // fit the bottom screen (PROFILE_3DS.option_rows = 13 plus title
        // and more-line; derived from the profile so geometry edits land
        // in one place).
        const LINE_H: f32 = 16.0;
        const MAX_ROWS: u32 = (PROFILE_3DS.option_rows + 2) as u32;
        if self.row >= MAX_ROWS {
            return;
        }
        let y = 4.0 + self.row as f32 * LINE_H;
        self.row += 1;
        if text.is_empty() {
            return;
        }
        let text_owned = crate::i18n::translate_names_in(text, self.lang);
        let line = format!("{}\0", text_owned);
        unsafe {
            _3ds_bot_queue_text(6.0, y, COL_LIGHT, SCALE_BODY, line.as_ptr());
        }
    }

    fn swap_buffers(&mut self) {
        unsafe {
            crate::ffi::_3ds_swap_buffers();
        }
    }

    fn poll_input(&mut self) {
        use crate::ffi::*;
        unsafe {
            // aptMainLoop gate: HOME/exit ends the process cleanly instead
            // of stranding the player in the engine's menu loop.
            if _3ds_main_loop() == 0 {
                std::process::exit(0);
            }
            _3ds_scan_input();
            let held = _3ds_keys_held();
            self.edges.poll(held);
        }
    }

    fn just_pressed_a(&self) -> bool {
        self.edges.just_pressed(Button::A)
    }
    fn just_pressed_b(&self) -> bool {
        self.edges.just_pressed(Button::B)
    }
    fn just_pressed_up(&self) -> bool {
        self.edges.just_pressed(Button::Up)
    }
    fn just_pressed_down(&self) -> bool {
        self.edges.just_pressed(Button::Down)
    }
    fn just_pressed_start(&self) -> bool {
        self.edges.just_pressed(Button::Start)
    }
    fn just_pressed_l(&self) -> bool {
        self.edges.just_pressed(Button::L)
    }
    fn just_pressed_r(&self) -> bool {
        self.edges.just_pressed(Button::R)
    }
    fn just_pressed_left(&self) -> bool {
        self.edges.just_pressed(Button::Left)
    }
    fn just_pressed_right(&self) -> bool {
        self.edges.just_pressed(Button::Right)
    }
    fn just_pressed_select(&self) -> bool {
        self.edges.just_pressed(Button::Select)
    }
    fn ui_lang(&self) -> rabuka_engine::game::platform_ui::Lang {
        self.lang
    }
    fn set_ui_lang(&mut self, lang: rabuka_engine::game::language::Lang) {
        self.lang = lang;
    }
    fn just_pressed_x(&self) -> bool {
        self.edges.just_pressed(Button::X)
    }
    fn just_pressed_y(&self) -> bool {
        self.edges.just_pressed(Button::Y)
    }

    fn option_cols(&self) -> usize {
        PROFILE_3DS.option_cols
    }
    fn option_rows(&self) -> usize {
        PROFILE_3DS.option_rows
    }

    fn wait_vblank(&mut self) {
        // _3ds_swap_buffers already synchronises the frame (C3D SYNCDRAW);
        // the engine loop calls swap+poll every iteration, so there is no
        // separate vblank wait to do here.
    }
}
