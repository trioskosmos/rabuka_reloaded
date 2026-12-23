//! `DsUi` — the engine `PlatformUi` adapter for the DS port.
//!
//! Screen roles mirror the 3DS exactly:
//! - Setup/main menus (Mode, deck pick): choice lists on the BOTTOM
//!   (touch) screen — 3DS `setup.rs` draws them via `_3ds_bot_queue_*`
//!   with detail/header on top. On DS engine text goes to the bottom
//!   board text layer until the first `render_board` (match start),
//!   while the top console mirrors `render_top_menu` (title, NOW
//!   SELECTING panel with the selected item, DS-true hint line).
//! - Gameplay: header + action list on the TOP text console (`display`),
//!   graphical board (real card-art sprites + text layer) on the BOTTOM
//!   — 3DS `render.rs` top queue + `ctru_shim.c` bottom board target.
//! The engine still owns input navigation (we return `false` — not
//! consumed — so the action list stays authoritative, like the GBA
//! actions view). Touchscreen taps queue navigation like the 3DS
//! touch rows: setup-list rows route to the tapped row + confirm;
//! in gameplay, grid cells and board cards route likewise (see
//! `enqueue_tap`).
//! Language is switchable (shared picker at flow start, JP default):
//! every DS chrome string, card name and ability text resolves in the
//! picked language only — English mode never leaks Japanese and vice
//! versa (names/abilities come from the baked 3DS locale tables).
//! Choice grids draw card art on the board screen via `draw_card_image`.
//! Gameplay taps route like the 3DS board touch: tap a grid cell to
//! pick it, tap a board card to jump to its action row and confirm
//! (see `enqueue_tap`).
//! X mirrors the 3DS graphical flow's preview button (card/deck detail);
//! Select in a choice grid shows the board overlay and Start opens the
//! stats/log/zones menu, like GBA/3DS. `begin_setup` re-enters setup
//! routing every time the shared flow starts (and loops back after a
//! match), so post-match menus stay on the bottom screen.

use alloc::collections::VecDeque;
use core::cell::RefCell;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use rabuka_engine::game::platform_ui;
use rabuka_engine::game_state::GameState;
use rabuka_nitro_shared::DS_PROFILE;

use crate::board::BoardRenderer;
use crate::display::Display;
use crate::input::{Button, Input};

/// Card-detail text column width in halfwidth units: the 64px art
/// preview sits at the top screen's right edge, leaving 192px
/// (24 units) for text; 23 keeps a 1-unit gutter (3DS detail
/// layout: portrait + narrow text column).
const DETAIL_COLS: usize = 23;
/// Visible lines on the 12-line top bitmap screen.
const TOP_LINES: usize = 12;

pub struct DsUi<'a> {
    display: &'a mut Display,
    input: &'a mut Input,
    board: BoardRenderer,
    actionable: Vec<String>,
    /// Per-row backing card of the current action list (tap routing:
    /// first row backed by the tapped card). Set by
    /// `set_action_rows` each frame of the action menu.
    action_rows: Vec<Option<String>>,
    /// Per-row stage area (0 none, 1 left, 2 center, 3 right) for
    /// two-tap zone deployment. Set by `set_action_zones`.
    action_zones: Vec<u8>,
    /// Per-row baton flags (graphical baton sheet trigger data).
    action_baton: Vec<bool>,
    /// Visible row descriptions captured at action-list flush
    /// (baton sheet labels; rows scrolled off-screen stay None).
    row_descs: Vec<Option<String>>,
    /// Pending baton-sheet request (normalized card_no), set by
    /// `enqueue_tap` when the tapped card has baton rows, consumed
    /// by `poll_input`.
    tap_baton: RefCell<Option<String>>,
    /// Rematch flow memory: once the language picker has been exited
    /// once (`auto_lang`), later matches auto-confirm it (cursor
    /// already sits on the picked language via `select_language`'s
    /// initial). Mode/deck cursors restore to their last position
    /// per menu title via Down-press injection in `poll_input`
    /// (the shared flow always starts menus at index 0).
    auto_lang: bool,
    /// One-shot rematch auto-confirm: armed when the language menu
    /// appears (title transition) and spent on the first poll of that
    /// appearance. Any D-pad press or tap on the entry frame cancels
    /// it — the old code queued A every frame, so pressing Down on
    /// the entry frame moved the cursor and the queued A then
    /// confirmed the WRONG (one-down) language.
    auto_lang_pending: RefCell<bool>,
    /// Rows used by the last top-screen action-list flush (0 when the
    /// last flush went to the bottom menu): render_board places the
    /// selected-card top preview below the list when it fits.
    top_list_rows: usize,
    last_title: String,
    menu_memory: Vec<(String, usize)>,
    menu_applied_title: String,
    /// Choice-grid cells drawn this frame (tile x,y,w,h + is_cursor),
    /// for tap-to-cell routing. Reset on every clear_screen.
    grid_cells: Vec<(i32, i32, i32, i32, bool)>,
    /// Card detail texts (card_no, title, stats, ability body) for
    /// cards seen on the board, populated in `render_board` — taps
    /// have no GameState, so tap-to-inspect reads from this cache
    /// (3DS default tap behavior). Cleared on language switch.
    detail_cache: Vec<(String, String, String, String)>,
    /// Pending tap-to-inspect request (card_no), set by
    /// `enqueue_tap`, consumed by `poll_input` (which owns &mut).
    tap_detail: RefCell<Option<String>>,
    /// Multi-row card tap cycle: (normalized card_no, row index the
    /// last tap landed on). Cards with several action rows (deploy
    /// areas, baton pairings) cycle row-by-row on repeated taps and
    /// confirm on the tap past the last row. Cleared when the action
    /// list changes (`set_action_rows` mismatch) or a tap confirms.
    tap_cycle: RefCell<Option<(String, usize)>>,
    /// Manual hand-window offset (Select key cycles pages); None =
    /// snapshot auto-window (actionable-first). Reset when the
    /// action list changes.
    hand_page: RefCell<Option<usize>>,
    /// Latest link traffic counters (perf readout).
    link_tx: u64,
    link_rx: u64,
    /// Gameplay println block buffering for menu routing: lines
    /// printed since the last clear/flush. At flush, main action
    /// lists (turn header first) go to the top console as before,
    /// while choice lists (cursor row, no turn header) render on the
    /// bottom touch screen as tappable rows (3DS choice placement).
    pending_lines: Vec<String>,
    /// Last flushed block went to the bottom menu (tap row routing).
    bottom_menu: bool,
    /// True between `open_link` and the next `begin_setup`: the
    /// self-test builds/shuffles a scratch match (global RNG draws),
    /// which would desync a live link match, so it refuses then.
    in_link: bool,
    action_line: String,
    action_index: usize,
    action_total: usize,
    /// True until the first `render_board` (match start): engine text
    /// (setup menus) renders on the bottom board layer like 3DS setup.
    setup_phase: bool,
    /// Next bottom-screen text row for setup-phase `println`.
    setup_row: i32,
    /// Setup menu title captured from the first printed line (for the
    /// top detail panel, mirroring 3DS `render_top_menu`).
    setup_title: String,
    /// Whether this frame's top detail panel was already emitted.
    setup_panel_shown: bool,
    /// Next choice-grid sprite slot this frame (reset on clear).
    grid_slot: usize,
    /// Picked UI language (JP default; shared picker at flow start).
    lang: platform_ui::Lang,
    /// English ability-text lookup (unused in JP mode).
    ability_en: crate::i18n::AbilityEn,
    /// Queued synthetic presses from touchscreen taps, consumed
    /// front-first by the just_pressed accessors (RefCell: the trait
    /// accessors take &self).
    pending: RefCell<VecDeque<Button>>,
    /// Bottom-screen row of the current setup cursor (`>` line), for
    /// tap-to-row routing; -1 when unknown this frame.
    cursor_row: i32,
    /// True inside modal viewers (tap = plain A there, no row routing).
    modal: bool,
    /// swap_buffers frame count (Start-menu Perf readout).
    frames: u64,
}

impl<'a> DsUi<'a> {
    pub fn new(display: &'a mut Display, input: &'a mut Input, argv0: &str) -> Self {
        // Board first: its FrontsCache initializes NitroFS, which the
        // AbilityEn open then reuses.
        let board = BoardRenderer::new(argv0);
        let ability_en = crate::i18n::AbilityEn::new(argv0);
        DsUi {
            display,
            input,
            board,
            actionable: Vec::new(),
            action_rows: Vec::new(),
            action_zones: Vec::new(),
            action_baton: Vec::new(),
            row_descs: Vec::new(),
            tap_baton: RefCell::new(None),
            auto_lang: false,
            auto_lang_pending: RefCell::new(false),
            top_list_rows: 0,
            last_title: String::new(),
            menu_memory: Vec::new(),
            menu_applied_title: String::new(),
            grid_cells: Vec::new(),
            detail_cache: Vec::new(),
            tap_detail: RefCell::new(None),
            pending_lines: Vec::new(),
            bottom_menu: false,
            tap_cycle: RefCell::new(None),
            hand_page: RefCell::new(None),
            link_tx: 0,
            link_rx: 0,
            in_link: false,
            action_line: String::new(),
            action_index: 0,
            action_total: 0,
            setup_phase: true,
            setup_row: 0,
            setup_title: String::new(),
            setup_panel_shown: false,
            grid_slot: 0,
            lang: platform_ui::Lang::Japanese,
            ability_en,
            pending: RefCell::new(VecDeque::new()),
            cursor_row: -1,
            modal: false,
            frames: 0,
        }
    }

    fn is_jp(&self) -> bool {
        self.lang == platform_ui::Lang::Japanese
    }

    /// Pick the chrome string for the current language.
    fn tr<'s>(&self, en: &'s str, jp: &'s str) -> &'s str {
        if self.is_jp() {
            jp
        } else {
            en
        }
    }

    /// Pop the front queued tap press if it is `btn`.
    fn take_queued(&self, btn: Button) -> bool {
        let mut q = self.pending.borrow_mut();
        if q.front() == Some(&btn) {
            q.pop_front();
            true
        } else {
            false
        }
    }

    /// Queue navigation for a touchscreen tap at bottom-screen
    /// (tx, ty) px, mirroring the 3DS touch behavior per context:
    /// - modal viewers: plain A (dismiss).
    /// - setup lists: route to the tapped row, then confirm.
    /// - choice grids: route to the tapped cell, then confirm
    ///   (Left/Right move the grid cursor).
    /// - board (action list): tap a card to jump to its action row
    ///   and confirm (single-row cards execute directly; multi-row
    ///   cards — deploy areas, baton pairings — cycle on repeated
    ///   taps, confirming past the last row; with a card pending,
    ///   tapping a stage area deploys it to that area); tap a
    ///   non-actionable card to inspect it (3DS default, via the
    ///   detail cache).
    fn enqueue_tap(&self, tx: i32, ty: i32) {
        let mut q = self.pending.borrow_mut();
        if self.modal {
            q.push_back(Button::A);
            return;
        }
        if self.setup_phase || self.bottom_menu {
            // A tap on the rematch language menu is a deliberate
            // choice: cancel the one-shot auto-confirm for this
            // appearance (it would otherwise confirm row 0 first).
            if self.setup_title == "言語 / Language" {
                *self.auto_lang_pending.borrow_mut() = false;
            }
            if self.cursor_row < 0 {
                q.push_back(Button::A);
                return;
            }
            let tapped = (ty / 8).clamp(1, 23);
            let delta = tapped - self.cursor_row;
            if delta > 0 {
                for _ in 0..delta {
                    q.push_back(Button::Down);
                }
            } else if delta < 0 {
                for _ in 0..(-delta) {
                    q.push_back(Button::Up);
                }
            }
            q.push_back(Button::A);
            return;
        }
        // Hand-label tap (row 16, cols 1..=12) pages the hand window,
        // same as the Select key.
        if ty / 8 == 16 && (1..=12).contains(&(tx / 8)) {
            self.cycle_hand_page();
            return;
        }
        if !self.grid_cells.is_empty() {
            let (gx, gy) = (tx / 8, ty / 8);
            let tapped = self
                .grid_cells
                .iter()
                .position(|&(x, y, w, h, _)| gx >= x && gx < x + w && gy >= y && gy < y + h);
            let cursor = self.grid_cells.iter().position(|&(_, _, _, _, c)| c);
            if let (Some(t), Some(c)) = (tapped, cursor) {
                if t == c {
                    // Tap the cursor cell again: inspect it (engine
                    // grid treats X like R = card detail) instead of
                    // confirming.
                    q.push_back(Button::X);
                } else {
                    let delta = t as i32 - c as i32;
                    if delta > 0 {
                        for _ in 0..delta {
                            q.push_back(Button::Right);
                        }
                    } else if delta < 0 {
                        for _ in 0..(-delta) {
                            q.push_back(Button::Left);
                        }
                    }
                    q.push_back(Button::A);
                }
            }
            return;
        }
        // Two-tap zone deploy: with a card tap pending (tap_cycle),
        // tapping one of our stage areas executes that card's row for
        // the area (normal or baton variant), like tapping the zone
        // slot on 3DS after picking the hand card.
        if let Some(zone) = self.board.stage_zone_at(tx, ty) {
            let pending = self.tap_cycle.borrow().clone();
            if let Some((cyc_card, _)) = pending {
                let target = self
                    .action_rows
                    .iter()
                    .enumerate()
                    .find(|(i, r)| {
                        r.as_deref()
                            .map(|n| rabuka_nitro_shared::normalize_card_no(n))
                            == Some(cyc_card.clone())
                            && self.action_zones.get(*i) == Some(&zone)
                    })
                    .map(|(i, _)| i);
                if let Some(idx) = target {
                    let delta = idx as i32 - self.action_index as i32;
                    if delta > 0 {
                        for _ in 0..delta {
                            q.push_back(Button::Down);
                        }
                    } else if delta < 0 {
                        for _ in 0..(-delta) {
                            q.push_back(Button::Up);
                        }
                    }
                    q.push_back(Button::A);
                    *self.tap_cycle.borrow_mut() = None;
                    return;
                }
            }
        }
        if let Some(cn) = self.board.tap_slot_at(tx, ty) {
            let want = rabuka_nitro_shared::normalize_card_no(&cn);
            let rows_for: Vec<usize> = self
                .action_rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.as_deref()
                        .map(|n| rabuka_nitro_shared::normalize_card_no(n))
                        == Some(want.clone())
                })
                .map(|(i, _)| i)
                .collect();
            if rows_for.is_empty() {
                *self.tap_cycle.borrow_mut() = None;
                *self.tap_detail.borrow_mut() = Some(cn);
                return;
            }
            // Baton variants exist for this card: open the graphical
            // sheet instead of tap-cycling blind through the rows.
            if rows_for
                .iter()
                .any(|&i| self.action_baton.get(i) == Some(&true))
            {
                *self.tap_cycle.borrow_mut() = None;
                *self.tap_baton.borrow_mut() = Some(want);
                return;
            }
            // Single row: jump + confirm (direct execution, like a
            // 3DS tap-to-play). Multiple rows (deploy areas, baton
            // pairings): cycle through them on repeated taps of the
            // same card, confirming on the tap past the last row —
            // the DS counterpart of walking the baton sheet's options.
            let (target, confirm) = if rows_for.len() == 1 {
                (rows_for[0], true)
            } else {
                let prev = self.tap_cycle.borrow().clone();
                match prev {
                    Some((c, p)) if c == want && rows_for.contains(&p) => {
                        let pos = rows_for.iter().position(|&i| i == p).unwrap();
                        if pos + 1 >= rows_for.len() {
                            (p, true)
                        } else {
                            (rows_for[pos + 1], false)
                        }
                    }
                    _ => (rows_for[0], false),
                }
            };
            if confirm {
                *self.tap_cycle.borrow_mut() = None;
            } else {
                *self.tap_cycle.borrow_mut() = Some((want, target));
            }
            let delta = target as i32 - self.action_index as i32;
            if delta > 0 {
                for _ in 0..delta {
                    q.push_back(Button::Down);
                }
            } else if delta < 0 {
                for _ in 0..(-delta) {
                    q.push_back(Button::Up);
                }
            }
            if confirm {
                q.push_back(Button::A);
            }
        }
    }

    /// Card detail title in the current language (EN names come from
    /// the baked names table; a missing name falls back to the card
    /// number alone — never the Japanese name in EN mode).
    /// Flush the buffered gameplay println block: main action lists
    /// (turn header first line) and non-menu text go to the top
    /// console; choice lists (a " >" cursor row, no turn header)
    /// render on the bottom touch screen via the setup-row renderer
    /// so their rows are tappable. Modal viewers bypass buffering
    /// in `println` and never reach here with content.
    fn flush_pending(&mut self) {
        if self.pending_lines.is_empty() {
            return;
        }
        let lines = core::mem::take(&mut self.pending_lines);
        let turn_header = lines.first().is_some_and(|l| {
            l.contains("ターン") || l.starts_with("Turn ") || l.starts_with("TURN ")
        });
        let has_cursor = lines.iter().any(|l| l.trim_start().starts_with('>'));
        if turn_header || !has_cursor {
            self.bottom_menu = false;
            self.top_list_rows = lines.len();
            if turn_header {
                // Capture visible action-row descriptions for the
                // baton sheet (rows are lines[3..], cursor line gives
                // the scroll offset against `action_index`). Entries
                // accumulate across frames (scrolling visits new
                // windows; set_selected_action fills the cursor row);
                // a resize preserves what was already captured.
                if let Some(ci) = lines.iter().position(|l| l.trim_start().starts_with('>')) {
                    if ci >= 3 {
                        let scroll = self.action_index.saturating_sub(ci - 3);
                        if self.row_descs.len() != self.action_rows.len() {
                            let mut grown = alloc::vec![None; self.action_rows.len()];
                            for (i, d) in self.row_descs.iter().enumerate() {
                                if i < grown.len() {
                                    grown[i] = d.clone();
                                }
                            }
                            self.row_descs = grown;
                        }
                        for (j, l) in lines.iter().enumerate().skip(3) {
                            if l.starts_with("..") {
                                break;
                            }
                            let gi = scroll + (j - 3);
                            if gi < self.row_descs.len() {
                                let desc =
                                    l.chars().skip(2).collect::<String>().trim().to_string();
                                self.row_descs[gi] = Some(desc);
                            }
                        }
                    }
                }
            }
            for l in &lines {
                self.display.println(l);
            }
        } else {
            self.bottom_menu = true;
            self.top_list_rows = 0;
            self.cursor_row = -1;
            for (i, l) in lines.iter().enumerate() {
                if l.trim_start().starts_with('>') {
                    self.cursor_row = i as i32;
                }
                self.board.setup_line(i as i32, l);
            }
            self.setup_row = lines.len() as i32;
        }
    }

    fn card_title(&self, c: &rabuka_engine::card::Card) -> String {
        if self.is_jp() {
            platform_ui::card_detail_title(c)
        } else {
            match crate::i18n::english_name(c.name.as_ref()) {
                Some(en) if !en.is_empty() => alloc::format!("[{}] {}", c.card_no, en),
                _ => alloc::format!("[{}]", c.card_no),
            }
        }
    }

    /// Swap JP card names embedded in engine text (action rows,
    /// mulligan list) for their EN names in EN mode — the engine
    /// formats descriptions with JP names regardless of `ui_lang`.
    fn translate_names(&self, text: &str) -> String {
        if self.is_jp() {
            return text.to_string();
        }
        let mut out = text.to_string();
        for (jp, en) in crate::names_en_gen::NAMES_EN {
            if out.contains(jp) {
                out = out.replace(jp, en);
            }
        }
        out
    }

    /// Ability body in the current language. EN texts come from the
    /// baked ability table; untranslated abilities get an EN
    /// placeholder (Japanese text never leaks into EN mode).
    fn ability_body(&self, c: &rabuka_engine::card::Card) -> String {
        if self.is_jp() {
            return platform_ui::card_ability_text(c);
        }
        let mut out = String::new();
        for ab in c.resolved_abilities() {
            let t = ab.full_text.trim();
            if t.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(
                &self
                    .ability_en
                    .english_ability(t)
                    .unwrap_or_else(|| "[EN text unavailable]".to_string()),
            );
        }
        if out.is_empty() {
            "[EN text unavailable]".to_string()
        } else {
            out
        }
    }

    /// Deck-contents viewer (DS equivalent of 3DS DeckViewer): paged
    /// 5x2 grid of the deck's cards with real art (hand sprite slots),
    /// Up/Down switches page, any confirm/close button returns.
    fn show_deck_contents(&mut self, deck: &crate::decks_baked::DeckInfo) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        const PER_PAGE: usize = 10;
        let pages = deck.cards.len().div_ceil(PER_PAGE).max(1);
        let mut page = 0usize;
        loop {
            self.clear_screen();
            self.println(self.tr("Your Deck", "デッキ内容"));
            if self.is_jp() {
                self.println(&alloc::format!("{}（{}枚）", deck.name, deck.cards.len()));
            } else {
                self.println(&alloc::format!("{} ({} cards)", deck.name, deck.cards.len()));
            }
            self.println(self.tr("UP/DN page  A/B close", "上下:ページ A/B:閉じる"));
            for (i, cn) in deck
                .cards
                .iter()
                .skip(page * PER_PAGE)
                .take(PER_PAGE)
                .enumerate()
            {
                let x = 1 + (i % 5) as i32 * 6;
                let y = 3 + (i / 5) as i32 * 7;
                let _ = self.board.draw_grid_card(i, cn, x, y, 5, 6, 0);
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_down() {
                page = (page + 1) % pages;
            } else if self.just_pressed_up() {
                page = (page + pages - 1) % pages;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_l()
                || self.just_pressed_r()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// Graphical baton sheet (3DS `game/baton.rs` counterpart): lists
    /// every action row for the tapped card (normal + baton variants
    /// per area) with the card's art preview on the top screen.
    /// D-pad/tap moves the sheet cursor, A/tap confirms — the choice
    /// is queued back into the engine's action list, which executes
    /// it. B closes without picking. Input is read raw (bypassing
    /// `poll_input`'s tap queueing) so sheet presses never leak into
    /// the underlying list.
    fn cycle_hand_page(&self) {
        let total = self.board.hand_total();
        let step = rabuka_nitro_shared::board::HAND_VISIBLE;
        if total <= step {
            return;
        }
        let cur = self.hand_page.borrow().unwrap_or(self.board.hand_offset());
        *self.hand_page.borrow_mut() = Some(if cur + step >= total { 0 } else { cur + step });
    }

    fn toggle_multi(selected: &mut Vec<usize>, ipos: usize, dimmed: &[bool], target: usize) {
        if dimmed.get(ipos).copied().unwrap_or(false) {
            return;
        }
        if let Some(p) = selected.iter().position(|&i| i == ipos) {
            selected.remove(p);
        } else if selected.len() < target {
            selected.push(ipos);
        }
    }

    fn step_multi_cursor(cur: usize, len: usize, dimmed: &[bool], down: bool) -> usize {
        if len == 0 {
            return 0;
        }
        let mut i = cur;
        for _ in 0..len {
            i = if down {
                (i + 1) % len
            } else if i == 0 {
                len - 1
            } else {
                i - 1
            };
            if !dimmed.get(i).copied().unwrap_or(false) {
                return i;
            }
        }
        cur
    }

    /// Art-grid multi-select for non-hand zones (`SelectCard`
    /// count>1 where the board cannot show the pool): paged card
    /// cells (5/page, engine grid layout), tap/D-pad toggles,
    /// auto-completes at `count`, B skips when allowed. Returns the
    /// chosen item positions, or None for skip.
    fn select_grid_multi(
        &mut self,
        items: &[String],
        card_nos: &[String],
        dimmed: &[bool],
        prompt: &str,
        count: usize,
        allow_skip: bool,
    ) -> Option<Vec<usize>> {
        use platform_ui::PlatformUi as _;
        let target = count.min(items.len());
        let is_dimmed = |i: usize| dimmed.get(i).copied().unwrap_or(false);
        let was_setup = self.setup_phase;
        self.setup_phase = false;
        let was_modal = self.modal;
        self.modal = true;
        let mut selected: Vec<usize> = Vec::new();
        let mut cursor = (0..items.len()).find(|&i| !is_dimmed(i)).unwrap_or(0);
        let outcome: Option<Vec<usize>> = loop {
            self.clear_screen();
            self.display.println(prompt);
            self.display.println(&alloc::format!(
                "{}/{} {}",
                selected.len(),
                target,
                if self.is_jp() { "選択中" } else { "selected" }
            ));
            if allow_skip {
                self.display
                    .println(if self.is_jp() { "B:中止" } else { "B:Skip" });
            }
            if !selected.is_empty() {
                let names: Vec<String> = selected
                    .iter()
                    .filter_map(|&i| items.get(i).cloned())
                    .collect();
                self.display.println(&names.join(", "));
            }
            let page = cursor / 5;
            for k in 0..5usize {
                let i = page * 5 + k;
                if i >= items.len() {
                    break;
                }
                let mut flag = 0usize;
                if i == cursor {
                    flag |= 1;
                }
                if is_dimmed(i) {
                    flag |= 2;
                }
                if selected.contains(&i) {
                    flag |= 4;
                }
                self.draw_card_image(&card_nos[i], 2 + (k as i32) * 5, 13, 5, 6, flag);
            }
            self.swap_buffers();
            self.input.poll();
            let tapped = self.input.take_tap().and_then(|(tx, ty)| {
                let (gx, gy) = (tx / 8, ty / 8);
                self.grid_cells
                    .iter()
                    .position(|&(x, y, w, h, _)| gx >= x && gx < x + w && gy >= y && gy < y + h)
                    .map(|k| page * 5 + k)
            });
            let mut done: Option<Option<Vec<usize>>> = None;
            if let Some(i) = tapped {
                if i < items.len() {
                    cursor = i;
                    Self::toggle_multi(&mut selected, i, dimmed, target);
                    if selected.len() >= target {
                        done = Some(Some(selected.clone()));
                    }
                }
            } else if self.input.just_pressed(Button::Left) {
                cursor = Self::step_multi_cursor(cursor, items.len(), dimmed, false);
            } else if self.input.just_pressed(Button::Right) {
                cursor = Self::step_multi_cursor(cursor, items.len(), dimmed, true);
            } else if self.input.just_pressed(Button::Up)
                || self.input.just_pressed(Button::Down)
            {
                let down = self.input.just_pressed(Button::Down);
                let col = cursor % 5;
                let rows = items.len().div_ceil(5);
                let row = cursor / 5;
                let new_row = if down {
                    (row + 1) % rows
                } else {
                    (row + rows - 1) % rows
                };
                cursor = (new_row * 5 + col).min(items.len() - 1);
                if is_dimmed(cursor) {
                    cursor = Self::step_multi_cursor(cursor, items.len(), dimmed, true);
                }
            } else if self.input.just_pressed(Button::A) {
                Self::toggle_multi(&mut selected, cursor, dimmed, target);
                if selected.len() >= target {
                    done = Some(Some(selected.clone()));
                }
            } else if self.input.just_pressed(Button::B) && allow_skip {
                done = Some(None);
            }
            if let Some(d) = done {
                break d;
            }
            self.wait_vblank();
        };
        self.modal = was_modal;
        self.setup_phase = was_setup;
        outcome
    }

    fn show_baton_sheet(&mut self, want: &str) {
        use platform_ui::PlatformUi as _;
        let rows_for: Vec<usize> = self
            .action_rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.as_deref()
                    .map(|n| rabuka_nitro_shared::normalize_card_no(n))
                    == Some(want.to_string())
            })
            .map(|(i, _)| i)
            .collect();
        if rows_for.is_empty() {
            return;
        }
        let card_raw = self.action_rows[rows_for[0]]
            .clone()
            .unwrap_or_default();
        // Snapshot variant data up front: the sheet loop's
        // clear_screen wipes action_rows/zones/baton/descs.
        let variants: Vec<(usize, String, u8, bool)> = rows_for
            .iter()
            .map(|&ri| {
                (
                    ri,
                    self.row_descs
                        .get(ri)
                        .and_then(|d| d.clone())
                        .unwrap_or_default(),
                    self.action_zones.get(ri).copied().unwrap_or(0),
                    self.action_baton.get(ri) == Some(&true),
                )
            })
            .collect();
        let was_modal = self.modal;
        self.modal = true;
        let mut sel = rows_for
            .iter()
            .position(|&i| i == self.action_index)
            .unwrap_or(0);
        let mut chosen: Option<usize> = None;
        loop {
            self.clear_screen();
            let _ = self.board.show_top_preview(&card_raw, 23, 5);
            self.board.setup_line(0, &card_raw);
            for (k, (_, desc, zone, baton)) in variants.iter().enumerate() {
                let desc = desc.as_str();
                let zone_name = match *zone {
                    1 => self.tr("Left", "左"),
                    2 => self.tr("Center", "センター"),
                    3 => self.tr("Right", "右"),
                    _ => "",
                };
                let baton_mark = if *baton { " [BATON]" } else { "" };
                let body = if desc.is_empty() {
                    alloc::format!("{}{}", zone_name, baton_mark)
                } else {
                    alloc::format!("{} {}{}{}", desc, zone_name, " ", baton_mark)
                        .trim_end()
                        .to_string()
                };
                let label = alloc::format!(
                    "{}{}",
                    if k == sel { "> " } else { "  " },
                    body
                );
                self.board.setup_line(1 + k as i32, &label);
            }
            self.swap_buffers();
            self.input.poll();
            let mut tapped: Option<usize> = None;
            if let Some((_, ty)) = self.input.take_tap() {
                let r = ty / 8 - 1;
                if r >= 0 && (r as usize) < rows_for.len() {
                    tapped = Some(r as usize);
                }
            }
            if self.input.just_pressed(Button::Up) {
                sel = if sel == 0 {
                    rows_for.len() - 1
                } else {
                    sel - 1
                };
            } else if self.input.just_pressed(Button::Down) {
                sel = (sel + 1) % rows_for.len();
            } else if self.input.just_pressed(Button::B) {
                break;
            } else if self.input.just_pressed(Button::A) || tapped.is_some() {
                if let Some(t) = tapped {
                    sel = t;
                }
                chosen = Some(rows_for[sel]);
                break;
            }
            self.wait_vblank();
        }
        self.modal = was_modal;
        self.board.hide_top_preview();
        if let Some(idx) = chosen {
            let delta = idx as i32 - self.action_index as i32;
            let mut q = self.pending.borrow_mut();
            if delta > 0 {
                for _ in 0..delta {
                    q.push_back(Button::Down);
                }
            } else if delta < 0 {
                for _ in 0..(-delta) {
                    q.push_back(Button::Up);
                }
            }
            q.push_back(Button::A);
            *self.tap_cycle.borrow_mut() = None;
        }
    }

    /// Tap-to-inspect detail screen from the render-time cache (no
    /// GameState at tap time; see `detail_cache`). Mirrors
    /// `show_detail_screen`'s loop without the gs lookup.
    fn show_cached_detail(&mut self, card_no: &str) {
        use platform_ui::PlatformUi as _;
        let Some((_, title, stats, body)) = self
            .detail_cache
            .iter()
            .find(|e| e.0 == card_no)
            .cloned()
        else {
            return;
        };
        let was_setup = self.setup_phase;
        self.setup_phase = false;
        let was_modal = self.modal;
        self.modal = true;
        // Detail column layout (3DS parity): title + stats + body
        // wrapped to the narrow column beside the art preview; the
        // bottom board stays frozen behind (clear_top_screen).
        let mut lines: Vec<String> = Vec::new();
        if !title.trim().is_empty() {
            lines.extend(crate::display::wrap_units(title.trim(), DETAIL_COLS));
        }
        if !stats.trim().is_empty() {
            lines.extend(crate::display::wrap_units(stats.trim(), DETAIL_COLS));
        }
        lines.extend(crate::display::wrap_units(&body, DETAIL_COLS));
        let mut off = 0usize;
        // Hint row + 11 detail lines fill the 12-line top screen.
        const H: usize = TOP_LINES - 1;
        loop {
            self.clear_top_screen();
            self.board.show_top_preview_px(card_no, 192, 16);
            self.println(rabuka_engine::game::language::scroll_hint(self.lang));
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                break;
            }
            self.wait_vblank();
        }
        self.setup_phase = was_setup;
        self.modal = was_modal;
    }

    /// Game-log sub-viewer for the Start menu (newest last; Up/Down
    /// scroll a line, Left/Right page, A/B/Start closes).
    fn show_game_log(&mut self, gs: &GameState) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        let mut lines: Vec<String> = Vec::new();
        for entry in &gs.rule_log {
            lines.extend(crate::display::wrap_units(entry, crate::display::COLS));
        }
        if lines.is_empty() {
            lines.push(String::from(self.tr("(empty)", "(空)")));
        }
        // Title line + H log lines fill the 12-line top screen; the
        // board stays frozen below (clear_top_screen).
        const H: usize = TOP_LINES - 1;
        let mut off = lines.len().saturating_sub(H);
        loop {
            self.clear_top_screen();
            self.board.hide_top_preview();
            self.println(
                self.tr(
                    "GAME LOG  UP/DN line  L/R page  A/B close",
                    "ゲームログ 上下:行 L/R:頁 A:閉じる",
                ),
            );
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_left() {
                off = off.saturating_sub(H);
            } else if self.just_pressed_right() {
                off = (off + H).min(lines.len().saturating_sub(H));
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// On-device self-test (Start menu; DS-scale counterpart of the
    /// 3DS `Testing` phase). The full card DB does not fit DS RAM, so
    /// checks run on the union of the first two baked decks: blob
    /// load, ability attachment, match build (incl. default energy),
    /// and a few executed actions. Refuses during link matches —
    /// building a scratch match draws the shared RNG and would
    /// desync lockstep.
    fn show_self_test(&mut self) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        let ja = self.is_jp();
        let mut lines: Vec<String> = Vec::new();
        lines.push(
            self.tr("SELF-TEST (DS scale)", "自己診断(DS版)")
                .to_string(),
        );
        if self.in_link {
            lines.push(
                self.tr(
                    "Unavailable during link matches (RNG sync).",
                    "対戦中は不可(RNG同期ずれ防止)",
                )
                .to_string(),
            );
        } else {
            let decks = crate::decks_baked::DECKS;
            let d0 = &decks[0];
            let d1 = if decks.len() > 1 { &decks[1] } else { d0 };
            let cards =
                rabuka_nitro_shared::load_deck_cards_from_blob(&[d0.cards, d1.cards]);
            lines.push(if ja {
                alloc::format!("カード: {}枚", cards.len())
            } else {
                alloc::format!("CARDS: {} loaded", cards.len())
            });
            let with_ab = cards
                .iter()
                .filter(|c| c.resolved_abilities().count() > 0)
                .count();
            lines.push(if ja {
                alloc::format!(
                    "能力付き: {}/{} {}",
                    with_ab,
                    cards.len(),
                    if with_ab > 0 { "OK" } else { "NG!" }
                )
            } else {
                alloc::format!(
                    "ABILITIES: {}/{} {}",
                    with_ab,
                    cards.len(),
                    if with_ab > 0 { "OK" } else { "FAIL!" }
                )
            });
            let p1: Vec<&str> = d0.cards.to_vec();
            let p2: Vec<&str> = d1.cards.to_vec();
            let mut gs = rabuka_engine::game::match_runner::build_match_state(&p1, &p2, cards);
            let energy_ok = !gs.player1.energy_deck.cards.is_empty()
                && !gs.player2.energy_deck.cards.is_empty();
            lines.push(if ja {
                alloc::format!(
                    "試合構築: OK エネルギー{}",
                    if energy_ok { "OK" } else { "NG!" }
                )
            } else {
                alloc::format!(
                    "MATCH BUILD: OK  ENERGY {}",
                    if energy_ok { "OK" } else { "FAIL!" }
                )
            });
            let mut acted = 0usize;
            for _ in 0..20 {
                rabuka_engine::game::game_setup::settle_auto(&mut gs);
                if gs.game_result != rabuka_engine::game_state::GameResult::Ongoing {
                    break;
                }
                let acts = rabuka_engine::game::game_setup::generate_possible_actions(&gs);
                let pick = acts.iter().find(|a| {
                    !matches!(
                        a.action_type,
                        rabuka_engine::game::game_setup::ActionType::MulliganHeader
                            | rabuka_engine::game::game_setup::ActionType::LiveCardHeader
                    )
                });
                match pick {
                    Some(a) => {
                        let a = a.clone();
                        let _ =
                            rabuka_engine::game::game_setup::execute_action(&mut gs, &a);
                        acted += 1;
                    }
                    None => break,
                }
            }
            lines.push(if ja {
                alloc::format!("実行アクション: {} OK", acted)
            } else {
                alloc::format!("ACTIONS EXECUTED: {} OK", acted)
            });
            lines.push(
                self.tr("SELF-TEST DONE", "自己診断 終了").to_string(),
            );
        }
        let mut off = 0usize;
        const H: usize = TOP_LINES;
        loop {
            self.clear_top_screen();
            self.board.hide_top_preview();
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// Controls guide (Start menu; the DS counterpart of the 3DS
    /// ControlGuide setup screen): static bilingual lines, scrollable.
    fn show_controls(&mut self) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        let raw: &[(&str, &str)] = &[
            ("CONTROLS", "操作説明"),
            ("D-Pad: select / scroll", "十字:選択/スクロール"),
            ("A: confirm", "A:決定"),
            ("B: back / abort wait", "B:戻る/待機中止"),
            ("X/R: card detail  L: action detail", "X/R:カード詳細 L:行動詳細"),
            ("Start: menu  Select(grid): board", "Start:メニュー Select:盤面表示"),
            ("Tap card: use / pick it", "タップ:カード使用/選択"),
            ("Tap other card: inspect it", "タップ:他のカード=詳細"),
        ];
        let lines: Vec<String> = raw
            .iter()
            .map(|(en, jp)| self.tr(en, jp).to_string())
            .collect();
        let mut off = 0usize;
        const H: usize = TOP_LINES;
        loop {
            self.clear_top_screen();
            self.board.hide_top_preview();
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_left() {
                off = off.saturating_sub(H);
            } else if self.just_pressed_right() {
                off = (off + H).min(lines.len().saturating_sub(H));
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// Zone-contents sub-viewer for the Start menu: paged 5x2 grid of
    /// card art on the bottom board (hidden zones render faceless
    /// "????" boxes — identities never reach the art loader).
    fn show_zone_grid(&mut self, gs: &GameState, title: &str, cards: &[i16], hidden: bool) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        const PER_PAGE: usize = 10;
        let pages = cards.len().div_ceil(PER_PAGE).max(1);
        let mut page = 0usize;
        loop {
            self.clear_screen();
            self.println(title);
            if cards.is_empty() {
                self.println(self.tr("(empty)  A/B back", "(空) A/B:戻る"));
            } else if self.is_jp() {
                self.println(&alloc::format!(
                    "{}枚 上下:ページ A/B:戻る",
                    cards.len()
                ));
            } else {
                self.println(&alloc::format!(
                    "{} cards  UP/DN page  A/B back",
                    cards.len()
                ));
            }
            // The grid is drawn in BOTH languages: it used to live inside the
            // English `else`, so Japanese mode (the default) printed a title
            // and a count over a just-cleared board.
            if !cards.is_empty() {
                for (i, &cid) in cards
                    .iter()
                    .skip(page * PER_PAGE)
                    .take(PER_PAGE)
                    .enumerate()
                {
                    let x = 1 + (i % 5) as i32 * 6;
                    let y = 3 + (i / 5) as i32 * 7;
                    if hidden {
                        self.board.draw_card_box(x, y, 5, 6, "????", false);
                    } else if let Some(c) = gs.card_database.get_card(cid) {
                        let _ = self.board.draw_grid_card(i, &c.card_no, x, y, 5, 6, 0);
                    }
                }
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_down() {
                page = (page + 1) % pages;
            } else if self.just_pressed_up() {
                page = (page + pages - 1) % pages;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// One pairing-wait iteration: show `status`, poll input.
    /// Returns false when B was pressed (abort pairing).
    fn link_poll_abort(&mut self, status: &str) -> bool {
        use platform_ui::PlatformUi as _;
        self.clear_screen();
        self.println(status);
        self.swap_buffers();
        self.poll_input();
        !self.just_pressed_b()
    }

    /// Perf readout for the Start menu (DS-scale counterpart of the
    /// 3DS PerfStats overlay): rendered frames + free-running timer
    /// seconds (TM0 prescaler 64 @ 33.554432 MHz ≈ 524288 ticks/s).
    fn show_perf(&mut self) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        loop {
            self.clear_top_screen();
            self.board.hide_top_preview();
            // ~60fps vblank-paced frames; the TM0 tick register is
            // 16-bit and wraps constantly, so frames are the clock.
            let secs = self.frames / 60;
            // Heap from picolibc sbrk (shim): used since __end__, free
            // to __eheap_end. -1 = readout unavailable (line omitted).
            let heap_used = unsafe { crate::ffi::nds_heap_used() };
            let heap_free = unsafe { crate::ffi::nds_heap_free() };
            if self.is_jp() {
                self.println(&alloc::format!("性能 フレーム{} 秒~{}", self.frames, secs));
                if heap_used >= 0 {
                    self.println(&alloc::format!(
                        "ヒープ 使用約{}K 空き約{}K",
                        heap_used / 1024,
                        heap_free.max(0) / 1024
                    ));
                }
                if self.link_tx + self.link_rx > 0 {
                    self.println(&alloc::format!("通信 tx:{} rx:{}", self.link_tx, self.link_rx));
                }
                self.println("A/B:閉じる");
            } else {
                self.println(&alloc::format!(
                    "PERF frames {}  seconds ~{}",
                    self.frames, secs
                ));
                if heap_used >= 0 {
                    self.println(&alloc::format!(
                        "HEAP used ~{}K free ~{}K",
                        heap_used / 1024,
                        heap_free.max(0) / 1024
                    ));
                }
                if self.link_tx + self.link_rx > 0 {
                    self.println(&alloc::format!("LINK tx:{} rx:{}", self.link_tx, self.link_rx));
                }
                self.println("A/B close");
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }

    /// Top-screen-only clear for modal text viewers (card detail,
    /// game log, self-test, controls, perf, list detail): the
    /// bottom board picture STAYS visible, frozen (3DS detail
    /// parity — its board is never cleared by detail screens; the
    /// next render_board redraws it live). Sprite VRAM/tilemap are
    /// left untouched; only the top text + routing state resets.
    fn clear_top_screen(&mut self) {
        self.pending_lines.clear();
        self.bottom_menu = false;
        self.display.clear();
        self.grid_cells.clear();
        self.setup_row = 0;
        self.setup_title.clear();
        self.setup_panel_shown = false;
        self.grid_slot = 0;
        self.cursor_row = -1;
    }
}

impl<'a> platform_ui::PlatformUi for DsUi<'a> {
    fn clear_screen(&mut self) {
        // Rematch memory capture: the frame being cleared holds the
        // last cursor position of the menu that just showed. (The
        // language auto-confirm flag is set on title transition in
        // `println` instead — capturing it here would fire on the
        // second frame of the FIRST language showing.)
        if self.cursor_row >= 1
            && matches!(
                self.setup_title.as_str(),
                "モード" | "Mode" | "あなたのデッキ" | "Your Deck" | "相手のデッキ" | "P2 Deck"
            )
        {
            let idx = (self.cursor_row - 1) as usize;
            match self.menu_memory.iter_mut().find(|(t, _)| *t == self.setup_title) {
                Some(e) => e.1 = idx,
                None => self
                    .menu_memory
                    .push((self.setup_title.clone(), idx)),
            }
        }
        self.pending_lines.clear();
        self.bottom_menu = false;
        self.display.clear();
        // Bottom (board) screen starts clean too (choice grids draw
        // their boxes fresh each frame; render_board repaints the board).
        self.board.clear();
        self.grid_cells.clear();
        self.action_rows.clear();
        self.action_zones.clear();
        self.action_baton.clear();
        self.setup_row = 0;
        self.setup_title.clear();
        self.setup_panel_shown = false;
        self.grid_slot = 0;
        self.cursor_row = -1;
    }
    fn println(&mut self, text: &str) {
        if self.setup_phase {
            // Setup/main menus: choices on the BOTTOM screen (3DS
            // `setup.rs` bot queue), drawn with the board text layer.
            // Top screen mirrors 3DS `render_top_menu`: title line,
            // then a detail panel (blank / NOW SELECTING / selected /
            // DS-true hint) emitted once per frame on the first cursor
            // row of the three match_runner setup menus.
            for line in text.split('\n') {
                if self.setup_row == 0 {
                    if self.last_title == "言語 / Language" && line != self.last_title.as_str() {
                        self.auto_lang = true;
                    }
                    // Arm the one-shot auto-confirm only on the
                    // transition INTO the language menu (first frame
                    // of this appearance), never per-frame.
                    if line == "言語 / Language"
                        && self.last_title != "言語 / Language"
                        && self.auto_lang
                    {
                        *self.auto_lang_pending.borrow_mut() = true;
                    }
                    self.last_title = alloc::string::String::from(line);
                    self.setup_title = alloc::string::String::from(line);
                    self.display.println(line);
                } else if !self.setup_panel_shown
                    && line.trim_start().starts_with('>')
                    && matches!(
                        self.setup_title.as_str(),
                        "Mode" | "モード" | "Your Deck" | "あなたのデッキ" | "P2 Deck" | "相手のデッキ"
                    )
                {
                    self.setup_panel_shown = true;
                    let sel = line.trim_start().trim_start_matches('>');
                    let is_mode_title =
                        matches!(self.setup_title.as_str(), "Mode" | "モード");
                    // Subtitle line (3DS top panel): DECK n/N for deck
                    // menus (index derived from the selected name),
                    // blank for Mode.
                    let subtitle = if is_mode_title {
                        alloc::string::String::new()
                    } else {
                        match crate::decks_baked::DECKS
                            .iter()
                            .position(|d| d.name == sel.trim())
                        {
                            Some(i) => {
                                if self.is_jp() {
                                    alloc::format!(
                                        "デッキ {}/{}",
                                        i + 1,
                                        crate::decks_baked::DECKS.len()
                                    )
                                } else {
                                    alloc::format!(
                                        "DECK {}/{}",
                                        i + 1,
                                        crate::decks_baked::DECKS.len()
                                    )
                                }
                            }
                            None => alloc::string::String::new(),
                        }
                    };
                    self.display.println(&subtitle);
                    self.display.println(self.tr("NOW SELECTING", "選択中"));
                    self.display.println(&alloc::format!(" >{}", sel));
                    self.display.println(
                        if is_mode_title {
                            self.tr(
                                "UP/DOWN move  A/START ok  TAP=A",
                                "上下:移動 A/START:決定 タップ=A",
                            )
                        } else {
                            self.tr(
                                "UP/DOWN select  A ok  L/R/X detail",
                                "上下:選択 A:決定 L/R/X:詳細",
                            )
                        },
                    );
                    // Top detail panel art (3DS `render_top_menu` card
                    // slot): first card of the selected deck, upscaled
                    // on the main-engine preview sprite. Bottom-right
                    // (rows 16-23) — the panel text lives in rows 0-4,
                    // and the old (23,5) slot overlapped long deck
                    // names on the right at small rows.
                    if matches!(
                        self.setup_title.as_str(),
                        "Your Deck" | "あなたのデッキ" | "P2 Deck" | "相手のデッキ"
                    ) {
                        if let Some(deck) = crate::decks_baked::DECKS
                            .iter()
                            .find(|d| d.name == sel.trim())
                        {
                            if let Some(first) = deck.cards.first() {
                                let _ = self.board.show_top_preview(first, 24, 16);
                            }
                        }
                    }
                }
                if line.trim_start().starts_with('>') {
                    self.cursor_row = self.setup_row;
                }
                if self.setup_row < 24 {
                    self.board.setup_line(self.setup_row, line);
                }
                self.setup_row += 1;
            }
        } else {
            let owned = self.translate_names(text);
            if self.modal {
                self.display.println(&owned);
            } else {
                // Buffer the block; flush (top vs bottom routing)
                // happens at swap_buffers/render_board/poll_input.
                self.pending_lines.push(owned);
            }
        }
    }

    fn swap_buffers(&mut self) {
        self.flush_pending();
        self.frames += 1;
        // Wait for vblank FIRST (display.swap_buffers waits, then
        // flips the top bitmap buffer), then flip the bottom
        // tilemap + flush sprite-tile uploads + push sprite OAM,
        // all inside vblank. Any of these mid-scanout tears a
        // visible frame (the flicker users reported).
        self.display.swap_buffers();
        self.board.present();
        self.board.flush_uploads();
        unsafe { crate::ffi::nds_oam_update() }
    }
    fn poll_input(&mut self) {
        self.flush_pending();
        self.input.poll();
        // Taps enqueue BEFORE the rematch auto-confirm below: a tap on
        // the language menu's entry frame must cancel the auto-confirm
        // (enqueue_tap clears it), not race it.
        if let Some((tx, ty)) = self.input.take_tap() {
            self.enqueue_tap(tx, ty);
        }
        // Rematch flow: auto-confirm the language picker after the
        // first-ever pick, and restore mode/deck cursors once per
        // menu appearance (see `auto_lang` field doc).
        if self.setup_phase && !self.modal {
            if self.auto_lang && self.setup_title == "言語 / Language" {
                // One-shot: spend the pending flag on this first poll
                // of the appearance. A D-pad press this same frame
                // means the user is choosing deliberately — cancel
                // instead of confirming wherever the cursor lands.
                if self.auto_lang_pending.replace(false) {
                    let user_choosing = self.input.just_pressed(Button::Up)
                        || self.input.just_pressed(Button::Down)
                        || self.input.just_pressed(Button::Left)
                        || self.input.just_pressed(Button::Right);
                    if !user_choosing {
                        self.pending.borrow_mut().push_back(Button::A);
                    }
                }
            } else if matches!(
                self.setup_title.as_str(),
                "モード" | "Mode" | "あなたのデッキ" | "Your Deck" | "相手のデッキ" | "P2 Deck"
            ) && self.menu_applied_title != self.setup_title
            {
                let title = self.setup_title.clone();
                self.menu_applied_title = title.clone();
                if let Some(idx) = self
                    .menu_memory
                    .iter()
                    .find(|(t, _)| *t == title)
                    .map(|e| e.1)
                {
                    let mut q = self.pending.borrow_mut();
                    for _ in 0..idx {
                        q.push_back(Button::Down);
                    }
                }
            }
        }
        // Manual hand paging: Select cycles the hand window through
        // the full hand (the snapshot otherwise windows around the
        // first actionable card and the tail stays invisible).
        // Grids/lists/modal viewers keep their own Select meaning.
        if !self.setup_phase
            && !self.modal
            && !self.bottom_menu
            && self.grid_cells.is_empty()
            && self.input.just_pressed(Button::Select)
        {
            self.cycle_hand_page();
        }
        // Y opens the baton sheet for the selected row's card
        // (keyboard counterpart of tapping the hand card; select_action
        // does not consume Y).
        if !self.setup_phase
            && !self.modal
            && !self.bottom_menu
            && self.grid_cells.is_empty()
            && self.input.just_pressed(Button::Y)
        {
            if let Some(card) = self.action_rows.get(self.action_index).and_then(|r| r.clone()) {
                let want = rabuka_nitro_shared::normalize_card_no(&card);
                let has_baton = self.action_rows.iter().enumerate().any(|(i, r)| {
                    r.as_deref()
                        .map(|n| rabuka_nitro_shared::normalize_card_no(n))
                        == Some(want.clone())
                        && self.action_baton.get(i) == Some(&true)
                });
                if has_baton {
                    *self.tap_baton.borrow_mut() = Some(want);
                }
            }
        }
        let detail_req = self.tap_detail.borrow_mut().take();
        if let Some(cn) = detail_req {
            self.show_cached_detail(&cn);
        }
        let baton_req = self.tap_baton.borrow_mut().take();
        if let Some(want) = baton_req {
            self.show_baton_sheet(&want);
        }
    }
    fn just_pressed_a(&self) -> bool {
        self.input.just_pressed(Button::A) || self.take_queued(Button::A)
    }
    fn just_pressed_b(&self) -> bool {
        self.input.just_pressed(Button::B)
    }
    fn just_pressed_up(&self) -> bool {
        self.input.just_pressed(Button::Up) || self.take_queued(Button::Up)
    }
    fn just_pressed_down(&self) -> bool {
        self.input.just_pressed(Button::Down) || self.take_queued(Button::Down)
    }
    fn just_pressed_start(&self) -> bool {
        self.input.just_pressed(Button::Start)
    }
    // The DS has the same shoulder/d-pad/Select hardware as the 3DS; wire
    // them all so the shared menus (L/R detail viewer, Left/Right paging,
    // Select) work exactly like they do in the 3DS text flow.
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
    fn just_pressed_x(&self) -> bool {
        // 3DS graphical flow: X = preview highlighted card / deck.
        self.input.just_pressed(Button::X)
    }
    fn just_pressed_y(&self) -> bool {
        self.input.just_pressed(Button::Y)
    }
    fn begin_setup(&mut self) {
        self.in_link = false;
        self.setup_phase = true;
        self.setup_row = 0;
        self.setup_title.clear();
        self.setup_panel_shown = false;
        self.grid_slot = 0;
        self.cursor_row = -1;
        self.actionable.clear();
        self.action_rows.clear();
        self.action_zones.clear();
        self.action_baton.clear();
        self.row_descs.clear();
        self.grid_cells.clear();
        *self.tap_cycle.borrow_mut() = None;
        *self.hand_page.borrow_mut() = None;
        self.action_line.clear();
        self.action_index = 0;
        self.action_total = 0;
    }
    fn ui_lang(&self) -> platform_ui::Lang {
        self.lang
    }
    fn set_ui_lang(&mut self, lang: platform_ui::Lang) {
        self.lang = lang;
        self.display.set_lang(lang);
        self.board.set_lang(lang);
        self.detail_cache.clear();
    }
    fn supports_link(&self) -> bool {
        true
    }
    fn load_link_cards(
        &mut self,
        p1: &[String],
        p2: &[String],
    ) -> Vec<rabuka_engine::card::Card> {
        let r1: Vec<&str> = p1.iter().map(|s| s.as_str()).collect();
        let r2: Vec<&str> = p2.iter().map(|s| s.as_str()).collect();
        rabuka_nitro_shared::load_deck_cards_from_blob(&[&r1[..], &r2[..]])
    }
    fn open_link(
        &mut self,
    ) -> Option<(alloc::boxed::Box<dyn platform_ui::LinkTransport>, bool)> {
        use platform_ui::LinkTransport as _;
        self.in_link = true;
        let ja = self.is_jp();
        let role_rows: [&str; 2] = if ja { ["ホスト", "参加"] } else { ["Host", "Join"] };
        let role_opts = [
            platform_ui::MenuOption::basic(role_rows[0]),
            platform_ui::MenuOption::basic(role_rows[1]),
        ];
        let role = platform_ui::select_options(
            self,
            &role_opts,
            if ja { "ローカルMP" } else { "Local MP" },
            0,
            false,
        )
        .unwrap_or(0);
        if unsafe { crate::ffi::nds_mp_init() } == 0 {
            return None;
        }
        let abort = |ui: &mut Self| {
            unsafe { crate::ffi::nds_mp_stop() }
            let _ = ui;
            None
        };
        if role == 0 {
            // Host: beacon up, wait for the first client, then lock the
            // group (1v1) and hand over to the lockstep loop.
            if unsafe {
                crate::ffi::nds_mp_host_start(1, crate::link::MP_PAYLOAD, crate::link::MP_PAYLOAD)
            } < 0
            {
                return abort(self);
            }
            while unsafe { crate::ffi::nds_mp_ready() } == 0 {
                if !self.link_poll_abort(if ja { "ホスト準備中…" } else { "HOST starting..." }) {
                    return abort(self);
                }
            }
            if unsafe { crate::ffi::nds_mp_beacon() } < 0 {
                return abort(self);
            }
            loop {
                let n = unsafe { crate::ffi::nds_mp_num_clients() };
                if n >= 1 {
                    break;
                }
                let s = if ja {
                    alloc::format!("ホスト: ゲスト待機中… ({}) B:中止", n)
                } else {
                    alloc::format!("HOST: waiting for guest... ({}) B:Abort", n)
                };
                if !self.link_poll_abort(&s) {
                    return abort(self);
                }
            }
            // Data-path handshake (the 3DS HostWait pattern): 802.11
            // association alone proves nothing about MP data frames.
            // Wait to *receive* the client's hello and ack it (the
            // client retransmits hello until acked) before locking
            // the group and returning to the engine exchange.
            let mut transport = crate::link::DsWifiTransport::new(true);
            let mut got_hello = false;
            loop {
                while let Some(pkt) = transport.recv_packet() {
                    if pkt.first() == Some(&crate::link::LINK_HELLO) {
                        got_hello = true;
                        let _ = transport.send_packet(&[crate::link::LINK_HELLO_ACK]);
                    }
                }
                if got_hello {
                    break;
                }
                if !self.link_poll_abort(if ja {
                    "ホスト: 接続確認中… B:中止"
                } else {
                    "HOST: confirming link... B:Abort"
                }) {
                    return None; // transport drop stops wifi
                }
            }
            unsafe { crate::ffi::nds_mp_allow_clients(0) };
            return Some((alloc::boxed::Box::new(transport), true));
        }
        // Client: scan for Rabuka beacons, pick one, associate.
        if unsafe { crate::ffi::nds_mp_client_start(crate::link::MP_PAYLOAD) } < 0 {
            return abort(self);
        }
        while unsafe { crate::ffi::nds_mp_ready() } == 0 {
            if !self.link_poll_abort(if ja { "参加準備中…" } else { "JOIN starting..." }) {
                return abort(self);
            }
        }
        unsafe { crate::ffi::nds_mp_scan_start() };
        'scan: loop {
            let mut labels: Vec<String> = Vec::new();
            let mut indices: Vec<i32> = Vec::new();
            for i in 0..unsafe { crate::ffi::nds_mp_scan_count() } {
                let mut ssid = [0u8; 34];
                let mut gid: u32 = 0;
                let mut allows: i32 = 0;
                if unsafe {
                    crate::ffi::nds_mp_scan_info(
                        i,
                        ssid.as_mut_ptr(),
                        ssid.len() as i32,
                        &mut gid,
                        &mut allows,
                    )
                } == 0
                    && gid == crate::link::GAME_ID
                    && allows == 1
                {
                    let end = ssid.iter().position(|&b| b == 0).unwrap_or(ssid.len());
                    labels.push(String::from_utf8_lossy(&ssid[..end]).into_owned());
                    indices.push(i);
                }
            }
            if labels.is_empty() {
                if !self.link_poll_abort(
                    if ja {
                        "ホスト検索中… B:中止"
                    } else {
                        "Searching for host... B:Abort"
                    },
                ) {
                    return abort(self);
                }
                continue 'scan;
            }
            let opts: Vec<platform_ui::MenuOption> =
                labels.iter().map(|l| platform_ui::MenuOption::basic(l)).collect();
            let pick = platform_ui::select_options(
                self,
                &opts,
                if ja { "ホスト選択" } else { "Select Host" },
                0,
                true,
            );
            let Some(pick) = pick else { continue 'scan };
            if unsafe { crate::ffi::nds_mp_connect(indices[pick]) } < 0 {
                continue 'scan;
            }
            let mut failed = false;
            loop {
                match unsafe { crate::ffi::nds_mp_assoc() } {
                    1 => break,
                    -1 => {
                        failed = true;
                        break;
                    }
                    _ => {}
                }
                if !self.link_poll_abort(
                    if ja { "接続中… B:中止" } else { "Connecting... B:Abort" },
                ) {
                    return abort(self);
                }
            }
            if !failed {
                // Hello/ack proof of the data path (mirrors the 3DS
                // client, which sends its hello immediately after
                // connecting): retransmit hello until the host acks.
                let mut transport = crate::link::DsWifiTransport::new(false);
                let mut polls = 0u32;
                loop {
                    if polls % 30 == 0 {
                        let _ = transport.send_packet(&[crate::link::LINK_HELLO]);
                    }
                    polls += 1;
                    let mut acked = false;
                    while let Some(pkt) = transport.recv_packet() {
                        if pkt.first() == Some(&crate::link::LINK_HELLO_ACK) {
                            acked = true;
                        }
                    }
                    if acked {
                        break;
                    }
                    if !self.link_poll_abort(if ja {
                        "参加: 接続確認中… B:中止"
                    } else {
                        "JOIN: confirming link... B:Abort"
                    }) {
                        return None; // transport drop stops wifi
                    }
                }
                return Some((alloc::boxed::Box::new(transport), false));
            }
        }
    }
    fn option_cols(&self) -> usize {
        DS_PROFILE.option_cols
    }
    fn option_rows(&self) -> usize {
        DS_PROFILE.option_rows
    }
    /// Real icon advances for wrapping (the 3DS maths, in
    /// halfwidth units): a baked icon advances cells*2 columns
    /// (16px cells) — hearts/blade/energy = 2 (the label estimate
    /// charged 7–8, wrapping heart-heavy lines at a third of the
    /// screen width), word icons 6–12 by their PNG aspect
    /// (`live_start` 6 cells ⇒ 12 columns; its label estimate was
    /// 10, and `leftside`'s was 2 vs a true 10 — those lines
    /// overflowed and safety-wrapped mid-row). Unknown tokens
    /// fall back to the engine label estimate.
    fn icon_token_cols(&self, inner: &str) -> usize {
        let name = inner.split('|').next().unwrap_or(inner);
        match crate::icons16_gen::icon16_tiles(name) {
            Some((_, cells)) => cells as usize * 2,
            None => platform_ui::token_label_cols(inner),
        }
    }
    fn action_visible_rows(&self) -> usize {
        // Top bitmap screen is 12 lines of 16px: 3 header lines +
        // 8 action rows + more-line fits (the old 8px console showed
        // 16 rows; bigger glyphs trade rows for readability).
        8
    }
    fn set_actionable_cards(&mut self, card_nos: &[String]) {
        self.actionable.clear();
        self.actionable.extend(card_nos.iter().cloned());
    }
    fn set_link_traffic(&mut self, tx: u64, rx: u64) {
        self.link_tx = tx;
        self.link_rx = rx;
    }
    fn set_action_baton(&mut self, baton: &[bool]) {
        self.action_baton.clear();
        self.action_baton.extend(baton.iter().copied());
    }
    fn set_action_descriptions(&mut self, descs: &[String]) {
        // Authoritative per-row descriptions from the engine: every
        // row gets one, including rows that never scrolled into the
        // printed window (baton sheet labels). Visible-window
        // capture in flush_pending/set_selected_action remains as a
        // fallback for rows the engine leaves empty.
        let want: Vec<Option<String>> = descs
            .iter()
            .map(|d| {
                if d.trim().is_empty() {
                    None
                } else {
                    Some(self.translate_names(d))
                }
            })
            .collect();
        if want != self.row_descs {
            self.row_descs = want;
        }
    }
    fn select_cards_board(
        &mut self,
        gs: &GameState,
        items: &[String],
        card_nos: &[String],
        dimmed: &[bool],
        prompt: &str,
        count: usize,
        allow_skip: bool,
        zone: &str,
        target_player_id: Option<&str>,
        shown: &[usize],
    ) -> Option<Option<Vec<usize>>> {
        // Board-hand toggles only make sense for the active player's
        // hand zone (the board shows exactly that hand); everything
        // else falls back to the shared toggle list.
        if items.is_empty() || count == 0 {
            return None;
        }
        if zone != "hand" {
            // Non-hand zones have no board picture to toggle on:
            // art-grid multi-select instead of the text list.
            return Some(self.select_grid_multi(
                items, card_nos, dimmed, prompt, count, allow_skip,
            ));
        }
        if let Some(pid) = target_player_id {
            if pid != gs.active_player().id.as_str() {
                return None;
            }
        }
        let target = count.min(items.len());
        let is_dimmed = |i: usize| dimmed.get(i).copied().unwrap_or(false);
        let was_setup = self.setup_phase;
        self.setup_phase = false;
        let was_modal = self.modal;
        self.modal = true;
        let mut selected: Vec<usize> = Vec::new();
        let mut cursor = (0..items.len())
            .find(|&i| !is_dimmed(i))
            .unwrap_or(0);
        let result: Option<Vec<usize>> = loop {
            self.display.clear();
            self.display.println(prompt);
            self.display.println(&alloc::format!(
                "{}/{} {}",
                selected.len(),
                target,
                if self.is_jp() { "選択中" } else { "selected" }
            ));
            if allow_skip {
                self.display
                    .println(if self.is_jp() { "B:中止" } else { "B:Skip" });
            }
            // Selected cards (and the cursor card) get corner ticks:
            // hl drives the snapshot actionable set, while the board's
            // multi fields distinguish selected (4 corners) from the
            // cursor card (top ticks) on the hand itself.
            let mut hl: Vec<String> = selected
                .iter()
                .filter_map(|&i| card_nos.get(i).cloned())
                .collect();
            if let Some(cn) = card_nos.get(cursor) {
                if !hl.contains(cn) {
                    hl.push(cn.clone());
                }
            }
            let sel_nos: Vec<String> = selected
                .iter()
                .filter_map(|&i| card_nos.get(i).cloned())
                .collect();
            self.board
                .set_multi(&sel_nos, card_nos.get(cursor).cloned());
            let act_line = items.get(cursor).cloned().unwrap_or_default();
            self.board.draw(
                gs,
                &hl,
                &act_line,
                cursor,
                items.len(),
                self.lang,
                *self.hand_page.borrow(),
            );
            self.swap_buffers();
            self.input.poll();
            let tapped_item = self.input.take_tap().and_then(|(tx, ty)| {
                self.board
                    .tap_hand_zone_index(tx, ty)
                    .and_then(|zidx| shown.iter().position(|&zi| zi == zidx))
            });
            let mut done = false;
            if let Some(ipos) = tapped_item {
                cursor = ipos;
                Self::toggle_multi(&mut selected, ipos, &dimmed, target);
                done = selected.len() >= target;
            } else if self.input.just_pressed(Button::Up) {
                cursor = Self::step_multi_cursor(cursor, items.len(), dimmed, false);
            } else if self.input.just_pressed(Button::Down) {
                cursor = Self::step_multi_cursor(cursor, items.len(), dimmed, true);
            } else if self.input.just_pressed(Button::A) {
                Self::toggle_multi(&mut selected, cursor, &dimmed, target);
                done = selected.len() >= target;
            } else if self.input.just_pressed(Button::B) && allow_skip {
                self.board.set_multi(&[], None);
                self.modal = was_modal;
                self.setup_phase = was_setup;
                return Some(None);
            }
            if done {
                break Some(selected.clone());
            }
            self.wait_vblank();
        };
        self.board.set_multi(&[], None);
        self.modal = was_modal;
        self.setup_phase = was_setup;
        Some(result)
    }
    fn set_action_zones(&mut self, zones: &[u8]) {
        self.action_zones.clear();
        self.action_zones.extend(zones.iter().copied());
    }
    fn set_action_rows(&mut self, rows: &[Option<String>]) {
        // A changed row list is a new decision: drop any tap cycle
        // into the previous list's rows.
        if rows != self.action_rows.as_slice() {
            *self.tap_cycle.borrow_mut() = None;
            *self.hand_page.borrow_mut() = None;
            self.row_descs.clear();
        }
        self.action_rows.clear();
        self.action_rows.extend(rows.iter().cloned());
    }
    fn show_waiting_for_peer(&mut self) {
        // Top screen: replace the stale action menu with the wait
        // state (the board render that precedes this call already
        // refreshed the bottom screen). Without this the waiting
        // side looks frozen on its last menu with dead buttons.
        self.display.clear();
        self.display.println(
            if self.is_jp() {
                "相手の行動を待っています…"
            } else {
                "Waiting for opponent…"
            },
        );
        self.display
            .println(if self.is_jp() { "B:中止" } else { "B:Abort" });
    }
    fn set_selected_action(&mut self, desc: &str, index: usize, total: usize) {
        self.action_line.clear();
        self.action_line.push_str(&self.translate_names(desc));
        self.action_index = index;
        self.action_total = total;
        // Baton-sheet descriptions: record the cursor row's full
        // text every frame it is selected, so rows the user has
        // visited carry real descriptions even when they were never
        // inside a flushed visible window.
        if self.row_descs.len() != self.action_rows.len() {
            let mut grown = alloc::vec![None; self.action_rows.len()];
            for (i, d) in self.row_descs.iter().enumerate() {
                if i < grown.len() {
                    grown[i] = d.clone();
                }
            }
            self.row_descs = grown;
        }
        if index < self.row_descs.len() && !desc.trim().is_empty() {
            self.row_descs[index] = Some(self.action_line.clone());
        }
    }
    fn render_board(&mut self, gs: &GameState) -> bool {
        // Match started: gameplay text (action list) belongs on the top
        // console like 3DS `render.rs`; setup routing ends here.
        self.flush_pending();
        self.setup_phase = false;
        // Highlight ticks mark the SELECTED row's card only (the full
        // deduped actionable set ticked every option at once).
        let highlight: Vec<String> = self
            .action_rows
            .get(self.action_index)
            .and_then(|r| r.clone())
            .into_iter()
            .collect();
        let actionable_ref: &[String] = if highlight.is_empty() {
            &self.actionable
        } else {
            &highlight
        };
        self.board.draw(
            gs,
            actionable_ref,
            &self.action_line,
            self.action_index,
            self.action_total,
            self.lang,
            *self.hand_page.borrow(),
        );
        // Selected-card art preview on the top screen (the gameplay
        // top screen is otherwise a bare text console): the selected
        // row's card below the action list at bottom-right when the
        // list leaves room (<=8 flushed 16px lines: preview at
        // y=lines*16 fills the rest of the 192px screen exactly);
        // hidden when the list fills the screen or the row has no
        // card. board.clear() already hid it this frame; re-show.
        if self.top_list_rows <= 8 {
            if let Some(cn) = self.action_rows.get(self.action_index).and_then(|r| r.clone()) {
                let py = (self.top_list_rows * 16) as i32;
                let _ = self.board.show_top_preview_px(&cn, 192, py);
            }
        }
        // Populate the tap-to-inspect detail cache for board cards
        // not seen yet (taps arrive without a GameState).
        for cn in self.board.tap_card_nos() {
            if self.detail_cache.iter().any(|e| e.0 == cn) {
                continue;
            }
            if let Some(c) = gs.card_database.get_card_by_no(&cn) {
                let entry = (
                    cn,
                    self.card_title(c),
                    platform_ui::card_stat_text(c),
                    self.ability_body(c),
                );
                self.detail_cache.push(entry);
            }
        }
        // Not consumed: the engine keeps driving the top action list.
        false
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
        // Real art in hand sprite slots (board hidden during grids);
        // text box fallback when slots run out or art is unavailable.
        // Record the cell for tap routing (palette bit 0 = cursor).
        // Bit 2 = selected (multi-select): 4-corner marker, distinct
        // from the cursor's top ticks.
        let gold = palette_index & 1 != 0;
        let marker: u8 = if palette_index & 4 != 0 {
            2
        } else if gold {
            1
        } else {
            0
        };
        self.grid_cells.push((x, y, cols, rows, gold));
        if palette_index & 2 != 0 {
            // Dimmed = unpickable: text box instead of art so disabled
            // options read as disabled at a glance (sprites share one
            // palette and cannot be greyed per-cell).
            self.board.draw_card_box(x, y, cols, rows, card_no, false);
            return;
        }
        let slot = self.grid_slot;
        self.grid_slot += 1;
        if slot < 10 && self.board.draw_grid_card(slot, card_no, x, y, cols, rows, marker) {
            return;
        }
        self.board.draw_card_box(x, y, cols, rows, card_no, marker >= 1);
    }
    fn show_list_detail(&mut self, title: &str, selected: &str) {
        // Deck rows open the deck-contents viewer (DS equivalent of
        // 3DS DeckViewer): paged grid of the deck's cards with art.
        // Titles arrive lang-resolved from the seed flow.
        if matches!(
            title,
            "Your Deck" | "あなたのデッキ" | "P2 Deck" | "相手のデッキ"
        ) {
            if let Some(deck) = crate::decks_baked::DECKS.iter().find(|d| d.name == selected) {
                self.show_deck_contents(deck);
                return;
            }
        }
        // Fallback: shared scrollable text viewer (same shape as the
        // engine default in menu::show_lines).
        self.modal = true;
        let lines = crate::display::wrap_units(selected, crate::display::COLS);
        let mut off = 0usize;
        const H: usize = TOP_LINES;
        loop {
            self.clear_top_screen();
            self.board.hide_top_preview();
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_l()
                || self.just_pressed_r()
                || self.just_pressed_x()
                || self.just_pressed_y()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                self.modal = false;
                return;
            }
            self.wait_vblank();
        }
    }
    fn show_board_overlay(&mut self, gs: &GameState) {
        // Select in a choice grid: show the current board (GBA/3DS
        // overlay contract). The caller waits for a dismissal press,
        // then redraws the choice page over us.
        self.board.draw(
            gs,
            &self.actionable,
            &self.action_line,
            self.action_index,
            self.action_total,
            self.lang,
            *self.hand_page.borrow(),
        );
        self.swap_buffers();
    }
    fn show_card_detail(&mut self, gs: &GameState, card_no: &str) {
        let (mut header, body) = match gs.card_database.get_card_by_no(card_no) {
            Some(c) => (
                alloc::vec![self.card_title(c), platform_ui::card_stat_text(c)],
                self.ability_body(c),
            ),
            None => (alloc::vec![alloc::string::String::from(card_no)], alloc::string::String::new()),
        };
        header.retain(|l| !l.trim().is_empty());
        self.show_detail_screen(gs, Some(card_no), &header, &body);
    }
    fn show_detail_screen(
        &mut self,
        gs: &GameState,
        art_card_no: Option<&str>,
        header: &[String],
        body: &str,
    ) {
        // Detail text always goes to the top console; art goes to the
        // bottom board (GBA detail-screen composition). Setup routing
        // is suspended for the duration and restored on close.
        let was_setup = self.setup_phase;
        self.setup_phase = false;
        let was_modal = self.modal;
        self.modal = true;
        // Language separation: rewrite the title line and swap the
        // composed JP ability block for its EN translation, so the
        // screen is single-language in either mode. Prompt/desc parts
        // of `body` arrive already resolved in `ui_lang` by callers.
        let mut header: Vec<String> = header.to_vec();
        let mut body_owned: Option<String> = None;
        if let Some(cn) = art_card_no {
            if let Some(c) = gs.card_database.get_card_by_no(cn) {
                // Title + stats as separate header lines (they wrap
                // into the detail column; choice-hint screens gain
                // the stats line they previously omitted).
                header = alloc::vec![
                    self.card_title(c),
                    platform_ui::card_stat_text(c).trim().to_string(),
                ];
                if !self.is_jp() {
                    let jp_ab = platform_ui::card_ability_text(c);
                    let jp_trim = jp_ab.trim();
                    if !jp_trim.is_empty() && body.contains(jp_trim) {
                        body_owned = Some(body.replacen(jp_trim, &self.ability_body(c), 1));
                    }
                }
            }
        }
        let body_ref: &str = body_owned.as_deref().unwrap_or(body);
        // Detail column (see show_cached_detail): header lines and
        // body wrapped to DETAIL_COLS beside the art preview; the
        // bottom board stays visible (clear_top_screen), exactly
        // like 3DS where detail never touches the board screen.
        let mut lines: Vec<String> = Vec::new();
        for h in &header {
            if !h.trim().is_empty() {
                lines.extend(crate::display::wrap_units(h.trim(), DETAIL_COLS));
            }
        }
        lines.extend(crate::display::wrap_units(body_ref, DETAIL_COLS));
        let mut off = 0usize;
        const H: usize = TOP_LINES - 1;
        loop {
            self.clear_top_screen();
            match art_card_no {
                Some(cn) => {
                    self.board.show_top_preview_px(cn, 192, 16);
                }
                None => self.board.hide_top_preview(),
            }
            self.println(rabuka_engine::game::language::scroll_hint(self.lang));
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&rabuka_engine::game::language::more_line(
                    lines.len() - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                off = off.saturating_sub(1);
            } else if self.just_pressed_down() && off + H < lines.len() {
                off += 1;
            } else if self.just_pressed_a()
                || self.just_pressed_b()
                || self.just_pressed_l()
                || self.just_pressed_r()
                || self.just_pressed_x()
                || self.just_pressed_y()
                || self.just_pressed_start()
                || self.just_pressed_select()
            {
                break;
            }
            self.wait_vblank();
        }
        self.setup_phase = was_setup;
        self.modal = was_modal;
    }
    fn open_start_menu(&mut self, gs: &GameState) {
        // Stats + game log + zone inspection (3DS StartMenu / GBA
        // overlay), adapted to two screens: board frame on the bottom,
        // menu text on top. Zone/log viewers are sub-loops.
        let was_setup = self.setup_phase;
        self.setup_phase = false;
        // Absolute P1/P2 stats (the board snapshot is active-relative).
        let stats = |p: &rabuka_engine::player::Player| {
            alloc::format!(
                "H{} D{} ED{} W{} EX{} S{} LS{} E{}/{} BL{}",
                p.hand.cards.len(),
                p.main_deck.cards.len(),
                p.energy_deck.cards.len(),
                p.waitroom.cards.len(),
                p.exclusion_zone.cards.len(),
                p.success_live_card_zone.cards.len(),
                p.live_card_zone.cards.len(),
                p.energy_zone.active_count(),
                p.energy_zone.cards.len(),
                p.stage.total_blades(
                    &gs.card_database,
                    &gs.mods.blade_modifiers,
                    &gs.mods.orientation_modifiers,
                    false
                )
            )
        };
        let hide_live = !matches!(
            gs.current_phase,
            rabuka_engine::game_state::Phase::FirstAttackerPerformance
                | rabuka_engine::game_state::Phase::SecondAttackerPerformance
                | rabuka_engine::game_state::Phase::LiveVictoryDetermination
        );
        let me = gs.active_player();
        let you = if me.id == gs.player1.id { &gs.player2 } else { &gs.player1 };
        let stage_ids = |p: &rabuka_engine::player::Player| {
            p.stage
                .stage
                .iter()
                .filter(|&&c| c != rabuka_engine::core::constants::EMPTY_SLOT)
                .copied()
                .collect::<Vec<i16>>()
        };
        let mut revealed: Vec<i16> = gs.revealed_cards.to_vec();
        revealed.extend_from_slice(&gs.revealed_cost_cards);
        let zl = |en: &'static str, jp: &'static str, n: usize| {
            alloc::format!("{} ({})", self.tr(en, jp), n)
        };
        // (label, cards, hidden)
        let zones: [(alloc::string::String, Vec<i16>, bool); 11] = [
            (zl("Waitroom", "控え室", me.waitroom.cards.len()), me.waitroom.cards.to_vec(), false),
            (zl("Opp Waitroom", "相手控え室", you.waitroom.cards.len()), you.waitroom.cards.to_vec(), false),
            (zl("Success", "成功", me.success_live_card_zone.cards.len()), me.success_live_card_zone.cards.to_vec(), false),
            (zl("Opp Success", "相手成功", you.success_live_card_zone.cards.len()), you.success_live_card_zone.cards.to_vec(), false),
            (zl("Hand", "手札", me.hand.cards.len()), me.hand.cards.to_vec(), false),
            (zl("Main Deck", "山札", me.main_deck.cards.len()), me.main_deck.cards.to_vec(), false),
            (zl("Energy", "エネルギー", me.energy_zone.cards.len()), me.energy_zone.cards.to_vec(), false),
            (zl("Energy Deck", "エネデッキ", me.energy_deck.cards.len()), me.energy_deck.cards.to_vec(), false),
            (zl("Stage", "ステージ", stage_ids(me).len()), stage_ids(me), false),
            (zl("Live Set", "ライブセット", me.live_card_zone.cards.len()), me.live_card_zone.cards.to_vec(), hide_live),
            (zl("Revealed", "公開", revealed.len()), revealed, false),
        ];
        // Items: 0 = Game Log, 1..n = zones, then Self-Test, Controls, Perf, Close.
        let total_items = zones.len() + 5;
        let mut sel = 0usize;
        let mut scroll = 0usize;
        // 12-line top screen: title + 2 stat lines + VIS + more-line.
        const VIS: usize = 8;
        loop {
            if sel < scroll {
                scroll = sel;
            }
            if sel >= scroll + VIS {
                scroll = sel + 1 - VIS;
            }
            self.clear_screen();
            self.board.draw(
                gs,
                &self.actionable,
                &self.action_line,
                self.action_index,
                self.action_total,
                self.lang,
                *self.hand_page.borrow(),
            );
            if self.is_jp() {
                self.println(&alloc::format!(
                    "ターン{} {} A:決定 B/Start:閉じる",
                    gs.turn_number, gs.current_phase
                ));
            } else {
                self.println(&alloc::format!(
                    "TURN {} {}  A:ok B/Sta:close",
                    gs.turn_number, gs.current_phase
                ));
            }
            self.println(&alloc::format!("P1 {}", stats(&gs.player1)));
            self.println(&alloc::format!("P2 {}", stats(&gs.player2)));
            let end = (scroll + VIS).min(total_items);
            for n in scroll..end {
                let prefix = if n == sel { " >" } else { "  " };
                let text = if n == 0 {
                    alloc::format!(
                        "{} ({})",
                        self.tr("Game Log", "ゲームログ"),
                        gs.rule_log.len()
                    )
                } else if n == total_items - 1 {
                    alloc::string::String::from(self.tr("Close", "閉じる"))
                } else if n == total_items - 2 {
                    alloc::string::String::from(self.tr("Perf", "パフォーマンス"))
                } else if n == total_items - 3 {
                    alloc::string::String::from(self.tr("Controls", "操作説明"))
                } else if n == total_items - 4 {
                    alloc::string::String::from(self.tr("Self-Test", "自己診断"))
                } else {
                    zones[n - 1].0.clone()
                };
                self.println(&alloc::format!("{}{}", prefix, text));
            }
            if total_items > end {
                self.println(&rabuka_engine::game::language::more_line(
                    total_items - end,
                    self.lang,
                ));
            }
            self.swap_buffers();
            self.poll_input();
            if self.just_pressed_up() {
                sel = if sel == 0 { total_items - 1 } else { sel - 1 };
            } else if self.just_pressed_down() {
                sel = if sel + 1 == total_items { 0 } else { sel + 1 };
            } else if self.just_pressed_b() || self.just_pressed_start() {
                break;
            } else if self.just_pressed_a() {
                if sel == 0 {
                    self.show_game_log(gs);
                } else if sel == total_items - 1 {
                    break;
                } else if sel == total_items - 2 {
                    self.show_perf();
                } else if sel == total_items - 3 {
                    self.show_controls();
                } else if sel == total_items - 4 {
                    self.show_self_test();
                } else {
                    let z = &zones[sel - 1];
                    self.show_zone_grid(gs, &z.0.clone(), &z.1.clone(), z.2);
                }
            }
            self.wait_vblank();
        }
        self.setup_phase = was_setup;
    }
    fn wait_vblank(&mut self) {
        // Wait FIRST, then advance tweens + push OAM inside vblank
        // (same mid-scanout OAM tear as swap_buffers): the engine's
        // Main loop ends iterations with wait_vblank (not
        // swap_buffers), so OAM must be pushed here too or board
        // sprites never reach hardware during battle (2026-12-14).
        // Present pending top lines first (swap_buffers waits
        // vblank internally): engine loops like select_action
        // end iterations here without calling swap_buffers, and
        // println now only RECORDS lines — without this the
        // action list/choice rows never reach the screen (they
        // appeared after detail screens, which swap themselves).
        if self.display.has_pending() {
            self.display.swap_buffers();
        } else {
            unsafe { crate::ffi::nds_wait_vblank() }
        }
        self.board.present();
        self.board.flush_uploads();
        self.board.tick_anim();
        unsafe { crate::ffi::nds_oam_update() }
    }
}
