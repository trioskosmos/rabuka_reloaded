//! PL!N-pb1-009-P＋ 天王寺璃奈 ab#0 (ライブ開始時): if THIS TURN a member card
//! WITHOUT a blade heart was put from your live card zone to the waitroom,
//! draw 1 and gain heart03/heart05/heart06 until live end.
//!
//! The condition is a zone-change over `turn_movements`, so the test records a
//! real movement event (source `live_card_zone`, destination `discard`) rather
//! than staging the board the condition would have produced.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const REINA: &str = "PL!N-pb1-009-P＋";
const FILLER: &str = "PL!-sd1-010-SD";
/// Member with NO blade heart.
const NO_BLADE_MEMBER: &str = "PL!-PR-001-PR";
/// Member that DOES print a blade heart (b_heart06).
const BLADE_HEART_MEMBER: &str = "PL!N-bp4-009-R";

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(REINA);
    game.assert_card_identity(me, REINA);
    game.state.player1.stage.stage = [-1, me, -1];
    let f = game.new_id(FILLER);
    fill_decks(&mut game, f);
    (game, me)
}

#[test]
fn moved_no_blade_member_from_live_zone_draws_and_gains_three_hearts() {
    let (mut game, me) = setup();
    let moved = game.id(NO_BLADE_MEMBER);
    game.assert_card_identity(moved, NO_BLADE_MEMBER);
    assert!(
        game.db.get_card(moved).unwrap().blade_heart.is_none(),
        "precondition: the moved member prints no blade heart"
    );
    // A real live-zone eviction leaves the card IN the waitroom; the engine
    // checks that the destination zone actually holds it at resolution time.
    game.state.player1.waitroom.cards.push(moved);
    game.state
        .push_movement_event(moved, "live_card_zone", "discard", None, "p1", true);
    let hand_before = game.state.player1.hand.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "「カードを1枚引き」"
    );
    for (color, label) in [
        (HeartColor::Heart03, "heart03"),
        (HeartColor::Heart05, "heart05"),
        (HeartColor::Heart06, "heart06"),
    ] {
        assert_eq!(
            game.state.mods.get_heart_modifier(me, color),
            1,
            "{label}を1つ得る"
        );
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart01),
        0,
        "no other colour is granted"
    );
}

#[test]
fn no_movement_draws_nothing_and_gains_nothing() {
    let (mut game, me) = setup();
    let hand_before = game.state.player1.hand.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(game.state.player1.hand.cards.len(), hand_before);
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart03),
        0
    );
}

#[test]
fn blade_heart_member_movement_does_not_open_the_gate() {
    let (mut game, me) = setup();
    let moved = game.id(BLADE_HEART_MEMBER);
    game.assert_card_identity(moved, BLADE_HEART_MEMBER);
    assert!(
        game.db.get_card(moved).unwrap().blade_heart.is_some(),
        "precondition: the moved member DOES print a blade heart"
    );
    // Same zone-consistent setup as the positive, so the ONLY difference is
    // the blade heart the filter rejects.
    game.state.player1.waitroom.cards.push(moved);
    game.state
        .push_movement_event(moved, "live_card_zone", "discard", None, "p1", true);
    let hand_before = game.state.player1.hand.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "「ブレードハートを持たないメンバーカード」 — a blade-heart member does not qualify"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart03),
        0
    );
}
