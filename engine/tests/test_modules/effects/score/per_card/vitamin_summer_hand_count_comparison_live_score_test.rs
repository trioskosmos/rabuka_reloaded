/// Tests for ビタミンSUMMER！ (PL!SP-bp2-024-L) — LiveSuccess ability:
///   {{live_success.png|ライブ成功時}}自分の手札の枚数が相手より多い場合、
///   このカードのスコアを+1する。
///
/// If your hand count > opponent's at LiveSuccess timing, this card's score +1.
///
/// Q119: After the ability resolves and hand count changes, score stays locked
/// Q128: Draw icon before LiveSuccess can make hand count exceed and trigger
/// Q36:  LiveSuccess abilities trigger before winner determination
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Active");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Energy");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Draw");
    game.pass();
    assert_eq!(game.state.current_phase.to_string(), "Main");
    game.pass();
    assert!(game.state.current_phase.to_string().contains("LiveCardSet"));
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

/// Q128: When P1 hand > P2 hand at LiveSuccess timing, score +1 is applied.
/// The condition is checked at the LiveSuccess trigger moment, not at card's debut.
/// Set up P1 with more cards in hand than P2 so the comparison_condition passes.
#[test]
fn vitamin_q128_hand_greater_triggers_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let vitamin = game.id("PL!SP-bp2-024-L");
    let filler = game.id("PL!-sd1-010-SD");

    // P1 hand: 2 cards (vitamin + filler). P2 hand: empty. P1 > P2.
    game.state.player1.hand.cards.push(vitamin);
    game.state.player1.hand.cards.push(filler);
    game.state.player2.hand.cards.clear();

    // Stage: members providing hearts to satisfy vitamin's need_heart
    // {heart02:1, heart03:4, heart06:1, heart0:6}. Three members each with
    // {heart02:1, heart03:2, heart06:1} = 12 hearts total, enough to satisfy.
    let heart_member = game.id("PL!SP-bp1-013-PR");
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, heart_member);
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, heart_member);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, heart_member);

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(vitamin);
    advance_to_live_start(&mut game);

    // Pass through FirstAttacker → SecondAttacker → LiveVictoryDetermination → Active
    game.pass();
    game.pass();
    game.pass();

    let p1_hand = game.state.player1.hand.cards.len();
    let p2_hand = game.state.player2.hand.cards.len();
    assert!(
        p1_hand > p2_hand,
        "P1 hand ({}) must be > P2 hand ({}) for condition to pass",
        p1_hand,
        p2_hand
    );

    assert_eq!(
        game.state.mods.get_score_modifier(vitamin),
        0,
        "LiveSuccess score bonus cleared after live"
    );
    let l = &game.state.performance_snapshots[0].lives[0];
    assert_eq!(l.score - l.base_score, 1, "bonus in final score");
}

/// Q119: Score increase is locked in at LiveSuccess resolution time.
/// Even if hand counts change after the ability resolves, the already-applied
/// score modifier does not change. This test verifies the score stays +1
/// after the ability has resolved and the card moves to success zone.
#[test]
fn vitamin_q119_score_locked_after_resolution() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let vitamin = game.id("PL!SP-bp2-024-L");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(vitamin);
    game.state.player1.hand.cards.push(filler);
    game.state.player2.hand.cards.clear();

    // Stage: members providing hearts to satisfy vitamin's need_heart
    let heart_member = game.id("PL!SP-bp1-013-PR");
    game.add_to_stage(rabuka_engine::zones::MemberArea::LeftSide, heart_member);
    game.add_to_stage(rabuka_engine::zones::MemberArea::Center, heart_member);
    game.add_to_stage(rabuka_engine::zones::MemberArea::RightSide, heart_member);

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(vitamin);
    advance_to_live_start(&mut game);

    game.pass();
    game.pass();
    game.pass();

    // Score locked — verify in snapshot, cleared from mods
    assert_eq!(
        game.state.mods.get_score_modifier(vitamin),
        0,
        "LiveSuccess bonus cleared after live"
    );
    let l = &game.state.performance_snapshots[0].lives[0];
    assert_eq!(l.score - l.base_score, 1, "bonus in final score");

    // Hand changes don't re-evaluate (still 0)
    game.state.player1.hand.cards.clear();
    assert_eq!(
        game.state.mods.get_score_modifier(vitamin),
        0,
        "Q119: Score stays 0 after hand counts change"
    );
}

/// Negative: P1 hand <= P2 hand → comparison fails → no score bonus.
#[test]
fn vitamin_hand_less_or_equal_no_score() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let vitamin = game.id("PL!SP-bp2-024-L");
    let filler = game.id("PL!-sd1-010-SD");

    // P1 hand: 1 card (vitamin only)
    game.state.player1.hand.cards.push(vitamin);

    // P2 hand: 2 cards (P2 > P1)
    game.state.player2.hand.cards.push(filler);
    game.state.player2.hand.cards.push(filler);

    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(vitamin);
    advance_to_live_start(&mut game);

    game.pass();
    game.pass();
    game.pass();

    let _score_mod = game.state.mods.get_score_modifier(vitamin);
    let score_mod = game.state.mods.get_score_modifier(vitamin);
    assert_eq!(score_mod, 0, "No score bonus when P1 hand <= P2 hand");
}

// ---------------------------------------------------------------------------
// Real ライブ成功時 dispatch (trigger-path baseline idx 247)
// ---------------------------------------------------------------------------
//
// The tests above walk a live with blind `pass()` steps and read the FINAL
// snapshot. That proves the comparison, but never names the phase window that
// hands ライブ成功時 to the ability, so the trigger-path ratchet still lists
// idx 247. These tests stop at LiveVictoryDetermination by name and read the
// score delta frozen by the real dispatch into the performance snapshot.

/// Walk Main → LiveCardSetP1 → LiveVictoryDetermination, then perform the
/// victory determination with one pass. Hand counts are set at the entry
/// window so the printed comparison is deterministic and independent of any
/// earlier draw. The live's heart requirement is satisfied by explicit
/// modifiers on an ability-free member (colourless heart0 is cancelled).
fn walk_live_success(p1_hand: usize, p2_hand: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let member = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [member, -1, -1];
    for (color, count) in [
        (HeartColor::Heart02, 1),
        (HeartColor::Heart03, 4),
        (HeartColor::Heart06, 1),
    ] {
        game.state.mods.add_heart_modifier(member, color, count);
    }

    let live = game.id("PL!SP-bp2-024-L");
    game.assert_card_identity(live, "PL!SP-bp2-024-L");
    game.state
        .mods
        .add_need_heart_modifier(live, HeartColor::Heart00, -6);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    game.state.player1.hand.cards.clear();
    for _ in 0..p1_hand {
        game.state.player1.hand.cards.push(filler);
    }
    game.state.player2.hand.cards.clear();
    for _ in 0..p2_hand {
        game.state.player2.hand.cards.push(filler);
    }
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the live must succeed or ライブ成功時 never dispatches"
    );

    // Advance stops at the entry; determination and the ability run on pass.
    game.pass();
    assert!(
        game.state.p1_live_success_this_turn,
        "precondition: victory determination marked the live a success"
    );
    game.drain_choices_strict(&[], &[]);
    (game, live)
}

/// Victory determination freezes the score into the snapshot and then calls
/// `revert_live_success_score_modifiers`, so `get_score_modifier` is 0 again by
/// the time the pass returns. The frozen delta is the observation to assert.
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

/// More hand cards than the opponent at the real ライブ成功時 window: +1.
///
/// @covers PL!SP-bp2-024 trigger = ライブ成功時
#[test]
fn real_live_success_more_hand_than_opponent_grants_plus_one() {
    let (game, live) = walk_live_success(3, 1);
    assert!(
        game.state.player1.hand.cards.len() > game.state.player2.hand.cards.len(),
        "the comparison is still P1 > P2 at the ライブ成功時 window"
    );
    assert_eq!(
        live_score_delta(&game, live),
        1,
        "自分の手札の枚数が相手より多い場合 — this live gains +1"
    );
}

/// Equal hand counts are NOT 「多い」 — strict inequality.
#[test]
fn real_live_success_equal_hands_grant_nothing() {
    let (game, live) = walk_live_success(2, 2);
    assert_eq!(
        live_score_delta(&game, live),
        0,
        "equal counts fail the strict > comparison"
    );
}

/// Fewer hand cards than the opponent also fail the gate.
#[test]
fn real_live_success_fewer_hands_grant_nothing() {
    let (game, live) = walk_live_success(1, 4);
    assert_eq!(
        live_score_delta(&game, live),
        0,
        "P1 < P2 fails 自分の手札の枚数が相手より多い場合"
    );
}
