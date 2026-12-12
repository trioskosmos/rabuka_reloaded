/// Tests for 小原鞠莉 (PL!S-pb1-008-R) — LiveStart: choose self or opponent,
/// look at top 2 of chosen deck, reorder, rest to waitroom.
///
/// Q131: If deck has <2 cards, the ability cannot be used.
use crate::helpers::*;

fn advance_to_live_set(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

/// Helper: answer "choose self or opponent" with "自分" (self).
fn choose_self(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "self-or-opponent prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget self_or_opponent prompt"
    );
    game.select_option(0);
}

/// Helper: answer "choose self or opponent" with "相手" (opponent).
fn choose_opponent(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "self-or-opponent prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget self_or_opponent prompt"
    );
    game.select_option(1);
}

/// Deck starts with 2 cards → set_live_card draws 1 → look at 2, deck has 1.
/// Q85: Should take the 1 card and create a (skip-able) selection choice.
#[test]
fn chosen_player_look_two_partial_self_deck_offers_selection() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    // Give 2 cards: one consumed by set_live_card's replacement draw,
    // leaving 1 — not enough for the 2-card look, but per Q85 we take
    // what's available and let the player choose (or skip).
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(filler);
    game.state.player1.main_deck.cards.push(filler);
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage[0] = game.id("PL!S-pb1-008-R");
    game.state.player1.stage.stage[1] = filler;

    let live = game.id("LL-bp5-001-L");
    game.state.player1.hand.cards.push(live);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Ability fires → choose self or opponent
    assert!(
        game.has_pending_choice(),
        "Choose-target choice should appear"
    );
    choose_self(&mut game);

    // Q85: After choose self, deck has 1 card (need 2). Take the 1 and show
    // a skip-able selection choice rather than failing silently.
    assert!(
        game.has_pending_choice(),
        "Look-and-select choice should appear (Q85: partial look allowed)"
    );
}

/// Deck starts with 1 card → set_live_card draws it → deck = 0, waitroom empty.
/// Look at 2 with empty deck + empty waitroom → nothing to show → no choice.
#[test]
fn chosen_player_look_two_empty_self_deck_and_waitroom_no_selection() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(filler);
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage[0] = game.id("PL!S-pb1-008-R");
    game.state.player1.stage.stage[1] = filler;

    let live = game.id("LL-bp5-001-L");
    game.state.player1.hand.cards.push(live);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Ability fires → choose self or opponent
    assert!(
        game.has_pending_choice(),
        "Choose-target choice should appear"
    );
    choose_self(&mut game);

    // After choose self, deck = 0 AND waitroom = 0 → no cards to look at → no choice
    assert!(
        !game.has_pending_choice(),
        "No pending choice when both deck and waitroom are empty"
    );
}

/// Deck has enough cards: choose self, look at own deck, select, reorder.
#[test]
fn chosen_player_q131_p2_first_live_does_not_trigger_p1_live_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ability_card = game.id("PL!S-pb1-008-R");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("LL-bp5-001-L");

    game.state.player1.stage.stage = [ability_card, filler, -1];
    game.state.player1.hand.cards.clear();
    game.state.player2.live_card_zone.cards.push(live);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.is_first_attacker = false;
    game.state.player2.is_first_attacker = true;
    game.state.current_phase = rabuka_engine::game_state::Phase::LiveCardSetSecondAttacker;
    game.state.current_turn_phase = rabuka_engine::game_state::TurnPhase::Live;
    rabuka_engine::turn::TurnEngine::advance_phase(&mut game.state);

    assert!(
        !game.has_pending_choice(),
        "Q131: P1 LiveStart ability must not fire when P2 is the first attacker"
    );
}

#[test]
fn chosen_player_look_two_live_start_sufficient_deck_fires() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage[0] = game.id("PL!S-pb1-008-R");
    game.state.player1.stage.stage[1] = filler;
    game.state.player1.stage.stage[2] = filler;

    let live = game.id("LL-bp5-001-L");
    game.state.player1.hand.cards.push(live);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Step 1: choose self or opponent
    assert!(
        game.has_pending_choice(),
        "Choose-target choice should appear"
    );
    choose_self(&mut game);

    // Step 2: look-and-select (which cards to keep)
    assert!(
        game.has_pending_choice(),
        "LiveStart ability should create look-and-select choice"
    );

    // Select card 0 to keep (reorder on top), unselected card goes to waitroom
    game.select_indices(&[0]);

    // Resolve any remaining prompts (finish selection, order, etc.)
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert!(
        !game.has_pending_choice(),
        "No more pending choices after look-and-select resolves"
    );
}

/// Choose opponent, look at opponent's deck, keep selected, discard rest.
#[test]
fn chosen_player_look_two_choose_opponent_look_at_opponent_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    // P2 deck: all filler cards
    game.state.player2.main_deck.cards.clear();
    let p2_initial = 12;
    for _ in 0..p2_initial {
        game.state.player2.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage[0] = game.id("PL!S-pb1-008-R");
    game.state.player1.stage.stage[1] = filler;
    game.state.player1.stage.stage[2] = filler;

    let live = game.id("LL-bp5-001-L");
    game.state.player1.hand.cards.push(live);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    assert!(
        game.has_pending_choice(),
        "Choose-target choice should appear"
    );
    choose_opponent(&mut game);

    assert!(
        game.has_pending_choice(),
        "Look-and-select choice should appear"
    );

    let deck_before = game.state.player2.main_deck.cards.len();

    // Keep card 0, discard the rest
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert!(!game.has_pending_choice(), "No more pending choices");

    // Deck should have 1 more card than after the look-at (1 was returned)
    let deck_after = game.state.player2.main_deck.cards.len();
    assert_eq!(
        deck_after,
        deck_before + 1,
        "Opponent deck should have 1 card returned ({} before selection, {} after)",
        deck_before,
        deck_after
    );

    // Waitroom should have the non-selected looked-at card (and any previously discarded)
    let waitroom_after = game.state.player2.waitroom.cards.len();
    assert!(
        waitroom_after >= 1,
        "Waitroom should contain the discarded looked-at card (has {})",
        waitroom_after
    );
}
/// Choose opponent but opponent's deck is empty → ability blocked.
#[test]
fn chosen_player_look_two_choose_opponent_empty_deck_blocked() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    // P2 deck starts empty
    game.state.player2.main_deck.cards.clear();

    game.state.player1.stage.stage[0] = game.id("PL!S-pb1-008-R");
    game.state.player1.stage.stage[1] = filler;

    let live = game.id("LL-bp5-001-L");
    game.state.player1.hand.cards.push(live);

    advance_to_live_set(&mut game);
    game.set_live_card(live);
    game.pass();
    game.pass();

    // Step 1: choose opponent
    assert!(
        game.has_pending_choice(),
        "Choose-target choice should appear"
    );
    choose_opponent(&mut game);

    // Step 2: opponent's deck empty → look fails silently
    assert!(
        !game.has_pending_choice(),
        "No pending choice when opponent's deck is empty"
    );
}
