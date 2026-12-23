//! PL!-bp3-024-L 夏色えがおで1,2,Jump! (ライブ開始時): 「自分の成功ライブカード
//! 置き場にカードがある場合、heart01 か heart03 か heart06 のうち、1つを選ぶ。
//! ライブ終了時まで、自分のステージにいる『μ's』のメンバー1人は、選んだハート
//! を1つ得る。」
//!
//! Pins the success-zone gate and that the CHOSEN colour is the one granted.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!-bp3-024-L";
const MUS_MEMBER: &str = "PL!-sd1-010-SD";

/// Fire with `success` cards in the success zone, answer the colour prompt with
/// option 0. Returns (heart01, heart03, heart06) modifiers on the member.
fn run(success: usize, option: i16) -> (i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let member = game.new_id(MUS_MEMBER);
    game.add_to_stage(MemberArea::Center, member);
    for _ in 0..success {
        let c = game.new_id("PL!-sd1-020-SD");
        game.state.player1.success_live_card_zone.cards.push(c);
    }

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        if game.pending_choice_type().as_deref() == Some("SelectHeartColor") {
            game.select_option(option);
        } else {
            game.select_indices(&[0]);
        }
    }
    (
        game.state.mods.get_heart_modifier(member, HeartColor::Heart01),
        game.state.mods.get_heart_modifier(member, HeartColor::Heart03),
        game.state.mods.get_heart_modifier(member, HeartColor::Heart06),
    )
}

#[test]
fn choosing_the_first_colour_grants_heart01() {
    assert_eq!(run(1, 0), (1, 0, 0), "option 0 = heart01, and only it");
}

#[test]
fn choosing_another_colour_grants_that_one() {
    // The printed order is heart01, heart03, heart06 -> option 2 = heart06.
    assert_eq!(run(1, 2), (0, 0, 1), "option 2 = heart06");
}

#[test]
fn an_empty_success_zone_grants_nothing() {
    assert_eq!(run(0, 0), (0, 0, 0), "the zone gate is empty -> no heart");
}

