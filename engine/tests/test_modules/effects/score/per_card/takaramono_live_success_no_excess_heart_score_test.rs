/// Tests for タカラモノズ (PL!-bp3-025-L) — LiveSuccess ability:
///
/// {{live_success.png|ライブ成功時}}このターン、自分が余剰ハートを持たない場合、
/// このカードのスコアを＋１する。
///
/// Q142: Definition of surplus heart (data-level, not engine behavior)
/// Q36:  LiveSuccess timing definition.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_success(game: &mut TestGame) {
    game.pass();
    game.pass();
    game.pass();
    game.pass();
    game.pass();
}

/// When self_no_excess_heart_this_turn is set, the condition passes
/// and score +1 is applied.
#[test]
fn takaramono_no_excess_heart_score_plus_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let takaramono = game.id("PL!-bp3-025-L");
    let filler = game.id("PL!-sd1-010-SD");
    let member = game.id("PL!-sd1-001-SD"); // heart01:1,03:2,06:1

    // 3 members on stage to satisfy heart requirements (2× heart01, 2× heart06)
    let member_copy2 = game.new_id("PL!-sd1-001-SD");
    let member_copy3 = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage = [member, member_copy2, member_copy3];
    game.state.player1.hand.cards.push(takaramono);

    // Seed decks
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Set the self_no_excess_heart flag AFTER phase advancement (it gets reset
    // at turn start). This simulates no surplus heart during this live.
    advance_to_live_card_set_p1(&mut game);
    game.state.self_no_excess_heart_this_turn = true;
    game.set_live_card(takaramono);
    advance_to_live_success(&mut game);

    assert_eq!(
        game.state.mods.get_score_modifier(takaramono),
        0,
        "LiveSuccess score bonus cleared after live"
    );
    let l = &game.state.performance_snapshots[0].lives[0];
    assert_eq!(l.score - l.base_score, 1, "bonus in final score");
}

/// When self has excess heart (flag not set), condition fails.
#[test]
fn takaramono_excess_heart_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let takaramono = game.id("PL!-bp3-025-L");
    let filler = game.id("PL!-sd1-010-SD");
    let member = game.id("PL!-sd1-001-SD");

    game.state.player1.stage.stage = [member, -1, -1];
    game.state.player1.hand.cards.push(takaramono);

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    // Flag not set — excess heart exists (default is false after reset)
    advance_to_live_card_set_p1(&mut game);
    // Confirm flag is false
    assert!(
        !game.state.self_no_excess_heart_this_turn,
        "Flag should be false after reset"
    );
    game.set_live_card(takaramono);
    advance_to_live_success(&mut game);

    let score_mod = game.state.mods.get_score_modifier(takaramono);
    assert_eq!(score_mod, 0, "Excess heart → no score boost");
}

// ---------------------------------------------------------------------------
// Real ライブ成功時 dispatch (trigger-path baseline idx 279)
// ---------------------------------------------------------------------------
//
// The tests above use blind `pass()` walks. They prove the resolver, but the
// trigger-path ratchet needs a NAMED LiveVictoryDetermination window showing
// that ライブ成功時 hands this ability over from a real victory determination.

/// Walk to the victory-determination entry by name, set the no-surplus flag
/// at that window (the engine recomputes it only after ライブ成功時 resolves),
/// then perform the determination with one pass.
fn walk_live_success(no_excess: bool) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let member = game.id("PL!-sd1-001-SD"); // heart01 1 / heart03 2 / heart06 1
    game.state.player1.stage.stage = [
        member,
        game.new_id("PL!-sd1-001-SD"),
        game.new_id("PL!-sd1-001-SD"),
    ];

    let live = game.id("PL!-bp3-025-L");
    game.assert_card_identity(live, "PL!-bp3-025-L");
    game.state.player1.hand.cards.push(live);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);
    game.state.self_no_excess_heart_this_turn = no_excess;
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the live must succeed or ライブ成功時 never dispatches"
    );

    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: victory determination marked the live a success"
    );
    game.drain_choices_strict(&[], &[]);
    (game, live)
}

/// Victory determination freezes the score into the snapshot and then reverts
/// the transient score modifier, so the snapshot delta is the observation.
fn live_score_delta(game: &TestGame, live: i16) -> i16 {
    let result = game
        .state
        .performance_snapshots
        .iter()
        .flat_map(|s| s.lives.iter())
        .find(|l| l.card_id == live)
        .unwrap_or_else(|| panic!("no snapshot for live {live}"));
    i16::from(result.score) - i16::from(result.base_score)
}

/// No surplus heart at the real ライブ成功時 window: +1 to THIS live.
///
/// @covers PL!-bp3-025 trigger = ライブ成功時
#[test]
fn real_live_success_no_excess_heart_grants_plus_one() {
    let (game, live) = walk_live_success(true);
    assert_eq!(
        live_score_delta(&game, live),
        1,
        "このターン、自分が余剰ハートを持たない場合 — this live gains +1"
    );
}

/// Surplus heart present: the live still succeeds, but the gate is closed.
#[test]
fn real_live_success_with_excess_heart_grants_nothing() {
    let (game, live) = walk_live_success(false);
    assert_eq!(
        live_score_delta(&game, live),
        0,
        "余剰ハートを持つ場合 the +1 gate must stay closed"
    );
}
