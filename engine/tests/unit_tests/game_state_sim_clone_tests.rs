//! `GameState::sim_clone` / `bound_sim_bookkeeping` — the one definition of
//! "a position to simulate on".
//!
//! Before this existed, six places under `bot/` each cloned a `GameState` and
//! then dropped the same four bookkeeping fields by hand: `fn compact_clone`
//! three times under the same name (`solver/{main_dag,choice_eval,live_solver}`),
//! inlined again in `solver/pimc::determinize_fair`, `neural_search::compact_sim`,
//! and `v7_ismcts::compact` — which drained the logs to 96 lines instead of
//! clearing them. Two of the six had already drifted apart.
//!
//! These tests pin the contract so the copies cannot come back:
//!
//! * the board survives a `sim_clone`;
//! * the per-game record does not;
//! * `action_history` is deliberately NOT dropped — `PublicObservation::history`
//!   reads it, which is exactly what `neural_search`'s deleted helper documented
//!   in its own doc comment. Dropping it here would silently blank the
//!   observation's history features rather than fail anything.

use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_state::{GameState, HistoryEvent, LogEntry, Phase};
use rabuka_engine::player::Player;

fn populated_state() -> GameState {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));

    // Board facts that a simulation MUST keep.
    gs.turn_number = 3;
    gs.current_phase = Phase::Main;

    // The per-game record a simulation must NOT keep.
    gs.rule_log.push("rule line".into());
    gs.structured_log.push(LogEntry {
        text: "structured line".into(),
        turn: 3,
        player_label: "P1".into(),
        source_card_id: None,
        source_card_name: None,
        category: "test".into(),
        metadata: None,
    });
    gs.debug_trace.push("[T3] debug note".into());
    gs.game_state_history.push(0xDEAD_BEEF);

    // Deliberately kept: the observation reads it.
    gs.push_action_history(HistoryEvent {
        turn: 3,
        seat: 0,
        action_type: 1,
        card: -1,
    });

    gs
}

#[test]
fn sim_clone_drops_the_per_game_record_and_keeps_the_board() {
    let gs = populated_state();
    let sim = gs.sim_clone();

    assert!(sim.rule_log.is_empty(), "rule_log must be dropped");
    assert!(
        sim.structured_log.is_empty(),
        "structured_log must be dropped"
    );
    assert!(sim.debug_trace.is_empty(), "debug_trace must be dropped");
    assert!(
        sim.game_state_history.is_empty(),
        "game_state_history must be dropped — a cloned history makes the \
         simulation believe the position has already repeated"
    );

    assert_eq!(sim.turn_number, 3, "turn_number is board state");
    assert_eq!(sim.current_phase, Phase::Main, "phase is board state");
    assert_eq!(sim.player1.name, "Player 1");
    assert_eq!(sim.player2.name, "Player 2");

    assert_eq!(
        sim.action_history.len(),
        1,
        "action_history is NOT bookkeeping: PublicObservation::history reads it"
    );
    assert_eq!(sim.action_history[0].turn, 3);

    // The source state must be untouched: sim_clone clones, it does not drain.
    assert_eq!(gs.rule_log.len(), 1);
    assert_eq!(gs.structured_log.len(), 1);
    assert_eq!(gs.debug_trace.len(), 1);
    assert_eq!(gs.game_state_history.len(), 1);
}

#[test]
fn bound_sim_bookkeeping_matches_sim_clone_and_is_idempotent() {
    let gs = populated_state();
    let cloned = gs.sim_clone();

    let mut in_place = gs.clone();
    in_place.bound_sim_bookkeeping();

    assert_eq!(in_place.rule_log.len(), cloned.rule_log.len());
    assert_eq!(in_place.structured_log.len(), cloned.structured_log.len());
    assert_eq!(in_place.debug_trace.len(), cloned.debug_trace.len());
    assert_eq!(
        in_place.game_state_history.len(),
        cloned.game_state_history.len()
    );
    assert_eq!(
        in_place.action_history.len(),
        cloned.action_history.len(),
        "the in-place form must preserve action_history too"
    );

    // Bounding an already-bounded state changes nothing.
    in_place.bound_sim_bookkeeping();
    assert!(in_place.rule_log.is_empty());
    assert!(in_place.game_state_history.is_empty());
    assert_eq!(in_place.action_history.len(), 1);
    assert_eq!(in_place.turn_number, 3);
}
