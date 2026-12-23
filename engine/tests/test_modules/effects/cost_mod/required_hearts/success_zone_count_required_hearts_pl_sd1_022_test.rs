/// Tests for PL!-sd1-022-SD 僕らは今のなかで (ab#0) — ライブ開始時:
///
///   自分の成功ライブカード置き場にあるカード1枚につき、このカードを成功させる
///   ための必要ハートは heart0 heart0 少なくなる。
///
/// For each card in YOUR success live card zone, this card's required heart00
/// drops by TWO. The count is per CARD (not per live card, not per heart icon),
/// reads only YOUR success zone, and touches only the colourless heart.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;

/// Stage `PL!-sd1-022-SD` as the live card, seed `own_success` cards into
/// player1's success live zone and `opp_success` into player2's, then advance
/// to the LiveStart window where the printed ability resolves.
fn own_heart00_modifier(own_success: usize, opp_success: usize) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let live = game.id("PL!-sd1-022-SD");
    game.assert_card_identity(live, "PL!-sd1-022-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);

    for _ in 0..own_success {
        game.state
            .player1
            .success_live_card_zone
            .cards
            .push(game.id("PL!-sd1-020-SD"));
    }
    for _ in 0..opp_success {
        game.state
            .player2
            .success_live_card_zone
            .cards
            .push(game.new_id("PL!-sd1-020-SD"));
    }

    game.add_to_hand(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    game.drain_auto_ability_choices();

    game.state
        .mods
        .get_need_heart_modifier(live, HeartColor::Heart00)
}

#[test]
fn empty_success_zone_reduces_nothing() {
    assert_eq!(
        own_heart00_modifier(0, 3),
        0,
        "zero cards in your success zone → no heart00 reduction, even with the opponent's zone filled"
    );
}

#[test]
fn one_success_card_reduces_heart00_by_two() {
    assert_eq!(
        own_heart00_modifier(1, 0),
        -2,
        "one card → the printed heart0 heart0 (exactly 2)"
    );
}

#[test]
fn two_success_cards_reduce_heart00_by_four_and_ignore_opponent_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-sd1-022-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    // Mixed card types in the owner's success zone: the clause counts CARDs,
    // not just live cards.
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(game.id("PL!-sd1-020-SD"));
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(game.id("PL!-sd1-010-SD"));
    for _ in 0..3 {
        game.state
            .player2
            .success_live_card_zone
            .cards
            .push(game.new_id("PL!-sd1-020-SD"));
    }

    game.add_to_hand(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(live, HeartColor::Heart00),
        -4,
        "two cards in YOUR success zone → -4; the opponent's three cards must not count"
    );
    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(live, HeartColor::Heart01),
        0,
        "only the colourless heart is reduced"
    );
}
