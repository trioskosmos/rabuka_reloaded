//! PL!-bp6-005-P/R 絢瀬絵里 (登場): 「手札を2枚控え室に置いてもよい：自分の
//! 控え室にある heart03 を持つメンバーカード1枚までと、必要ハートに heart03 を
//! 含むライブカード1枚までを手札に加える。」
//!
//! Two separate max-1 picks with DIFFERENT filters over the same waitroom, plus
//! the optional cost. Exactly one candidate matches each filter, so both
//! recoveries resolve without a prompt and the decoys' exclusion is visible in
//! the resulting hand.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-bp6-005-P";
const HEART03_MEMBER: &str = "PL!-sd1-009-SD"; // 矢澤にこ, heart03 present
const NON_MATCH_MEMBER: &str = "PL!-sd1-010-SD"; // no heart03

/// The first live from `candidates` whose need_heart includes heart03; other
/// candidates are parked in the opponent's waitroom so they cannot match.
fn live_with_heart03_need(game: &mut TestGame) -> i16 {
    for no in [
        "PL!-sd1-019-SD",
        "PL!-sd1-020-SD",
        "PL!S-sd1-001-SD",
        "PL!N-sd1-025-SD",
        "PL!SP-sd1-001-SD",
    ] {
        let id = game.new_id(no);
        let has = game
            .db
            .get_card(id)
            .and_then(|c| c.need_heart.clone())
            .is_some_and(|nh| nh.hearts.contains_key(&HeartColor::Heart03));
        if has {
            return id;
        }
        game.state.player2.waitroom.cards.push(id);
    }
    panic!("no live card with heart03 in need_heart among the candidates");
}

#[test]
fn recovers_one_heart03_member_and_one_heart03_need_live() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    for _ in 0..2 {
        game.add_to_hand(game.new_id(NON_MATCH_MEMBER));
    }
    let h3_member = game.new_id(HEART03_MEMBER);
    let decoy_member = game.new_id(NON_MATCH_MEMBER);
    let h3_live = live_with_heart03_need(&mut game);
    game.state.player1.waitroom.cards.push(h3_member);
    game.state.player1.waitroom.cards.push(decoy_member);
    game.state.player1.waitroom.cards.push(h3_live);

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => match game.pending_choice_count() {
                2 => game.select_indices(&[0, 1]), // the discard-2 cost
                _ => game.select_indices(&[0]),
            },
            other => panic!("unexpected prompt {other:?}"),
        }
    }

    assert!(
        game.state.player1.hand.cards.contains(&h3_member),
        "the heart03 member is recovered"
    );
    assert!(
        game.state.player1.hand.cards.contains(&h3_live),
        "the live whose NEED includes heart03 is recovered"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&decoy_member),
        "a member without heart03 is never recovered by the first pick"
    );
}
