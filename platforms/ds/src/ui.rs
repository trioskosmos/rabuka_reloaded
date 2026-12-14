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
//! touch rows: tap a setup-list row to move the cursor there and
//! confirm; elsewhere a tap confirms like A (see `input.rs`).
//! Language is switchable (shared picker at flow start, JP default):
//! every DS chrome string, card name and ability text resolves in the
//! picked language only — English mode never leaks Japanese and vice
//! versa (names/abilities come from the baked 3DS locale tables).
//! Choice grids draw card art on the board screen via `draw_card_image`.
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

pub struct DsUi<'a> {
    display: &'a mut Display,
    input: &'a mut Input,
    board: BoardRenderer,
    actionable: Vec<String>,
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

    /// Queue navigation for a touchscreen tap at bottom-screen y:
    /// setup lists route to the tapped row then confirm (3DS touch
    /// rows); everywhere else a tap is a plain A.
    fn enqueue_tap(&self, ty: i32) {
        let mut q = self.pending.borrow_mut();
        if self.modal || !self.setup_phase || self.cursor_row < 0 {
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
    }

    /// Card detail title in the current language (EN names come from
    /// the baked names table; a missing name falls back to the card
    /// number alone — never the Japanese name in EN mode).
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
                let _ = self.board.draw_grid_card(i, cn, x, y, 5, 6, false);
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

    /// Game-log sub-viewer for the Start menu (newest last; Up/Down
    /// scroll a line, Left/Right page, A/B/Start closes).
    fn show_game_log(&mut self, gs: &GameState) {
        use platform_ui::PlatformUi as _;
        self.modal = true;
        let mut lines: Vec<String> = Vec::new();
        for entry in &gs.rule_log {
            lines.extend(platform_ui::wrap_text(entry, self.option_cols()));
        }
        if lines.is_empty() {
            lines.push(String::from(self.tr("(empty)", "(空)")));
        }
        const H: usize = 10;
        let mut off = lines.len().saturating_sub(H);
        loop {
            self.clear_screen();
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
                        let _ = self.board.draw_grid_card(i, &c.card_no, x, y, 5, 6, false);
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
            self.clear_screen();
            // ~60fps vblank-paced frames; the TM0 tick register is
            // 16-bit and wraps constantly, so frames are the clock.
            let secs = self.frames / 60;
            if self.is_jp() {
                self.println(&alloc::format!("性能 フレーム{} 秒~{}", self.frames, secs));
                self.println("A/B:閉じる");
            } else {
                self.println(&alloc::format!(
                    "PERF frames {}  seconds ~{}",
                    self.frames, secs
                ));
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
}

impl<'a> platform_ui::PlatformUi for DsUi<'a> {
    fn clear_screen(&mut self) {
        self.display.clear();
        // Bottom (board) screen starts clean too (choice grids draw
        // their boxes fresh each frame; render_board repaints the board).
        self.board.clear();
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
                    // on the main-engine preview sprite, bottom-right
                    // of the top screen clear of the text rows above.
                    if matches!(
                        self.setup_title.as_str(),
                        "Your Deck" | "あなたのデッキ" | "P2 Deck" | "相手のデッキ"
                    ) {
                        if let Some(deck) = crate::decks_baked::DECKS
                            .iter()
                            .find(|d| d.name == sel.trim())
                        {
                            if let Some(first) = deck.cards.first() {
                                let _ = self.board.show_top_preview(first, 23, 5);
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
            self.display.println(&owned);
        }
    }
    fn swap_buffers(&mut self) {
        self.frames += 1;
        // Push the frame's sprite OAM before waiting on vblank.
        unsafe { crate::ffi::nds_oam_update() }
        self.display.swap_buffers();
    }
    fn poll_input(&mut self) {
        self.input.poll();
        if let Some((_, ty)) = self.input.take_tap() {
            self.enqueue_tap(ty);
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
        self.setup_phase = true;
        self.setup_row = 0;
        self.setup_title.clear();
        self.setup_panel_shown = false;
        self.grid_slot = 0;
        self.cursor_row = -1;
        self.actionable.clear();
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
            unsafe { crate::ffi::nds_mp_allow_clients(0) };
            return Some((
                alloc::boxed::Box::new(crate::link::DsWifiTransport::new(true)),
                true,
            ));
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
                return Some((
                    alloc::boxed::Box::new(crate::link::DsWifiTransport::new(false)),
                    false,
                ));
            }
        }
    }
    fn option_cols(&self) -> usize {
        DS_PROFILE.option_cols
    }
    fn option_rows(&self) -> usize {
        DS_PROFILE.option_rows
    }
    fn set_actionable_cards(&mut self, card_nos: &[String]) {
        self.actionable.clear();
        self.actionable.extend(card_nos.iter().cloned());
    }
    fn set_selected_action(&mut self, desc: &str, index: usize, total: usize) {
        self.action_line.clear();
        self.action_line.push_str(&self.translate_names(desc));
        self.action_index = index;
        self.action_total = total;
    }
    fn render_board(&mut self, gs: &GameState) -> bool {
        // Match started: gameplay text (action list) belongs on the top
        // console like 3DS `render.rs`; setup routing ends here.
        self.setup_phase = false;
        self.board.draw(
            gs,
            &self.actionable,
            &self.action_line,
            self.action_index,
            self.action_total,
            self.lang,
        );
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
        let slot = self.grid_slot;
        self.grid_slot += 1;
        if slot < 10
            && self
                .board
                .draw_grid_card(slot, card_no, x, y, cols, rows, palette_index != 0)
        {
            return;
        }
        self.board
            .draw_card_box(x, y, cols, rows, card_no, palette_index != 0);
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
        let lines = platform_ui::wrap_text(selected, self.option_cols());
        let mut off = 0usize;
        const H: usize = 8;
        loop {
            self.clear_screen();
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
                if !header.is_empty() {
                    header[0] = self.card_title(c);
                }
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
        let mut lines: Vec<String> = header;
        if !lines.is_empty() && !body_ref.trim().is_empty() {
            lines.push(String::new());
        }
        lines.extend(platform_ui::wrap_text(body_ref, self.option_cols()));
        let mut off = 0usize;
        const H: usize = 8;
        loop {
            self.clear_screen();
            if let Some(cn) = art_card_no {
                if !self.board.draw_detail_art(cn) {
                    self.board.draw_card_box(11, 1, 10, 8, cn, true);
                }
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
        // Items: 0 = Game Log, 1..n = zones, n+1 = Perf, last = Close.
        let total_items = zones.len() + 3;
        let mut sel = 0usize;
        let mut scroll = 0usize;
        const VIS: usize = 10;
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
        // The engine's Main loop ends iterations with wait_vblank (not
        // swap_buffers), so OAM must be pushed here too or board sprites
        // never reach hardware during battle (measured 2026-12-14).
        unsafe { crate::ffi::nds_oam_update() }
        unsafe { crate::ffi::nds_wait_vblank() }
    }
}
