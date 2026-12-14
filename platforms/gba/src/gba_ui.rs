//! The integrated board UI shared by the main binary and the auto-play smoke
//! test, mirroring the 3DS's two-screen flow on one GBA screen:
//!
//! - **Board view** (default): graphical board with card fronts, actionable
//!   badges and a bottom bar showing the selected action. Up/Down/A drive the
//!   engine's action list; Left/Right move the cursor; B cycles the zone
//!   focus forward (Hand -> Own Stage -> Opp Stage); R on an empty slot
//!   cycles it backward; L opens the engine action detail (full text +
//!   acting card); R pops the art detail of the focused card.
//! - **Actions view**: full-screen action list (Select or B returns). Input
//!   stays with the engine so Up/Down/A/L/R work exactly like the text ports.

use alloc::vec::Vec;

use rabuka_engine::game::platform_ui;
use rabuka_engine::game_state::GameState;

use crate::board::Board;
use crate::display::Display;
use crate::input::{Button, Input};

/// Anything that can feed button presses to [`GbaUi`] (real hardware input or
/// a scripted driver in tests).
pub trait InputSource {
    fn poll(&mut self);
    fn just_pressed(&self, btn: Button) -> bool;
}

impl InputSource for Input {
    fn poll(&mut self) {
        Input::poll(self);
    }
    fn just_pressed(&self, btn: Button) -> bool {
        Input::just_pressed(self, btn)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Board,
    Actions,
}

pub struct GbaUi<'u, 'd, I: InputSource> {
    pub display: &'u mut Display<'d>,
    pub input: &'u mut I,
    pub board: Board,
    view: View,
    actionable: Vec<alloc::string::String>,
    action_line: alloc::string::String,
    action_index: usize,
    action_total: usize,
}

impl<'u, 'd, I: InputSource> GbaUi<'u, 'd, I> {
    pub fn new(display: &'u mut Display<'d>, input: &'u mut I) -> Self {
        GbaUi {
            display,
            input,
            board: Board::new(),
            view: View::Board,
            actionable: Vec::new(),
            action_line: alloc::string::String::new(),
            action_index: 0,
            action_total: 0,
        }
    }

    fn render_board_view(&mut self, gs: &GameState) -> bool {
        // Start opens the in-game menu overlay (Game Log / Cards). The
        // blocking menu consumes input until closed; report the frame as
        // consumed so the engine skips its own navigation for it.
        if self.input.just_pressed(Button::Start) {
            crate::overlay::run_start_menu(self.display, self.input, gs);
            return true;
        }

        if self.input.just_pressed(Button::Select) {
            self.view = View::Actions;
            self.display.render_action_text();
            return false;
        }

        // B cycles board focus (board view only): Hand -> Own Stage -> Opp
        // Stage. B is free here — the engine's action list ignores it and
        // every other view already owns it (back/close/cancel).
        if self.input.just_pressed(Button::B) {
            self.board.cycle_focus();
            let frame = self.board.build(
                gs,
                &self.actionable,
                &self.action_line,
                self.action_index,
                self.action_total,
            );
            self.display.render_board_frame(&frame);
            return true;
        }

        let left = self.input.just_pressed(Button::Left);
        let right = self.input.just_pressed(Button::Right);
        let scrolled = if left || right {
            let delta = if left { -1 } else { 1 };
            let hand_len = gs.active_player().hand.cards.len();
            self.board.move_focused(delta, hand_len)
        } else {
            false
        };

        // R pops detail of the focused card (hand or stage). On an empty
        // slot there is no card to show, so R cycles focus *backward*
        // instead (B overshoots cost one press, not two). L is deliberately
        // NOT consumed: it falls through to the engine, whose action detail
        // (full text + acting card) owns L.
        if self.input.just_pressed(Button::R) && !scrolled {
            let mut frame = self.board.build(
                gs,
                &self.actionable,
                &self.action_line,
                self.action_index,
                self.action_total,
            );
            if let Some(cn) = frame.focused_card {
                crate::menu::show_card_detail(self.display, self.input, gs, cn);
                return true;
            }
            self.board.cycle_focus_rev();
            frame = self.board.build(
                gs,
                &self.actionable,
                &self.action_line,
                self.action_index,
                self.action_total,
            );
            self.display.render_board_frame(&frame);
            return true;
        }

        let frame = self.board.build(
            gs,
            &self.actionable,
            &self.action_line,
            self.action_index,
            self.action_total,
        );
        self.display.render_board_frame(&frame);
        scrolled
    }
}

impl<'u, 'd, I: InputSource> platform_ui::PlatformUi for GbaUi<'u, 'd, I> {
    fn clear_screen(&mut self) {
        self.display.clear();
    }
    fn println(&mut self, text: &str) {
        self.display.println(text);
    }
    fn swap_buffers(&mut self) {
        self.display.swap_buffers();
    }
    fn poll_input(&mut self) {
        self.input.poll();
    }
    fn just_pressed_a(&self) -> bool {
        self.input.just_pressed(Button::A)
    }
    fn just_pressed_b(&self) -> bool {
        self.input.just_pressed(Button::B)
    }
    fn just_pressed_up(&self) -> bool {
        self.input.just_pressed(Button::Up)
    }
    fn just_pressed_down(&self) -> bool {
        self.input.just_pressed(Button::Down)
    }
    fn just_pressed_start(&self) -> bool {
        self.input.just_pressed(Button::Start)
    }
    fn just_pressed_l(&self) -> bool {
        self.input.just_pressed(Button::L)
    }
    fn just_pressed_r(&self) -> bool {
        self.input.just_pressed(Button::R)
    }
    fn just_pressed_left(&self) -> bool {
        self.input.just_pressed(Button::Left)
    }
    fn just_pressed_right(&self) -> bool {
        self.input.just_pressed(Button::Right)
    }
    fn just_pressed_select(&self) -> bool {
        self.input.just_pressed(Button::Select)
    }
    fn wait_vblank(&mut self) {
        self.display.wait();
    }
    fn reset_vram(&mut self) {
        self.display.reset_vram();
    }
    fn open_start_menu(&mut self, gs: &GameState) {
        crate::overlay::run_start_menu(self.display, self.input, gs);
    }
    fn ui_lang(&self) -> rabuka_engine::game::language::Lang {
        crate::lang::current_lang()
    }
    fn set_ui_lang(&mut self, lang: rabuka_engine::game::language::Lang) {
        crate::lang::set_lang(lang);
    }
    fn draw_card_image(
        &mut self,
        card_no: &str,
        x: i32,
        y: i32,
        cols: i32,
        rows: i32,
        palette_index: usize,
    ) {
        // Queue for the next swap_buffers, which composites all queued art
        // on one 8bpp BG under the text BG in a single frame. (Committing a
        // throwaway BG per card here would be wiped by swap_buffers and
        // flash.) Coordinates are in tiles, matching the trait contract.
        // palette_index is bit flags: bit 0 = cursor, bit 1 = dimmed
        // (greyed, unpickable) — mirroring the 3DS `disabled` overlay.
        let selected = palette_index & 1 != 0;
        let dimmed = palette_index & 2 != 0;
        self.display
            .queue_card_image(card_no, x, y, cols, rows, selected, dimmed);
    }

    fn show_board_overlay(&mut self, gs: &GameState) {
        let frame = self.board.build(
            gs,
            &self.actionable,
            &self.action_line,
            self.action_index,
            self.action_total,
        );
        self.display.render_board_frame(&frame);
        self.display.swap_buffers();
    }
    fn show_card_detail(&mut self, gs: &GameState, card_no: &str) {
        crate::menu::show_card_detail(
            self.display,
            self.input,
            gs,
            card_no,
        );
    }
    fn show_detail_screen(
        &mut self,
        gs: &GameState,
        art_card_no: Option<&str>,
        header: &[alloc::string::String],
        body: &str,
    ) {
        crate::menu::show_detail_screen(
            self.display,
            self.input,
            gs,
            art_card_no,
            header,
            body,
        );
    }
    fn set_actionable_cards(&mut self, card_nos: &[alloc::string::String]) {
        self.actionable.clear();
        self.actionable.extend_from_slice(card_nos);
    }
    fn set_selected_action(&mut self, desc: &str, index: usize, total: usize) {
        use alloc::string::ToString;
        self.action_line = desc.to_string();
        self.action_index = index;
        self.action_total = total;
    }
    fn render_board(&mut self, gs: &GameState) -> bool {
        match self.view {
            View::Board => self.render_board_view(gs),
            View::Actions => {
                if self.input.just_pressed(Button::Start) {
                    crate::overlay::run_start_menu(self.display, self.input, gs);
                    return true;
                }
                if self.input.just_pressed(Button::Select)
                    || self.input.just_pressed(Button::B)
                {
                    self.view = View::Board;
                }
                // Re-render the list every frame so engine-driven scrolling
                // shows live; do not consume input.
                self.display.render_action_text();
                false
            }
        }
    }
}
