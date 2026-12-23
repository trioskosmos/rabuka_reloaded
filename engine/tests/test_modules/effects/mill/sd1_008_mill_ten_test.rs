//! PL!-sd1-008-SD 小泉花陽 ab#0 (起動 / ターン1回, E E):
//! 自分のデッキの上からカードを10枚控え室に置く。
//!
//! Pinned: the count is exactly 10 (an 11th card stays in the deck), the cards
//! come from the TOP in deck order, the two-energy cost is really paid, and the
//! ターン1回 limit refuses a second activation without spending more energy.

use crate::helpers::*;

const ME: &str = "PL!-sd1-008-SD";
const FILLER: &str = "PL!-sd1-010-SD";

fn staged(energy: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.state.player1.stage.stage = [-1, me, -1];
    game.give_energy(energy);
    (game, me)
}

#[test]
fn mills_the_top_ten_in_order_and_pays_two_energy() {
    let (mut game, me) = staged(3);

    // Twelve tracked cards on top of the deck: tracked[0] is the top.
    let tracked: Vec<i16> = (0..12).map(|_| game.new_id(FILLER)).collect();
    for id in tracked.iter().rev() {
        game.state.player1.main_deck.cards.insert(0, *id);
    }

    game.activate_ability(me);
    game.drain_auto_ability_choices();

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "E E is a real cost: two of three energy are spent"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.as_slice(),
        &tracked[..10],
        "exactly the top ten, in deck order"
    );
    assert_eq!(
        &game.state.player1.main_deck.cards[..2],
        &tracked[10..],
        "the 11th and 12th cards are still on top of the deck"
    );
}

#[test]
fn turn_one_limit_refuses_a_second_activation_without_spending_energy() {
    let (mut game, me) = staged(4);
    game.activate_ability(me);
    game.drain_auto_ability_choices();
    assert_eq!(game.state.player1.energy_zone.active_count(), 2);
    let turn = game.state.turn_number;
    assert!(
        game.state
            .turn_limited_abilities_used
            .contains_key(&(me, 0, turn)),
        "the first activation must record its ターン1回 use"
    );

    let err = game
        .try_activate_ability(me)
        .expect_err("ターン1回 must refuse the second activation");
    assert!(
        err.contains("No activatable ability") || err.contains("already used"),
        "the refusal must be the spent ターン1回 limit, got: {err}"
    );
    game.assert_energy_untouched_after_refusal(2, "second activation this turn");
    assert!(
        !game.has_pending_choice(),
        "a refusal must not open a prompt"
    );
}
