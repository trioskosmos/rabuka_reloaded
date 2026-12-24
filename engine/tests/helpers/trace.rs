//! Option-D v2 execution tracer for C parity replay.
//!
//! Env-gated: set `RABUKA_TRACE_DIR` to a directory; each `TestGame` appends
//! to `<dir>/<test-name>.trace` on drop (libtest thread name, sanitized).
//! Unset = zero overhead, existing tests untouched.
//!
//! Protocol (consumed by `engine_c_wip/tools/trace_replay.c`):
//! - `V 2` — format marker, emitted per `TestGame` instance.
//! - `SYNC` followed by `S` ... canonical block ... : fixture/untracked state.
//!   Emitted at `TestGame::new`, and whenever the canonical state changed
//!   OUTSIDE a traced `A` action since the last snapshot (direct `game.state`
//!   pokes, fixture helpers, `fire_trigger`, `set_active_side`, etc.). The C
//!   runner IMPORTS a `SYNC` block and checks the round-trip dump — it is
//!   counted as `sync`, NEVER as a verified engine transition.
//! - `A <op> ...` — an engine action executed by Rust on its live state.
//!   Before emitting `A`, `emit_action` runs the dirty check above so C's
//!   starting state is guaranteed to equal Rust's pre-action state. The C
//!   runner EXECUTES the op on its live C state and compares its OWN live
//!   canonical dump against the following `S` block WITHOUT loading it.
//! - `AR <ok|err>` — optional action-result line (whether Rust's engine call
//!   returned `Ok(())` or `Err`). C compares its own accept/refuse result.
//! - `X <spec>` + `CHECK <n> <pass|FAIL> <actual> <expected>` — hooked asserts.
//!
//! Canonical card tokens:
//! - `Z`/`ST`/`U` carry `card_no@<rust_id>` (`-` for empty slot / empty zone).
//! - `O` and `M` are keyed by `<rust_id>` (Rust's raw `i16` card id), which is
//!   stable as a card moves between zones (unlike `card_no#k` occurrence refs).
//! - Comparison in the C runner sorts the block's lines before comparing, so
//!   intra-block line ordering (`O`, `M`, `U`) is irrelevant.
//! - `PH` uses `Phase::to_string()` (identical to C `rb_phase_display`).
//! - `FA <0|1>` records whether P1 (`0`) or P2 (`1`) is first attacker.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use rabuka_engine::card::{BladeColor, HeartColor};

use super::TestGame;

fn blade_color_ord(bc: &BladeColor) -> u8 {
    match bc {
        BladeColor::Peach => 0,
        BladeColor::Red => 1,
        BladeColor::Yellow => 2,
        BladeColor::Green => 3,
        BladeColor::Blue => 4,
        BladeColor::Purple => 5,
        BladeColor::All => 6,
    }
}

pub struct Trace {
    path: Option<String>,
    buf: RefCell<Vec<String>>,
    check_n: Cell<usize>,
    quiet: Cell<bool>,
    since_action: Cell<bool>,
    last_fp: RefCell<Vec<String>>,
}

impl Trace {
    pub fn new() -> Self {
        let path = std::env::var("RABUKA_TRACE_DIR").ok().map(|d| {
            let t = std::thread::current()
                .name()
                .unwrap_or("unknown")
                .to_string();
            let safe: String = t
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect();
            format!("{}/{}.trace", d.trim_end_matches('/'), safe)
        });
        Self {
            path,
            buf: RefCell::new(Vec::new()),
            check_n: Cell::new(0),
            quiet: Cell::new(false),
            since_action: Cell::new(false),
            last_fp: RefCell::new(Vec::new()),
        }
    }

    pub fn live(&self) -> bool {
        self.path.is_some()
    }

    /// Suppress per-step lines (used by drain loops that emit one summary).
    pub fn set_quiet(&self, q: bool) {
        self.quiet.set(q);
    }

    pub fn emit(&self, line: String) {
        if self.path.is_some() && !self.quiet.get() {
            self.buf.borrow_mut().push(line);
        }
    }

    pub fn flush(&self) {
        if let Some(p) = &self.path {
            let lines = self.buf.borrow().join("\n");
            if lines.is_empty() {
                return;
            }
            use std::io::Write;
            // One block per write, serialised process-wide. Tests that run
            // TestGames on UNNAMED worker threads (corpus_smoke_test's
            // per-card pool, game_link_tests' scoped threads) all share the
            // single `unknown.trace` path; without the lock their appends
            // interleaved mid-block and the file content differed between
            // regenerations (measured: 30020 vs 30006 blocks, 44/58 unique
            // blocks changed). The lock + single write_all keeps every block
            // whole; only the ORDER of independent blocks across workers can
            // still vary.
            static FLUSH_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let mut payload = lines;
            payload.push('\n');
            let _guard = FLUSH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = f.write_all(payload.as_bytes());
            }
            self.buf.borrow_mut().clear();
        }
    }
}

/// Seat index (0 = P1, 1 = P2) of Rust's current `active_player()`.
pub fn active_seat(game: &TestGame) -> usize {
    let p = game.state.active_player() as *const rabuka_engine::player::Player;
    if std::ptr::eq(p, &game.state.player1 as *const _) {
        0
    } else {
        1
    }
}

/// Seat index (0 = P1, 1 = P2) of the first attacker (`is_first_attacker`).
pub fn first_attacker_seat(game: &TestGame) -> usize {
    if game.state.player1.is_first_attacker {
        0
    } else {
        1
    }
}

fn area_of(a: usize) -> rabuka_engine::zones::MemberArea {
    match a {
        0 => rabuka_engine::zones::MemberArea::LeftSide,
        1 => rabuka_engine::zones::MemberArea::Center,
        _ => rabuka_engine::zones::MemberArea::RightSide,
    }
}

fn heart_variant(i: usize) -> HeartColor {
    match i {
        0 => HeartColor::Heart00,
        1 => HeartColor::Heart01,
        2 => HeartColor::Heart02,
        3 => HeartColor::Heart03,
        4 => HeartColor::Heart04,
        5 => HeartColor::Heart05,
        6 => HeartColor::Heart06,
        // Slot 7 is the all-heart (icon_all) bucket, HeartColor::index() == 7
        // (core/card/data.rs heart_color_table: All => 7). It was BAll, whose
        // bucket holds blade-heart wildcards and is never written by a
        // gain_resource heart grant, so every `M heart <id> 7 <n>` line was
        // silently absent from the oracle while the C dump printed it.
        _ => HeartColor::All,
    }
}

fn card_token(game: &TestGame, id: i16) -> String {
    if id < 0 {
        return "-".to_string();
    }
    let no = game
        .db
        .get_card(id)
        .map(|c| c.card_no.to_string())
        .unwrap_or_else(|| format!("#{}", id));
    format!("{}@{}", no, id)
}

fn zone_list(game: &TestGame, ids: &[i16]) -> String {
    if ids.is_empty() {
        return "-".to_string();
    }
    ids.iter()
        .map(|id| card_token(game, *id))
        .collect::<Vec<_>>()
        .join(",")
}

/// Canonical state block body (lines after `S`, ending with `PD` / `FA`).
pub fn canonical_lines(game: &TestGame) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let p = [&game.state.player1, &game.state.player2];
    for (pi, pl) in p.iter().enumerate() {
        let n = pi + 1;
        out.push(format!("Z {} hand {}", n, zone_list(game, &pl.hand.cards)));
        out.push(format!("Z {} deck {}", n, zone_list(game, &pl.main_deck.cards)));
        out.push(format!(
            "Z {} waitroom {}",
            n,
            zone_list(game, &pl.waitroom.cards)
        ));
        out.push(format!(
            "Z {} live {}",
            n,
            zone_list(game, &pl.live_card_zone.cards)
        ));
        out.push(format!(
            "Z {} success {}",
            n,
            zone_list(game, &pl.success_live_card_zone.cards)
        ));
        out.push(format!(
            "Z {} energy {}",
            n,
            zone_list(game, &pl.energy_zone.cards)
        ));
        out.push(format!(
            "Z {} energy_deck {}",
            n,
            zone_list(game, &pl.energy_deck.cards)
        ));
        out.push(format!("E {} {}", n, pl.energy_zone.active_count()));
        let st: Vec<String> = (0..3)
            .map(|a| card_token(game, pl.stage.stage[a]))
            .collect();
        out.push(format!("ST {} {} {} {}", n, st[0], st[1], st[2]));
        for a in 0..3 {
            let u: Vec<i16> = pl.stage.get_under_cards(area_of(a)).to_vec();
            if !u.is_empty() {
                out.push(format!("U {} {} {}", n, a, zone_list(game, &u)));
            }
        }
        for a in 0..3 {
            let id = pl.stage.stage[a];
            if id >= 0 {
                if let Some(o) = game.state.mods.get_orientation_modifier(id) {
                    out.push(format!("O {} {}", id, o));
                }
            }
        }
    }
    // Mods: absolute totals on cards in listed zones, keyed by rust_id, sorted
    // lexicographically as formatted strings (matches C qsort strcmp).
    let mut ids: Vec<i16> = Vec::new();
    let mut seen: HashSet<i16> = HashSet::new();
    let mut add_id = |id: i16| {
        if id >= 0 && seen.insert(id) {
            ids.push(id);
        }
    };
    for pl in p.iter() {
        for &id in &pl.stage.stage {
            add_id(id);
        }
        for id in pl
            .hand
            .cards
            .iter()
            .chain(pl.main_deck.cards.iter())
            .chain(pl.waitroom.cards.iter())
            .chain(pl.live_card_zone.cards.iter())
            .chain(pl.success_live_card_zone.cards.iter())
            .chain(pl.energy_zone.cards.iter())
            .chain(pl.energy_deck.cards.iter())
        {
            add_id(*id);
        }
        for a in 0..3 {
            for &id in pl.stage.get_under_cards(area_of(a)).iter() {
                add_id(id);
            }
        }
    }
    ids.sort();
    let mut mods: Vec<String> = Vec::new();
    for id in ids {
        let b = game.state.mods.get_blade_modifier(id);
        if b != 0 {
            mods.push(format!("M blade {} {}", id, b));
        }
        let s = game.state.mods.get_score_modifier(id);
        if s != 0 {
            mods.push(format!("M score {} {}", id, s));
        }
        let c = game.state.mods.get_cost_modifier(id);
        if c != 0 {
            mods.push(format!("M cost {} {}", id, c));
        }
        if let Some(bt) = game.state.mods.blade_type_modifiers.get(&id) {
            mods.push(format!("M btype {} {}", id, blade_color_ord(bt)));
        }
        for color in 0..8 {
            let h = game
                .state
                .mods
                .get_heart_modifier(id, heart_variant(color));
            if h != 0 {
                mods.push(format!("M heart {} {} {}", id, color, h));
            }
            let nh = game
                .state
                .mods
                .get_need_heart_modifier(id, heart_variant(color));
            if nh != 0 {
                mods.push(format!("M need {} {} {}", id, color, nh));
            }
        }
    }
    mods.sort();
    out.extend(mods);
    // Delayed cannot-active counters (mods.delayed_cannot_active): a
    // per-card prohibition that is otherwise invisible to SYNC import.
    let mut delayed: Vec<String> = Vec::new();
    for (&id, &turns) in game.state.mods.delayed_cannot_active.iter() {
        if turns > 0 {
            delayed.push(format!("DA {} {}", id, turns));
        }
    }
    delayed.sort();
    out.extend(delayed);
    if !game.state.revealed_cards.is_empty() {
        out.push(format!("REV {}", zone_list(game, &game.state.revealed_cards)));
    }
    out.push(format!(
        "PH {} {}",
        game.state.current_phase.to_string(),
        game.state.turn_number
    ));
    out.push(format!("FA {}", first_attacker_seat(game)));
    let pd = match game.pending_choice_type() {
        None => "none".to_string(),
        Some(t) => format!("{}:{}", t, game.pending_choice_count()),
    };
    out.push(format!("PD {}", pd));
    let pf = game.pending_choice_filtered_indices();
    if !pf.is_empty() {
        let s = pf
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        out.push(format!("PF {}", s));
    }
    out
}

fn emit_s_block(tr: &Trace, lines: &[String]) {
    tr.emit("S".to_string());
    for l in lines {
        tr.emit(l.clone());
    }
}

/// Emit a state dump. If no traced action is in flight (`since_action` false)
/// and the state changed since the last snapshot, prefix with `SYNC` so the C
/// runner treats it as fixture/untracked setup to import rather than a
/// verified engine step. Consecutive identical idle dumps are still emitted
/// as plain `S` checkpoints (C verifies them live without importing).
pub fn dump_state(game: &TestGame, tr: &Trace) {
    if !tr.live() || tr.quiet.get() {
        return;
    }
    let lines = canonical_lines(game);
    let changed = lines != *tr.last_fp.borrow();
    if !tr.since_action.get() && changed {
        tr.emit("SYNC".to_string());
    }
    emit_s_block(tr, &lines);
    tr.last_fp.replace(lines);
    tr.since_action.set(false);
}

/// Emit an engine-action op (`A ...`) preceded by a `SYNC` snapshot iff
/// untracked mutations happened since the last snapshot.
pub fn emit_action(game: &TestGame, label: String) {
    if !game.trace.live() || game.trace.quiet.get() {
        return;
    }
    let lines = canonical_lines(game);
    if lines != *game.trace.last_fp.borrow() {
        game.trace.emit("SYNC".to_string());
        emit_s_block(&game.trace, &lines);
        game.trace.last_fp.replace(lines);
    }
    game.trace.emit(label);
    game.trace.since_action.set(true);
}

/// Record whether Rust's engine action returned `Ok(())` or `Err(_)`.
pub fn emit_result(game: &TestGame, ok: bool) {
    if !game.trace.live() || game.trace.quiet.get() {
        return;
    }
    game.trace.emit(format!("AR {}", if ok { "ok" } else { "err" }));
}

/// Legacy occurrence label — kept for diagnostic strings only; returns the
/// rust raw id string so `X` specs resolve by instance id in C.
pub fn ref_of(game: &TestGame, id: i16) -> String {
    let _ = game;
    format!("{}", id)
}

/// Emit an `X` spec line plus a `CHECK` line for a hooked assert helper.
pub fn check(tr: &Trace, spec: String, actual: String, expected: String) {
    if !tr.live() || tr.quiet.get() {
        return;
    }
    let n = tr.check_n.get() + 1;
    tr.check_n.set(n);
    tr.emit(format!("X {}", spec));
    let verdict = if actual == expected { "pass" } else { "FAIL" };
    tr.emit(format!("CHECK {} {} {} {}", n, verdict, actual, expected));
}
