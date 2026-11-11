use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

#[test]
fn nandodatte_yakusoku_pl_s_bp7_019_l_places_two_aqours_cards_under_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp7-019-L");
    let aq1 = game.id("PL!S-sd1-003-SD");
    let aq2 = game.id("PL!S-sd1-017-SD");
    let non_aq = game.new_id("PL!-sd1-010-SD");

    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.waitroom.cards.push(non_aq);
    game.state.player1.waitroom.cards.push(aq1);
    game.state.player1.waitroom.cards.push(aq2);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        game.has_pending_choice(),
        "valid candidates -> selection prompt"
    );
    game.select_indices(&[0, 1]);

    // 「2枚を**好きな順番で**デッキの下に置く」 — after the selection the player is
    // asked for the sequence. Answering with the SECOND candidate first is what makes
    // the assertion below able to tell "the chosen order" apart from "the order the
    // cards were selected in": they are the opposite of each other here.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「好きな順番で」 must be asked after the 控え室 selection, got {:?}",
        game.pending_choice_summary()
    );
    game.select_option(1);

    assert!(
        !game.state.player1.waitroom.cards.contains(&aq1)
            && !game.state.player1.waitroom.cards.contains(&aq2),
        "both Aqours cards left the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&non_aq),
        "non-Aqours card stays in the waitroom"
    );
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.len(), 32, "30 fillers + 2 returned cards");
    assert!(
        deck.ends_with(&[aq2, aq1]),
        "「好きな順番で」 names the group top-to-bottom, so the card picked FIRST sits \
         above the other one — both under the deck. Selected [aq1, aq2], chose aq2 first."
    );
}

#[test]
fn nandodatte_yakusoku_pl_s_bp7_019_l_no_aqours_is_a_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp7-019-L");
    let non_aq = game.new_id("PL!-sd1-010-SD");
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.waitroom.cards.push(non_aq);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert!(!game.has_pending_choice());
    assert!(game.state.player1.waitroom.cards.contains(&non_aq));
    assert_eq!(game.state.player1.main_deck.cards.len(), 30);
}
