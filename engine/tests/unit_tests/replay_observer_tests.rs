//! Unit tests for `replay::observe` — the snapshot the replay/telemetry layer
//! publishes after every action. It is a pure function over `GameState`, so it
//! can be pinned directly without a UI or a live match.
use crate::helpers::*;
use rabuka_engine::replay::observe;

#[test]
fn observe_publishes_both_players_and_the_core_clock_fields() {
    let game = TestGame::new(load_real_database());
    let v = observe(&game.state).expect("observe must serialize a fresh state");

    assert_eq!(
        v["players"].as_array().map(|a| a.len()),
        Some(2),
        "both seats must be present"
    );
    for key in [
        "phase",
        "turn_phase",
        "turn",
        "result",
        "ended",
        "rng",
        "queue",
        "snapshots",
        "resolution_zone",
        "usage",
        "batch_movements",
        "turn_movements",
        "turn_area_movements",
        "depth_first_cutoff",
        "rps",
        "observations",
    ] {
        assert!(v.get(key).is_some(), "observe must publish `{key}`");
    }
    assert_eq!(v["turn"].as_u64(), Some(game.state.turn_number as u64));
    assert_eq!(v["ended"].as_bool(), Some(game.state.game_ended));
}

#[test]
fn observe_sorts_turn_limited_usage_by_ability_id() {
    let mut game = TestGame::new(load_real_database());
    // Key is (card_id, queue_index, ability_index); observe sorts the keys.
    game.state.turn_limited_abilities_used.insert((9, 0, 0), 1);
    game.state.turn_limited_abilities_used.insert((2, 0, 0), 3);
    game.state.turn_limited_abilities_used.insert((5, 0, 0), 2);

    let v = observe(&game.state).expect("observe must serialize");
    let usage = v["usage"].as_array().expect("usage must be an array");
    let ids: Vec<i64> = usage
        .iter()
        .map(|pair| pair[0][0].as_i64().expect("usage key must start with the card id"))
        .collect();
    assert_eq!(ids, vec![2, 5, 9], "usage must be sorted by ability id");
}

#[test]
fn observe_reflects_a_terminal_game_state() {
    let mut game = TestGame::new(load_real_database());
    game.state.game_ended = true;
    let v = observe(&game.state).expect("observe must serialize an ended state");
    assert_eq!(v["ended"].as_bool(), Some(true));
    assert!(
        v["result"].is_string() || v["result"].is_object(),
        "the game result must be serialized, got {:?}",
        v["result"]
    );
}
