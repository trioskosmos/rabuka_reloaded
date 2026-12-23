//! LL-bp1-001-R＋ (上原歩夢&澁谷かのん&日野下花帆) ab#0, 登場:
//! 「自分の控え室からメンバーカードを1枚手札に加える。」
//!
//! The waitroom pool mixes two members and a live card: the printed
//! `メンバーカード` filter must exclude the live card, exactly one card is
//! taken, and an empty member pool raises no prompt at all.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const JOINT: &str = "LL-bp1-001-R＋"; // cost 20

fn stage_joint(game: &mut TestGame) -> i16 {
    let joint = game.id(JOINT);
    game.assert_card_identity(joint, JOINT);
    game.assert_card_cost(joint, 20);
    game.add_to_hand(joint);
    game.give_energy(20);
    joint
}

#[test]
fn debut_recovers_exactly_one_member_from_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let member_a = game.id("PL!-sd1-002-SD");
    let member_b = game.id("PL!-sd1-006-SD");
    let live = game.id("PL!-sd1-020-SD");
    game.state.player1.waitroom.cards.extend([member_a, member_b, live]);

    let joint = stage_joint(&mut game);
    game.play_to_stage(joint, MemberArea::Center);

    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            card_type,
            ..
        } => {
            assert_eq!(zone, "discard", "控え室 is the waitroom");
            assert_eq!(*count, 1, "メンバーカードを1枚");
            assert_eq!(
                card_type.as_deref(),
                Some("member_card"),
                "live cards are not legal picks"
            );
        }
        other => panic!("expected a waitroom SelectCard, got {other:?}"),
    }

    // Waitroom order: [member_a, member_b, live]. Take exactly member_a.
    game.select_indices(&[0]);

    let hand = &game.state.player1.hand.cards;
    assert!(hand.contains(&member_a), "the selected member joins the hand");
    assert!(!hand.contains(&member_b), "1枚 — the second member stays");
    let wr = &game.state.player1.waitroom.cards;
    assert!(wr.contains(&member_b), "only one member is taken");
    assert!(wr.contains(&live), "a live card is not a member card");
}

#[test]
fn debut_without_a_member_in_waitroom_raises_no_prompt() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let live = game.id("PL!-sd1-020-SD");
    game.state.player1.waitroom.cards.push(live);

    let joint = stage_joint(&mut game);
    let hand_before = game.state.player1.hand.cards.len();
    game.play_to_stage(joint, MemberArea::Center);

    assert!(
        !game.has_pending_choice(),
        "no member in the waitroom: the debut must not ask an empty question"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "the play consumes the joint card; nothing is recovered from an empty pool"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "the live card stays in the waitroom"
    );
}
