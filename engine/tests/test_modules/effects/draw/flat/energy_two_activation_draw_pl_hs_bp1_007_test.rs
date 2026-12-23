//! 百生吟子 `PL!HS-bp1-007-P` ab#0 (起動):
//!
//! 「E E：カードを1枚引く。」
//!
//! Simple text, but two independent claims: exactly TWO energy are paid (not
//! one, not all) and exactly ONE card is drawn. Both are asserted as exact
//! deltas, plus the refusal arm proving the cost gate is real.

use crate::helpers::*;

const GINKO: &str = "PL!HS-bp1-007-P";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(energy: usize) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let ginko = game.id(GINKO);
    game.assert_card_identity(ginko, GINKO);
    game.state.player1.stage.stage = [-1, ginko, -1];
    game.give_energy(energy);
    (game, ginko)
}

#[test]
fn activation_pays_two_energy_and_draws_one() {
    let (mut game, ginko) = setup(4);
    let marker = game.new_id("PL!S-bp2-001-R");
    game.state.player1.main_deck.cards.insert(0, marker);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();

    game.activate_ability(ginko);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「E E」 — exactly two of the four energy were paid"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "「カードを1枚引く」 — exactly one card left the deck"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "and exactly one reached the hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&marker),
        "the card that reached the hand is the deck top"
    );
}

#[test]
fn activation_is_refused_with_one_energy() {
    let (mut game, ginko) = setup(1);
    let deck_before = game.state.player1.main_deck.cards.len();

    let res = game.try_activate_ability(ginko);
    assert!(res.is_err(), "「E E」 cannot be paid with one energy: {res:?}");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "a refused activation spends nothing"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "and draws nothing"
    );
    assert!(
        !game.has_pending_choice(),
        "a refusal must not open a prompt"
    );
}
