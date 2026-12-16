//! Mathematical Solver Bot (`v11` / `solver`) — see `docs/MATH_SOLVER_DESIGN.md`.
//!
//! Components:
//! - `macro_dp`: exact 18-state outer Bellman value table `V(s1, s2, tau)`
//! - `live_solver`: full `LiveStart` engine projection + multi-live synergy
//!   enumeration + `cannot_place` + `LiveSuccess` score + exact hypergeometric DP
//! - `main_dag`: fair 1-turn transposition-deduplicated Main DAG scored by `live_solver`
//! - `choice_eval`: exact check-DP choice evaluator during `Performance` / `LiveStart`
//!
//! Env ablation switches (clean single-variable A/B against `v8`):
//! - `V11_NO_MAIN_DAG=1`   — use `v8`/`v7` Main phase instead of `main_dag`
//! - `V11_NO_MULTI_LIVE=1` — disable 2-live / 3-live synergy enumeration
//! - `V11_NO_LIVE=1`       — fall back to `v8` live set
//! - `V11_NO_LOOKAHEAD=1`  — disable the 2-turn Main lookahead
//! - `V11_NO_MAIN_CHOICE=1`— disable the continuation-aware Main choice evaluator
//! - `V11_PURE_EXACT=1`    — drop `v8`'s residual from the live-set value
//! - `V11_TRACE_LA=1`      — print the 2-turn-lookahead branch table
//! - `V13_BLEND_W=<0..1>`  — `v13` lookahead blend weight instead of `val1 + 0.35*next_v`
//!
//! `v13` (`BotKind::V13`) is `v11` with `NextTurnEval::ExactLive`: the 2-turn
//! lookahead prices the simulated next turn with the exact `live_solver`
//! end-of-Main leaf instead of a board proxy. Measured **worse** than `v11`
//! (50.25% head-to-head over 800 games, 71.25% vs `v8` against `v11`'s 73.00%);
//! kept as a re-runnable ablation. See `docs/MATH_SOLVER_DESIGN.md` §4.5.

pub mod analyze;
pub mod belief;
pub mod choice_eval;
pub mod deck_profile;
pub mod journal;
pub mod live_game;
pub mod live_solver;
pub mod macro_dp;
pub mod main_dag;
pub mod mulligan;
pub mod pair_residual;
pub mod pimc;
pub mod variant;

use crate::card::CardDatabase;
use crate::game_setup::Action;
use crate::game_state::{GameState, Phase};

use super::strategy_v8;

pub fn choose_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_action_with(gs, actions, me, main_dag::NextTurnEval::BoardProxy)
}

/// `v14`: unified zero-`v8_live` solver across Main (`main_dag` + `choice_eval`)
/// and Live (`live_game`), evaluating all end-of-Main leaves with
/// `live_game::evaluate_live_phase_value_v14`.
pub fn choose_action_v14(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let _v14_guard = main_dag::V14LiveGuard::enter();
    choose_action_with(gs, actions, me, main_dag::NextTurnEval::BoardProxy)
}

/// `v15`: `v14` with the 2-turn Main-phase lookahead rerank removed.
///
/// The rerank was priced as `val1 + w * next_v` — a win-probability-scale value
/// plus a raw board score whose LEVEL (~1.5) dwarfs `val1`'s branch spread
/// (~0.1). Subtracting the root's own T+1 rollout leaves the ordering bit-for-bit
/// identical (`w` = 0.35 / 0.7 / 1.5 all reproduce 304-96 on `aqours_cup` with
/// the same 16,920-action log), which proves the level never reordered anything
/// and the term's only contribution is the DIFFERENCE — noise the exact
/// evaluator would rather not have. Measured: +1.00pp `aqours_cup`, +0.75pp
/// `nijigaku_cup`, -0.50pp `5CP3Z idou` vs `v14`, and **-30% wall clock**.
/// `V15_LA_MODE=0` restores `v14`'s rerank exactly.
pub fn choose_action_v15(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let _v15_guard = main_dag::V15LiveGuard::enter();
    choose_action_with(gs, actions, me, main_dag::NextTurnEval::BoardProxy)
}

/// `v16` (ABLATION, measured negative — §4.7): `v15` plus a policy-consistent
/// T+1 continuation value. The next turn is rolled with the same DAG value
/// function as the current decision instead of the greedy stat-ranked playout,
/// so `next_v` is conditional on the root action's board rather than
/// re-optimised away. Uses v15's difference form so the board-score level
/// cannot reorder; only the root-conditional T+1 difference can.
/// −2.75 pp over 1,200 games and ~6× slower. `V15_LA_MODE=2` reproduces `v15`.
pub fn choose_action_v16(gs: &GameState, actions: &[Action], me: u8) -> Action {
    let _v16_guard = main_dag::V16LiveGuard::enter();
    choose_action_with(gs, actions, me, main_dag::NextTurnEval::BoardProxy)
}

/// `v13`: `v11` with the 2-turn lookahead's next-turn value replaced by the
/// exact `live_solver` end-of-Main leaf (real next-turn pass probability and
/// yell-score EV) instead of the scalar board proxy.
pub fn choose_action_exact(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_action_with(gs, actions, me, main_dag::NextTurnEval::ExactLive)
}

fn choose_action_with(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    next_eval: main_dag::NextTurnEval,
) -> Action {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();

    // Use exact check-DP choice evaluation during Performance / LiveVictoryDetermination.
    if matches!(
        gs.current_phase,
        Phase::FirstAttackerPerformance
            | Phase::SecondAttackerPerformance
            | Phase::LiveVictoryDetermination
    ) && choice_eval::is_choice_prompt(gs, actions)
    {
        return choice_eval::choose_choice_action(gs, actions, me);
    }

    // Use continuation-aware end-of-Main evaluator (with 1-ply remaining-energy
    // playout) for top-level Main-phase choices (look-top-N, recover, discard,
    // targets, yes/no). Disable via `V11_NO_MAIN_CHOICE=1` for ablation.
    let no_main_dag = variant::env_once!(bool, std::env::var("V11_NO_MAIN_DAG").as_deref() == Ok("1"));
    let no_main_choice = variant::env_once!(bool, std::env::var("V11_NO_MAIN_CHOICE").as_deref() == Ok("1"));
    if gs.current_phase == Phase::Main
        && choice_eval::is_choice_prompt(gs, actions)
        && !no_main_dag
        && !no_main_choice
    {
        let _t = crate::timer::Timer::start("main::choice");
        return choice_eval::choose_main_choice_action(gs, actions, me);
    }

    // Use 3-pass transposition DAG during Main phase (non-choice).
    if gs.current_phase == Phase::Main
        && !gs.has_pending_choice()
        && !no_main_dag
    {
        let _t = crate::timer::Timer::start("main::dag");
        return match next_eval {
            main_dag::NextTurnEval::BoardProxy => main_dag::choose_main_action(gs, actions, me),
            main_dag::NextTurnEval::ExactLive => {
                main_dag::choose_main_action_exact(gs, actions, me)
            }
        };
    }

    strategy_v8::choose_action(gs, actions, me)
}

pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
    if variant::env_once!(bool, std::env::var("V11_NO_LIVE").as_deref() == Ok("1")) {
        return strategy_v8::choose_live_set(gs, actions, db);
    }
    live_solver::choose_live_set(gs, actions, db)
}

pub fn choose_mulligan(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _quiet = crate::core::runtime_flags::SearchQuietGuard::enter();
    if variant::env_once!(bool, std::env::var("V11_NO_MULL").as_deref() == Ok("1")) {
        return strategy_v8::choose_mulligan(gs, actions, db);
    }
    mulligan::choose_mulligan(gs, actions, db)
}
