use crate::helpers::*;

#[test]
fn pl_hs_bp6_030_l_draws_then_discards_the_only_hand_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let live = game.id("PL!HS-bp6-030-L");
    game.state.player1.live_card_zone.cards.push(live);
    let drawn = game.new_id("PL!S-sd1-001-SD");
    game.state.player1.main_deck.cards.insert(0, drawn);
    fire_live_start(&mut game, live);
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        game.assert_choice_kind(&[]);
        game.select_indices(&[0]);
    }
    assert!(
        !game.state.player1.hand.cards.contains(&drawn),
        "the drawn card was immediately paid back to the waitroom"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0);
    assert!(
        game.state.player1.waitroom.cards.contains(&drawn),
        "discarded card lands in the waitroom"
    );
}
