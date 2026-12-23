//! PL!HS-sd1-004-SD 百生吟子 ab#0 (登場):
//! 手札の『蓮ノ空』のカードを1枚控え室に置いてもよい：
//! 自分の控え室からメンバーカードを1枚手札に加える。
//!
//! The cost is OPTIONAL and filtered (『蓮ノ空』 only); the retrieval is
//! filtered to member cards. ab#1 (常時 heart04) has its own file and is not
//! re-tested here.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const GINKO: &str = "PL!HS-sd1-004-SD";
const HS_COST: &str = "PL!HS-bp2-023-L"; // 蓮ノ空 live, payable as the cost
const HS_MEMBER: &str = "PL!HS-bp5-001-P"; // 蓮ノ空 member, the recovery target
const OTHER_LIVE: &str = "PL!-sd1-020-SD"; // μ's live, wrong type for the recovery
const NON_HS: &str = "PL!-sd1-010-SD"; // μ's member, not payable as the cost

/// Play Ginko with `hand_cost` as the only hand card and `waitroom` seeded.
fn play_ginko(hand_cost: &str, waitroom: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let wr: Vec<i16> = waitroom.iter().map(|c| game.id(c)).collect();
    for &id in &wr {
        game.state.player1.waitroom.cards.push(id);
    }
    let cost = game.id(hand_cost);
    game.state.player1.hand.cards.push(cost);
    let ginko = game.id(GINKO);
    game.assert_card_identity(ginko, GINKO);
    game.add_to_hand(ginko);
    game.give_energy(20);
    game.play_to_stage(ginko, MemberArea::Center);
    (game, cost, wr)
}

#[test]
fn paying_discards_the_hs_card_and_recovers_a_member() {
    let (mut game, cost, wr) = play_ginko(HS_COST, &[OTHER_LIVE, HS_MEMBER]);

    game.assert_select_card("hand", 1, true);
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();

    assert!(
        game.state.player1.waitroom.cards.contains(&cost),
        "the 蓮ノ空 hand card paid the cost"
    );
    assert!(
        game.state.player1.hand.cards.contains(&wr[1]),
        "the member card reached the hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr[0]),
        "a live card is not a member card and stays in the 控え室"
    );
}

#[test]
fn declining_keeps_the_hand_and_recovers_nothing() {
    let (mut game, cost, wr) = play_ginko(HS_COST, &[HS_MEMBER]);

    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]);
    game.drain_auto_ability_choices();

    assert!(
        game.state.player1.hand.cards.contains(&cost),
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
fn a_non_hs_hand_card_cannot_pay() {
    let (mut game, non_hs, wr) = play_ginko(NON_HS, &[HS_MEMBER]);

    // No 蓮ノ空 card in hand → the optional cost has nothing to pay with, so it
    // must not be offered at all. An empty allowed list turns any prompt into a
    // failure, which is the point.
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&non_hs),
        "a non-蓮ノ空 card is never discarded for this cost"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wr[0]),
        "unpaid cost → no recovery"
    );
}
