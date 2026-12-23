//! PL!HS-sd1-014-SD 安養寺姫芽 ab#0 (登場):
//! 手札を1枚控え室に置いてもよい：自分の控え室から『蓮ノ空』のカードを1枚手札に加える。
//!
//! The cost is OPTIONAL but unfiltered (any hand card pays), while the retrieval
//! is filtered to 『蓮ノ空』 (member OR live). Both halves are pinned, plus the
//! 「1枚」 single-pick when two 蓮ノ空 cards are eligible.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const HIMENO: &str = "PL!HS-sd1-014-SD";
const PAY: &str = "PL!-sd1-010-SD"; // μ's member: still legal for the cost (no group filter)
const HS_MEMBER: &str = "PL!HS-bp2-004-R"; // 蓮ノ空 member
const HS_LIVE: &str = "PL!HS-bp2-023-L"; // 蓮ノ空 live
const NON_HS: &str = "PL!-sd1-008-SD"; // μ's member, fails the retrieval filter

/// Play Himeno with `PAY` as the only hand card and `waitroom` seeded.
fn play_himeno(waitroom: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let wr: Vec<i16> = waitroom.iter().map(|c| game.id(c)).collect();
    for &id in &wr {
        game.state.player1.waitroom.cards.push(id);
    }
    let pay = game.id(PAY);
    game.state.player1.hand.cards.push(pay);
    let himeno = game.id(HIMENO);
    game.assert_card_identity(himeno, HIMENO);
    game.add_to_hand(himeno);
    game.give_energy(20);
    game.play_to_stage(himeno, MemberArea::Center);
    (game, pay, wr)
}

#[test]
fn paying_any_hand_card_recovers_one_hs_card() {
    let (mut game, pay, wr) = play_himeno(&[HS_MEMBER, HS_LIVE, NON_HS]);

    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "two 蓮ノ空 cards are eligible → the retrieval asks which one: {}",
        game.pending_choice_summary()
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "the μ's member is not a 蓮ノ空 candidate"
    );
    assert_eq!(game.pending_choice_count(), 1, "1枚 — exactly one");

    game.select_indices(&[1]); // the second candidate = HS_LIVE
    game.drain_auto_ability_choices();

    assert!(
        game.state.player1.waitroom.cards.contains(&pay),
        "any hand card pays this cost"
    );
    assert!(
        game.state.player1.hand.cards.contains(&wr[1]),
        "the chosen 蓮ノ空 live reached the hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&wr[0]),
        "the unchosen 蓮ノ空 member did not"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr[2]),
        "the μ's member fails the 『蓮ノ空』 filter"
    );
}

#[test]
fn declining_keeps_the_hand_and_recovers_nothing() {
    let (mut game, pay, wr) = play_himeno(&[HS_MEMBER]);

    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]);
    game.drain_auto_ability_choices();

    assert!(
        game.state.player1.hand.cards.contains(&pay),
        "置いてもよい — declining keeps the hand card"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr[0]),
        "declining recovers nothing"
    );
    assert!(
        !game.has_pending_choice(),
        "declining ends the chain: {}",
        game.pending_choice_summary()
    );
}

#[test]
fn paying_into_a_waitroom_without_hs_cards_recovers_nothing() {
    let (mut game, pay, wr) = play_himeno(&[NON_HS]);

    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);
    // No 蓮ノ空 card in the waitroom → the retrieval must resolve without a prompt.
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&pay),
        "precondition: the cost really was paid"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr[0]),
        "the μ's member is never recovered by the 『蓮ノ空』 filter"
    );
    assert!(
        game.state.player1.hand.cards.is_empty(),
        "nothing entered the hand"
    );
}
