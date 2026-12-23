//! 中須かすみ `PL!N-bp1-002-P` ab#1 (起動, idx 83):
//!
//! 「E E 手札を1枚控え室に置く：このカードを控え室からステージに登場させる。
//!   この能力は、このカードが控え室にある場合のみ起動できる。」
//!
//! The cost and the effect move the same card in opposite directions, so a test
//! that only checks "it left the waitroom" cannot see where it went. This one
//! asserts the card lands ON STAGE, that exactly two energy and one hand card
//! were paid, and that the 起動 is refused from hand and from stage.

use crate::helpers::*;

const KASUMI: &str = "PL!N-bp1-002-P";
const FILLER: &str = "PL!-sd1-010-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage = [-1, -1, -1];
    game
}

#[test]
fn waitroom_self_deploy_plays_the_card_from_the_waitroom_onto_the_stage() {
    let mut game = setup();
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    let fodder = game.new_id(FILLER);
    game.state.player1.waitroom.cards.push(kasumi);
    game.state.player1.hand.cards.push(fodder);
    game.give_energy(2);

    game.activate_ability(kasumi);

    // Cost: E E (paid silently) then one hand card.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「手札を1枚控え室に置く」 must be paid from the hand"
    );
    game.assert_select_card("hand", 1, false);
    game.select_indices(&[0]);
    // Placement of the deployed member; the deployed card's own 登場 (look at
    // the top 3 and take one) then resolves on the same card, so its
    // SelectCard is expected too.
    game.drain_choices_taking(&["SelectCard", "SelectPosition", "SelectTarget"]);

    assert!(
        game.state.player1.stage.stage.contains(&kasumi),
        "「このカードを控え室からステージに登場させる」 — the card is ON STAGE, \
         stage={:?}",
        game.state.player1.stage.stage
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&kasumi),
        "and it left the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E E」 — exactly two energy were paid"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the single hand card paid the discard cost"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&fodder),
        "and it left the hand"
    );
}

#[test]
fn waitroom_self_deploy_is_refused_outside_the_waitroom() {
    let mut game = setup();
    let in_hand = game.id(KASUMI);
    let on_stage = game.new_id(KASUMI);
    game.state.player1.hand.cards.push(in_hand);
    game.state.player1.stage.stage[1] = on_stage;
    game.give_energy(5);

    assert!(
        game.try_activate_ability(in_hand).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from hand"
    );
    assert!(
        game.try_activate_ability(on_stage).is_err(),
        "「このカードが控え室にある場合のみ起動できる」 — not from stage"
    );
    assert!(
        !game.has_pending_choice(),
        "a refusal must not open a prompt"
    );

    // Positive control: the SAME card in the waitroom does activate.
    let in_waitroom = game.new_id(KASUMI);
    game.add_to_discard(in_waitroom);
    let fodder = game.new_id(FILLER);
    game.state.player1.hand.cards.push(fodder);
    assert!(
        game.try_activate_ability(in_waitroom).is_ok(),
        "from the waitroom the 起動 works"
    );
    game.drain_choices_taking(&["SelectCard", "SelectPosition", "SelectTarget"]);
    assert!(
        game.state.player1.stage.stage.contains(&in_waitroom),
        "the positive control really deployed the card"
    );
}
