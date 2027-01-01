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
//! - `CL <tag> <entries>` — hidden constant-ownership ledgers (`mods.constant_*`
//!   and `mods.success_zone_*_bonuses`), emitted alongside `M` lines and
//!   imported by C on `SYNC` but excluded from S-block equality. Without them
//!   C cannot distinguish a constant-owned modifier (withdrawn on the next
//!   `recalculate_constants()`) from a temporary/one-shot grant that must
//!   survive, nor withdraw a stale constant whose source left the stage.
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
use std::rc::Rc;
use std::sync::Arc;

use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::{parse_heart_color, BladeColor, CardDatabase, HeartColor};
use rabuka_engine::core::game_state::GameState;
use rabuka_engine::core::types::{Duration, EffectData};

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

thread_local! {
    /// The active `TestGame`'s Trace on this thread, so the engine-side
    /// `recalculate_constants()` hook (which receives only `&GameState`) can
    /// emit into the same buffer. A stack preserves the outer trace when a
    /// helper constructs and drops a short-lived inner `TestGame`.
    pub(crate) static ACTIVE_TRACE: RefCell<Vec<Rc<Trace>>> = const { RefCell::new(Vec::new()) };
}

fn active_trace() -> Option<Rc<Trace>> {
    ACTIVE_TRACE.with(|stack| stack.borrow().last().cloned())
}

/// True when trace output must be suppressed on this thread: outside trace
/// mode, inside a harness `set_quiet` scope, or inside a speculative search
/// (`SearchQuietGuard` — pooled clones must never emit engine ops into the
/// live trace, otherwise the replayer executes simulation steps as real ones).
fn trace_suppressed(tr: &Trace) -> bool {
    !tr.live()
        || tr.quiet.get()
        || rabuka_engine::core::runtime_flags::is_search_quiet()
}

pub struct Trace {
    path: Option<String>,
    buf: RefCell<Vec<String>>,
    check_n: Cell<usize>,
    quiet: Cell<bool>,
    since_action: Cell<bool>,
    last_fp: RefCell<Vec<String>>,
    /// Depth of direct `recalculate_constants()` calls currently in flight,
    /// so a nested recompute does not emit a second `R recalc` op.
    recalc_depth: Cell<u32>,
    /// Depth of direct fixture-op trace hooks; outer enter emits pre-state +
    /// `A <op>`, outer leave emits the post-state `S` block.
    direct_op_depth: Cell<u32>,
    /// A direct `trigger_auto_idx` op just queued work that a following direct
    /// `process_pending` op may resolve. Without an armed trigger, a
    /// `process_pending` after an untraced scan/fixture has no C-side queue and
    /// must not be emitted as a partial op.
    direct_trigger_armed: Cell<bool>,
}

impl Trace {
    pub fn new() -> Rc<Self> {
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
        let tr = Rc::new(Self {
            path,
            buf: RefCell::new(Vec::new()),
            check_n: Cell::new(0),
            quiet: Cell::new(false),
            since_action: Cell::new(false),
            last_fp: RefCell::new(Vec::new()),
            recalc_depth: Cell::new(0),
            direct_op_depth: Cell::new(0),
            direct_trigger_armed: Cell::new(false),
        });
        if tr.path.is_some() {
            install_recompute_hook();
        }
        ACTIVE_TRACE.with(|stack| stack.borrow_mut().push(Rc::clone(&tr)));
        tr
    }

    pub fn live(&self) -> bool {
        self.path.is_some()
    }

    /// Suppress per-step lines (used by drain loops that emit one summary).
    pub fn set_quiet(&self, q: bool) {
        self.quiet.set(q);
    }

    pub fn emit(&self, line: String) {
        if self.path.is_some()
            && !self.quiet.get()
            && !rabuka_engine::core::runtime_flags::is_search_quiet()
        {
            self.buf.borrow_mut().push(line);
        }
    }

    pub fn flush(&self) {
        if let Some(p) = &self.path {
            /* Differential replay verifies C engine transitions (`A ...` /
             * `R recalc`). Pure Rust unit tests that never reach an engine
             * action emit only SYNC + S fixture snapshots with zero ops;
             * writing those files produced vacuous SETUP_ONLY traces. */
            let lines = {
                let buf = self.buf.borrow();
                if !buf.iter().any(|l| l.starts_with("A ") || l.starts_with("R ")) {
                    return;
                }
                buf.join("\n")
            };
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
    first_attacker_seat_of(&game.state)
}

/// Same as `first_attacker_seat`, driven by `&GameState` alone (used by
/// `canonical_lines_of` inside the recompute hook).
pub fn first_attacker_seat_of(state: &GameState) -> usize {
    if state.player1.is_first_attacker {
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

fn card_token(db: &CardDatabase, id: i16) -> String {
    if id < 0 {
        return "-".to_string();
    }
    let no = db
        .get_card(id)
        .map(|c| c.card_no.to_string())
        .unwrap_or_else(|| format!("#{}", id));
    format!("{}@{}", no, id)
}

fn zone_list(db: &CardDatabase, ids: &[i16]) -> String {
    if ids.is_empty() {
        return "-".to_string();
    }
    ids.iter()
        .map(|id| card_token(db, *id))
        .collect::<Vec<_>>()
        .join(",")
}

fn seat_of_player_id(state: &GameState, id: &str) -> i32 {
    if id == state.player1.id.as_str() {
        0
    } else if id == state.player2.id.as_str() {
        1
    } else {
        -1
    }
}

/// Trace-v3 duration vocabulary: the same strings `rb_parse_duration` accepts.
fn duration_str(d: Duration) -> &'static str {
    match d {
        Duration::LiveEnd => "live_end",
        Duration::ThisTurn => "this_turn",
        Duration::Permanent => "permanent",
        Duration::AsLongAs => "as_long_as",
        Duration::Unless => "unless",
    }
}

fn heart_idx_opt(c: Option<&str>) -> i32 {
    match c {
        Some(s) => parse_heart_color(s).index() as i32,
        None => -1,
    }
}

/// FNV-1a 32-bit digest of a gained ability's identity (full_text + triggers).
/// The `GA` hidden ledger uses this so C can import/compare the gained-ability
/// store without shipping Japanese ability prose in every trace line.
fn ga_hash(full_text: &str, triggers: Option<&str>) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in full_text
        .as_bytes()
        .iter()
        .chain(core::iter::once(&0u8))
        .chain(triggers.unwrap_or("").as_bytes())
    {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Encode one `TemporaryEffect.effect_data` as `<kind>|<payload>` for the
/// trace-v3 `TE` line. Payload uses no spaces, `|` or `;`.
fn effect_data_kind_payload(data: Option<&EffectData>) -> (&'static str, String) {
    match data {
        None => ("none", "-".to_string()),
        Some(EffectData::HeartOverride {
            card_id,
            color,
            count,
        }) => (
            "heart_override",
            format!("{}:{}:{}", card_id, parse_heart_color(color).index(), count),
        ),
        Some(EffectData::SingleCard {
            card_id,
            amount,
            color,
        }) => (
            "single",
            format!("{}:{}:{}", card_id, amount, heart_idx_opt(color.as_deref())),
        ),
        Some(EffectData::MultiCard { items }) => {
            let parts: Vec<String> = items
                .iter()
                .map(|it| {
                    format!(
                        "{}:{}:{}",
                        it.card_id,
                        it.amount,
                        heart_idx_opt(it.color.as_deref())
                    )
                })
                .collect();
            ("multi", parts.join(","))
        }
        Some(EffectData::AllCards { amount }) => ("all", format!("{}", amount)),
        Some(EffectData::SetBladeCount { card_id }) => {
            ("set_blade_count", format!("{}", card_id))
        }
        Some(EffectData::SurplusHeart { is_p1, old_value }) => (
            "surplus",
            format!("{}:{}", if *is_p1 { 1 } else { 0 }, old_value),
        ),
        Some(EffectData::GainAbility {
            card_id,
            amount,
            is_live_total,
        }) => (
            "gain_ability",
            format!(
                "{}:{}:{}",
                card_id,
                amount,
                if *is_live_total { 1 } else { 0 }
            ),
        ),
    }
}

/// Canonical state block body (lines after `S`, ending with `PD` / `FA`).
pub fn canonical_lines(game: &TestGame) -> Vec<String> {
    canonical_lines_of(&game.db, &game.state)
}

/// Same canonical block as `canonical_lines`, driven directly from a `GameState`
/// + `CardDatabase`. Used by the Trace-v2 recompute hook, which fires from
/// inside `GameState::recalculate_constants()` where no `TestGame` is in hand.
pub fn canonical_lines_of(db: &CardDatabase, state: &GameState) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let p = [&state.player1, &state.player2];
    for (pi, pl) in p.iter().enumerate() {
        let n = pi + 1;
        out.push(format!("Z {} hand {}", n, zone_list(db, &pl.hand.cards)));
        out.push(format!("Z {} deck {}", n, zone_list(db, &pl.main_deck.cards)));
        out.push(format!(
            "Z {} waitroom {}",
            n,
            zone_list(db, &pl.waitroom.cards)
        ));
        out.push(format!(
            "Z {} live {}",
            n,
            zone_list(db, &pl.live_card_zone.cards)
        ));
        out.push(format!(
            "Z {} success {}",
            n,
            zone_list(db, &pl.success_live_card_zone.cards)
        ));
        out.push(format!(
            "Z {} energy {}",
            n,
            zone_list(db, &pl.energy_zone.cards)
        ));
        out.push(format!(
            "Z {} energy_deck {}",
            n,
            zone_list(db, &pl.energy_deck.cards)
        ));
        out.push(format!("E {} {}", n, pl.energy_zone.active_count()));
        let st: Vec<String> = (0..3)
            .map(|a| card_token(db, pl.stage.stage[a]))
            .collect();
        out.push(format!("ST {} {} {} {}", n, st[0], st[1], st[2]));
        for a in 0..3 {
            let u: Vec<i16> = pl.stage.get_under_cards(area_of(a)).to_vec();
            if !u.is_empty() {
                out.push(format!("U {} {} {}", n, a, zone_list(db, &u)));
            }
        }
        // DP — Rule 10.4 duplicate-member pending pairs (Stage::
        // pending_duplicate_members, zones.rs:342). Staging onto an occupied
        // area parks (older member, its taken under-cards) here until the
        // next check timing drains them (actions/mod.rs:2408-2435), and the
        // zone is NOT one of the rendered lines: a fixture that stacked
        // through stage_member_for_check_timing was invisible, the C drained
        // nothing, and rule_10_4_keeps_newest_member_and_routes_older_stacks
        // read as three lost cards. One line per non-empty area; pairs are
        // `<member>:<under csv|->` joined by ';'. Raw rust ids. Hidden like
        // PE: imported by C on SYNC, excluded from S-block equality.
        for a in 0..3 {
            let pd = &pl.stage.pending_duplicate_members[a];
            if pd.is_empty() {
                continue;
            }
            let rows: Vec<String> = pd
                .iter()
                .map(|(m, under)| {
                    let us = if under.is_empty() {
                        "-".to_string()
                    } else {
                        under
                            .iter()
                            .map(|u| u.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    format!("{}:{}", m, us)
                })
                .collect();
            out.push(format!("DP {} {} {}", n, a, rows.join(";")));
        }
        for a in 0..3 {
            let id = pl.stage.stage[a];
            if id >= 0 {
                if let Some(o) = state.mods.get_orientation_modifier(id) {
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
    // The revealed (yell) pool carries its own modifiers too: Q192 recolours a
    // revealed b_all card, and the condition that reads it (has_all_blade) has
    // to see the `M btype` line for that card. Without its id in this set the
    // C replay never imported the override and granted the score bonus.
    for &id in state
        .revealed_cards
        .iter()
        .chain(state.initial_yell_revealed_cards.iter())
        .chain(state.re_yell_revealed_cards.iter())
        .chain(state.player1_cheer_revealed_cards.iter())
        .chain(state.player2_cheer_revealed_cards.iter())
    {
        add_id(id);
    }
    ids.sort();
    let mut mods: Vec<String> = Vec::new();
    for id in ids {
        let b = state.mods.get_blade_modifier(id);
        if b != 0 {
            mods.push(format!("M blade {} {}", id, b));
        }
        // The set channel is not derivable from the additive total (set 3 +
        // add -3 totals 0): emit it explicitly so the C replay can import the
        // ABSOLUTE set_blade_count override with its constant_blade_set
        // bookkeeping instead of guessing. Additive-only modifiers keep the
        // additive import path.
        let bs = state.mods.get_blade_set_modifier(id);
        if bs != 0 {
            mods.push(format!("M bladeset {} {}", id, bs));
        }
        let s = state.mods.get_score_modifier(id);
        if s != 0 {
            mods.push(format!("M score {} {}", id, s));
        }
        // Set channels, emitted like `M bladeset`: the additive total cannot
        // distinguish an absolute override (Q304's `set_cost_modifier(10)` on a
        // printed-15 partner total 10 via set 10 + add 0) from a +N grant.
        let ss = state.mods.get_score_set_modifier(id);
        if ss != 0 {
            mods.push(format!("M scoreset {} {}", id, ss));
        }
        let c = state.mods.get_cost_modifier(id);
        if c != 0 {
            mods.push(format!("M cost {} {}", id, c));
        }
        let cs = state.mods.get_cost_modifier_set(id).unwrap_or(0);
        if cs != 0 {
            mods.push(format!("M costset {} {}", id, cs));
        }
        if let Some(bt) = state.mods.blade_type_modifiers.get(&id) {
            mods.push(format!("M btype {} {}", id, blade_color_ord(bt)));
        }
        for color in 0..8 {
            let h = state.mods.get_heart_modifier(id, heart_variant(color));
            if h != 0 {
                mods.push(format!("M heart {} {} {}", id, color, h));
            }
            let nh = state.mods.get_need_heart_modifier(id, heart_variant(color));
            if nh != 0 {
                mods.push(format!("M need {} {} {}", id, color, nh));
            }
        }
    }
    mods.sort();
    out.extend(mods);
    // Hidden constant-ownership ledgers. Canonical `M` lines carry only
    // absolute committed modifier totals, while `recalculate_constants()` is a
    // diff over `mods.constant_*` — withdrawing only what Rust itself owns.
    // A SYNC import into C cannot otherwise tell a constant-owned modifier
    // from a temporary grant (e.g. ライブ終了時 blade), nor tell a stale
    // constant that must be withdrawn when its source leaves the stage from a
    // one-shot grant that must survive. `CL` serializes the hidden ownership
    // state verbatim; the C runner imports it on SYNC and excludes `CL` lines
    // from canonical S-block equality.
    {
        let m = &state.mods;
        let mut cl: Vec<String> = Vec::new();
        let mut emit_i16_map = |tag: &str, map: &HashMap<i16, i16>| {
            let mut entries: Vec<String> = map
                .iter()
                .filter(|(_, &v)| v != 0)
                .map(|(&id, &v)| format!("{}:{}", id, v))
                .collect();
            entries.sort();
            if !entries.is_empty() {
                cl.push(format!("CL {} {}", tag, entries.join(",")));
            }
        };
        emit_i16_map("B", &m.constant_blade_bonuses);
        emit_i16_map("C", &m.constant_cost_bonuses);
        emit_i16_map("X", &m.constant_cost_set_bonuses);
        emit_i16_map("S", &m.constant_score_bonuses);
        emit_i16_map("ZB", &m.success_zone_blade_bonuses);
        emit_i16_map("ZS", &m.success_zone_score_bonuses);
        let mut emit_heart_map = |tag: &str, map: &HashMap<i16, HashMap<String, i16>>| {
            let mut entries: Vec<String> = Vec::new();
            for (&id, cols) in map {
                for (cs, &v) in cols {
                    if v != 0 {
                        entries.push(format!("{}:{}:{}", id, parse_heart_color(cs).index(), v));
                    }
                }
            }
            entries.sort();
            if !entries.is_empty() {
                cl.push(format!("CL {} {}", tag, entries.join(",")));
            }
        };
        emit_heart_map("H", &m.constant_heart_bonuses);
        emit_heart_map("ZH", &m.success_zone_heart_bonuses);
        let mut need: Vec<String> = Vec::new();
        for &(cid, ref cs, val) in m
            .constant_global_need_heart
            .iter()
            .chain(m.constant_stage_need_heart.iter())
        {
            if val != 0 {
                need.push(format!("{}:{}:{}", cid, parse_heart_color(cs).index(), val));
            }
        }
        need.sort();
        if !need.is_empty() {
            cl.push(format!("CL N {}", need.join(",")));
        }
        if m.p1_constant_total_score_bonus != 0 || m.p2_constant_total_score_bonus != 0 {
            cl.push(format!(
                "CL T {} {}",
                m.p1_constant_total_score_bonus, m.p2_constant_total_score_bonus
            ));
        }
        if m.p1_success_zone_score_ref_bonus != 0 || m.p2_success_zone_score_ref_bonus != 0 {
            cl.push(format!(
                "CL R {} {}",
                m.p1_success_zone_score_ref_bonus, m.p2_success_zone_score_ref_bonus
            ));
        }
        cl.sort();
        out.extend(cl);
    }
    // Delayed cannot-active counters (mods.delayed_cannot_active): a
    // per-card prohibition that is otherwise invisible to SYNC import.
    let mut delayed: Vec<String> = Vec::new();
    for (&id, &turns) in state.mods.delayed_cannot_active.iter() {
        if turns > 0 {
            delayed.push(format!("DA {} {}", id, turns));
        }
    }
    delayed.sort();
    out.extend(delayed);
    // Turn-scoped movement ledger: `temporal_condition` / `has_moved` reads
    // `cards_moved_this_turn` and `position_change_occurred_this_turn`, which
    // tests can poke directly before `recalculate_constants()`. Without a
    // canonical line the C replayer cannot know a member moved this turn, so
    // hand-cost discounts such as Kinako PL!SP-bp5-017-N were missed on
    // `R recalc` blocks even though Rust's post-state expected them.
    if state.position_change_occurred_this_turn || !state.cards_moved_this_turn.is_empty() {
        let mut moved: Vec<i16> = state.cards_moved_this_turn.to_vec();
        moved.sort_unstable();
        moved.dedup();
        let ids = if moved.is_empty() {
            "-".to_string()
        } else {
            moved.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        };
        out.push(format!(
            "TM {} {}",
            if state.position_change_occurred_this_turn { 1 } else { 0 },
            ids
        ));
    }
    // Turn-scoped per-card histories. Fixtures push directly into these
    // GameState Vecs before advancing a phase, so a SYNC import into C would
    // otherwise start with empty histories and fail conditions such as
    // card_count_condition(activated_this_turn) (PL!-pb2-040-L). Hidden
    // `AH`/`AP`/`PC` lines are imported by C on SYNC and excluded from
    // canonical S-block equality, exactly like `TM` and `CL`.
    for (tag, ids) in [
        ("AH", &state.cards_activated_this_turn),
        ("AP", &state.cards_appeared_this_turn),
        ("PC", &state.cards_paid_cost_this_turn),
    ] {
        if ids.is_empty() {
            continue;
        }
        let mut v: Vec<i16> = ids.to_vec();
        v.sort_unstable();
        v.dedup();
        out.push(format!(
            "{} {}",
            tag,
            v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        ));
    }
    // Appearance provenance: the zone a card arrived FROM. `AP` only carries
    // the card ids; fixtures that call record_card_appearance(card, "discard")
    // before a direct trigger need this for appearance_source conditions
    // (「控え室から登場したとき」). Hidden-on-SYNC like AP/AH/PC: imported by C,
    // excluded from canonical S-block equality. Order is preserved (the reader
    // takes the first entry per card).
    if !state.card_appearance_source.is_empty() {
        let rows: Vec<String> = state
            .card_appearance_source
            .iter()
            .map(|(cid, src)| format!("{}:{}", cid, src))
            .collect();
        out.push(format!("AS {}", rows.join(",")));
    }
    // Recently-appeared window: the current-batch identity that
    // appeared_in_current_batch reads. Fixtures push directly via
    // record_card_appearance; hidden on SYNC like AP.
    if !state.recently_appeared_cards.is_empty() {
        let mut v: Vec<i16> = state.recently_appeared_cards.to_vec();
        v.sort_unstable();
        v.dedup();
        out.push(format!(
            "RA {}",
            v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        ));
    }
    // Live-success result flags (this-turn): conditions such as
    // opponent_live_success read these; fixtures set them directly before a
    // SYNC. Hidden like AP/AH/PC.
    if state.opponent_live_success_this_turn
        || state.p1_live_success_this_turn
        || state.p1_live_success_no_excess
        || state.p2_live_success_this_turn
        || state.p2_live_success_no_excess
    {
        out.push(format!(
            "LS {} {} {} {} {}",
            state.opponent_live_success_this_turn as u8,
            state.p1_live_success_this_turn as u8,
            state.p1_live_success_no_excess as u8,
            state.p2_live_success_this_turn as u8,
            state.p2_live_success_no_excess as u8
        ));
    }
    // Turn-scoped attributed state-change log (cause card, target card,
    // from, to). Fixtures that force a transition push here directly; without
    // it C's state_change_condition fallback sees no matching transition on
    // the following direct op. Hidden like TM/CL/AH/AP/PC: imported on SYNC,
    // excluded from S-block equality.
    if !state.turn_state_changes.is_empty() {
        let mut rows: Vec<String> = state
            .turn_state_changes
            .iter()
            .map(|(source, cid, from, to)| {
                let fc = from.as_str().chars().next().unwrap_or('o');
                let tc = to.as_str().chars().next().unwrap_or('o');
                format!("{}:{}:{}:{}", source, cid, fc, tc)
            })
            .collect();
        rows.sort();
        out.push(format!("TS {}", rows.join(",")));
    }
    // Recently-changed window: (card, from, to, cause player id, cause card).
    // Same hidden-on-SYNC treatment as TS; fixtures push directly here.
    if !state.recently_state_changed.is_empty() {
        let mut rows: Vec<String> = state
            .recently_state_changed
            .iter()
            .map(|(cid, from, to, cause_pid, cause_card)| {
                let fc = from.as_str().chars().next().unwrap_or('o');
                let tc = to.as_str().chars().next().unwrap_or('o');
                format!("{}:{}:{}:{}:{}", cid, fc, tc, cause_pid.as_str(), cause_card)
            })
            .collect();
        rows.sort();
        out.push(format!("RS {}", rows.join(",")));
    }
    // Recently-moved batch (fixtures seed this with set_recently_moved_cards;
    // C's condition readers read recently_moved[] directly). Hidden like CL.
    if let Some(moved) = state.recently_moved_typed() {
        if !moved.is_empty() {
            let ids: Vec<String> = moved.iter().map(|m| m.card_id.to_string()).collect();
            out.push(format!("RM {}", ids.join(",")));
        }
    }
    // Turn-wide typed movement log + batch_start (fixtures call
    // push_movement_event directly before trigger_auto_abilities_for_player).
    // Imported by C on SYNC into turn_movements / batch_movements /
    // turn_area_movements / last_energy_placed_by_*. Hidden like TM/RM.
    if !state.turn_movements.is_empty() {
        let rows: Vec<String> = state
            .turn_movements
            .iter()
            .map(|m| {
                let cpl = if m.cause_player_id == "p2" || m.cause_player_id == "player2" {
                    1
                } else if m.cause_player_id == "p1" || m.cause_player_id == "player1" {
                    0
                } else {
                    -1
                };
                format!(
                    "{}:{}:{}:{}:{}:{}",
                    m.moved_card_id,
                    m.source_zone.as_str(),
                    m.dest_zone.as_str(),
                    m.cause_card_id.unwrap_or(-1),
                    cpl,
                    m.effect_only as u8
                )
            })
            .collect();
        out.push(format!("ME {} {}", state.batch_start, rows.join(",")));
    }
    // Pre-computed stage hearts (fixtures inject player.stage_hearts directly
    // before calling trigger_live_success_abilities). Hidden on SYNC like CL.
    for (idx, p) in [(1, &state.player1), (2, &state.player2)] {
        if let Some(ref sh) = p.stage_hearts {
            let mut arr = [0u8; 8];
            for &(hc, cnt) in &sh.hearts {
                let ci = hc.index();
                if ci < 8 {
                    arr[ci] = cnt;
                }
            }
            let csv = arr.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",");
            out.push(format!("SH {} {}", idx, csv));
        }
    }
    if !state.revealed_cards.is_empty() {
        out.push(format!("REV {}", zone_list(db, &state.revealed_cards)));
        // Per-reveal metadata: owner+1 (0 none, 1 p1, 2 p2), kind code
        // (0 untracked, 1 ability, 2 cost, 3 yell/re_yell), and source card id
        // (-1 none), aligned with REV.
        if !state.revealed_card_meta.is_empty() {
            let toks: Vec<String> = state
                .revealed_card_meta
                .iter()
                .map(|m| {
                    let owner = m.owner.map(|o| o as u32 + 1).unwrap_or(0);
                    let kind = match m.reveal_type {
                        rabuka_engine::core::types::RevealType::Untracked => 0,
                        rabuka_engine::core::types::RevealType::Ability => 1,
                        rabuka_engine::core::types::RevealType::Cost => 2,
                        rabuka_engine::core::types::RevealType::Yell => 3,
                        rabuka_engine::core::types::RevealType::ReYell => 3,
                    };
                    format!("{}:{}:{}", owner, kind, m.source.unwrap_or(-1))
                })
                .collect();
            out.push(format!("RV {}", toks.join(",")));
        }
    }
    // Hidden fixture flags the C conditions read directly.
    if state.yell_occurred {
        out.push("YC 1".to_string());
    }
    if state.live_surplus_ready_this_turn
        || state.self_live_surplus_count != 0
        || state.opponent_live_surplus_count != 0
    {
        out.push(format!(
            "SU {} {} {}",
            state.live_surplus_ready_this_turn as u8,
            state.self_live_surplus_count,
            state.opponent_live_surplus_count
        ));
    }
    if state.player1.deck_refreshed_this_turn || state.player2.deck_refreshed_this_turn {
        out.push(format!(
            "DR {} {}",
            state.player1.deck_refreshed_this_turn as u8,
            state.player2.deck_refreshed_this_turn as u8
        ));
    }
    // Trace-v3 hidden ledgers. These live in GameState but are not derivable
    // from the visible board; a fixture mutation followed by SYNC would
    // otherwise reset C's copy and turn a genuine parity check into a false
    // DIVERGED. Imported authoritatively by C `load_block`, excluded from
    // S-block equality (like CL/TM/AH/AP/PC).
    {
        // RC — standing heart-recolour conversions (Q353).
        let mut rc: Vec<String> = Vec::new();
        for conv in &state.mods.heart_recolour_conversions {
            let mut s = format!(
                "{}:{}:{}",
                conv.card_id,
                conv.dest.index(),
                conv.per_source.len()
            );
            for (src, snap, shifted) in &conv.per_source {
                s.push_str(&format!(":{}:{}:{}", src.index(), snap, shifted));
            }
            rc.push(s);
        }
        if rc.is_empty() {
            out.push("RC -".to_string());
        } else {
            out.push(format!("RC {}", rc.join(";")));
        }
        // HM — heart colour multipliers (`set_heart_type`, 「元々持つハートは
        // {{heart_01}}になる」 — heart.rs:212-231 `set_heart_color_multiplier`),
        // plus its two neighbours HO (`heart_override`, 「元々持つハートはNに
        // なる」) and HC (`heart_copy`). None of the three is derivable from the
        // board, and the TE ledger records only the temp-effect payload — a
        // card id, never the colour — so a SYNC taken before a live check lost
        // the conversion and C judged the live on unconverted hearts
        // (bot_converts_member_with_most_non_pink_hearts_under_josho: the
        // converted member kept its 1 heart04 + 1 heart06, so the snapshot
        // total read [0,8,0,0,1,0,1,0] instead of [0,10,0,0,0,0,0,0]). Sorted
        // because the maps are HashMaps.
        let mut hm: Vec<String> = state
            .mods
            .heart_color_multiplier
            .iter()
            .map(|(cid, color)| format!("{}:{}", cid, color.index()))
            .collect();
        hm.sort();
        if hm.is_empty() {
            out.push("HM -".to_string());
        } else {
            out.push(format!("HM {}", hm.join(",")));
        }
        let mut ho: Vec<String> = state
            .mods
            .heart_override
            .iter()
            .map(|(cid, (color, count))| format!("{}:{}:{}", cid, color.index(), count))
            .collect();
        ho.sort();
        if ho.is_empty() {
            out.push("HO -".to_string());
        } else {
            out.push(format!("HO {}", ho.join(",")));
        }
        let mut hc: Vec<String> = state
            .mods
            .heart_copy
            .iter()
            .map(|(cid, src)| format!("{}:{}", cid, src))
            .collect();
        hc.sort();
        if hc.is_empty() {
            out.push("HC -".to_string());
        } else {
            out.push(format!("HC {}", hc.join(",")));
        }
        // WI — wait-immunity members, triggered (T) and constant (C) halves.
        let emit_wi = |tag: &str, list: &[(i16, String)]| -> String {
            let entries: Vec<String> = list
                .iter()
                .map(|(cid, owner)| {
                    format!("{}:{}", cid, seat_of_player_id(state, owner.as_str()))
                })
                .collect();
            if entries.is_empty() {
                format!("WI {} -", tag)
            } else {
                format!("WI {} {}", tag, entries.join(","))
            }
        };
        out.push(emit_wi("T", &state.wait_immune_members));
        out.push(emit_wi("C", &state.constant_wait_immune_members));
        // AI — ability invalidations.
        let ai: Vec<String> = state
            .ability_invalidations
            .iter()
            .map(|inv| {
                format!(
                    "{}:{}:{}:{}",
                    inv.card_id,
                    inv.trigger.canonical_key(),
                    duration_str(inv.duration),
                    inv.created_turn
                )
            })
            .collect();
        if ai.is_empty() {
            out.push("AI -".to_string());
        } else {
            out.push(format!("AI {}", ai.join(";")));
        }
        // SN — performance snapshots (per-colour surplus, total hearts, lives).
        let sn: Vec<String> = state
            .performance_snapshots
            .iter()
            .map(|snap| {
                let seat = seat_of_player_id(state, snap.player_id.as_str());
                let th: Vec<String> = snap.total_hearts.iter().map(|v| v.to_string()).collect();
                let su: Vec<String> = snap.surplus_hearts.iter().map(|v| v.to_string()).collect();
                let mut s = format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}",
                    seat,
                    snap.turn,
                    th.join(","),
                    su.join(","),
                    snap.total_score,
                    if snap.success { 1 } else { 0 },
                    snap.note_icons,
                    snap.lives.len()
                );
                for live in &snap.lives {
                    let req: Vec<String> = live.required.iter().map(|v| v.to_string()).collect();
                    let fill: Vec<String> = live.filled.iter().map(|v| v.to_string()).collect();
                    s.push_str(&format!(
                        ":{}:{}:{}:{}:{}",
                        live.card_id,
                        live.score,
                        if live.passed { 1 } else { 0 },
                        req.join(","),
                        fill.join(",")
                    ));
                }
                s
            })
            .collect();
        if sn.is_empty() {
            out.push("SN -".to_string());
        } else {
            out.push(format!("SN {}", sn.join(";")));
        }
        // TE — temporary-effect revert ledger.
        let te: Vec<String> = state
            .temporary_effects
            .iter()
            .map(|eff| {
                let tseat = seat_of_player_id(state, eff.target_player_id.as_str());
                let (kind, payload) = effect_data_kind_payload(eff.effect_data.as_ref());
                format!(
                    "{}|{}|{}|{}|{}",
                    eff.effect_type,
                    duration_str(eff.duration),
                    tseat,
                    kind,
                    payload
                )
            })
            .collect();
        if te.is_empty() {
            out.push("TE -".to_string());
        } else {
            out.push(format!("TE {}", te.join(";")));
        }
        // PE — stage position-change events. Fixtures push directly into
        // `position_change_events` (e.g. PL!SP-pb2-011 area_direction:"from"),
        // so C needs these on SYNC to evaluate the same paused state. Hidden
        // like TE: imported by C on SYNC, excluded from S-block equality.
        if !state.position_change_events.is_empty() {
            let pe: Vec<String> = state
                .position_change_events
                .iter()
                .map(|e| format!("{}:{}:{}", e.moved_card_id, e.old_position, e.new_position))
                .collect();
            out.push(format!("PE {}", pe.join(",")));
        }
        // FU — live_card_zone.face_up flags. Fixtures set these directly before
        // check_timing (rule 10.5.1); hidden like PE, imported on SYNC.
        if state.player1.live_card_zone.face_up || state.player2.live_card_zone.face_up {
            out.push(format!(
                "FU {} {}",
                state.player1.live_card_zone.face_up as u8,
                state.player2.live_card_zone.face_up as u8
            ));
        }
        // RZ — resolution-zone snapshot (cards + per-card owner seat). The zone
        // is not one of the rendered Z lines, so a fixture that pokes it
        // directly (`resolution_zone.add_card_for_owner`) changed no
        // canonical_lines fingerprint: emit_action saw no diff, emitted no
        // SYNC, and the C import never materialized the card — Rule 10.6.1's
        // owner-return at the check timing then looked like a dropped card
        // (invalid_resolution_card_returns_to_its_owner). Raw rust ids, same
        // convention as RC; owner 255 = the C's unknown sentinel. Hidden like
        // PE: imported by C on SYNC, excluded from S-block equality.
        if !state.resolution_zone.cards.is_empty() {
            let rz: Vec<String> = state
                .resolution_zone
                .cards
                .iter()
                .enumerate()
                .map(|(i, &cid)| {
                    format!(
                        "{}:{}",
                        cid,
                        state.resolution_zone.owners.get(i).copied().unwrap_or(255)
                    )
                })
                .collect();
            out.push(format!("RZ {}", rz.join(",")));
        }
        // BT — fixture-pushed baton_touch facts + recently_moved_from_zone.
        // Without these on SYNC C's baton_touch conditions see count=0 and no
        // partner id (PL!N-bp5-005-R+ cost/heart gate, 3 traces).
        // 6th field: the FULL baton_touch_arriving_card_ids list — the
        // card_count baton filter (card_count/zone.rs:392-417) counts stage
        // members against this LIST, not the singular last-arrival id, and a
        // two-baton fixture leaves the singular Option cleared while the list
        // persists (leaf_prices/two_hasunosora: M need never applied).
        if state.baton_touch_count_p1 != 0
            || state.baton_touch_count_p2 != 0
            || state.baton_touch_replaced_member_id.is_some()
            || state.baton_touch_arriving_card_id.is_some()
            || !state.baton_touch_arriving_card_ids.is_empty()
            || state.recently_moved_from_zone.is_some()
        {
            let bt_ids: Vec<String> = state
                .baton_touch_arriving_card_ids
                .iter()
                .map(|cid| cid.to_string())
                .collect();
            out.push(format!(
                "BT {} {} {} {} {} {}",
                state.baton_touch_count_p1,
                state.baton_touch_count_p2,
                state.baton_touch_replaced_member_id.unwrap_or(-1),
                state.baton_touch_arriving_card_id.unwrap_or(-1),
                state
                    .recently_moved_from_zone
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("-"),
                if bt_ids.is_empty() {
                    "-".to_string()
                } else {
                    bt_ids.join(",")
                }
            ));
        }
        // DT — per-seat deployed_this_turn (Rule 9.6.2.1.2.1). Fixtures call
        // Player::track_deployment directly before SYNC, and this bitset is not
        // derivable from the visible board; C needs it authoritatively to gate
        // plays and baton touches on the same locked member. Emitted
        // unconditionally so a cleared lock is authoritative too.
        let dt = |list: &smallvec::SmallVec<[i16; 4]>| -> String {
            if list.is_empty() {
                "-".to_string()
            } else {
                list.iter().map(|cid| cid.to_string()).collect::<Vec<_>>().join(",")
            }
        };
        out.push(format!(
            "DT {} {}",
            dt(&state.player1.deployed_this_turn),
            dt(&state.player2.deployed_this_turn)
        ));
        // GA — authoritative gained-ability store (`gained_card_abilities`,
        // C's `gained_slots`). Rust's `clear_gained_abilities_for_card` mutates
        // no rendered board line, so a trace was byte-identical before and
        // after a grant was revoked: no pre-op SYNC was emitted, C kept its
        // gained 常時 and re-applied withdrawn blades on the next `R recalc`
        // (revoking_the_gained_constant_withdraws_every_blade). Entries are
        // `<rid>:<hash>[,<hash>...]` in insertion order, sorted by rust_id;
        // FNV-1a over full_text + triggers matches C's `ga_hash`. Emitted
        // unconditionally ("GA -" when empty) so a revocation is authoritative
        // on SYNC, like DT/CR. Hidden like DT: imported by C on SYNC, excluded
        // from S-block equality unless RB_TR2_COMPARE=GA.
        let mut ga: Vec<(i16, Vec<u32>)> = state
            .gained_card_abilities
            .iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(&cid, list)| {
                (
                    cid,
                    list.iter()
                        .map(|ab| ga_hash(&ab.full_text, ab.triggers.as_deref()))
                        .collect(),
                )
            })
            .collect();
        ga.sort_by_key(|(cid, _)| *cid);
        if ga.is_empty() {
            out.push("GA -".to_string());
        } else {
            let rows: Vec<String> = ga
                .iter()
                .map(|(cid, hs)| {
                    format!(
                        "{}:{}",
                        cid,
                        hs.iter()
                            .map(|h| h.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .collect();
            out.push(format!("GA {}", rows.join(";")));
        }
    }
    // CR — per-seat yell-revealed card counts (player1 / player2). Fixtures
    // push directly into these buffers (e.g. 渡辺曜 PL!S-bp3-005-R's two-sided
    // differential), so C needs them on SYNC. Hidden like BT: imported by C on
    // SYNC, excluded from S-block equality; emitted unconditionally so a
    // cleared buffer is authoritative too.
    out.push(format!(
        "CR {} {}",
        state.player1_cheer_revealed_cards.len(),
        state.player2_cheer_revealed_cards.len()
    ));
    out.push(format!(
        "PH {} {}",
        state.current_phase.to_string(),
        state.turn_number
    ));
    // TP — GameState.current_turn_phase (independent of current_phase: rule
    // 10.5.1 excludes cleanup during TurnPhase::Live even when current_phase
    // is Draw, and fixtures/phase transitions set the two at different times).
    // Hidden like FU: imported on SYNC, excluded from S-block equality unless
    // RB_TR2_COMPARE=TP.
    out.push(format!("TP {}", state.current_turn_phase));
    out.push(format!("FA {}", first_attacker_seat_of(state)));
    // GR — game result (Rust GameResult). Fixtures can stage a decided game by
    // assigning game_result/game_ended directly without touching a winner
    // field; C models "ended" as `winner` and needs this line to mirror the
    // terminal-phase guards (advance_phase's LiveVictoryDetermination arm).
    out.push(format!(
        "GR {}",
        match state.game_result {
            rabuka_engine::core::types::GameResult::FirstAttackerWins => "first",
            rabuka_engine::core::types::GameResult::SecondAttackerWins => "second",
            rabuka_engine::core::types::GameResult::Draw => "draw",
            rabuka_engine::core::types::GameResult::Ongoing => "ongoing",
        }
    ));
    // Pending choice (PD/PF) — derive from `state` exactly as
    // TestGame::pending_choice_view does, so the hook needs no TestGame.
    let (pd, pf): (String, Vec<usize>) =
        if let Some(choice) = state.ability_queue.is_waiting_for_choice() {
            let cnt = match choice {
                Choice::SelectCard { count, .. } => *count,
                _ => 0,
            };
            let filt = match choice {
                Choice::SelectCard {
                    filtered_indices: Some(v),
                    ..
                } => v.clone(),
                _ => Vec::new(),
            };
            (format!("{}:{}", super::choices::choice_type(choice), cnt), filt)
        } else if let Some(pc) = state.get_pending_choice_json() {
            let ty = pc["choice_type"].as_str().unwrap_or("Unknown");
            let cnt = pc["count"].as_u64().map_or(0, |c| c as usize);
            let filt = pc["filtered_indices"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64().map(|u| u as usize))
                        .collect()
                })
                .unwrap_or_default();
            (format!("{}:{}", ty, cnt), filt)
        } else {
            ("none".to_string(), Vec::new())
        };
    out.push(format!("PD {}", pd));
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
    if trace_suppressed(tr) {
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
    if trace_suppressed(&game.trace) {
        return;
    }
    let lines = canonical_lines(game);
    if lines != *game.trace.last_fp.borrow() {
        game.trace.emit("SYNC".to_string());
        emit_s_block(&game.trace, &lines);
        game.trace.last_fp.replace(lines);
    }
    // One-line diagnostic breadcrumb (comment, ignored by the C replay parser):
    // records the last active ability's card, ability index and action so
    // `A select` / `A resume` divergences pinpoint the exact ability without
    // manual scrolling. Uses `activating_card` before the action executes
    // (choice_resume takes it on entry, so it is still populated here).
    let (card_no, card_id, ab_idx) = match game.state.activating_card {
        Some(cid) => {
            let no = game.db.get_card(cid).map(|c| c.card_no.to_string()).unwrap_or_else(|| "-".to_string());
            (no, cid.to_string(), game.state
                .activating_ability_index
                .map(|i| i.to_string())
                .unwrap_or_else(|| "-".to_string()))
        }
        None => ("-".to_string(), "-".to_string(), "-".to_string()),
    };
    game.trace.emit(format!(
        "# ABIL card={} id={} ab={} action={}",
        card_no, card_id, ab_idx, label
    ));
    game.trace.emit(label);
    game.trace.since_action.set(true);
}

/// Record whether Rust's engine action returned `Ok(())` or `Err(_)`.
pub fn emit_result(game: &TestGame, ok: bool) {
    if trace_suppressed(&game.trace) {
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
    if trace_suppressed(tr) {
        return;
    }
    let n = tr.check_n.get() + 1;
    tr.check_n.set(n);
    tr.emit(format!("X {}", spec));
    let verdict = if actual == expected { "pass" } else { "FAIL" };
    tr.emit(format!("CHECK {} {} {} {}", n, verdict, actual, expected));
}

/// Trace-v2 hook for direct `GameState` recompute calls.
///
/// Installed on the thread by `Trace::new` when `RABUKA_TRACE_DIR` is set.
/// ~800 Rust unit tests poke `game.state` and call `recalculate_constants()` or
/// `evaluate_success_zone_constant_abilities()` directly with no `A` op, so
/// their traces previously had zero verified engine transitions (`SETUP_ONLY`).
/// On enter we emit a `SYNC` pre-snapshot (if dirty) plus `R recalc` or
/// `R recalc_sz`; on exit we emit the post-recompute `S` block. The C replayer
/// executes the matching C recompute on the imported state and verifies its
/// canonical dump against Rust's post block — turning those tests into real
/// C-vs-Rust engine checks. The two ops MUST stay distinct: the success-zone
/// variant clears `mods.need_heart_modifiers` (as_long_as semantics), whereas
/// `recalculate_constants` does not.
///
/// Suppressed when a traced `A` action is in flight (`since_action`): those
/// recomputes are part of action resolution and already covered by the action's
/// post `S` block. Nested recomputes are collapsed by `recalc_depth`.
pub fn recompute_hook(state: &GameState, phase: &'static str) {
    let op = match phase {
        "recalc_enter" => "R recalc",
        "recalc_sz_enter" => "R recalc_sz",
        "recalc_exit" | "recalc_sz_exit" => "",
        _ => return,
    };
    let tr = match active_trace() {
        Some(t) => t,
        None => return,
    };
    if trace_suppressed(&tr) {
        return;
    }
    if !op.is_empty() {
        // Suppress recomputes that are part of an in-flight traced `A` action:
        // those are already covered by the action's post `S` block.
        if tr.since_action.get() {
            return;
        }
        if tr.recalc_depth.get() > 0 {
            tr.recalc_depth.set(tr.recalc_depth.get() + 1);
            return;
        }
        tr.recalc_depth.set(1);
        let lines = canonical_lines_of(&state.card_database, state);
        if lines != *tr.last_fp.borrow() {
            tr.emit("SYNC".to_string());
            emit_s_block(&tr, &lines);
            tr.last_fp.replace(lines);
        }
        tr.emit(op.to_string());
        tr.since_action.set(true);
    } else {
        let d = tr.recalc_depth.get();
        if d == 0 {
            return;
        }
        if d > 1 {
            tr.recalc_depth.set(d - 1);
            return;
        }
        tr.recalc_depth.set(0);
        let lines = canonical_lines_of(&state.card_database, state);
        emit_s_block(&tr, &lines);
        tr.last_fp.replace(lines);
        tr.since_action.set(false);
    }
}

/// Trace-v3 ability-coverage hook: emit a comment line whenever
/// `process_current_ability` actually starts resolving an ability. Comments
/// are ignored by the C replay parser; `tools/ability_coverage.py` consumes
/// them to build the full-ability coverage manifest.
pub fn resolve_hook(card_no: &str, card_id: Option<i16>, ability_index: usize, trigger: &'static str) {
    let tr = match active_trace() {
        Some(t) => t,
        None => return,
    };
    if !tr.live()
        || tr.quiet.get()
        || rabuka_engine::core::runtime_flags::is_search_quiet()
    {
        return;
    }
    let id = match card_id {
        Some(v) => v.to_string(),
        None => "-".to_string(),
    };
    tr.emit(format!(
        "# RESOLVE card={} id={} ab={} trigger={}",
        card_no, id, ability_index, trigger
    ));
}

/// Direct fixture-op hook enter: emit a `SYNC` pre-state if the fixture poked
/// state since the last snapshot, then `A <op>`. Suppressed while a traced
/// `TestGame` action is already in flight (those wrappers emit their own op).
pub fn direct_op_enter(state: &GameState, op: &str) {
    let tr = match active_trace() {
        Some(t) => t,
        None => return,
    };
    if trace_suppressed(&tr) {
        return;
    }
    if tr.direct_op_depth.get() > 0 {
        tr.direct_op_depth.set(tr.direct_op_depth.get() + 1);
        return;
    }
    if tr.since_action.get() {
        return;
    }
    if rabuka_engine::core::runtime_flags::in_engine_action() {
        return;
    }
    if op.starts_with("process_pending") {
        if !tr.direct_trigger_armed.get() {
            return;
        }
        tr.direct_trigger_armed.set(false);
    } else if op.starts_with("trigger_auto") || op.starts_with("scan_") {
        tr.direct_trigger_armed.set(true);
    }
    let lines = canonical_lines_of(&state.card_database, state);
    if lines != *tr.last_fp.borrow() {
        tr.emit("SYNC".to_string());
        emit_s_block(&tr, &lines);
        tr.last_fp.replace(lines);
    }
    tr.emit(format!("A {}", op));
    tr.direct_op_depth.set(1);
    tr.since_action.set(true);
}

/// Direct fixture-op hook leave: emit the post-state `S` block.
pub fn direct_op_leave(state: &GameState) {
    let tr = match active_trace() {
        Some(t) => t,
        None => return,
    };
    let d = tr.direct_op_depth.get();
    if d == 0 {
        return;
    }
    if d > 1 {
        tr.direct_op_depth.set(d - 1);
        return;
    }
    tr.direct_op_depth.set(0);
    let lines = canonical_lines_of(&state.card_database, state);
    emit_s_block(&tr, &lines);
    tr.last_fp.replace(lines);
    tr.since_action.set(false);
}

/// Install the trace hooks on this thread (called from `Trace::new` when
/// tracing is live). Cleared by `clear_recompute_hook` in `TestGame::drop`.
pub fn install_recompute_hook() {
    rabuka_engine::core::runtime_flags::TRACE_RECOMPUTE_HOOK
        .with(|h| *h.borrow_mut() = Some(recompute_hook));
    rabuka_engine::core::runtime_flags::TRACE_RESOLVE_HOOK
        .with(|h| *h.borrow_mut() = Some(resolve_hook));
    rabuka_engine::core::runtime_flags::TRACE_DIRECT_ENTER_HOOK
        .with(|h| *h.borrow_mut() = Some(direct_op_enter));
    rabuka_engine::core::runtime_flags::TRACE_DIRECT_LEAVE_HOOK
        .with(|h| *h.borrow_mut() = Some(direct_op_leave));
}

pub fn clear_recompute_hook(trace: &Rc<Trace>) {
    let empty = ACTIVE_TRACE.with(|stack| {
        let mut stack = stack.borrow_mut();
        if let Some(pos) = stack.iter().position(|active| Rc::ptr_eq(active, trace)) {
            stack.remove(pos);
        }
        stack.is_empty()
    });
    if !empty {
        return;
    }
    rabuka_engine::core::runtime_flags::TRACE_RECOMPUTE_HOOK
        .with(|h| *h.borrow_mut() = None);
    rabuka_engine::core::runtime_flags::TRACE_RESOLVE_HOOK
        .with(|h| *h.borrow_mut() = None);
    rabuka_engine::core::runtime_flags::TRACE_DIRECT_ENTER_HOOK
        .with(|h| *h.borrow_mut() = None);
    rabuka_engine::core::runtime_flags::TRACE_DIRECT_LEAVE_HOOK
        .with(|h| *h.borrow_mut() = None);
}
