use crate::helpers::*;

/// PL!S-bp2-021-L 未体験HORIZON — LiveSuccess: from revealed yell cards, place 1 live ≤ deck bottom (max 1, optional)
#[test]
fn s_bp2_021_live_success_with_live_in_yell_moves_to_deck_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp2-021-L");
    let filler = game.id("PL!-sd1-010-SD");
    let live_in_yell = game.id("PL!-sd1-019-SD"); // live card to be in revealed
    // Setup live success scenario: need to trigger LiveSuccess after a successful live
    // Use fire_trigger helper to directly fire LiveSuccess
    game.state.player1.stage.stage = [game.id("PL!S-sd1-001-SD"), -1, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..10 { game.state.player1.main_deck.cards.push(filler); game.state.player2.main_deck.cards.push(filler); }
    // Simulate yell revealing a live card. A reveal does not move the card:
    // keep it in a real zone (yell resolution) - the engine only offers
    // zone-resident candidates.
    game.state.clear_revealed_cards();
    game.state.resolution_zone.cards.push(live_in_yell);
    game.state.push_revealed_card(live_in_yell, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.yell_occurred = true;
    game.state.player1.main_deck.cards.push(filler); // ensure deck has filler
    let deck_len_before = game.state.player1.main_deck.cards.len();
    crate::helpers::fire_trigger(&mut game, live, rabuka_engine::core::types::AbilityTrigger::LiveSuccess, "ライブ成功時");
    // The move must be pending as SelectCard over revealed_cards (max 1,
    // allow_skip) — a missing prompt here is a failure, not a skip.
    let choice = game
        .state
        .get_pending_choice()
        .cloned()
        .expect("LiveSuccess must offer the revealed-live pick");
    match choice {
        rabuka_engine::ability::types::Choice::SelectCard { .. } => {
            game.select_indices(&[0]);
        }
        other => panic!("Unexpected choice type: {:?}", other),
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    // Live should now be exactly at the deck bottom, deck grown by one.
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.last(), Some(&live_in_yell), "revealed live must be at the deck bottom");
    assert_eq!(deck.len(), deck_len_before + 1, "deck grew by exactly the moved live");
    assert!(!game.state.revealed_cards.contains(&live_in_yell), "revealed should be cleared");
}

#[test]
fn s_bp2_021_live_success_no_live_in_yell_no_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp2-021-L");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [game.id("PL!S-sd1-001-SD"), -1, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..10 { game.state.player1.main_deck.cards.push(filler); game.state.player2.main_deck.cards.push(filler); }
    game.state.clear_revealed_cards();
    game.state.resolution_zone.cards.push(filler);
    game.state.push_revealed_card(filler, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell); // only filler, no live
    game.state.yell_occurred = true;
    let deck_before = game.state.player1.main_deck.cards.clone();
    crate::helpers::fire_trigger(&mut game, live, rabuka_engine::core::types::AbilityTrigger::LiveSuccess, "ライブ成功時");
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                // No live eligible, should be skippable or auto-skip
                game.select_indices(&[]);
            }
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    assert_eq!(game.state.player1.main_deck.cards, deck_before, "no live in yell should not change deck");
}

#[test]
fn s_bp2_021_live_success_empty_yell_no_move() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp2-021-L");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [game.id("PL!S-sd1-001-SD"), -1, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..10 { game.state.player1.main_deck.cards.push(filler); }
    game.state.clear_revealed_cards();
    game.state.yell_occurred = false;
    let deck_before = game.state.player1.main_deck.cards.clone();
    crate::helpers::fire_trigger(&mut game, live, rabuka_engine::core::types::AbilityTrigger::LiveSuccess, "ライブ成功時");
    if let Some(choice) = game.state.get_pending_choice() {
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                game.select_indices(&[]);
            }
            _ => panic!("Unexpected choice type: {:?}", choice),
        }
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    assert_eq!(game.state.player1.main_deck.cards, deck_before);
}

#[test]
fn s_bp2_021_live_success_skip_optional() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp2-021-L");
    let filler = game.id("PL!-sd1-010-SD");
    let live_in_yell = game.id("PL!-sd1-019-SD");
    game.state.player1.stage.stage = [game.id("PL!S-sd1-001-SD"), -1, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..10 { game.state.player1.main_deck.cards.push(filler); }
    game.state.clear_revealed_cards();
    game.state.resolution_zone.cards.push(live_in_yell);
    game.state.push_revealed_card(live_in_yell, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.yell_occurred = true;
    let deck_before = game.state.player1.main_deck.cards.clone();
    crate::helpers::fire_trigger(&mut game, live, rabuka_engine::core::types::AbilityTrigger::LiveSuccess, "ライブ成功時");
    let choice = game
        .state
        .get_pending_choice()
        .cloned()
        .expect("the optional pick must be offered before it can be skipped");
    match choice {
        rabuka_engine::ability::types::Choice::SelectCard { .. } => {
            game.select_indices(&[]); // skip optional
        }
        other => panic!("Unexpected choice type: {:?}", other),
    }
    game.drain_choices_strict(&["SelectCard", "SelectAutoAbility"], &[]);
    // Deck should be unchanged when skipped, and the revealed live stays
    // in the revealed pool (nowhere else it could have gone).
    assert_eq!(game.state.player1.main_deck.cards, deck_before);
    assert!(
        game.state.revealed_cards.contains(&live_in_yell),
        "skip must leave the revealed live in the revealed pool"
    );
}
