use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

fn setup_mirai(game: &mut TestGame, aqours_ids: &[i16]) {
    let mirai = game.id("PL!S-bp6-021-L");
    game.state.player1.live_card_zone.cards.push(mirai);
    // Give P1 a real main deck of distinct filler cards so MIRAI TICKET's
    // additional yells draw fresh cards instead of refreshing `aqours_ids`
    // straight back out of the waitroom.
    for _ in 0..10 {
        let filler = game.new_id("PL!-sd1-010-SD");
        game.state.player1.main_deck.cards.push(filler);
    }
    for &id in aqours_ids {
        // A reveal does not move the card: in a real yell it sits in the
        // resolution zone while revealed, and the engine only offers
        // candidates that exist in a zone. A bare reveal id could only be
        // answered through the helper's old silent bypass.
        game.state.resolution_zone.cards.push(id);
        game.state.push_revealed_card(id, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    game.state.yell_occurred = true;
}

fn fire(game: &mut TestGame) {
    game.state.trigger_auto_abilities_for_player("p1");
    game.state.process_pending_auto_abilities("p1");
}

/// Decline the remaining "up to 1" prompts.
///
/// The prompt kind is named instead of matched on a dead `match` (both arms used
/// to answer `[]`, so the match distinguished nothing). Naming it matters here:
/// several callers assert absence, and a blind decline of an unexpected prompt
/// would produce exactly the same absence as a correct resolution.
fn drain(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 1000, "drain: non-terminating prompt loop");
        let kind = game.pending_choice_type().unwrap_or_default();
        assert_eq!(
            kind, "SelectCard",
            "unexpected prompt {kind} while resolving the extra-yell ability"
        );
        game.select_indices(&[]);
    }
}

// MIRAI TICKET: Auto 1/turn. When you yell, put up to 1 Aqours member card
// without blade heart from revealed cards to waitroom. If you do,
// perform 1 additional yell per 5 cost (max 4 extra yells).

#[test]
fn mirai_ticket_two_cards_select_first() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq1 = game.id("PL!S-bp3-009-R");
    let aq2 = game.id("PL!S-bp2-002-R");
    setup_mirai(&mut game, &[aq1, aq2]);
    fire(&mut game);

    assert!(game.has_pending_choice(), "MIRAI TICKET must show a choice");
    match game.get_pending_choice().clone() {
        Choice::SelectCard {
            zone,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "revealed_cards");
            assert_eq!(count, 1);
            assert!(allow_skip);
        }
        c => panic!("Expected SelectCard(revealed_cards), got: {:?}", c),
    }

    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq1),
        "first revealed card should move to waitroom"
    );
}

#[test]
fn mirai_ticket_two_cards_select_second() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq1 = game.id("PL!S-bp3-009-R");
    let aq2 = game.id("PL!S-bp2-002-R");
    setup_mirai(&mut game, &[aq1, aq2]);
    fire(&mut game);

    assert!(game.has_pending_choice(), "MIRAI TICKET must show a choice");
    game.select_indices(&[1]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq2),
        "second revealed card should move to waitroom"
    );
}

#[test]
fn mirai_ticket_skip_leaves_both_in_revealed() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq1 = game.id("PL!S-bp3-009-R");
    let aq2 = game.id("PL!S-bp2-002-R");
    setup_mirai(&mut game, &[aq1, aq2]);
    fire(&mut game);

    assert!(game.has_pending_choice(), "MIRAI TICKET must show a choice");
    game.select_indices(&[]);
    drain(&mut game);

    assert!(
        game.state.revealed_cards.contains(&aq1),
        "skipped: aq1 should stay in revealed"
    );
    assert!(
        game.state.revealed_cards.contains(&aq2),
        "skipped: aq2 should stay in revealed"
    );
}

#[test]
fn mirai_ticket_skip_with_single_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp3-009-R");
    setup_mirai(&mut game, &[aq]);
    fire(&mut game);

    assert!(
        game.has_pending_choice(),
        "choice expected even with 1 card"
    );
    game.select_indices(&[]);
    drain(&mut game);
    assert!(
        game.state.revealed_cards.contains(&aq),
        "skipped: card should stay in revealed"
    );
}

#[test]
fn mirai_ticket_use_limit_blocks_second_trigger() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp2-002-R");
    let aq2 = game.id("PL!S-bp3-009-R");
    setup_mirai(&mut game, &[aq]);
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "first trigger: card should move from revealed"
    );

    game.state.push_revealed_card(aq2, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.player1.waitroom.cards.push(aq2);
    game.state.yell_occurred = true;
    fire(&mut game);

    assert!(
        !game.has_pending_choice(),
        "second trigger must be blocked by use_limit"
    );
    assert!(
        game.state.revealed_cards.contains(&aq2),
        "aq2 should remain in revealed since ability didn't fire again"
    );
}

#[test]
fn mirai_ticket_empty_revealed_triggers_and_auto_skips() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!S-bp6-021-L"));
    game.state.yell_occurred = true;
    fire(&mut game);

    assert!(
        !game.has_pending_choice(),
        "empty revealed: ability should auto-skip with no choice"
    );
}

#[test]
fn mirai_ticket_cost4_zero_extra_yells() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp2-002-R");
    setup_mirai(&mut game, &[aq]);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "selected card should move to waitroom"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        0,
        "cost 4 / 5 = 0 additional yell cards"
    );
}

#[test]
fn mirai_ticket_cost5_one_extra_yell() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp6-013-N");
    setup_mirai(&mut game, &[aq]);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "selected card should move to waitroom"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        1,
        "cost 5 / 5 = 1 additional yell card"
    );
}

#[test]
fn mirai_ticket_cost9_one_extra_yell() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp3-009-R");
    setup_mirai(&mut game, &[aq]);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "selected card should move to waitroom"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        1,
        "cost 9 / 5 = 1 additional yell card"
    );
}

#[test]
fn mirai_ticket_cost10_two_extra_yells() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("PL!S-bp5-001-R+");
    setup_mirai(&mut game, &[aq]);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "selected card should move to waitroom"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        2,
        "cost 10 / 5 = 2 additional yell cards"
    );
}

#[test]
fn mirai_ticket_cost20_capped_at_four() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aq = game.id("LL-bp2-001-R+");
    setup_mirai(&mut game, &[aq]);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire(&mut game);

    assert!(game.has_pending_choice(), "choice expected");
    game.select_indices(&[0]);
    drain(&mut game);
    assert!(
        !game.state.revealed_cards.contains(&aq),
        "selected card should move to waitroom"
    );
    assert_eq!(
        deck_before - game.state.player1.main_deck.cards.len(),
        4,
        "cost 20 / 5 = 4 additional yell cards (capped at 4)"
    );
}
