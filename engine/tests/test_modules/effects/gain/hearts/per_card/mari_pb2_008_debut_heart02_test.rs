//! 小原鞠莉 `PL!S-pb2-008-PP` ab#0 (登場, idx 597 — PBLS02 QA):
//! if the number of cards in your success live card zone is fewer than
//! the opponent's, OR the number of cards in your hand is fewer than
//! the opponent's, gain heart02 x2 until end of live.
//
//! The hand count is the whole hand (live cards included), and the
//! gain applies to Mari herself only.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const MARI: &str = "PL!S-pb2-008-PP";
const AQ_LIVE: &str = "PL!S-sd1-020-SD";
const MEMBER_FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    mari: i16,
    bystander: i16,
}

/// Stage Mari (center) + a bystander member (left), seed both hands
/// (`own`/`opp` are card numbers to push), seed both success zones,
/// then fire the Debut trigger. Asserts every fixture count before
/// firing and that no choice prompt is left pending afterwards.
fn setup_fire(
    game: &mut TestGame,
    own_hand: &[&str],
    opp_hand: &[&str],
    own_success: usize,
    opp_success: usize,
) -> Staged {
    fill_decks_default(game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);
    let bystander = game.new_id(MEMBER_FILLER);
    game.assert_card_identity(bystander, MEMBER_FILLER);
    game.add_to_stage(MemberArea::Center, mari);
    game.add_to_stage(MemberArea::LeftSide, bystander);

    for no in own_hand {
        game.state.player1.hand.cards.push(game.new_id(no));
    }
    for no in opp_hand {
        game.state.player2.hand.cards.push(game.new_id(no));
    }
    for _ in 0..own_success {
        game.state
            .player1
            .success_live_card_zone
            .cards
            .push(game.new_id(AQ_LIVE));
    }
    for _ in 0..opp_success {
        game.state
            .player2
            .success_live_card_zone
            .cards
            .push(game.new_id(AQ_LIVE));
    }

    assert_eq!(
        game.state.player1.hand.cards.len(),
        own_hand.len(),
        "fixture: own hand size"
    );
    assert_eq!(
        game.state.player2.hand.cards.len(),
        opp_hand.len(),
        "fixture: opponent hand size"
    );
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        own_success,
        "fixture: own success zone size"
    );
    assert_eq!(
        game.state.player2.success_live_card_zone.cards.len(),
        opp_success,
        "fixture: opponent success zone size"
    );

    fire_trigger(game, mari, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);

    Staged { mari, bystander }
}

fn heart02(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart02)
}

#[test]
fn mari_pb2_008_hand_fewer_gains_two_heart02() {
    let mut game = TestGame::new(load_real_database());
    // Success zones equal (0/0); hand 1 < 3 — the hand leg alone fires.
    let s = setup_fire(
        &mut game,
        &[MEMBER_FILLER],
        &[MEMBER_FILLER, MEMBER_FILLER, MEMBER_FILLER],
        0,
        0,
    );

    assert_eq!(heart02(&game, s.mari), 2, "fewer hand cards -> +2 heart02");
    assert_eq!(
        heart02(&game, s.bystander),
        0,
        "gain applies to Mari herself only, not the bystander member"
    );
    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(s.mari, HeartColor::Heart04),
        0,
        "only heart02 is gained (Mari's printed heart04 untouched)"
    );
}

#[test]
fn mari_pb2_008_success_fewer_gains_two_heart02() {
    let mut game = TestGame::new(load_real_database());
    // Hands equal (2/2); success zone 1 < 2 — the success leg alone fires.
    let s = setup_fire(
        &mut game,
        &[MEMBER_FILLER, MEMBER_FILLER],
        &[MEMBER_FILLER, MEMBER_FILLER],
        1,
        2,
    );

    assert_eq!(
        heart02(&game, s.mari),
        2,
        "fewer success live cards -> +2 heart02"
    );
    assert_eq!(heart02(&game, s.bystander), 0, "bystander gains nothing");
}

#[test]
fn mari_pb2_008_hand_counts_live_cards_too() {
    let mut game = TestGame::new(load_real_database());
    // Own hand: 1 live card. Opponent hand: 2 members. Hand counts are
    // 1 < 2 as whole hands (a live-only count would read 1 vs 0).
    let s = setup_fire(&mut game, &[AQ_LIVE], &[MEMBER_FILLER, MEMBER_FILLER], 0, 0);

    assert_eq!(
        heart02(&game, s.mari),
        2,
        "whole-hand count 1 < 2 -> +2 heart02 (live cards count in hand)"
    );
}

#[test]
fn mari_pb2_008_equal_counts_gain_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Success 0/0 and hand 2/2: neither leg is strictly fewer.
    let s = setup_fire(
        &mut game,
        &[MEMBER_FILLER, MEMBER_FILLER],
        &[MEMBER_FILLER, MEMBER_FILLER],
        0,
        0,
    );

    assert_eq!(
        heart02(&game, s.mari),
        0,
        "equal success and equal hand -> no gain (strict fewer on both legs)"
    );
}

#[test]
fn mari_pb2_008_more_hand_cards_gain_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Own hand 3 lives vs opponent 2 members; success equal.
    // Whole-hand count 3 >= 2 -> no gain (a member-only count would
    // read 0 < 2 and wrongly fire).
    let s = setup_fire(
        &mut game,
        &[AQ_LIVE, AQ_LIVE, AQ_LIVE],
        &[MEMBER_FILLER, MEMBER_FILLER],
        0,
        0,
    );

    assert_eq!(
        heart02(&game, s.mari),
        0,
        "hand not fewer (3 lives vs 2 members) -> no gain"
    );
}

#[test]
fn mari_pb2_008_both_legs_true_gains_two_not_four() {
    let mut game = TestGame::new(load_real_database());
    // Hand 1 < 2 AND success 0 < 1: the OR condition is one gain of
    // heart02 x2, not one per satisfied leg.
    let s = setup_fire(&mut game, &[MEMBER_FILLER], &[MEMBER_FILLER, MEMBER_FILLER], 0, 1);

    assert_eq!(
        heart02(&game, s.mari),
        2,
        "both legs fewer -> still exactly +2 heart02 (single OR gain)"
    );
}

#[test]
fn mari_pb2_008_more_success_cards_gain_nothing() {
    let mut game = TestGame::new(load_real_database());
    // Hands equal (1/1); success zone 2 > 1: neither leg is fewer.
    let s = setup_fire(&mut game, &[MEMBER_FILLER], &[MEMBER_FILLER], 2, 1);

    assert_eq!(
        heart02(&game, s.mari),
        0,
        "success zone not fewer and hand equal -> no gain"
    );
}
