#![cfg(feature = "3ds")]

// Overlay system (START menu, game log, perf stats, revealed cards).
// Co-locates each overlay's input handling with its rendering; both were
// previously ~3,000 lines apart inside play_step (see engine_duplication.md 1.5).

use std::collections::HashMap;

use rabuka_engine::game_state::GameState;

use crate::ffi::*;
use crate::game::anim;
use crate::i18n;
use crate::i18n::Lang;
use crate::lang::{current_lang, set_lang, tl};
use crate::steps::{Overlay, PerfTab};
use crate::ui::card_atlas::CardAtlas;
use crate::ui::colors::*;
use crate::ui::grid::{card_grid_input, render_card_detail, render_card_grid, GridAction};
use crate::ui::hint::render_hint_bar;
use crate::ui::text::{heart_label_to_icon, measure_text_width, segment_text, truncate_to_width, SCALE_BODY, SCALE_LARGE, SCALE_SMALL, TextSeg};

/// Number of scrollable entries in a PerfTab for a given snapshot.
fn perf_tab_len(s: &rabuka_engine::types::PerformanceSnapshot, tab: PerfTab) -> usize {
    match tab {
        PerfTab::Overview | PerfTab::Hearts => 1,
        PerfTab::Live => s.lives.len(),
        PerfTab::Yell => s.yell_cards.len(),
        PerfTab::Contributions => s.member_contributions.len(),
        PerfTab::Triggered => s.triggered_abilities.len(),
    }
}

/// Build a compact row of heart texticons for non-zero entries, e.g.
/// `{{heart_01.png|h01}} 2 {{icon_all.png|ALL}} 1`.
fn hearts_row(hearts: &[u8]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (i, &count) in hearts.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let label = if i == 7 {
            format!("{{{{icon_all.png|ALL}}}}{}", count)
        } else {
            heart_label_to_icon(&format!("h{:02}{}", i, count))
        };
        parts.push(label);
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(" ")
    }
}

fn blade_str(n: u8) -> String {
    if n == 0 {
        "-".to_string()
    } else {
        format!("{{{{icon_blade.png|BLADE}}}}{}", n)
    }
}

fn notes_str(note: u8, draw: u8) -> String {
    let mut parts: Vec<String> = Vec::new();
    if note > 0 {
        parts.push(format!("{{{{icon_score.png|SCORE}}}}{}", note));
    }
    if draw > 0 {
        parts.push(format!("{{{{icon_draw.png|DRAW}}}}{}", draw));
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(" ")
    }
}

fn card_display_name(gs: &GameState, cid: i16) -> String {
    gs.card_database
        .get_card(cid)
        .map(|c| c.card_no[..].to_string())
        .unwrap_or_else(|| "?".to_string())
}

/// Color + result text for a snapshot's overall status.
fn perf_outcome(s: &rabuka_engine::types::PerformanceSnapshot) -> (u32, &'static str) {
    if s.success {
        (0xFF88FF88, "PASS")
    } else {
        (0xFFFF8888, "FAIL")
    }
}

/// Flatten `{{img|alt}}` markers to their alt text so
/// pixel measurement sees the rendered width instead of
/// the raw markup bytes.
fn plain_text(s: &str) -> String {
    segment_text(s)
        .into_iter()
        .map(|seg| match seg {
            TextSeg::Icon(icon) => icon.split('|').nth(1).unwrap_or("").to_string(),
            TextSeg::Text(t) => t,
        })
        .collect()
}

/// Verdict marker for a triggered ability: OK = applied
/// (contributed to the live); OK* = condition met but
/// the effect grants no hearts/blades; NG = condition
/// failed; -- = the ability carries no condition.
fn ability_verdict(ta: &rabuka_engine::types::TriggeredAbility) -> String {
    match ta.condition_passed {
        Some(true) if ta.applied => tl("OK"),
        Some(true) => tl("OK*"),
        Some(false) => tl("NG"),
        None => tl("--"),
    }
}

/// Overlay input handling. Mutates `overlay` and `redraw` based on `keys`.
/// No-op when `*overlay == Overlay::None`.
pub(crate) fn overlay_input(
    overlay: &mut Overlay,
    gs: &GameState,
    keys: u32,
    is_host: bool,
    redraw: &mut bool,
    quit_to_menu: &mut bool,
) {
    if *overlay != Overlay::None {
        match *overlay {
            Overlay::BatonPicker => {
                // B/START dismisses the picker. Other keys are consumed by
                // game::baton::handle_input before the next frame.
                if keys & (0x00000008 | 0x00000002) != 0 {
                    *overlay = Overlay::None;
                    *redraw = true;
                }
            }
            Overlay::StartMenu(ref mut sel) => {
                if keys & 0x00000040 != 0 {
                    *sel = sel.saturating_sub(1);
                    *redraw = true;
                }
                if keys & 0x00000080 != 0 {
                    *sel = sel.saturating_add(1).min(5);
                    *redraw = true;
                }
                if keys & 0x00000001 != 0 {
                    *overlay = match *sel {
                        0 => Overlay::PerfStats(None, PerfTab::Overview, 0, 0),
                        1 => Overlay::GameLog(0, 0),
                        2 => Overlay::RevealedCards(true, 0, None),
                        3 => {
                            // Cycle language (registry order; jp ↔ en today)
                            set_lang(current_lang().next());
                            i18n::init();
                            Overlay::StartMenu(*sel)
                        }
                        4 => {
                            // Full -> Short -> None -> Full. Default is None.
                            anim::cycle();
                            Overlay::StartMenu(*sel)
                        }
                        // Quit back to the mode-select menu
                        5 => {
                            *quit_to_menu = true;
                            Overlay::StartMenu(*sel)
                        }
                        _ => Overlay::None,
                    };
                    *redraw = true;
                }
                if keys & 0x00000002 != 0 {
                    *overlay = Overlay::None;
                    *redraw = true;
                }
            }
            Overlay::GameLog(ref mut offset, ref mut cursor) => {
                let n = gs.rule_log.len();
                if n == 0 { /* nothing */
                } else {
                    let max_vis = 12usize;
                    // The cursor is an ABSOLUTE entry index in the visible
                    // window the renderer draws: entries [n-offset-max_vis,
                    // n-offset). It used to be kept in offset-relative space
                    // while the renderer compared it against absolute indices,
                    // so no visible row was ever highlighted.
                    let clamp_cursor = |offset: usize, cursor: &mut usize| {
                        let end_idx = n.saturating_sub(offset);
                        let start_idx = end_idx.saturating_sub(max_vis);
                        *cursor = (*cursor).clamp(start_idx, end_idx.saturating_sub(1));
                    };
                    if keys & 0x00000040 != 0 {
                        if *offset == 0 {
                            *offset = n.saturating_sub(max_vis);
                        } else {
                            *offset = offset.saturating_sub(1);
                        }
                        clamp_cursor(*offset, cursor);
                        *redraw = true;
                    }
                    if keys & 0x00000080 != 0 {
                        let max_off = n.saturating_sub(max_vis);
                        if *offset >= max_off {
                            *offset = 0;
                        } else {
                            *offset = offset.saturating_add(1).min(max_off);
                        }
                        clamp_cursor(*offset, cursor);
                        *redraw = true;
                    }
                    if keys & 0x00000020 != 0 {
                        *offset = offset.saturating_sub(max_vis);
                        clamp_cursor(*offset, cursor);
                        *redraw = true;
                    }
                    if keys & 0x00000010 != 0 {
                        let max_off = n.saturating_sub(max_vis);
                        *offset = offset.saturating_add(max_vis).min(max_off);
                        clamp_cursor(*offset, cursor);
                        *redraw = true;
                    }
                }
            }
            Overlay::PerfStats(ref mut si, ref mut tab, ref mut cursor, ref mut summary_cursor) => {
                let n = gs.performance_snapshots.len();
                let a = 0x00000001;
                let b = 0x00000002;
                let up = 0x00000040;
                let down = 0x00000080;
                let left = 0x00000020;
                let right = 0x00000010;
                if si.is_none() {
                    // Summary list of snapshots (newest first, row 0 = newest).
                    if keys & up != 0 && *cursor > 0 {
                        *cursor -= 1;
                        *redraw = true;
                    }
                    if keys & down != 0 && *cursor + 1 < n {
                        *cursor += 1;
                        *redraw = true;
                    }
                    if keys & a != 0 && n > 0 {
                        *summary_cursor = *cursor;
                        *si = Some(n - 1 - *cursor);
                        *tab = PerfTab::Overview;
                        *cursor = 0;
                        *redraw = true;
                    }
                    if keys & b != 0 {
                        *overlay = Overlay::None;
                        *redraw = true;
                    }
                } else {
                    // Tabbed view of one snapshot.
                    let idx = si.unwrap_or(0);
                    let s = &gs.performance_snapshots[idx];
                    let tabs = [
                        PerfTab::Overview,
                        PerfTab::Live,
                        PerfTab::Hearts,
                        PerfTab::Yell,
                        PerfTab::Contributions,
                        PerfTab::Triggered,
                    ];
                    if keys & left != 0 {
                        let pos = tabs.iter().position(|t| *t == *tab).unwrap_or(0);
                        *tab = tabs[(pos + tabs.len() - 1) % tabs.len()];
                        *cursor = 0;
                        *redraw = true;
                    }
                    if keys & right != 0 {
                        let pos = tabs.iter().position(|t| *t == *tab).unwrap_or(0);
                        *tab = tabs[(pos + 1) % tabs.len()];
                        *cursor = 0;
                        *redraw = true;
                    }
                    let max_items = perf_tab_len(s, *tab);
                    if keys & up != 0 && *cursor > 0 {
                        *cursor -= 1;
                        *redraw = true;
                    }
                    if keys & down != 0 && *cursor + 1 < max_items {
                        *cursor += 1;
                        *redraw = true;
                    }
                    if keys & b != 0 {
                        *si = None;
                        *cursor = *summary_cursor;
                        *redraw = true;
                    }
                }
            }
            Overlay::RevealedCards(ref mut show_self, ref mut cursor, ref mut view_card) => {
                let filter_owner: Option<u8> = if *show_self {
                    if is_host {
                        Some(0)
                    } else {
                        Some(1)
                    }
                } else {
                    if is_host {
                        Some(1)
                    } else {
                        Some(0)
                    }
                };
                let mut owner_of: HashMap<i16, Option<u8>> = HashMap::new();
                for (i, &cid) in gs.revealed_cards.iter().enumerate() {
                    if let Some(meta) = gs.revealed_card_meta.get(i) {
                        owner_of.insert(cid, meta.owner);
                    }
                }
                for (i, &cid) in gs.revealed_cost_cards.iter().enumerate() {
                    if let Some(meta) = gs.revealed_cost_card_meta.get(i) {
                        owner_of.insert(cid, meta.owner);
                    }
                }
                let filter_cards = |cards: &[i16]| -> Vec<i16> {
                    cards
                        .iter()
                        .filter(|&&cid| {
                            if let Some(owner) = owner_of.get(&cid) {
                                *owner == filter_owner || owner.is_none()
                            } else {
                                true
                            }
                        })
                        .copied()
                        .collect()
                };
                let mut flat: Vec<i16> = Vec::new();
                flat.extend(filter_cards(&gs.initial_yell_revealed_cards));
                flat.extend(filter_cards(&gs.re_yell_revealed_cards));
                flat.extend(filter_cards(&gs.revealed_cost_cards));
                flat.extend(filter_cards(&gs.revealed_cards));
                if keys & 0x00000100 != 0 || keys & 0x00000200 != 0 {
                    *show_self = !*show_self;
                    *cursor = 0;
                    *view_card = None;
                    *redraw = true;
                } else {
                    let action = card_grid_input(keys, cursor, view_card, &flat, 5);
                    match action {
                        GridAction::CloseGrid => {
                            *overlay = Overlay::None;
                        }
                        _ => {}
                    }
                    if !matches!(action, GridAction::None) {
                        *redraw = true;
                    }
                }
            }
            Overlay::None => {}
        }
    }
}

/// Overlay rendering (top screen). Caller guards with `zone_viewer.is_none()`.
pub(crate) fn render_overlay(gs: &GameState, overlay: Overlay, is_host: bool, atlas: &CardAtlas) {
    match overlay {
        Overlay::BatonPicker => {
            // Painted by game::baton::render_top_context after render_board,
            // so it covers the normal action list instead of mixing with it.
        }
        Overlay::StartMenu(sel) => unsafe {
            // Dim the play field behind the sheet so the menu reads as a pause
            // overlay rather than a grey box dropped on top of the board.
            _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, 0xB8000000);

            // Drop shadow, then the panel itself.
            _3ds_top_queue_rect(48.0, 28.0, 312.0, 184.0, 0x66000000);
            _3ds_top_queue_rect(44.0, 24.0, 312.0, 184.0, COL_PANEL);

            // Header band + gold rule, same language as the setup dashboard.
            _3ds_top_queue_rect(44.0, 24.0, 312.0, 32.0, COL_TOP_BG);
            _3ds_top_queue_rect(44.0, 56.0, 312.0, 2.0, COL_GOLD);
            _3ds_top_queue_text(
                58.0,
                28.0,
                COL_GOLD,
                SCALE_LARGE,
                format!("{}\0", tl("MENU")).as_ptr(),
            );
            // Turn/phase readout sits opposite the title, so pausing keeps you
            // oriented instead of dropping you into a context-free list.
            let phase_name = if current_lang() == Lang::Japanese {
                gs.current_phase.label_jp().to_string()
            } else {
                format!("{}", gs.current_phase)
            };
            let ctx_label = format!("T{} {}", gs.turn_number, phase_name);
            let ctx_w = measure_text_width(&ctx_label, SCALE_SMALL);
            let ctx_x = (348.0 - ctx_w).max(160.0);
            _3ds_top_queue_text(
                ctx_x,
                31.0,
                COL_MED,
                SCALE_SMALL,
                format!("{}\0", ctx_label).as_ptr(),
            );

            let lang_label = current_lang().label();
            let items = [
                tl("Performance"),
                tl("Game Log"),
                tl("Revealed Cards"),
                format!("{}: {}", tl("Language"), lang_label),
                format!("{}: {}", tl("Animation"), anim::label()),
                tl("Quit to Menu"),
            ];
            for (i, item) in items.iter().enumerate() {
                let iy = 66.0 + i as f32 * 22.0;
                // Hairlines group the sheet: view tools / settings / exit.
                if i == 3 || i == 5 {
                    _3ds_top_queue_rect(52.0, iy - 5.0, 296.0, 1.0, 0x44FFFFFF);
                }
                if i == sel {
                    _3ds_top_queue_rect(52.0, iy, 296.0, 20.0, COL_SEL);
                    _3ds_top_queue_rect(52.0, iy, 3.0, 20.0, COL_GOLD);
                }
                let fg = if i == sel { COL_GOLD } else { COL_LIGHT };
                _3ds_top_queue_text(
                    64.0,
                    iy + 5.0,
                    fg,
                    SCALE_BODY,
                    format!("{}\0", item).as_ptr(),
                );
                if i == sel {
                    _3ds_top_queue_text(338.0, iy + 5.0, COL_GOLD, SCALE_BODY, b">\0".as_ptr());
                }
            }
            render_hint_bar(&tl("UP/DOWN=move, A=select, B/Start=close"));
        },
        Overlay::GameLog(offset, cursor) => {
            let logs = &gs.rule_log;
            let n = logs.len();
            unsafe {
                _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
                let log_hdr = tl("Game Log");
                _3ds_top_queue_text(
                    4.0,
                    2.0,
                    COL_GOLD,
                    SCALE_BODY,
                    format!("{}  {} entries (B/Start=close, U/D=scroll, L/R=page)\0", log_hdr, n).as_ptr(),
                );
            }
            let max_vis = 12usize;
            let end_idx = n.saturating_sub(offset);
            let start_idx = end_idx.saturating_sub(max_vis);
            let mut ly = 20.0_f32;
            for idx in (start_idx..end_idx).rev() {
                // Translate inline `[[key:...]]` markers (performance
                // summaries, considered-ability verdicts) so the log
                // reads in the active language; unknown markers keep
                // their raw form.
                let translated =
                    i18n::translate_log_markers(&logs[idx], current_lang());
                let truncated = if translated.chars().count() > 55 {
                    let cutoff = translated
                        .char_indices()
                        .nth(55)
                        .map(|(i, _)| i)
                        .unwrap_or(translated.len());
                    &translated[..cutoff]
                } else {
                    &translated[..]
                };
                let is_cursor = idx == cursor;
                let col = if is_cursor { COL_GOLD } else { 0xFFCCCCCC };
                let prefix = "";
                unsafe {
                    _3ds_top_queue_text(
                        4.0,
                        ly,
                        col,
                        SCALE_BODY,
                        format!("{}{}\0", prefix, truncated).as_ptr(),
                    );
                }
                ly += 16.0;
            }
            if n > max_vis {
                let lo = start_idx + 1;
                let hi = end_idx.min(n);
                unsafe {
                    _3ds_top_queue_text(
                        300.0,
                        2.0,
                        COL_MED,
                        SCALE_SMALL,
                        format!("{}-{} of {}\0", lo, hi, n).as_ptr(),
                    );
                }
            }
        }
        Overlay::PerfStats(si, tab, cursor, _summary_cursor) => {
            unsafe {
                _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
            }
            let snapshots = &gs.performance_snapshots;
            if snapshots.is_empty() {
                let msg = tl("No performance data yet");
                unsafe {
                    _3ds_top_queue_text(
                        40.0,
                        60.0,
                        COL_MED,
                        SCALE_BODY,
                        format!("{}\0", msg).as_ptr(),
                    );
                }
            } else if let Some(idx) = si {
                let idx = idx.min(snapshots.len() - 1);
                let s = &snapshots[idx];
                // Header.
                unsafe {
                    _3ds_top_queue_text(
                        4.0,
                        2.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!(
                            "{}  T{} {}  (L/R=tab, U/D=scroll, B=back)\0",
                            tl("Performance"),
                            s.turn,
                            s.player_id
                        )
                        .as_ptr(),
                    );
                    // Outcome pill.
                    let (out_col, out_txt) = perf_outcome(s);
                    _3ds_top_queue_text(
                        300.0,
                        2.0,
                        out_col,
                        SCALE_BODY,
                        format!("{}\0", tl(out_txt)).as_ptr(),
                    );
                }
                // Tab bar.
                let tab_labels = [
                    (PerfTab::Overview, "Overall"),
                    (PerfTab::Live, "Live"),
                    (PerfTab::Hearts, "Hearts"),
                    (PerfTab::Yell, "Yell"),
                    (PerfTab::Contributions, "Member"),
                    (PerfTab::Triggered, "Abils"),
                ];
                let mut tx = 4.0;
                for (t, label) in tab_labels {
                    let active = t == tab;
                    let bg = if active { 0xFF557755 } else { 0xFF333333 };
                    unsafe {
                        _3ds_top_queue_rect(tx, 20.0, 60.0, 16.0, bg);
                        _3ds_top_queue_text(
                            tx + 2.0,
                            22.0,
                            if active { COL_GOLD } else { COL_MED },
                            SCALE_SMALL,
                            format!("{}\0", label).as_ptr(),
                        );
                    }
                    tx += 62.0;
                }
                match tab {
                    PerfTab::Overview => unsafe {
                        let mut ly = 44.0;
                        // Header line: player + turn + outcome.
                        let passed = s.lives.iter().filter(|l| l.passed).count();
                        let (out_col, out_txt) = perf_outcome(s);
                        _3ds_top_queue_text(
                            8.0,
                            ly,
                            COL_LIGHT,
                            SCALE_BODY,
                            format!(
                                "{}{}  {}{} {}/{}\0",
                                tl("Player"),
                                s.player_id,
                                tl("T"),
                                s.turn,
                                passed,
                                s.lives.len()
                            )
                            .as_ptr(),
                        );
                        ly += 2.0;
                        _3ds_top_queue_text(
                            8.0,
                            ly,
                            out_col,
                            SCALE_LARGE,
                            format!("{}\0", out_txt).as_ptr(),
                        );
                        ly += 24.0;
                        let rows = [
                            (
                                format!("{{{{icon_score.png|S}}}}{} {}", tl("Live Pts:"), s.base_score_total),
                                0xFFCCCCCC,
                            ),
                            (
                                format!("{{{{icon_score.png|S}}}}{} {}", tl("Bonus:"), s.card_bonus_total),
                                0xFFCCCCCC,
                            ),
                            (
                                format!("{{{{icon_score.png|S}}}}{} {}", tl("Notes:"), s.note_icons),
                                0xFFCCCCCC,
                            ),
                            (
                                format!("{{{{icon_blade.png|B}}}}{} {}", tl("Yells:"), s.yell_count),
                                0xFFCCCCCC,
                            ),
                            (
                                format!("{{{{icon_score.png|S}}}}{} {}", tl("Total:"), s.total_score),
                                0xFFFFFF88,
                            ),
                            (
                                format!("{} {}", tl("Hearts:"), hearts_row(&s.total_hearts)),
                                0xFF88DDFF,
                            ),
                            (
                                format!("{} {}", tl("Surplus:"), if s.success { hearts_row(&s.surplus_hearts) } else { tl("N/A (failed)").to_string() }),
                                0xFF88DDFF,
                            ),
                        ];
                        for (r, col) in rows {
                            _3ds_top_queue_text(8.0, ly, col, SCALE_BODY, format!("{}\0", r).as_ptr());
                            ly += 18.0;
                            if ly > 230.0 {
                                break;
                            }
                        }
                    },
                    PerfTab::Live => {
                        let mut ly = 42.0;
                        for (li, lc) in s.lives.iter().enumerate() {
                            let is_cur = li == cursor;
                            let cn = card_display_name(gs, lc.card_id);
                            let status = tl(if lc.passed { "PASS" } else { "FAIL" });
                            let bonus = lc.score.saturating_sub(lc.base_score);
                            let name_col = if is_cur { COL_GOLD } else { COL_LIGHT };
                            unsafe {
                                _3ds_top_queue_text(
                                    6.0,
                                    ly,
                                    name_col,
                                    SCALE_BODY,
                                    format!("{} {} {}+{}={}\0", cn, status, lc.base_score, bonus, lc.score)
                                        .as_ptr(),
                                );
                                ly += 15.0;
                                _3ds_top_queue_text(
                                    10.0,
                                    ly,
                                    COL_MED,
                                    SCALE_SMALL,
                                    format!(
                                        "{} {}  {} {}\0",
                                        tl("Need"),
                                        hearts_row(&lc.required),
                                        tl("Got"),
                                        hearts_row(&lc.filled)
                                    )
                                    .as_ptr(),
                                );
                            }
                            ly += 15.0;
                            for adj in &lc.adjustments {
                                if ly > 220.0 {
                                    break;
                                }
                                unsafe {
                                    _3ds_top_queue_text(
                                        10.0,
                                        ly,
                                        COL_MED,
                                        SCALE_SMALL,
                                        format!("  +{} {}\0", adj.value, adj.desc).as_ptr(),
                                    );
                                }
                                ly += 14.0;
                            }
                            if ly > 232.0 {
                                break;
                            }
                        }
                    }
                    PerfTab::Hearts => {
                        unsafe {
                            _3ds_top_queue_text(
                                6.0,
                                44.0,
                                COL_LIGHT,
                                SCALE_BODY,
                                format!("{}  {}\0", tl("Total"), hearts_row(&s.total_hearts)).as_ptr(),
                            );
                            _3ds_top_queue_text(
                                6.0,
                                62.0,
                                COL_MED,
                                SCALE_BODY,
                                format!("{} {}\0", tl("Surplus"), if s.success { hearts_row(&s.surplus_hearts) } else { tl("N/A (failed)").to_string() }).as_ptr(),
                            );
                            let passed = s.lives.iter().filter(|l| l.passed).count();
                            _3ds_top_queue_text(
                                6.0,
                                80.0,
                                COL_MED,
                                SCALE_BODY,
                                format!("{} {}/{}\0", tl("Passed:"), passed, s.lives.len()).as_ptr(),
                            );
                        }
                    }
                    PerfTab::Yell => {
                        let mut ly = 42.0;
                        for (yi, yc) in s.yell_cards.iter().enumerate() {
                            let is_cur = yi == cursor;
                            let cn = card_display_name(gs, yc.card_id);
                            unsafe {
                                _3ds_top_queue_text(
                                    6.0,
                                    ly,
                                    if is_cur { COL_GOLD } else { COL_LIGHT },
                                    SCALE_BODY,
                                    format!(
                                        "{} {} {}\0",
                                        cn,
                                        hearts_row(&yc.blade_hearts),
                                        notes_str(yc.note_icons, yc.draw_icons)
                                    )
                                    .as_ptr(),
                                );
                            }
                            ly += 16.0;
                            if ly > 232.0 {
                                break;
                            }
                        }
                    }
                    PerfTab::Contributions => {
                        let mut ly = 42.0;
                        for (mi, mc) in s.member_contributions.iter().enumerate() {
                            let is_cur = mi == cursor;
                            let cn = card_display_name(gs, mc.source_id);
                            let mut hearts = [0u8; 8];
                            for (c, v) in hearts.iter_mut().enumerate() {
                                *v = mc.base_hearts[c].saturating_add(mc.bonus_hearts[c]);
                            }
                            let blades = mc.base_blades.saturating_add(mc.bonus_blades);
                            unsafe {
                                _3ds_top_queue_text(
                                    6.0,
                                    ly,
                                    if is_cur { COL_GOLD } else { COL_LIGHT },
                                    SCALE_BODY,
                                    format!(
                                        "{} {} {}  {}\0",
                                        cn,
                                        hearts_row(&hearts),
                                        blade_str(blades),
                                        notes_str(mc.base_notes.saturating_add(mc.bonus_notes), mc.draw_icons)
                                    )
                                    .as_ptr(),
                                );
                            }
                            ly += 16.0;
                            if ly > 232.0 {
                                break;
                            }
                        }
                    }
                    PerfTab::Triggered => {
                        let mut ly = 42.0;
                        for (ti, ta) in s.triggered_abilities.iter().enumerate() {
                            let is_cur = ti == cursor;
                            let cn = if ta.card_name.is_empty() {
                                "?".to_string()
                            } else {
                                ta.card_name.to_string()
                            };
                            let verdict = ability_verdict(ta);
                            let name_col = if is_cur { COL_GOLD } else { COL_LIGHT };
                            let head = format!("{} [{}] ", cn, verdict);
                            let body = plain_text(&ta.effect_text);
                            unsafe {
                                _3ds_top_queue_text(
                                    6.0,
                                    ly,
                                    name_col,
                                    SCALE_BODY,
                                    format!(
                                        "{}\0",
                                        truncate_to_width(&head, &body, SCALE_BODY, 392.0)
                                    )
                                    .as_ptr(),
                                );
                                if let Some(cond_raw) =
                                    ta.condition_text.as_deref().filter(|s| !s.is_empty())
                                {
                                    ly += 15.0;
                                    let cond = plain_text(cond_raw);
                                    _3ds_top_queue_text(
                                        10.0,
                                        ly,
                                        COL_MED,
                                        SCALE_SMALL,
                                        format!(
                                            "{}\0",
                                            truncate_to_width("    ", &cond, SCALE_SMALL, 388.0)
                                        )
                                        .as_ptr(),
                                    );
                                }
                            }
                            ly += 16.0;
                            if ly > 232.0 {
                                break;
                            }
                        }
                    }
                }
            } else {
                // Summary list (newest first). Row 0 = newest snapshot.
                let mut ly = 20.0;
                let max_vis = 11usize;
                let total = snapshots.len();
                // Keep the cursor row on screen: the cursor's row is
                // `cursor - top_row`, visible while top_row is in
                // [cursor - (max_vis-1), cursor]. The old min with
                // `total - cursor - 1` could undercut the lower bound and
                // push the highlight off screen for the oldest entries.
                let top_row = cursor
                    .saturating_sub(max_vis - 1)
                    .min(total.saturating_sub(max_vis));
                for row in 0..max_vis {
                    // Past the end: `saturating_sub` would clamp every
                    // remaining row to 0 and repeat the OLDEST snapshot down
                    // the screen (the `idx >= total` guard can never fire).
                    if top_row + row >= total {
                        continue;
                    }
                    let idx = total - (top_row + row) - 1;
                    let s = &snapshots[idx];
                    let is_cur = (top_row + row) == cursor;
                    let pc = perf_outcome(s).0;
                    let passed = s.lives.iter().filter(|l| l.passed).count();
                    let label = format!(
                        "{} {} {} {}/{} {} {}{}{}",
                        tl("T"),
                        s.turn,
                        tl("score"),
                        s.total_score,
                        tl("pass"),
                        passed,
                        s.lives.len(),
                        if s.success { tl("PASS") } else { tl("FAIL") },
                        blade_str(s.yell_count),
                    );
                    let base_col = if s.success { 0xFF88FF88 } else { 0xFFFF8888 };
                    let col = if is_cur { pc } else { base_col };
                    let truncated = if label.chars().count() > 55 {
                        let cutoff = label
                            .char_indices()
                            .nth(55)
                            .map(|(i, _)| i)
                            .unwrap_or(label.len());
                        &label[..cutoff]
                    } else {
                        &label
                    };
                    unsafe {
                        if is_cur {
                            _3ds_top_queue_rect(2.0, ly - 2.0, 396.0, 15.0, 0xFF557755);
                        }
                        _3ds_top_queue_text(
                            4.0,
                            ly,
                            col,
                            SCALE_BODY,
                            format!("{}\0", truncated).as_ptr(),
                        );
                    }
                    // Second line for the selected snapshot: hearts + notes.
                    if is_cur {
                        unsafe {
                            _3ds_top_queue_text(
                                6.0,
                                ly + 15.0,
                                COL_LIGHT,
                                SCALE_SMALL,
                                format!(
                                    "{}{} {}\0",
                                    hearts_row(&s.total_hearts),
                                    notes_str(s.note_icons, 0),
                                    if s.success {
                                        tl("surplus").to_string() + " " + &hearts_row(&s.surplus_hearts)
                                    } else {
                                        tl("surplus: N/A (failed)").to_string()
                                    }
                                )
                                .as_ptr(),
                            );
                        }
                        ly += 6.0;
                    }
                    ly += 17.0;
                }
            }
        }
        Overlay::RevealedCards(show_self, ref cursor, view_card) => {
            if let Some(vcid) = view_card {
                render_card_detail(vcid, &gs.card_database, atlas, 0.0, Some(gs));
            } else {
                let who = if show_self { tl("You") } else { tl("Opponent") };
                let rev_hdr = tl("Revealed Cards");
                let filter_owner: Option<u8> = if show_self {
                    if is_host {
                        Some(0)
                    } else {
                        Some(1)
                    }
                } else {
                    if is_host {
                        Some(1)
                    } else {
                        Some(0)
                    }
                };
                let mut owner_of: HashMap<i16, Option<u8>> = HashMap::new();
                for (i, &cid) in gs.revealed_cards.iter().enumerate() {
                    if let Some(meta) = gs.revealed_card_meta.get(i) {
                        owner_of.insert(cid, meta.owner);
                    }
                }
                for (i, &cid) in gs.revealed_cost_cards.iter().enumerate() {
                    if let Some(meta) = gs.revealed_cost_card_meta.get(i) {
                        owner_of.insert(cid, meta.owner);
                    }
                }
                let filter_cards = |cards: &[i16]| -> Vec<i16> {
                    cards
                        .iter()
                        .filter(|&&cid| {
                            if let Some(owner) = owner_of.get(&cid) {
                                *owner == filter_owner || owner.is_none()
                            } else {
                                true
                            }
                        })
                        .copied()
                        .collect()
                };
                struct RevSection {
                    label: &'static str,
                    cards: Vec<i16>,
                }
                let sections: Vec<RevSection> = vec![
                    RevSection {
                        label: "Yell",
                        cards: filter_cards(&gs.initial_yell_revealed_cards),
                    },
                    RevSection {
                        label: "Re-Yell",
                        cards: filter_cards(&gs.re_yell_revealed_cards),
                    },
                    RevSection {
                        label: "Cost",
                        cards: filter_cards(&gs.revealed_cost_cards),
                    },
                    RevSection {
                        label: "Effects",
                        cards: filter_cards(&gs.revealed_cards),
                    },
                ];
                let total_cards: usize = sections.iter().map(|s| s.cards.len()).sum();
                let mut flat: Vec<i16> = Vec::new();
                for sec in &sections {
                    flat.extend(sec.cards.iter().copied());
                }
                unsafe {
                    _3ds_top_queue_rect(0.0, 0.0, 400.0, 240.0, COL_TOP_BG);
                    _3ds_top_queue_text(
                        4.0,
                        4.0,
                        COL_GOLD,
                        SCALE_BODY,
                        format!(
                            "{} ({})  {} cards  (B=close, A/X=detail, L/R=self/opp)\0",
                            rev_hdr, who, total_cards
                        )
                        .as_ptr(),
                    );
                }
                if flat.is_empty() {
                    let msg = tl("No revealed cards");
                    unsafe {
                        _3ds_top_queue_text(
                            40.0,
                            60.0,
                            COL_MED,
                            SCALE_BODY,
                            format!("{}\0", msg).as_ptr(),
                        );
                    }
                } else {
                    render_card_grid(
                        &flat,
                        *cursor as usize,
                        5,
                        2,
                        28.0,
                        &gs.card_database,
                        atlas,
                    );
                    let mut sec_text = String::new();
                    for sec in &sections {
                        if !sec.cards.is_empty() {
                            if !sec_text.is_empty() {
                                sec_text.push_str("  ");
                            }
                            sec_text.push_str(sec.label);
                            sec_text.push('(');
                            sec_text.push_str(&sec.cards.len().to_string());
                            sec_text.push(')');
                        }
                    }
                    unsafe {
                        _3ds_top_queue_text(
                            4.0,
                            228.0,
                            COL_MED,
                            SCALE_SMALL,
                            format!("{}\0", sec_text).as_ptr(),
                        );
                    }
                }
            }
        }
        Overlay::None => {}
    }
}
