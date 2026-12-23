//! PL!-bp8-003 南ことり ab#1 (起動, ターン1回): 「このメンバーをウェイトにし、
//! 手札を1枚控え室に置く：自分のデッキの上からカードを2枚見る。その中から
//! 1枚を手札に加え、残りを控え室に置く。」
//!
//! The take and the remainder routing, after a real cost payment.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!-bp8-003-P";
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn pays_wait_and_discard_then_takes_one_of_two_and_discards_the_rest() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.add_to_hand(game.new_id(FILLER));
    game.give_energy(5);

    // Known deck top: two distinguishable cards.
    let top_a = game.new_id("PL!-sd1-013-SD");
    let top_b = game.new_id("PL!-sd1-019-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(top_a);
    game.state.player1.main_deck.cards.push(top_b);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.new_id(FILLER));
    }
    let waitroom_before = game.state.player1.waitroom.cards.len();

    game.activate_ability(me);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        game.select_indices(&[0]);
    }

    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "the self-wait cost is paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&top_a),
        "the first looked card is taken"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len() - waitroom_before,
        2,
        "one discarded cost card + the looked remainder"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&top_b),
        "the looked remainder goes to the waitroom"
    );
}
