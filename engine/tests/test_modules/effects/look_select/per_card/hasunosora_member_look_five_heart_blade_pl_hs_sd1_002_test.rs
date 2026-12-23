//! PL!HS-sd1-002-SD (ライブ開始時): 「手札を2枚控え室に置いてもよい。自分の
//! デッキの上からカードを5枚見る。その中からメンバーカードを1枚公開して
//! 手札に加えてもよい。残りを控え室に置く。これにより『蓮ノ空』のカードを
//! 手札に加えた場合、ライブ終了時まで、heart05 とブレードを得る。」
//!
//! Pins: the paid look-take flow, the 『蓮ノ空』-taken payoff (and its absence
//! for a non-蓮ノ空 member), and declining the cost.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;

const ME: &str = "PL!HS-sd1-002-SD";
const HASU_MEMBER: &str = "PL!HS-sd1-009-SD"; // 日野下花帆, 蓮ノ空
const OTHER_MEMBER: &str = "PL!-sd1-010-SD"; // μ's, not 蓮ノ空

/// Stage ME, 2 hand cards, deck top of 5 with `top_member` first.
/// `take`: Some(true) takes the member, Some(false)/None declines the take,
/// `pay`: whether to pay the discard cost.
fn run(top_member: &str, take: bool, pay: bool) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id(OTHER_MEMBER);
    fill_decks(&mut game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage[1] = me;
    game.add_to_hand(game.new_id(OTHER_MEMBER));
    game.add_to_hand(game.new_id(OTHER_MEMBER));
    game.state.player1.main_deck.cards.clear();
    let top = game.new_id(top_member);
    game.state.player1.main_deck.cards.push(top);
    for _ in 0..9 {
        let id = game.new_id(OTHER_MEMBER);
        game.state.player1.main_deck.cards.push(id);
    }
    let _ = top;

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    if pay {
        assert!(game.has_pending_choice(), "the optional discard must prompt");
        game.select_indices(&[0, 1]);
    } else if game.has_pending_choice() {
        game.select_indices(&[]);
    }
    if take && game.has_pending_choice() {
        // The look-selection prompt; the only member candidate is index 0.
        game.select_indices(&[0]);
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, me)
}

#[test]
fn taking_a_hasunosora_member_grants_heart05_and_blade() {
    let (game, me) = run(HASU_MEMBER, true, true);
    let has_taken = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .any(|&c| game.db.get_card(c).is_some_and(|x| x.card_no == HASU_MEMBER));
    assert!(has_taken, "the taken member is in hand");
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        1,
        "『蓮ノ空』 taken -> heart05 until live end"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        1,
        "『蓮ノ空』 taken -> one blade until live end"
    );
}

#[test]
fn taking_a_non_hasunosora_member_grants_no_payoff() {
    let (game, me) = run(OTHER_MEMBER, true, true);
    assert!(
        game.state.player1.hand.cards.iter().any(|&c| game
            .db
            .get_card(c)
            .is_some_and(|x| x.card_no == OTHER_MEMBER)),
        "the taken member is in hand"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0,
        "a non-蓮ノ空 member grants no heart05"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        0,
        "a non-蓮ノ空 member grants no blade"
    );
}

#[test]
fn declining_the_cost_skips_the_whole_look() {
    let (game, me) = run(HASU_MEMBER, false, false);
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart05),
        0
    );
    assert_eq!(game.state.mods.get_blade_modifier(me), 0);
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "no card was taken and no cost was paid"
    );
}
