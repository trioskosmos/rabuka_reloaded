//! PL!HS-bp2-019-L Bloom the smile, Bloom the dream! (ライブ開始時):
//! 「自分のステージに『蓮ノ空』のメンバーがいる場合、このカードを成功させる
//! ための必要ハートを、heart01×2+heart0 か、heart04×2+heart0 か、
//! heart05×2+heart0 のうち、好きな1つにしてもよい。」
//!
//! Pins that the chosen option is the one applied (`operation: set`, so a
//! second option must not leave the first colour behind), that all three
//! options are distinct, and the 『蓮ノ空』 member gate.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!HS-bp2-019-L";
const RENO_MEMBER: &str = "PL!HS-sd1-009-SD"; // 日野下花帆, 蓮ノ空
const OTHER_MEMBER: &str = "PL!-sd1-010-SD"; // μ's, not 蓮ノ空

fn need(game: &TestGame, live: i16, color: HeartColor) -> i16 {
    game.state
        .mods
        .need_heart_modifiers
        .get(&live)
        .and_then(|m| m.get(&color))
        .map_or(0, rabuka_engine::core::game_modifiers::ModifierEntry::total)
}

/// Stage a member, fire the live's LiveStart, optionally answer the choice.
/// Returns (game, live, was a choice offered).
fn run(member: &str, option: Option<i16>) -> (TestGame, i16, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let m = game.new_id(member);
    game.add_to_stage(MemberArea::Center, m);

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    let offered = game.has_pending_choice();
    if let Some(o) = option {
        assert!(offered, "the 『蓮ノ空』 member arms the choice");
        game.select_option(o);
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, live, offered)
}

#[test]
fn option0_sets_heart01_twice_and_heart0_once() {
    let (game, live, saw) = run(RENO_MEMBER, Some(0));
    assert!(saw);
    assert_eq!(need(&game, live, HeartColor::Heart01), 2);
    assert_eq!(need(&game, live, HeartColor::Heart00), 1);
    assert_eq!(need(&game, live, HeartColor::Heart04), 0, "the other options do not leak in");
    assert_eq!(need(&game, live, HeartColor::Heart05), 0);
}

#[test]
fn option1_sets_heart04_not_heart01() {
    let (game, live, saw) = run(RENO_MEMBER, Some(1));
    assert!(saw);
    assert_eq!(need(&game, live, HeartColor::Heart04), 2);
    assert_eq!(need(&game, live, HeartColor::Heart00), 1);
    assert_eq!(
        need(&game, live, HeartColor::Heart01),
        0,
        "a fresh determination: option 0's colour must not linger"
    );
}

#[test]
fn option2_sets_heart05() {
    let (game, live, saw) = run(RENO_MEMBER, Some(2));
    assert!(saw);
    assert_eq!(need(&game, live, HeartColor::Heart05), 2);
    assert_eq!(need(&game, live, HeartColor::Heart00), 1);
}

#[test]
fn without_a_reno_member_no_choice_and_no_modification() {
    let (game, live, saw) = run(OTHER_MEMBER, None);
    assert!(!saw, "no 蓮ノ空 member on stage -> no choice");
    assert_eq!(need(&game, live, HeartColor::Heart01), 0);
    assert_eq!(need(&game, live, HeartColor::Heart00), 0);
}
