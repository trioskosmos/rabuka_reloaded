//! Console menu / navigation front-end.
//!
//! Every scrollable list, the per-turn action menu, the choice prompts, and
//! the result viewer live here. They are port-agnostic: each takes a
//! `&mut dyn PlatformUi` (or a generic `U: PlatformUi`) and drives it. The
//! low-level text/card formatting they rely on lives in `platform_ui`, and the
//! shared game loop that calls these lives in `match_runner`.

#[cfg(feature = "no_std")]
use alloc::format;
use crate::core::constants::CountCast;
#[cfg(feature = "no_std")]
use alloc::string::{String, ToString};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;
#[cfg(not(feature = "no_std"))]
use std::format;

use crate::ability::types::Choice;
use crate::ability::util::zone_cards;

use crate::game::game_setup;
use crate::game::language::{more_line, scroll_hint, skip_row, Lang};
use crate::game::platform_ui::{card_ability_text, card_detail_title, card_stat_text, choose_card_grid, one_line_with, PlatformUi, wrap_text_with};
use crate::game_state::GameState;
use crate::turn::TurnEngine;

/// Resolve a Choice's prompt in the port's language: Japanese prefers
/// `description_ja`, every other language prefers `description_en`, each
/// falling back to the Japanese source `description`. Single place to
/// extend when a third language ships (add `description_<code>` on
/// [`Choice`] and match it here).
fn choice_prompt<'a>(choice: &'a Choice, fallback: &'a str, lang: Lang) -> &'a str {
    match lang {
        Lang::Japanese => choice
            .description_ja()
            .or(choice.description_en())
            .unwrap_or(fallback),
        _ => choice
            .description_en()
            .or(choice.description_ja())
            .unwrap_or(fallback),
    }
}

/// Scrollable full-text viewer. Shows `lines` in a window; Up/Down scroll,
/// and A/B/L/R close it back to the menu without disturbing the option list's
/// own scroll position.
fn show_lines(ui: &mut dyn PlatformUi, lines: &[String]) {
    let mut off = 0usize;
    const H: usize = 8; // 9 screen rows, one held for a hint bar
    // Console chrome follows the port's language like every other prompt.
    let lang = ui.ui_lang();
    loop {
        ui.clear_screen();
        ui.println(scroll_hint(lang));
        let end = (off + H).min(lines.len());
        for l in &lines[off..end] {
            ui.println(l);
        }
        if lines.len() > end {
            ui.println(&more_line(lines.len() - end, lang));
        }
        ui.swap_buffers();
        ui.poll_input();
        if ui.just_pressed_up() {
            off = off.saturating_sub(1);
        } else if ui.just_pressed_down() && off + H < lines.len() {
            off += 1;
        } else if ui.just_pressed_a()
            || ui.just_pressed_b()
            || ui.just_pressed_l()
            || ui.just_pressed_r()
            || ui.just_pressed_start()
        {
            return;
        }
        ui.wait_vblank();
    }
}

/// Wrap `text` and show it in a scrollable viewer (L: full action/ability text).
pub(crate) fn show_detail(ui: &mut dyn PlatformUi, text: &str) {
    let cols = ui.option_cols();
    let lines = wrap_text_with(text, cols, &|inner: &str| ui.icon_token_cols(inner));
    show_lines(ui, &lines);
}

/// What an option's detail key (L / R / X) opens. Every row declares
/// its kind up front, instead of the menu guessing from context:
/// a row whose whole meaning is its label (a language autonym, a
/// mode name, the [Skip] row) is [`MenuDetail::None`] and detail
/// keys are dead on it; a row backed by a card opens the card
/// viewer; a row with longer text than fits one line opens that
/// text; a row backed by a collection (a deck) opens the port's
/// list-detail hook (deck-contents viewer on graphical ports).
#[derive(Clone, Copy)]
pub enum MenuDetail<'a> {
    /// No detail: detail keys do nothing on this row.
    None,
    /// Full text viewer over this (untruncated) text.
    Text(&'a str),
    /// Card viewer for this card number (R/X; L falls back to the
    /// list-detail hook, matching the legacy card-list split).
    Card(&'a str),
    /// Port list-detail hook over (menu title, row label) — e.g.
    /// the deck-contents viewer for deck rows.
    ListRow,
}

/// One selectable row: its one-line label plus what its detail key
/// opens (see [`MenuDetail`]). Legacy string-list APIs derive these
/// per row (skip row = `basic`, card rows = `card`, other rows =
/// `text`/`list_row` per their historical behavior).
#[derive(Clone, Copy)]
pub struct MenuOption<'a> {
    pub label: &'a str,
    pub detail: MenuDetail<'a>,
}

impl<'a> MenuOption<'a> {
    /// A basic option: label only, no detail.
    pub const fn basic(label: &'a str) -> Self {
        MenuOption {
            label,
            detail: MenuDetail::None,
        }
    }
    /// An option whose full text (past the one-line row) opens in
    /// the text viewer.
    pub const fn text(label: &'a str, detail: &'a str) -> Self {
        MenuOption {
            label,
            detail: MenuDetail::Text(detail),
        }
    }
    /// An option backed by a card: R/X open its card viewer.
    pub const fn card(label: &'a str, card_no: &'a str) -> Self {
        MenuOption {
            label,
            detail: MenuDetail::Card(card_no),
        }
    }
    /// An option backed by a collection: detail keys open the
    /// port's list-detail hook (deck contents).
    pub const fn list_row(label: &'a str) -> Self {
        MenuOption {
            label,
            detail: MenuDetail::ListRow,
        }
    }
}

/// Open one option's declared detail. `prefer_card` (R/X vs L) picks
/// the card viewer over the list hook for card-backed rows; menus
/// without a `GameState` (plain option lists) fall back to the hook.
fn open_option_detail(
    ui: &mut dyn PlatformUi,
    gs: Option<&GameState>,
    title: &str,
    opt: &MenuOption,
    prefer_card: bool,
) {
    match opt.detail {
        MenuDetail::None => {}
        MenuDetail::Text(text) => show_detail(ui, text),
        MenuDetail::ListRow => ui.show_list_detail(title, opt.label),
        MenuDetail::Card(card_no) => {
            if prefer_card {
                if let Some(gs) = gs {
                    ui.show_card_detail(gs, card_no);
                    return;
                }
            }
            ui.show_list_detail(title, opt.label);
        }
    }
}

/// Show the game result screen and wait for a button press.
/// Follows the port's language (default Japanese) like every other prompt.
pub fn show_result(ui: &mut dyn PlatformUi, gs: &GameState) {
    let ja = ui.ui_lang() == Lang::Japanese;
    let zone_line = |label: &str, p: &crate::core::player::Player| {
        if ja {
            format!(
                "{} 成功:{} 控え室:{}",
                label,
                p.success_live_card_zone.cards.len(),
                p.waitroom.cards.len()
            )
        } else {
            format!(
                "{} success:{} wait:{}",
                label,
                p.success_live_card_zone.cards.len(),
                p.waitroom.cards.len()
            )
        }
    };
    loop {
        ui.clear_screen();
        ui.println(if ja {
            "=== ゲームオーバー ==="
        } else {
            "=== GAME OVER ==="
        });
        ui.println(&format!("{:?}", gs.game_result));
        ui.println(&zone_line("P1", &gs.player1));
        ui.println(&zone_line("P2", &gs.player2));
        ui.println(if ja {
            "A/Bを押して続ける"
        } else {
            "Press A/B to continue"
        });
        ui.poll_input();
        if ui.just_pressed_a() || ui.just_pressed_b() || ui.just_pressed_start() {
            break;
        }
        ui.wait_vblank();
    }
}

/// Select from a list of items, starting the cursor at `initial`.
/// Returns the selected index, or None when `cancelable` and B is pressed.
/// Start button also confirms (same as A). Left/Right page by one window.
/// [`select`] is this with `initial = 0` and no cancel; menus that restore
/// a previous choice (e.g. the engine language picker) pass it in.
pub fn select_with_initial(
    ui: &mut dyn PlatformUi,
    items: &[&str],
    title: &str,
    initial: usize,
) -> usize {
    // Legacy string lists: every row carries the list-detail hook,
    // matching the historical L/R/X behavior of this entry point.
    // Menus whose rows are basic options or collections with their
    // own detail semantics should use [`select_options`] instead.
    let options: Vec<MenuOption> = items.iter().map(|l| MenuOption::list_row(l)).collect();
    select_options(ui, &options, title, initial, false).unwrap_or(0)
}

/// Cancelable variant of [`select_with_initial`]: B backs out with None
/// (e.g. deck pickers returning to the previous screen). Ports that used
/// plain [`select`] keep the old no-cancel behavior untouched.
pub fn select_opt(
    ui: &mut dyn PlatformUi,
    items: &[&str],
    title: &str,
    initial: usize,
) -> Option<usize> {
    let options: Vec<MenuOption> = items.iter().map(|l| MenuOption::list_row(l)).collect();
    select_options(ui, &options, title, initial, true)
}

/// Select from descriptor rows ([`MenuOption`]): each row declares
/// what its detail keys open, so basic options (mode names, language
/// autonyms) carry no detail while deck rows open the port's
/// contents viewer. Returns the selected index, or None when
/// `cancelable` and B is pressed. Start also confirms (like A);
/// Left/Right page by one window.
pub fn select_options(
    ui: &mut dyn PlatformUi,
    options: &[MenuOption],
    title: &str,
    initial: usize,
    cancelable: bool,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let mut sel: usize = initial.min(options.len() - 1);
    let mut scroll: usize = 0;
    let vis = ui.option_rows();
    let cols = ui.option_cols();
    // Same hoist as the other selectors: wrap once, swap the cursor
    // per frame.
    let est = |inner: &str| ui.icon_token_cols(inner);
    let rows: Vec<String> = options
        .iter()
        .map(|opt| one_line_with(&format!("   {}", opt.label), cols, &est))
        .collect();
    loop {
        draw_option_page(ui, title, &rows, sel, &mut scroll, vis, |_| "");
        ui.swap_buffers();
        ui.poll_input();
        if ui.just_pressed_up() {
            sel = if sel == 0 { options.len() - 1 } else { sel - 1 };
        } else if ui.just_pressed_down() {
            sel = if sel + 1 == options.len() { 0 } else { sel + 1 };
        } else if ui.just_pressed_left() {
            sel = sel.saturating_sub(vis);
        } else if ui.just_pressed_right() {
            sel = (sel + vis).min(options.len() - 1);
        } else if ui.just_pressed_l() {
            open_option_detail(ui, None, title, &options[sel], false);
        } else if ui.just_pressed_r() || ui.just_pressed_x() {
            open_option_detail(ui, None, title, &options[sel], true);
        } else if ui.just_pressed_a() || ui.just_pressed_start() {
            return Some(sel);
        } else if cancelable && ui.just_pressed_b() {
            return None;
        }
        ui.wait_vblank();
    }
}

/// Scroll `sel` into view and draw one page of a flat option list — the section
/// shared by every non-detailed selector below: title, the visible pre-wrapped
/// rows (bytes `[0..2]` are the cursor slot), and a 「…もっと」 line when rows
/// remain below the fold. `extra` appends a per-row suffix (e.g. the dim
/// marker); pass `|_| ""` when there is none. `scroll` is the caller's top row.
fn draw_option_page(
    ui: &mut dyn PlatformUi,
    title: &str,
    rows: &[String],
    sel: usize,
    scroll: &mut usize,
    vis: usize,
    extra: impl Fn(usize) -> &'static str,
) {
    if sel < *scroll {
        *scroll = sel;
    }
    if sel >= *scroll + vis {
        *scroll = sel + 1 - vis;
    }
    ui.clear_screen();
    ui.println(title);
    let end = (*scroll + vis).min(rows.len());
    let mut buf = String::new();
    for (n, row) in rows.iter().enumerate().skip(*scroll).take(end - *scroll) {
        buf.clear();
        buf.push_str(if n == sel { " >" } else { "  " });
        buf.push_str(&row[2..]);
        buf.push_str(extra(n));
        ui.println(&buf);
    }
    if rows.len() > end {
        ui.println(&more_line(rows.len() - end, ui.ui_lang()));
    }
}

/// Select from a list of items. Returns the selected index.
/// Start button also confirms (same as A).
pub fn select(ui: &mut dyn PlatformUi, items: &[&str], title: &str) -> usize {
    select_with_initial(ui, items, title, 0)
}

/// Select from a list of string items with optional skip. Returns None if skipped.
pub fn menu_select(
    ui: &mut dyn PlatformUi,
    items: &[String],
    title: &str,
    allow_skip: bool,
) -> Option<usize> {
    let mut all_items: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
    let skip_idx = if allow_skip {
        all_items.push(skip_row(ui.ui_lang()));
        Some(all_items.len() - 1)
    } else {
        None
    };
    let mut sel: usize = 0;
    let mut scroll: usize = 0;
    let vis = ui.option_rows();
    let cols = ui.option_cols();
    // Rows are invariant while the menu is open; wrap them once (the 3-space
    // base keeps the original "prefix + space + item" layout) and per frame
    // only swap the cursor onto a reused buffer.
    let est = |inner: &str| ui.icon_token_cols(inner);
    let rows: Vec<String> = all_items
        .iter()
        .map(|item| one_line_with(&format!("   {item}"), cols, &est))
        .collect();
    // Per-row detail kinds: real items open their full text; the
    // appended [Skip] row is a basic option with no detail.
    let options: Vec<MenuOption> = all_items
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if Some(i) == skip_idx {
                MenuOption::basic(l)
            } else {
                MenuOption::text(l, l)
            }
        })
        .collect();
    loop {
        draw_option_page(ui, title, &rows, sel, &mut scroll, vis, |_| "");
        ui.swap_buffers();
        ui.poll_input();
        if ui.just_pressed_up() {
            sel = if sel == 0 { all_items.len() - 1 } else { sel - 1 };
        } else if ui.just_pressed_down() {
            sel = if sel + 1 == all_items.len() { 0 } else { sel + 1 };
        } else if ui.just_pressed_left() {
            sel = sel.saturating_sub(vis);
        } else if ui.just_pressed_right() {
            sel = (sel + vis).min(all_items.len() - 1);
        } else if ui.just_pressed_l() {
            open_option_detail(ui, None, title, &options[sel], false);
        } else if ui.just_pressed_r() || ui.just_pressed_x() {
            open_option_detail(ui, None, title, &options[sel], true);
        } else if ui.just_pressed_a() || ui.just_pressed_start() {
            if Some(sel) == skip_idx {
                return None;
            }
            return Some(sel);
        } else if ui.just_pressed_b() {
            // B skips exactly like the [Skip] row: only when skipping is
            // allowed, otherwise it stays dead (mandatory prompts need an
            // explicit pick, matching the card grid's B behavior contract).
            if skip_idx.is_some() {
                return None;
            }
        }
        ui.wait_vblank();
    }
}

/// Select from a list of string items with optional card images.
/// Returns the selected index. `card_nos` (1:1 with `items`, `""` when a
/// row has no card) backs the R shortcut: the focused card opens in the
/// port's art detail viewer ([`PlatformUi::show_card_detail`], text fallback
/// on text ports), like the 3DS list + detail split. `dimmed` (1:1 with
/// `items`, skip row excluded) marks unpickable rows: shown dimmed (and
/// `" --"` suffixed on text ports) and A on them is ignored.
pub fn menu_select_with_cards(
    ui: &mut dyn PlatformUi,
    gs: &GameState,
    items: &[String],
    title: &str,
    allow_skip: bool,
    card_nos: Option<&[String]>,
    dimmed: Option<&[bool]>,
) -> Option<usize> {
    let mut all_items: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
    let skip_idx = if allow_skip {
        all_items.push(skip_row(ui.ui_lang()));
        Some(all_items.len() - 1)
    } else {
        None
    };
    let mut sel: usize = 0;
    let mut scroll: usize = 0;
    let vis = ui.option_rows();
    let cols = ui.option_cols();
    // Rows are invariant while the menu is open; wrap them once.
    let est = |inner: &str| ui.icon_token_cols(inner);
    let rows: Vec<String> = all_items
        .iter()
        .map(|item| one_line_with(&format!("   {item}"), cols, &est))
        .collect();
    let card_nos = card_nos.unwrap_or(&[]);
    let is_dimmed = |n: usize| -> bool { dimmed.and_then(|d| d.get(n).copied()).unwrap_or(false) };
    // Per-row detail kinds: card-backed rows open the graphical card
    // viewer on R/X (3DS list + detail split — queuing thumbnails here
    // would trample the full-width text rows on single-screen ports);
    // card-less rows open their full text; the [Skip] row is basic.
    let options: Vec<MenuOption> = all_items
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if Some(i) == skip_idx {
                MenuOption::basic(l)
            } else if let Some(no) = card_nos.get(i).filter(|n| !n.is_empty()) {
                MenuOption::card(l, no)
            } else {
                MenuOption::text(l, l)
            }
        })
        .collect();
    loop {
        draw_option_page(ui, title, &rows, sel, &mut scroll, vis, |n| {
            // Dimmed rows read as unpickable on text-only ports too.
            if Some(n) != skip_idx && is_dimmed(n) {
                " --"
            } else {
                ""
            }
        });
        ui.swap_buffers();
        ui.poll_input();
        if ui.just_pressed_up() {
            sel = if sel == 0 { all_items.len() - 1 } else { sel - 1 };
        } else if ui.just_pressed_down() {
            sel = if sel + 1 == all_items.len() { 0 } else { sel + 1 };
        } else if ui.just_pressed_left() {
            sel = sel.saturating_sub(vis);
        } else if ui.just_pressed_right() {
            sel = (sel + vis).min(all_items.len() - 1);
        } else if ui.just_pressed_l() {
            open_option_detail(ui, Some(gs), title, &options[sel], false);
        } else if ui.just_pressed_r() || ui.just_pressed_x() {
            // X mirrors R: on the 3DS graphical flow X is the
            // card-preview button.
            open_option_detail(ui, Some(gs), title, &options[sel], true);
        } else if ui.just_pressed_a() || ui.just_pressed_start() {
            if Some(sel) == skip_idx {
                return None;
            }
            // Dimmed rows can't be picked.
            if is_dimmed(sel) {
                ui.wait_vblank();
            } else {
                return Some(sel);
            }
        } else if ui.just_pressed_b() {
            // B skips exactly like the [Skip] row: only when skipping is
            // allowed, otherwise it stays dead (mandatory prompts need an
            // explicit pick, matching the card grid's B behavior contract).
            if skip_idx.is_some() {
                return None;
            }
        }
        ui.wait_vblank();
    }
}

/// Select from options with full multi-line body text (3DS auto-ability
/// queue style). `items` are (header, body, card_no) with card_no `""`
/// when the row has no card. The list anchors the selected option at the
/// top with ^+N / v+N scroll indicators, so long ability text stays
/// readable — one_line rows would truncate it away. L shows the row's full
/// text, R the card's art detail (text fallback without a card). Returns
/// the selected index, or None if skipped.
pub fn menu_select_detailed(
    ui: &mut dyn PlatformUi,
    gs: &GameState,
    items: &[(String, String, String)],
    title: &str,
    allow_skip: bool,
) -> Option<usize> {
    let mut all_items: Vec<(String, String, String)> = items.to_vec();
    let skip_idx = if allow_skip {
        all_items.push((
            String::from(skip_row(ui.ui_lang())),
            String::new(),
            String::new(),
        ));
        Some(all_items.len() - 1)
    } else {
        None
    };
    if all_items.is_empty() {
        return None;
    }
    let mut sel: usize = 0;
    let vis = ui.option_rows();
    let cols = ui.option_cols();
    // Bodies are invariant while the menu is open; wrap once.
    let est = |inner: &str| ui.icon_token_cols(inner);
    let bodies: Vec<Vec<String>> = all_items
        .iter()
        .map(|(_, body, _)| wrap_text_with(body, cols, &est))
        .collect();
    // Line count of one item (header + body), for the v+N remainder.
    let item_lines = |n: usize| -> usize { 1 + bodies[n].len() };
    loop {
        ui.clear_screen();
        ui.println(title);
        if sel > 0 {
            ui.println(&format!("^ +{}", sel));
        }
        // Window anchored at the selected item, like the 3DS queue: the
        // selected option (and its full ability text) is always visible.
        let mut shown = 0usize;
        let mut n = sel;
        let mut leftover = 0usize;
        while n < all_items.len() {
            let need = item_lines(n);
            if shown > 0 && shown + need > vis {
                leftover += need;
                for m in n + 1..all_items.len() {
                    leftover += item_lines(m);
                }
                break;
            }
            if shown + need > vis && shown == 0 {
                // Single option taller than the window: show its head.
                let (header, _, _) = &all_items[n];
                ui.println(&format!(" > {}", header));
                for line in bodies[n].iter().take(vis - 1) {
                    ui.println(&format!("  {}", line));
                }
                leftover = bodies[n].len().saturating_sub(vis - 1);
                for m in n + 1..all_items.len() {
                    leftover += item_lines(m);
                }
                break;
            }
            let (header, _, _) = &all_items[n];
            ui.println(&format!(
                "{} {}",
                if n == sel { " >" } else { "  " },
                header
            ));
            for line in &bodies[n] {
                ui.println(&format!("  {}", line));
            }
            shown += need;
            n += 1;
        }
        if leftover > 0 {
            ui.println(&format!("v +{}", leftover));
        }
        ui.swap_buffers();
        ui.poll_input();
        if ui.just_pressed_up() {
            sel = if sel == 0 { all_items.len() - 1 } else { sel - 1 };
        } else if ui.just_pressed_down() {
            sel = if sel + 1 == all_items.len() { 0 } else { sel + 1 };
        } else if ui.just_pressed_left() {
            sel = sel.saturating_sub(vis);
        } else if ui.just_pressed_right() {
            sel = (sel + vis).min(all_items.len() - 1);
        } else if ui.just_pressed_l() {
            // The [Skip] row is a basic option: no detail text.
            if Some(sel) != skip_idx {
                let (header, body, _) = &all_items[sel];
                show_detail(ui, &format!("{}\n{}", header, body));
            }
        } else if ui.just_pressed_r() || ui.just_pressed_x() {
            if Some(sel) != skip_idx {
                let (header, body, card_no) = &all_items[sel];
                if !card_no.is_empty() {
                    ui.show_card_detail(gs, card_no);
                } else {
                    show_detail(ui, &format!("{}\n{}", header, body));
                }
            }
        } else if ui.just_pressed_a() || ui.just_pressed_start() {
            if Some(sel) == skip_idx {
                return None;
            }
            return Some(sel);
        } else if ui.just_pressed_b() {
            // B skips exactly like the [Skip] row: only when skipping is
            // allowed, otherwise it stays dead (mandatory prompts need an
            // explicit pick, matching the card grid's B behavior contract).
            if skip_idx.is_some() {
                return None;
            }
        }
        ui.wait_vblank();
    }
}

/// Shared action-list picker behind [`human_turn`] (and link-mode local
/// picks): drives `ui` over `acts` and returns the picked index. Loops
/// until A is pressed — callers guarantee a non-empty list.
pub fn select_action(
    ui: &mut dyn PlatformUi,
    gs: &GameState,
    acts: &[game_setup::Action],
) -> usize {
    let mut sel = 0;
    let mut scroll = 0;
    let vis = ui.action_visible_rows();
    let cols = ui.option_cols();

    // Nothing on this screen changes between frames except the cursor: gs is
    // read-only until an action executes (which returns). Building every line
    // via format! + DB lookups *per poll* was the dominant cost on interpreted
    // console targets (Dreamcast/WAMR), so construct it all once up front.
    // Text is resolved in the port's language (PlatformUi::ui_lang, default
    // Japanese) so language switching works on every console port.
    let lang = ui.ui_lang();
    // Header phase follows the port's language (zone counts stay compact).
    let header_turn = match lang {
        Lang::Japanese => format!(
            "ターン{} | {}",
            gs.turn_number,
            gs.current_phase.label_jp()
        ),
        _ => format!("Turn {} | {:?}", gs.turn_number, gs.current_phase),
    };
    let p1 = &gs.player1;
    let p2 = &gs.player2;
    let is_p1 = gs.active_player().id == "p1";
    let tag = |a: bool| if a { ">>" } else { "  " };
    let header_p1 = format!(
        "{} P1 h:{} e:{} dk:{}",
        tag(is_p1),
        p1.hand.cards.len(),
        p1.energy_zone.active_count(),
        p1.main_deck.cards.len()
    );
    let header_p2 = format!(
        "{} P2 h:{} e:{} dk:{}",
        tag(!is_p1),
        p2.hand.cards.len(),
        p2.energy_zone.active_count(),
        p2.main_deck.cards.len()
    );
    // Rows carry the neutral 2-char prefix through one_line so the wrapped
    // width matches the original exactly; per frame only bytes [0..2] differ,
    // swapped onto a reused buffer instead of re-running fmt machinery.
    // Token widths come from the port's icon advances, so a row shown
    // truncated here truncates at the port's true line width.
    let est = |inner: &str| ui.icon_token_cols(inner);
    let rows: Vec<String> = acts
        .iter()
        .map(|a| {
            let line = a.display_desc_for(lang).lines().next().unwrap_or("");
            // Card tag disambiguates rows that don't name their card
            // ("Draw 2", "Pass"...). When the row already contains the
            // name, appending " [Name]" is pure redundancy, so skip it.
            let tag_str = a
                .parameters
                .as_ref()
                .and_then(|p| p.card_no.as_ref())
                .and_then(|n| gs.card_database.get_card_by_no(n))
                .filter(|c| !line.contains(c.name.as_ref()))
                .map(|c| format!(" [{}]", c.name))
                .unwrap_or_default();
            one_line_with(&format!("  {line}{tag_str}"), cols, &est)
        })
        .collect();
    let action_cards: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        for a in acts {
            if let Some(n) = a.parameters.as_ref().and_then(|p| p.card_no.as_ref()) {
                if !v.contains(n) {
                    v.push(n.clone());
                }
            }
        }
        v
    };
    // Per-row backing cards for board-tap routing on graphical ports
    // (tap a card = jump to its first action row and confirm).
    let action_rows: Vec<Option<String>> = acts
        .iter()
        .map(|a| {
            a.parameters
                .as_ref()
                .and_then(|p| p.card_no.as_ref().map(|n| n.to_string()))
        })
        .collect();
    // Per-row stage areas for two-tap zone deployment on touch ports.
    let action_zones: Vec<u8> = acts
        .iter()
        .map(|a| {
            let p = a.parameters.as_ref();
            match p.and_then(|p| p.stage_area_index) {
                Some(0) => 1,
                Some(1) => 2,
                Some(2) => 3,
                Some(_) => 0,
                None => match p.and_then(|p| p.stage_area.as_deref()) {
                    Some("left") => 1,
                    Some("center") => 2,
                    Some("right") => 3,
                    _ => 0,
                },
            }
        })
        .collect();
    // Per-row baton flags for graphical baton pickers on touch ports.
    let action_batons: Vec<bool> = acts
        .iter()
        .map(|a| {
            a.parameters
                .as_ref()
                .and_then(|p| p.use_baton_touch)
                == Some(true)
        })
        .collect();
    // Per-row descriptions for graphical pickers whose rows may sit
    // outside the printed scroll window (baton sheet). Computed once:
    // the action list and language are fixed for this selection.
    let action_descs: Vec<String> = acts
        .iter()
        .map(|a| a.display_desc_for(lang).lines().next().unwrap_or("").to_string())
        .collect();
    loop {
        ui.clear_screen();
        ui.println(&header_turn);
        ui.println(&header_p1);
        ui.println(&header_p2);
        if sel < scroll {
            scroll = sel;
        }
        if sel >= scroll + vis {
            scroll = sel + 1 - vis;
        }
        let end = (scroll + vis).min(acts.len());
        let mut buf = String::new();
        for (a, row) in rows.iter().enumerate().skip(scroll).take(end - scroll) {
            buf.clear();
            buf.push_str(if a == sel { " >" } else { "  " });
            buf.push_str(row);
            ui.println(&buf);
        }
        if acts.len() > end {
            ui.println(&more_line(acts.len() - end, lang));
        }
        ui.set_actionable_cards(&action_cards);
        ui.set_action_rows(&action_rows);
        ui.set_action_zones(&action_zones);
        ui.set_action_baton(&action_batons);
        ui.set_action_descriptions(&action_descs);
        ui.set_selected_action(
            acts[sel].display_desc_for(lang).lines().next().unwrap_or(""),
            sel,
            acts.len(),
        );
        let consumed = ui.render_board(gs);
        ui.poll_input();
        if !consumed {
            if ui.just_pressed_down() {
                sel = if sel + 1 == acts.len() { 0 } else { sel + 1 };
            } else if ui.just_pressed_up() {
                sel = if sel == 0 { acts.len() - 1 } else { sel - 1 };
            } else if ui.just_pressed_left() {
                // Page jump (ports that consume Left/Right for their own
                // cursor report consumed=true above, so this only fires
                // where the keys would otherwise do nothing).
                sel = sel.saturating_sub(vis);
            } else if ui.just_pressed_right() {
                sel = (sel + vis).min(acts.len() - 1);
            } else if ui.just_pressed_l() {
                // Action detail: the full action text plus the acting
                // card's screen (art/stats/ability), composed by the
                // port's detail renderer from these parts.
                let act = &acts[sel];
                let card = act
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_no.as_ref())
                    .and_then(|n| gs.card_database.get_card_by_no(n));
                match card {
                    Some(c) => {
                        let header: Vec<String> =
                            vec![card_detail_title(c), card_stat_text(c)];
                        let ab = card_ability_text(c);
                        let desc = act.display_desc_for(lang);
                        let body = if ab.trim().is_empty() {
                            desc.to_string()
                        } else {
                            format!("{}\n\n{}", desc, ab)
                        };
                        ui.show_detail_screen(gs, Some(c.card_no.as_ref()), &header, &body);
                    }
                    None => {
                        ui.show_detail_screen(gs, None, &[], act.display_desc_for(lang));
                    }
                }
            } else if ui.just_pressed_r() || ui.just_pressed_x() {
                let card = acts[sel]
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_no.as_ref())
                    .and_then(|n| gs.card_database.get_card_by_no(n));
                if let Some(c) = card {
                    let header: Vec<String> =
                        vec![card_detail_title(c), card_stat_text(c)];
                    ui.show_detail_screen(
                        gs,
                        Some(c.card_no.as_ref()),
                        &header,
                        &card_ability_text(c),
                    );
                }
            } else if ui.just_pressed_start() {
                // In-match Start menu (stats + game log + zones), like
                // the 3DS/GBA board Start. Ports without an override
                // no-op here (Start stays inert there).
                ui.open_start_menu(gs);
            } else if ui.just_pressed_a() {
                return sel;
            }
        }
        ui.wait_vblank();
    }
}

/// Scrollable action list for a human player's turn.
/// Returns true if an action was executed, false if the turn was passed.
pub fn human_turn(
    ui: &mut dyn PlatformUi,
    gs: &mut GameState,
    acts: &[game_setup::Action],
) -> bool {
    let sel = select_action(ui, gs, acts);
    let _ = game_setup::execute_action(gs, &acts[sel]);
    true
}

/// Handle a pending player choice (SelectCard, SelectTarget, etc).
/// Returns true if the choice was handled.
pub fn handle_choice(ui: &mut dyn PlatformUi, gs: &mut GameState) -> bool {
    let choice = match gs.get_pending_choice() {
        Some(c) => c.clone(),
        None => return true,
    };
    // Port's language for every prompt below. The prompt is resolved once
    // here (Japanese prefers description_ja, others description_en) so no
    // arm hardcodes a language; arms keep matching the owned `choice`.
    let lang = ui.ui_lang();
    let prompt = choice_prompt(&choice, choice.description(), lang).to_string();
    let prompt = prompt.as_str();

    match choice {
        Choice::SelectAutoAbility {
            options,
            description: _description,
            ..
        } => {
            // Full ability text per option (3DS auto-ability queue style):
            // (header, body, card_no) rows show everything, unlike one_line
            // truncation which hid what each ability does.
            let items: Vec<(String, String, String)> = options
                .iter()
                .map(|o| {
                    let (header, card_no) = match o
                        .card_id
                        .and_then(|cid| gs.card_database.get_card(cid))
                    {
                        // Option names come from the same DB read, so the
                        // shared title helper covers both.
                        Some(c) => (card_detail_title(c), c.card_no.to_string()),
                        None => (o.card_name.clone(), String::new()),
                    };
                    (header, o.ability_text.clone(), card_no)
                })
                .collect();
            if items.is_empty() {
                TurnEngine::resume_with_choice(gs, Some(0), None).ok();
                return true;
            }
            let sel = menu_select_detailed(ui, gs, &items, prompt, false).unwrap_or(0);
            TurnEngine::resume_with_choice(gs, Some(sel.i16_count()), None).ok();
            true
        }
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            target_player_id,
            description: _description,
            filtered_indices,
            ..
        } => {
            let player = target_player_id
                .as_ref()
                .and_then(|pid| {
                    if pid == &gs.player1.id {
                        Some(&gs.player1)
                    } else if pid == &gs.player2.id {
                        Some(&gs.player2)
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| gs.active_player());
            // Option pool. Player zones resolve via `zone_cards`, but engine-
            // global pools don't live on a player: LookedAt (look abilities)
            // mirrors game_setup's ChoiceSelect resolution. This is also why
            // a look choice showed imageless "#i" rows before — `card_ids`
            // was empty so nothing resolved.
            let is_look_zone = zone == crate::ability::enums::ZoneId::LookedAt.to_str();
            let pool_ids: Vec<i16> = if is_look_zone {
                gs.looked_at_cards.to_vec()
            } else {
                zone_cards(player, &zone).to_vec()
            };
            let card_ids: &[i16] = &pool_ids;
            // Selectable set. Look zones show ALL looked-at cards with the
            // non-matching ones dimmed (mirroring the 3DS ChoiceSelect
            // `disabled` flag); other zones list matching cards only.
            let selectable = |idx: usize| -> bool {
                match filtered_indices {
                    Some(ref fi) if !fi.is_empty() => fi.contains(&idx),
                    _ => true,
                }
            };
            let show_all = is_look_zone;
            let shown: Vec<usize> = if show_all {
                (0..card_ids.len()).collect()
            } else {
                match filtered_indices {
                    Some(ref fi) => fi.iter().copied().filter(|&i| i < card_ids.len()).collect(),
                    None => (0..card_ids.len()).collect(),
                }
            };
            // Bare display names here: the grid's selected-identity line
            // already prints "> [card_no] name", so embedding the number
            // in the item would show it twice. (The multi-pick list below
            // re-attaches the number itself, since it has no identity line.)
            let name_of = |idx: usize| -> String {
                gs.card_database
                    .get_card(card_ids[idx])
                    .map(|c| c.name.to_string())
                    .unwrap_or_else(|| format!("#{}", card_ids[idx]))
            };
            let items: Vec<String> = shown.iter().map(|&i| name_of(i)).collect();

            // Card numbers for image display (3DS-style grid). These must be
            // the printable card_no strings (e.g. "BP1-005-R") that the
            // port's art lookup understands — NOT the numeric DB ids.
            // 1:1 with `items` so grid images line up with names.
            let card_nos: Vec<String> = shown
                .iter()
                .map(|&i| {
                    gs.card_database
                        .get_card(card_ids[i])
                        .map(|c| c.card_no.to_string())
                        .unwrap_or_default()
                })
                .collect();
            // Dim flags 1:1 with `items` (look zones only; elsewhere None).
            let dimmed: Vec<bool> = shown.iter().map(|&i| !selectable(i)).collect();

if count <= 1 {
                let sel = choose_card_grid(
                    ui,
                    gs,
                    prompt,
                    &items,
                    &card_nos,
                    allow_skip,
                    Some(&dimmed),
                );
                match sel {
                    None => {
                        TurnEngine::resume_with_choice(gs, None, Some(Vec::new().into())).ok();
                    }
                    Some(idx) => {
                        // `shown` maps the grid position back to the zone
                        // index the engine resolves (look zones show the
                        // whole pool, so this is the identity there).
                        let actual_idx = shown.get(idx).copied().unwrap_or(idx);
                        TurnEngine::resume_with_choice(gs, None, Some(vec![actual_idx].into())).ok();
                    }
                }
            } else if let Some(chosen) = ui.select_cards_board(
                gs,
                &items,
                &card_nos,
                &dimmed,
                prompt,
                count,
                allow_skip,
                &zone,
                target_player_id.as_deref(),
                &shown,
            ) {
                // Board-UI multi-select (ports that override): the
                // port returns item positions (or skip); map back to
                // zone indices exactly like the list loop below.
                match chosen {
                    None => {
                        TurnEngine::resume_with_choice(gs, None, Some(Vec::new().into())).ok();
                    }
                    Some(idxs) => {
                        let actual_indices: Vec<usize> = idxs
                            .iter()
                            .map(|&i| shown.get(i).copied().unwrap_or(i))
                            .collect();
                        TurnEngine::resume_with_choice(
                            gs,
                            None,
                            Some(actual_indices.into()),
                        )
                        .ok();
                    }
                }
                return true;
            } else {
                // Multi-select: A toggles the highlighted card in/out of the
                // selection ([X] marker follows). The loop ends when exactly
                // `count` distinct cards are chosen, or immediately via
                // allow_skip (B). Previously, pressing A on an
                // already-selected card pushed nothing and left the loop
                // condition unchanged -> unavoidable infinite menu (the
                // "stuck in mulligan" freeze).
                let mut selected: Vec<usize> = Vec::new();
                while selected.len() < count.min(items.len()) {
                    let display_items: Vec<String> = items
                        .iter()
                        .enumerate()
                        .map(|(i, name)| {
                            let mark = if selected.contains(&i) {
                                "[X]"
                            } else if dimmed.get(i).copied().unwrap_or(false) {
                                "[--]"
                            } else {
                                "[ ]"
                            };
                            // The text list has no art/identity line, so the
                            // card number goes back on (it was stripped from
                            // `items` for the grid path above).
                            match card_nos.get(i).map(|s| s.as_str()).unwrap_or("") {
                                "" => format!("{} {}", mark, name),
                                no => format!("{} {} {}", mark, no, name),
                            }
                        })
                        .collect();
                    let sel = menu_select_with_cards(
                        ui,
                        gs,
                        &display_items,
                        prompt,
                        allow_skip,
                        Some(&card_nos),
                        Some(&dimmed),
                    );
                    match sel {
                        None => break,
                        Some(idx) => {
                            // Dimmed cards can't be picked.
                            if dimmed.get(idx).copied().unwrap_or(false) {
                                continue;
                            }
                            if let Some(pos) = selected.iter().position(|&x| x == idx) {
                                selected.remove(pos);
                            } else {
                                selected.push(idx);
                            }
                        }
                    }
                }
                let actual_indices: Vec<usize> =
                    selected.iter().map(|&i| shown.get(i).copied().unwrap_or(i)).collect();
                TurnEngine::resume_with_choice(gs, None, Some(actual_indices.into())).ok();
            }
            true
        }
        Choice::SelectTarget {
            target,
            description: _description,
            allow_skip,
            ..
        } => {
            // Same options the web server and 3DS offer: the shared
            // pending-choice action list (Yes/No, positions, draw counts,
            // card choices...). The raw-`options` menu used to degrade to
            // "Option 1 / Option 2" whenever the ability embedded no
            // strings, hiding what each pick does.
            let acts = game_setup::generate_possible_actions(gs);
            if acts.is_empty() {
                log::debug!("[CHOICE] SelectTarget '{}' produced no actions", target);
                TurnEngine::resume_with_choice(gs, Some(-1), None).ok();
                return true;
            }
            // Resolve option text in the port's language so language
            // switching applies to choice menus by default (prompt was
            // resolved once above via choice_prompt).
            let items: Vec<String> = acts
                .iter()
                .map(|a| a.display_desc_for(lang).to_string())
                .collect();
            let sel = menu_select(ui, &items, prompt, allow_skip);
            match sel {
                None => match target.as_str() {
                    "choice" | "choice_string" | "conditional_optional" => {
                        TurnEngine::resume_with_choice(gs, None, Some(Vec::new().into())).ok();
                    }
                    _ => {
                        TurnEngine::resume_with_choice(gs, Some(-1), None).ok();
                    }
                },
                Some(idx) => {
                    if game_setup::execute_action(gs, &acts[idx]).is_err() {
                        log::debug!(
                            "[CHOICE] SelectTarget '{}' execute failed for act {}",
                            target,
                            idx
                        );
                    }
                }
            };
            true
        }
        Choice::SelectPosition {
            position,
            description: _description,
            allow_skip,
            ..
        } => {
            // Offer only the areas the effect allows: the choice carries them
            // in `position` and the action generator expands exactly that
            // list. The menu used to show all three regardless, and the
            // resolver accepts any 0..2 from card_id.
            let allowed = crate::ability::types::position_area_indices(&position);
            let labels = ["Left", "Center", "Right"];
            let items: Vec<String> = allowed.iter().map(|&i| labels[i].to_string()).collect();
            let sel = menu_select(ui, &items, prompt, allow_skip);
            match sel {
                None => TurnEngine::resume_with_choice(gs, Some(-1), None).ok(),
                // card_id is the AREA INDEX, not the ordinal in the
                // (possibly filtered) menu.
                Some(ord) => TurnEngine::resume_with_choice(
                    gs,
                    Some(allowed.get(ord).copied().unwrap_or(0).i16_count()),
                    None,
                )
                .ok(),
            };
            true
        }
        // A heart colour and a heart type are answered the same way: pick an
        // index into the offered list.
        Choice::SelectHeartColor {
            options,
            description: _description,
            ..
        }
        | Choice::SelectHeartType {
            options,
            description: _description,
            ..
        } => {
            let sel = menu_select(ui, &options, prompt, false).unwrap_or(0);
            TurnEngine::resume_with_choice(gs, Some(sel.i16_count()), None).ok();
            true
        }
        Choice::SelectLiveSuccess {
            options,
            description: _description,
            player_id,
            ..
        } => {
            let items: Vec<String> = options.iter().map(|o| o.card_name.clone()).collect();
            if items.is_empty() {
                TurnEngine::resume_with_choice(gs, None, Some(Vec::new().into())).ok();
                return true;
            }
            // Card numbers for the focused-row art preview. Options were
            // built in live-zone order (see try_take_success_zone_choice),
            // so index back into the deciding player's live zone.
            // Unknown ids preview nothing (legacy `&[]` fallback).
            let zone: &[i16] = match gs.try_player_by_id(player_id.as_str()) {
                Some(player) => &player.live_card_zone.cards,
                None => &[],
            };
            let card_nos: Vec<String> = options
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    zone.get(i)
                        .and_then(|cid| gs.card_database.get_card(*cid))
                        .map(|c| c.card_no.to_string())
                        .unwrap_or_default()
                })
                .collect();
            let sel = menu_select_with_cards(
                ui, gs, &items, prompt, false, Some(&card_nos), None,
            )
            .unwrap_or(0);
            TurnEngine::resume_with_choice(gs, None, Some(vec![sel].into())).ok();
            true
        }
    }
}
