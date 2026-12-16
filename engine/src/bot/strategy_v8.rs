//! Strategy bot v8 — improvement-ladder rung 1: the proven split.
//!
//! ## What this bot is (2026-10-14 cleanup)
//!
//! The `v8` name used to belong to a full architectural rewrite (its own
//! two-ply Main phase, its own forward-walk mulligan) that measured WORSE
//! than v7 — 43.7% head-to-head — and `v10`–`v17` were ablation arms on it
//! that measured null. All of that is gone (see `docs/EXPERIMENT_ARCHIVE.md`
//! for the record). What survived the cleanup is the single best split the
//! project ever measured, which was briefly called `v9`:
//!
//! - **Main phase** — v7's Main (`strategy_v7::choose_action`), the strongest
//!   Main phase on record. The crossover that produced this rung measured
//!   v8's Main at 43.7% against v7's at 53.9%; the deficit was entirely in
//!   the Main phase, so the Main phase is v7's.
//! - **Live set** — the outcome-model argmax (`v8_live::choose_live_set_v8`),
//!   worth ~3 points over v7's live set in the same crossover, and the
//!   component every subsequent improvement was built against.
//! - **Mulligan** — v7's (v4) mulligan. v8's forward-walk mulligan measured
//!   -3.4 points against v8 and -5.8 against this rung, so it is gone.
//!
//! The late-game band-crossing gate from the 2026-10-12 session is part of
//! `v8_live` and ships here (measured +0.77 net per game over 39,000 paired
//! games, McNemar p = 0.0000305).
//!
//! Measured: **v8 beats v7 ~56%** (234+214 of 800, both seats, seed 11,
//! `5CP3Z idou`). The next rung, `v9`, replaces the Main phase with an
//! ISMCTS search and has to beat THIS number to ship.
//!
//! Fairness: reads own hand / deck / stage / energy / waitroom plus the
//! opponent's PUBLIC zones (stage, success count, live-zone size). Never the
//! opponent's hand, deck, energy deck or set contents. Own-deck composition
//! (blade-heart density, live count) is fair information per
//! docs/BOT_STRATEGY.md §9.
//!
//! ## Experiment switches
//!
//! - `V8_LIVE_V7` - give the live set to v7, keeping everything else. The
//!   reciprocal crossover arm: the split above was measured this way, and
//!   the switch keeps that measurement reproducible from one binary.
//! - `V8_DEBUG` - decision table on stderr (UNTRACED runs only; logging
//!   perturbs allocation layout and changes outcomes, BOT_STRATEGY.md §8.4).

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::GameState;

// ── The bot ─────────────────────────────────────────────────────────────

/// Main-phase (and any other action-phase) decision: v7's Main phase, the
/// strongest one-ply-with-search policy on record.
pub fn choose_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    crate::bot::strategy_v7::choose_action(gs, actions, me)
}

/// Live-card-set decision: the outcome-model argmax. `V8_LIVE_V7` swaps in
/// v7's live set so the crossover that built this rung stays reproducible.
pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if std::env::var_os("V8_LIVE_V7").is_some() {
        return crate::bot::strategy_v7::choose_live_set(gs, actions, db);
    }
    super::v8_live::choose_live_set_v8(gs, actions, db)
}

/// Mulligan: v7's (v4's) curve rule. The forward-walk mulligan that used to
/// live here lost -3.4 against v8 and -5.8 against this rung.
pub fn choose_mulligan(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    crate::bot::strategy_v7::choose_mulligan(gs, actions, db)
}

// ── Tooling (offline calibration / replay; never the played path) ───────

/// Per-action Main-phase score labels, for the replay scorer.
/// B2: delegates to v7's scorer (v8's Main is v7's Main); the archived
/// v8_main two-ply scorer is deleted.
pub fn score_actions_v8(gs: &GameState, actions: &[Action], me: u8) -> Vec<(f64, String)> {
    super::v7_main::score_actions(gs, actions, me)
}

pub use super::v8_live::LivePrediction;

/// The live-set decision's own numbers, for offline calibration against
/// engine outcomes. Recomputes the argmax from the same inputs and reads no
/// hidden state, so calling it cannot change a game.
pub fn predict_live_set_v8(gs: &GameState, db: &CardDatabase) -> Option<LivePrediction> {
    super::v8_live::predict_live_set(gs, db)
}
