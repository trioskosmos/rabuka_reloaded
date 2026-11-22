//! `settle_single_player_state` must terminate for a decided game.
//!
//! The `LiveVictoryDetermination` arm of `advance_phase` returns immediately once
//! the result is decided. That is deliberate — the UI keeps showing "Live
//! Result" — and it makes the phase a *stable terminal state* rather than a
//! phase with work left to do. The settle loop did not know that: it only
//! checked for a pending choice and for "is this an automatic phase", so it
//! re-entered the same arm until the 500-iteration guard tripped and logged an
//! ERROR. Measured 4 times in one full-suite run (`characterization` seed
//! replays and `game_link_tests::loopback_full_match_stays_in_lockstep`).
//!
//! The contract these tests pin:
//!
//! - settling a decided game reports **settled** and changes nothing (no extra
//!   turn is consumed, the result is not overwritten);
//! - settling a live game still advances normally to a phase that needs input,
//!   so the fix cannot have been bought by stopping early in general.

use crate::helpers::*;
use rabuka_engine::game_setup::{is_automatic_phase, settle_single_player_state};
use rabuka_engine::game_state::{GameResult, Phase, TurnPhase};

/// Stage a decided game sitting in `LiveVictoryDetermination`.
///
/// `current_turn_phase` must move to `Live` at the same time: `phase_invariant`
/// ties the live phases to it, and `advance_phase` debug-asserts that invariant
/// on entry. Staging the phase alone panics before the loop is even reached.
fn stage_decided_live(game: &mut TestGame, result: GameResult, ended: bool) {
    game.state.current_turn_phase = TurnPhase::Live;
    game.state.current_phase = Phase::LiveVictoryDetermination;
    game.state.game_result = result;
    game.state.game_ended = ended;
}

/// A game decided while sitting in `LiveVictoryDetermination` — the exact shape
/// the guard used to trip on.
#[test]
fn a_decided_game_in_live_victory_determination_settles_without_spinning() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    stage_decided_live(&mut game, GameResult::FirstAttackerWins, true);

    let turn_before = game.state.turn_number;
    let settled = settle_single_player_state(&mut game.state);

    assert!(
        settled,
        "a decided game is already settled — the loop must not report a stall \
         (it used to burn 500 no-op advances and log an ERROR here)"
    );
    assert_eq!(
        game.state.current_phase,
        Phase::LiveVictoryDetermination,
        "the decided result screen keeps the live-result phase; settling must not \
         move it"
    );
    assert_eq!(
        game.state.turn_number, turn_before,
        "settling a finished game must not roll the turn over"
    );
    assert_eq!(
        game.state.game_result,
        GameResult::FirstAttackerWins,
        "and it must not overwrite the recorded result"
    );
}

/// The other half of the codebase's own "ended" predicate: a result recorded
/// without `game_ended`. `reject_if_ended` treats these as equivalent, and the
/// victory arm returns on either, so the settle loop must stop on either too.
#[test]
fn a_result_without_the_ended_flag_also_settles() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    stage_decided_live(&mut game, GameResult::Draw, false);

    let settled = settle_single_player_state(&mut game.state);

    assert!(
        settled,
        "a non-ongoing result is enough to make the phase terminal, even when the \
         game_ended flag was never raised"
    );
    assert_eq!(
        game.state.game_result,
        GameResult::Draw,
        "the draw must survive settling"
    );
}

/// The fix must not have been bought by stopping early in the general case: a
/// live game still walks its automatic phases and stops where a human acts.
#[test]
fn a_live_game_still_settles_to_a_phase_that_needs_input() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    game.state.current_turn_phase = TurnPhase::FirstAttackerNormal;
    game.state.current_phase = Phase::Active;
    game.state.game_result = GameResult::Ongoing;
    game.state.game_ended = false;

    let settled = settle_single_player_state(&mut game.state);

    assert!(settled, "a live game settles, it does not stall");
    assert!(
        !is_automatic_phase(&game.state) || game.state.has_pending_choice(),
        "settling must stop at a phase that needs input (or a pending choice), \
         got {:?} with pending_choice={}",
        game.state.current_phase,
        game.state.has_pending_choice()
    );
    assert_eq!(
        game.state.game_result,
        GameResult::Ongoing,
        "settling a live game must not decide it"
    );
}
