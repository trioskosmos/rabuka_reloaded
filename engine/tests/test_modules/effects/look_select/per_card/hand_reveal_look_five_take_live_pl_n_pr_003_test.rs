//! PL!N-PR-003-PR 上原歩夢 (起動, ターン1回): 「手札をすべて公開する：自分の
//! ステージにほかのメンバーがおり、かつこれにより公開した手札の中にライブ
//! カードがない場合、自分のデッキの上からカードを5枚見る。その中からライブ
//! カードを1枚公開して手札に加えてもよい。残りを控え室に置く。」
//!
//! Pins both legs of the compound gate (another member on stage AND no live in
//! the revealed hand), the look-5 take-1 flow, and the 「残りを控え室に置く」
//! cleanup of the cards that were not taken.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const ME: &str = "PL!N-PR-003-PR";
const OTHER: &str = "PL!-sd1-010-SD";
const LIVE: &str = "PL!-sd1-020-SD";

/// Stage `ME` at slot 1, optionally another member, a hand with or without a
/// live, and a known deck top of 5 where `live_pos` is a live card.
fn setup(
    game: &mut TestGame,
    other_member: bool,
    hand_has_live: bool,
    live_pos: usize,
) -> i16 {
    let filler = game.new_id(OTHER);
    fill_decks(game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage[1] = me;
    if other_member {
        game.state.player1.stage.stage[0] = game.new_id(OTHER);
    }
    game.add_to_hand(game.new_id(if hand_has_live { LIVE } else { OTHER }));
    game.state.player1.main_deck.cards.clear();
    for i in 0..10 {
        let id = game.new_id(if i == live_pos { LIVE } else { OTHER });
        game.state.player1.main_deck.cards.push(id);
    }
    me
}

/// Assert the pending choice is a SelectCard over `zone`.
fn assert_select_over(game: &TestGame, zone: &str) {
    match game.get_pending_choice() {
        Choice::SelectCard { zone: z, .. } => assert_eq!(
            z, zone,
            "expected the SelectCard over {zone}, got {z}"
        ),
        other => panic!("expected SelectCard, got {other:?}"),
    }
}

#[test]
fn takes_one_live_from_the_top_five_and_discards_the_rest() {
    let mut game = TestGame::new(load_real_database());
    let me = setup(&mut game, true, false, 2);
    let waitroom_before = game.state.player1.waitroom.cards.len();

    game.activate_ability(me);
    // Cost: reveal the whole hand.
    assert_select_over(&game, "hand");
    game.select_indices(&[0]);
    // Then the look-5 take-1.
    assert!(
        game.has_pending_choice(),
        "condition met -> look 5 must prompt to take a live"
    );
    assert_select_over(&game, "looked_at");
    game.select_indices(&[0]); // the only offered candidate: the live
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }

    let live_count = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&c| game.db.get_card(c).is_some_and(|card| card.card_no == LIVE))
        .count();
    assert_eq!(live_count, 1, "the chosen live went to hand");
    let discarded = game.state.player1.waitroom.cards.len() - waitroom_before;
    assert_eq!(
        discarded, 4,
        "the four looked cards that were not taken go to the waitroom"
    );
}

#[test]
fn a_live_in_the_revealed_hand_blocks_the_look() {
    let mut game = TestGame::new(load_real_database());
    let me = setup(&mut game, true, true, 2);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(me);
    // The reveal cost still resolves (it is the cost), but no look follows.
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert!(
        !game.has_pending_choice(),
        "hand contains a live -> the second condition leg is false -> no look"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "nothing looked, nothing moved"
    );
}

#[test]
fn without_another_member_the_look_does_not_happen() {
    let mut game = TestGame::new(load_real_database());
    let me = setup(&mut game, false, false, 2);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(me);
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    assert!(
        !game.has_pending_choice(),
        "only the activating member on stage -> first condition leg is false -> no look"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "nothing looked, nothing moved"
    );
}
