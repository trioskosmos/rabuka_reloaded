//! PL!SP-pb1-001-PR/P＋ 澁谷かのん (ライブ開始時): 「E E 支払わないぎり、
//! 自分の手札を2枚控え室に置く。」
//!
//! Either branch: paying 2 energy keeps the hand; declining discards exactly 2.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!SP-pb1-001-PR";
const FILLER: &str = "PL!-sd1-010-SD";

/// Returns (hand delta, active energy delta).
fn run(pay: bool) -> (i32, i32) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.give_energy(5);
    for _ in 0..4 {
        game.add_to_hand(game.new_id(FILLER));
    }
    let hand_before = game.state.player1.hand.cards.len() as i32;
    let active_before = game.state.player1.energy_zone.active_count() as i32;

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_choice_option(if pay { 1 } else { 0 }),
            Some("SelectCard") => game.select_indices(&[0, 1]),
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    (
        game.state.player1.hand.cards.len() as i32 - hand_before,
        game.state.player1.energy_zone.active_count() as i32 - active_before,
    )
}

#[test]
fn paying_two_energy_keeps_the_hand() {
    let (hand, energy) = run(true);
    assert_eq!(energy, -2, "2 energy paid");
    assert_eq!(hand, 0, "the hand is not discarded when the energy is paid");
}

#[test]
fn declining_discards_exactly_two_hand_cards() {
    let (hand, energy) = run(false);
    assert_eq!(energy, 0, "no energy paid");
    assert_eq!(hand, -2, "exactly 2 hand cards discarded");
}
