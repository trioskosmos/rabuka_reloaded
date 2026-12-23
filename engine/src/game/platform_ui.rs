//! Portable UI abstraction for console front-ends.
//!
//! This module defines the `PlatformUi` trait — the seam every console
//! implements — plus the low-level text/card formatting helpers that are
//! portable across ports. The *menus* (list selection, turn/choice screens,
//! result viewer) live in [`menu`], the *match runner* (mode/deck select +
//! game loop) lives in [`match_runner`], and the shared UI *language*
//! (`Lang` + picker) lives in [`language`]. All three are re-exported here
//! so the other ports keep compiling against
//! `rabuka_engine::game::platform_ui::*`.

#[cfg(feature = "no_std")]
use alloc::format;
#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
#[cfg(not(feature = "no_std"))]
use std::format;

use crate::card::Card;
use crate::game::language::{more_line, scroll_hint};
use crate::game_state::GameState;

/// A console's UI backend. The engine drives menus through this trait; each
/// port supplies its own display/input implementation.
pub trait PlatformUi {
    fn clear_screen(&mut self);
    fn println(&mut self, text: &str);
    fn swap_buffers(&mut self);
    fn poll_input(&mut self);
    fn just_pressed_a(&self) -> bool;
    fn just_pressed_b(&self) -> bool;
    fn just_pressed_up(&self) -> bool;
    fn just_pressed_down(&self) -> bool;
    fn just_pressed_start(&self) -> bool;
    fn wait_vblank(&mut self);

    /// Render a graphical board for `gs` (consoles that support one). Called
    /// from the human-turn loop in place of `swap_buffers` so a board can be
    /// drawn. Return `true` if the renderer consumed this frame's input (e.g.
    /// it is in a board-navigation mode that handles Up/Down itself) so the
    /// engine skips its own action navigation/execution for this frame. The
    /// default just swaps the text buffer and does not consume input.
    fn render_board(&mut self, _gs: &GameState) -> bool {
        self.swap_buffers();
        false
    }

    /// Cards referenced by the currently available actions (deduped), for
    /// consoles whose board highlights actionable cards. Called from the
    /// human-turn loop each frame before [`PlatformUi::render_board`].
    fn set_actionable_cards(&mut self, _card_nos: &[String]) {}

    /// The currently selected action in the human-turn list (first line of its
    /// description plus its index and the total count), for consoles whose
    /// board shows an action bar. Called each frame before
    /// [`PlatformUi::render_board`].
    fn set_selected_action(&mut self, _desc: &str, _index: usize, _total: usize) {}

    /// Per-row backing card for the current action list (`rows[i]` =
    /// card number behind action `i`, `None` for card-less rows), for
    /// ports whose board taps target cards: a tap on a card navigates
    /// to the first row backed by it and confirms. Called each frame
    /// alongside [`PlatformUi::set_actionable_cards`] (which stays the
    /// deduped highlight set). Default: ignored (text-only ports).
    fn set_action_rows(&mut self, _rows: &[Option<String>]) {}

    /// Per-row stage area for the current action list (`zones[i]` =
    /// 0 none, 1 left, 2 center, 3 right), for touchscreen ports whose
    /// two-tap deploy (tap card, then tap area) targets a specific
    /// area's row. Called each frame alongside
    /// [`PlatformUi::set_action_rows`]. Default: ignored.
    fn set_action_zones(&mut self, _zones: &[u8]) {}

    /// Per-row baton flag for the current action list (`baton[i]` =
    /// row `i` spends baton touch), for ports presenting baton
    /// variants graphically (picker sheet). Called each frame
    /// alongside [`PlatformUi::set_action_zones`]. Default: ignored.
    fn set_action_baton(&mut self, _baton: &[bool]) {}

    /// Per-row first-line descriptions for the current action list
    /// (`descs[i]` = first line of row `i`'s description in the UI
    /// language), for graphical ports that present rows outside the
    /// printed list window (e.g. a baton picker sheet for a tapped
    /// card whose rows may never have scrolled into view). Called
    /// each frame alongside [`PlatformUi::set_action_baton`].
    /// Default: ignored.
    fn set_action_descriptions(&mut self, _descs: &[String]) {}

    /// Multi-card selection (`Choice::SelectCard` with count > 1:
    /// mulligan swaps, live sets, discards) on this port's own board
    /// UI. `items`/`card_nos`/`dimmed` are 1:1 (dimmed = unpickable);
    /// `shown[i]` is the zone index item `i` came from; `zone` is the
    /// raw zone string, `target_player_id` the owning player when the
    /// prompt named one. Returns `None` to fall back to the shared
    /// toggle list, `Some(None)` for skip, `Some(Some(idxs))` for the
    /// chosen item positions. Default: fall back.
    fn select_cards_board(
        &mut self,
        _gs: &GameState,
        _items: &[String],
        _card_nos: &[String],
        _dimmed: &[bool],
        _prompt: &str,
        _count: usize,
        _allow_skip: bool,
        _zone: &str,
        _target_player_id: Option<&str>,
        _shown: &[usize],
    ) -> Option<Option<Vec<usize>>> {
        None
    }

    /// The link loop is waiting on the peer (its pick/action has not
    /// arrived yet). Called periodically from the lockstep wait spins
    /// right after [`PlatformUi::render_board`] so ports can show a
    /// waiting indicator instead of a frozen frame that looks like a
    /// hang. Default: ignored.
    fn show_waiting_for_peer(&mut self) {}

    /// Latest link-traffic counters from the wait spins (bytes sent /
    /// received), for perf readouts. Default: ignored.
    fn set_link_traffic(&mut self, _tx: u64, _rx: u64) {}

    /// This port's current UI language. The engine resolves bilingual
    /// action/choice text through it, so language switching works by
    /// default on every port that tracks a language (3DS, GBA, …).
    /// Ports without a language setting keep the default (Japanese).
    fn ui_lang(&self) -> crate::game::language::Lang {
        crate::game::language::Lang::default()
    }

    /// Store the UI language picked in the shared flow's language menu.
    /// Ports with a language setting override to remember it (the
    /// engine resolves all prompt text through `ui_lang`).
    fn set_ui_lang(&mut self, _lang: crate::game::language::Lang) {}

    /// Whether this port can do same-device link multiplayer (adds the
    /// Local MP row to the shared mode menu). Default off.
    fn supports_link(&self) -> bool {
        false
    }

    /// Open a link transport for Local MP: the port drives its own
    /// role/pairing UI (host a beacon, or scan+join) and returns the
    /// transport plus whether this console is the host. `None` aborts
    /// back to the mode menu. Default: unsupported.
    fn open_link(&mut self) -> Option<(alloc::boxed::Box<dyn LinkTransport>, bool)> {
        let _ = self;
        None
    }

    /// Resolve the union card set for a link match from the two deck
    /// card-number lists (host first). Ports with a blob loader
    /// override; the default empty set only serves ports that never
    /// enable `supports_link`.
    fn load_link_cards(
        &mut self,
        _p1: &[alloc::string::String],
        _p2: &[alloc::string::String],
    ) -> Vec<Card> {
        Vec::new()
    }

    /// Shoulder buttons. Default off; consoles without them keep the menu
    /// behaviour unchanged. L/R open the full-text detail viewer on the
    /// currently highlighted option.
    fn just_pressed_l(&self) -> bool {
        false
    }
    fn just_pressed_r(&self) -> bool {
        false
    }
    fn just_pressed_left(&self) -> bool {
        false
    }
    fn just_pressed_right(&self) -> bool {
        false
    }
    fn just_pressed_select(&self) -> bool {
        false
    }

    /// Face buttons X/Y (DS/3DS hardware). Default off; ports with the
    /// buttons wire them so the shared menus can treat X like the 3DS
    /// graphical flow does (X = card/deck preview/detail).
    fn just_pressed_x(&self) -> bool {
        false
    }
    fn just_pressed_y(&self) -> bool {
        false
    }

    /// Called when the shared flow (re)enters setup menus (mode/deck
    /// select). Ports whose setup presentation differs from gameplay
    /// (DS bottom-screen setup lists) reset their routing here.
    fn begin_setup(&mut self) {}

    /// Max characters that fit on one menu line, in half-width columns
    /// (a CJK glyph is 2 columns). Used to keep each option on a single
    /// line and to wrap the detail viewer. 30 fits a GBA screen row
    /// (240px / 8px tiles).
    fn option_cols(&self) -> usize {
        30
    }

    /// Width (halfwidth columns) of a `{{icon|label}}` token for
    /// line wrapping/truncation: `inner` is the token body between
    /// `{{` and `}}`. The default is the label-length estimate
    /// (`token_label_cols`), which is wrong in both directions for
    /// real icons — a heart token's label "heart_01" estimates 8
    /// columns for a 2-column glyph (lines wrap at a third of the
    /// screen), while a wide word icon (`leftside`, label 2
    /// columns, glyph ~9) overflows the line. Ports whose renderer
    /// knows each icon's true advance (DS bitmap icons, GBA tile
    /// icons) override this so `wrap_text`/`one_line` pack lines
    /// by the same maths the renderer draws with (the 3DS
    /// graphical flow does the equivalent in pixels).
    fn icon_token_cols(&self, inner: &str) -> usize {
        token_label_cols(inner)
    }

    /// Max menu items visible at once (the scroll window height).
    /// Platforms with tall screens override this so menus use the full
    /// display instead of scrolling after 7 items. The engine adds a
    /// title line and possibly a ".. N more" line around the list.
    fn option_rows(&self) -> usize {
        7
    }

    /// Rows visible in the main action list (`select_action`), which
    /// carries 3 header lines the plain option lists don't. Default
    /// preserves the historical 9-row cap (small-screen ports);
    /// tall-screen ports override with their real capacity.
    fn action_visible_rows(&self) -> usize {
        self.option_rows().min(9)
    }

    /// Draw a card's image at (x, y) with given dimensions (in tiles).
    /// Used by choice menus to show card art next to options.
    /// `palette_index` is the 4bpp palette bank (0-14) for this card.
    fn draw_card_image(
        &mut self,
        _card_no: &str,
        _x: i32,
        _y: i32,
        _cols: i32,
        _rows: i32,
        _palette_index: usize,
    ) {
    }

    /// Show the current board as an overlay in menus (L/R pressed in choice menus).
    fn show_board_overlay(&mut self, _gs: &GameState) {
    }

    /// Card detail viewer (art + stats + ability) for `card_no`. Ports with a
    /// graphical detail screen override this; the default is a scrollable
    /// full-text viewer (name + ability), so row-level R shortcuts work the
    /// same everywhere. Used by choice grids (L = ability source, R = cursor)
    /// and card-bearing text menus (R = focused card).
    fn show_card_detail(&mut self, gs: &GameState, card_no: &str) {
        let (title, body) = match gs.card_database.get_card_by_no(card_no) {
            Some(c) => (card_detail_title(c), card_ability_text(c)),
            None => (card_no.to_string(), String::new()),
        };
        let lines = wrap_text_with(&body, self.option_cols(), &|inner: &str| {
            self.icon_token_cols(inner)
        });
        let mut off = 0usize;
        const H: usize = 8;
        loop {
            self.clear_screen();
            self.println(&title);
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&more_line(lines.len() - end, self.ui_lang()));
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
                return;
            }
            self.wait_vblank();
        }
    }

    /// List-row detail viewer (L/R in list selectors). Default: the
    /// shared scrollable text viewer over the row text. Ports with a
    /// graphical contents viewer (DS deck contents, 3DS DeckViewer)
    /// override with art.
    fn show_list_detail(&mut self, _title: &str, selected: &str) {
        // Same scrollable viewer as menu::show_detail, inlined via self
        // (a trait default method cannot forward unsized `self` as
        // `&mut dyn PlatformUi`). Mirrors show_detail_screen below.
        let cols = self.option_cols();
        let lines = wrap_text_with(selected, cols, &|inner: &str| self.icon_token_cols(inner));
        let lang = self.ui_lang();
        let mut off = 0usize;
        const H: usize = 8;
        loop {
            self.clear_screen();
            self.println(scroll_hint(lang));
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&more_line(lines.len() - end, lang));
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
            {
                return;
            }
            self.wait_vblank();
        }
    }

    /// Reset VRAM tile pressure (commit an empty frame so the previous
    /// screen's dead tiles are collected before the next screen allocates).
    /// Ports with a pooled tile allocator (GBA) override this and call it
    /// on heavy screen transitions; other ports no-op.
    fn reset_vram(&mut self) {
    }

    /// In-match Start menu (stats + game log + card zones). Openable from
    /// the board, the action list, and choice menus. Ports without a start
    /// menu no-op (Start stays inert there).
    fn open_start_menu(&mut self, _gs: &GameState) {
    }

    /// Modular detail screen: card art for `art_card_no`, `header` lines,
    /// then scrollable `body` text. One hook serves every detail view —
    /// action detail (L: full action text + acting card), card detail (R:
    /// stats + ability), choice hint (L: prompt + source card), cursor
    /// detail (R). The default renders header + body as paginated text;
    /// ports with art (GBA) override with a graphical screen reusing the
    /// same parts, so new detail types compose instead of re-rendering.
    fn show_detail_screen(
        &mut self,
        _gs: &GameState,
        _art_card_no: Option<&str>,
        header: &[String],
        body: &str,
    ) {
        let cols = self.option_cols();
        let mut lines: Vec<String> = header.to_vec();
        if !header.is_empty() && !body.trim().is_empty() {
            lines.push(String::new());
        }
        lines.extend(wrap_text_with(body, cols, &|inner: &str| {
            self.icon_token_cols(inner)
        }));
        let mut off = 0usize;
        const H: usize = 8; // 9 screen rows, one held for a hint bar
        loop {
            self.clear_screen();
            self.println(scroll_hint(self.ui_lang()));
            let end = (off + H).min(lines.len());
            for l in &lines[off..end] {
                self.println(l);
            }
            if lines.len() > end {
                self.println(&more_line(lines.len() - end, self.ui_lang()));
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
            {
                return;
            }
            self.wait_vblank();
        }
    }
}

/// Graphical card-choice grid (3DS-style): shows one card image per option
/// instead of a text-only list. `dimmed` (1:1 with `items`) marks options
/// that can't be picked — ports render them greyed/dimmed like the 3DS
/// `disabled` overlay. Forwards to the shared [`crate::choice_renderer`]
/// grid, which draws via [`PlatformUi::draw_card_image`] and composites on
/// ports that queue art (e.g. GBA `Display::queue_card_image`).
pub fn choose_card_grid(
    ui: &mut dyn PlatformUi,
    gs: &GameState,
    title: &str,
    items: &[String],
    card_nos: &[String],
    allow_skip: bool,
    dimmed: Option<&[bool]>,
) -> Option<usize> {
    crate::choice_renderer::render_card_choice_grid(ui, gs, title, items, card_nos, allow_skip, dimmed)
}

/// Width of a single character in half-width columns (CJK glyphs = 2).
pub(crate) fn char_cols(c: char) -> usize {
    if (c as u32) < 0x1100 {
        1
    } else {
        2
    }
}

/// Column width estimate for a `{{name|label}}` texticon token's inner part.
/// Renderers substitute the token with a baked icon whose width varies by
/// name; the label's column count (min 2, like a CJK glyph) is a close
/// portable estimate good enough to wrap around — the default
/// `PlatformUi::icon_token_cols` returns this; ports with real
/// per-icon advances override it.
pub fn token_label_cols(inner: &str) -> usize {
    let label = inner.split('|').next_back().unwrap_or("");
    2.max(label.chars().map(char_cols).sum())
}

/// Split `text` into per-char pieces, keeping `{{...}}` texticon tokens as
/// single atomic `(width, token)` units so wrapping never cuts a token in
/// half (renderers draw the whole token as one inline icon). Token
/// widths come from `est` (see `PlatformUi::icon_token_cols`).
fn text_units_with<'a>(text: &'a str, est: &dyn Fn(&str) -> usize) -> Vec<(usize, &'a str)> {
    let mut units: Vec<(usize, &str)> = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        if text[i..].starts_with("{{") {
            if let Some(close) = text[i + 2..].find("}}") {
                let end = i + 2 + close + 2;
                let inner = &text[i + 2..i + 2 + close];
                units.push((est(inner), &text[i..end]));
                i = end;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        units.push((char_cols(ch), &text[i..i + ch.len_utf8()]));
        i += ch.len_utf8();
    }
    units
}

/// Wrap `text` into lines of at most `cols` half-width columns, honouring
/// existing newlines as hard breaks and keeping `{{...}}` texticon tokens
/// intact. Public so console ports reuse it instead of re-rolling
/// token-unaware wrappers. Token widths use the label estimate
/// (`token_label_cols`); ports with real icon advances should call
/// `wrap_text_with` with their `PlatformUi::icon_token_cols`.
pub fn wrap_text(text: &str, cols: usize) -> Vec<String> {
    wrap_text_with(text, cols, &token_label_cols)
}

/// `wrap_text` with a caller-supplied token-width estimator
/// (`inner` = token body between `{{` and `}}`), for ports whose
/// icons have known advances.
pub fn wrap_text_with(text: &str, cols: usize, est: &dyn Fn(&str) -> usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut w = 0usize;
    for piece in text.split('\n') {
        for (cw, unit) in text_units_with(piece, est) {
            if w + cw > cols && !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
                w = 0;
            }
            cur.push_str(unit);
            w += cw;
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

/// Truncate `text` to a single line of at most `cols` columns, marking the
/// cut so the player knows more is available (see the L/R detail viewer).
/// `{{...}}` texticon tokens are kept whole: a token that no longer fits
/// ends the line instead of being cut in half. Public for console ports.
/// Token widths use the label estimate; see `one_line_with`.
pub fn one_line(text: &str, cols: usize) -> String {
    one_line_with(text, cols, &token_label_cols)
}

/// `one_line` with a caller-supplied token-width estimator.
pub fn one_line_with(text: &str, cols: usize, est: &dyn Fn(&str) -> usize) -> String {
    let mut s = String::new();
    let mut w = 0usize;
    for (cw, unit) in text_units_with(text, est) {
        if w + cw > cols {
            s.push_str("..");
            break;
        }
        s.push_str(unit);
        w += cw;
    }
    s
}

#[cfg(any(feature = "gba", feature = "ds"))]
fn heart_icon_for(c: &crate::card::HeartColor) -> Option<&'static str> {
    use crate::card::HeartColor;
    match c {
        HeartColor::Heart00 => Some("heart_00"),
        HeartColor::Heart01 => Some("heart_01"),
        HeartColor::Heart02 => Some("heart_02"),
        HeartColor::Heart03 => Some("heart_03"),
        HeartColor::Heart04 => Some("heart_04"),
        HeartColor::Heart05 => Some("heart_05"),
        HeartColor::Heart06 => Some("heart_06"),
        HeartColor::BAll => Some("icon_b_all"),
        HeartColor::Draw => Some("icon_draw"),
        HeartColor::Score => Some("icon_score"),
        HeartColor::All => Some("icon_all"),
        // ver.1.09: 橙 heart (rule 2.1.1.1). There is NO orange heart icon in
        // any asset set (only heart_00..06 + icon_all), and the orange BLADE
        // heart is a different icon family - so this used to name
        // `heart_08`, which exists nowhere and rendered an unknown token.
        // None falls back to the plain text label, which always renders.
        HeartColor::Orange => None,
    }
}

/// Format a heart map — GBA/3DS emit `{{icon}}` markers, other ports keep "R2 B3" plain.
#[cfg(any(feature = "gba", feature = "ds"))]
pub fn heart_str(hm: &crate::card::HeartMap) -> String {
    hm.iter()
        .map(|(c, v)| {
            if let Some(name) = heart_icon_for(c) {
                format!("{{{{{}.png|{}}}}}{}", name, name, v)
            } else {
                format!("{}{}", c.short_label(), v)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
#[cfg(not(any(feature = "gba", feature = "ds")))]
pub fn heart_str(hm: &crate::card::HeartMap) -> String {
    hm.iter()
        .map(|(c, v)| format!("{}{}", c.short_label(), v))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Single-line stat summary — GBA/DS use baked texticons, others keep plain codes.
#[cfg(any(feature = "gba", feature = "ds"))]
pub fn card_stat_text(card: &Card) -> String {
    use crate::card::CardType;
    match card.card_type {
        CardType::Member => {
            let mut s = String::new();
            if let Some(cost) = card.cost {
                if cost > 0 {
                    s.push_str(&format!("{{{{icon_energy.png|E}}}}{}  ", cost));
                }
            }
            let hs = card
                .base_heart
                .as_ref()
                .map(|bh| heart_str(&bh.hearts))
                .unwrap_or_default();
            if !hs.is_empty() {
                s.push_str(&hs);
                s.push_str("  ");
            }
            if card.blade > 0 {
                s.push_str(&format!("{{{{icon_blade.png|BLADE}}}}{}", card.blade));
            }
            s
        }
        CardType::Live => {
            let mut s = String::new();
            if let Some(score) = card.score {
                if score > 0 {
                    s.push_str(&format!("{{{{icon_score.png|SCORE}}}}{}  ", score));
                }
            }
            let ns = card
                .need_heart
                .as_ref()
                .map(|nh| heart_str(&nh.hearts))
                .unwrap_or_default();
            if !ns.is_empty() {
                s.push_str(&ns);
            }
            s
        }
        CardType::Energy => String::new(),
    }
}
#[cfg(not(any(feature = "gba", feature = "ds")))]
pub fn card_stat_text(card: &Card) -> String {
    use crate::card::CardType;
    match card.card_type {
        CardType::Member => {
            let mut s = String::new();
            if let Some(cost) = card.cost {
                if cost > 0 {
                    s.push_str(&format!("E{}  ", cost));
                }
            }
            let hs = card
                .base_heart
                .as_ref()
                .map(|bh| heart_str(&bh.hearts))
                .unwrap_or_default();
            if !hs.is_empty() {
                s.push_str(&hs);
                s.push_str("  ");
            }
            if card.blade > 0 {
                s.push_str(&format!("BL{}", card.blade));
            }
            s
        }
        CardType::Live => {
            let mut s = String::new();
            if let Some(score) = card.score {
                if score > 0 {
                    s.push_str(&format!("SC{}  ", score));
                }
            }
            let ns = card
                .need_heart
                .as_ref()
                .map(|nh| heart_str(&nh.hearts))
                .unwrap_or_default();
            if !ns.is_empty() {
                s.push_str(&ns);
            }
            s
        }
        CardType::Energy => String::new(),
    }
}

/// Detail-screen title line for a card: `[card_no] name`. Every port's
/// card/art/detail viewer opens with this line, so it lives here once.
pub fn card_detail_title(card: &Card) -> String {
    format!("[{}] {}", card.card_no, card.name)
}

/// A card's ability text. In compact builds `ability_text()` is empty, so the
/// abilities are decoded from bytecode (which reconstructs `full_text`).
/// `{{...}}` icon markers are kept so the renderer can show them.
pub fn card_ability_text(card: &Card) -> String {
    let mut parts: Vec<String> = Vec::new();
    for ab in card.resolved_abilities() {
        let t = ab.full_text.trim();
        if !t.is_empty() {
            parts.push(t.to_string());
        }
    }
    if parts.is_empty() {
        card.ability_text().trim().to_string()
    } else {
        parts.join("\n")
    }
}

pub use crate::game::menu::*;
pub use crate::game::match_runner::*;
pub use crate::game::language::{Lang, select_language};
pub use crate::game::link::{LinkAction, LinkTransport, run_link_match};
