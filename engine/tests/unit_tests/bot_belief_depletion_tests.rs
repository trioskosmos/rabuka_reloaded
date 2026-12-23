//! `belief.rs` true 控え室カウント: opponent-public Lives must deplete the
//! mirror score pool by printed card number, never by instance id and never
//! from hidden zones.
//!
//! These tests call the pure builder directly so they do not depend on the
//! process-wide `V15_OPP_LIVE_DEPLETE` env flag.

use rabuka_engine::bot::solver::belief::{
    chance_hand_holds_a_live, live_score_histogram, live_score_histogram_with_spent,
    opponent_known_hand_live_numbers, opponent_public_spent_live_numbers,
};

use crate::helpers::{load_real_database, TestGame};

const LIVE2: &str = "PL!-sd1-020-SD"; // printed score 2
const LIVE3: &str = "PL!-sd1-021-SD"; // printed score 3

#[test]
fn opponent_waitroom_life_depletes_the_matching_printed_score_only() {
    let mut game = TestGame::new(load_real_database());
    let my_l2a = game.id(LIVE2);
    let my_l2b = game.id(LIVE2);
    let my_l3 = game.id(LIVE3);
    let opp_spent_l2 = game.id(LIVE2);
    let opp_hidden_l3 = game.id(LIVE3);

    game.assert_card_identity(my_l2a, LIVE2);
    game.assert_card_identity(my_l3, LIVE3);

    game.state.player1.main_deck.cards.extend([my_l2a, my_l2b, my_l3]);
    game.state.player2.waitroom.cards.push(opp_spent_l2);
    // Hidden zones must not contribute to depletion even when they hold the
    // same card number as a life in my mirror pool.
    game.state.player2.hand.cards.push(opp_hidden_l3);

    let spent = opponent_public_spent_live_numbers(&game.state, 0, &game.db);
    assert_eq!(spent.len(), 1, "only the public waitroom life is counted");

    let mut spent_mut = spent;
    let (hist, total, removed) =
        live_score_histogram_with_spent(&game.state, 0, &game.db, &mut spent_mut);

    assert_eq!(removed, 1, "exactly one mirror life must be removed");
    assert_eq!(total, 2.0, "three mirror lives minus one spent life");
    assert_eq!(hist[2], 1.0, "one score-2 life remains");
    assert_eq!(hist[3], 1.0, "the hidden score-3 life was NOT subtracted");
    assert!(
        spent_mut.values().all(|&n| n == 0),
        "each spent life must be consumed exactly once"
    );
}

#[test]
fn opponent_hidden_lives_never_deplete_the_pool() {
    let mut game = TestGame::new(load_real_database());
    let my_l2 = game.id(LIVE2);
    let my_l3 = game.id(LIVE3);
    game.state.player1.hand.cards.extend([my_l2, my_l3]);
    game.state.player2.hand.cards.push(game.id(LIVE2));
    game.state.player2.main_deck.cards.push(game.id(LIVE3));
    game.state.player2.live_card_zone.face_up = true;
    game.state
        .player2
        .live_card_zone
        .cards
        .push(game.id(LIVE2));

    let spent = opponent_public_spent_live_numbers(&game.state, 0, &game.db);
    assert!(
        spent.is_empty(),
        "hidden hand/deck and face-up committed lives are not public spent lives"
    );

    let mut spent_mut = spent;
    let (hist, total, removed) =
        live_score_histogram_with_spent(&game.state, 0, &game.db, &mut spent_mut);

    assert_eq!(removed, 0);
    assert_eq!(total, 2.0);
    assert_eq!(hist[2], 1.0);
    assert_eq!(hist[3], 1.0);
}

#[test]
fn success_zone_lives_deplete_with_multiplicity_and_never_over_remove() {
    let mut game = TestGame::new(load_real_database());
    let my_l2a = game.id(LIVE2);
    let my_l2b = game.id(LIVE2);
    let my_l3 = game.id(LIVE3);
    game.state.player1.main_deck.cards.extend([my_l2a, my_l2b, my_l3]);

    // Three publicly spent score-2 lives but only two in the mirror pool.
    game.state
        .player2
        .success_live_card_zone
        .cards
        .extend([game.id(LIVE2), game.id(LIVE2), game.id(LIVE2)]);

    let spent = opponent_public_spent_live_numbers(&game.state, 0, &game.db);
    assert_eq!(spent.values().sum::<usize>(), 3);

    let mut spent_mut = spent;
    let (hist, total, removed) =
        live_score_histogram_with_spent(&game.state, 0, &game.db, &mut spent_mut);

    assert_eq!(removed, 2, "cannot remove more lives than the pool holds");
    assert_eq!(total, 1.0, "only the score-3 life remains");
    assert_eq!(hist[2], 0.0);
    assert_eq!(hist[3], 1.0);
}

#[test]
fn hand_live_probability_reflects_public_live_starvation() {
    // No lives left in the mirror pool: the opponent cannot commit at all.
    assert_eq!(chance_hand_holds_a_live(10, 0, 3), Some(0.0));
    // Whole pool is lives: any hand holds one.
    assert_eq!(chance_hand_holds_a_live(10, 10, 3), Some(1.0));
    // One life in ten, one card in hand: 10% (within float rounding).
    let p_one = chance_hand_holds_a_live(10, 1, 1).expect("valid counts");
    assert!((p_one - 0.1).abs() < 1e-12, "got {p_one}");
    // One life in ten, ten cards in hand: it must be in that hand.
    assert_eq!(chance_hand_holds_a_live(10, 1, 10), Some(1.0));

    let p2 = chance_hand_holds_a_live(12, 2, 4).expect("valid counts");
    let p4 = chance_hand_holds_a_live(12, 4, 4).expect("valid counts");
    assert!(p2 < p4, "more surviving lives must raise commit probability");
    assert!(p4 < 1.0, "four lives in twelve is not a certainty");
    assert_eq!(chance_hand_holds_a_live(3, 4, 2), None, "invalid pool");
}

// ---------------------------------------------------------------------------
// Known-hand tracking: a Live the opponent publicly recovers from the
// waitroom into hand keeps its identity known to belief instead of
// dissolving into the hidden pool. Deck→hand stays private; leaving the
// hand ends the knowledge.
// ---------------------------------------------------------------------------

#[test]
fn publicly_recovered_live_is_known_in_hand_until_it_leaves() {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE2);
    game.assert_card_identity(live, LIVE2);
    game.state.player2.waitroom.cards.push(live);

    // Opponent recovers it waitroom -> hand (public move).
    game.state.player2.waitroom.cards.retain(|c| *c != live);
    game.state.player2.hand.cards.push(live);
    game.state
        .push_movement_event(live, "waitroom", "hand", None, "p2", true);

    let known = opponent_known_hand_live_numbers(&game.state, 0, &game.db);
    // Keyed by BASE card number: a -SD copy and an -SRL copy are the same card.
    assert!(
        known.iter().any(|(no, &n)| n == 1 && &**no == "PL!-sd1-020"),
        "the recovered Live's printed number is known to seat 1's belief: {known:?}"
    );
    assert!(
        game.state.publicly_seen_hand_cards_for(1).contains(&live),
        "recorder stores the observation under the hand owner's seat"
    );

    // It leaves the hand (discarded): knowledge ends.
    game.state.player2.hand.cards.retain(|c| *c != live);
    game.state.player2.waitroom.cards.push(live);
    game.state
        .push_movement_event(live, "hand", "waitroom", None, "p2", true);
    let known = opponent_known_hand_live_numbers(&game.state, 0, &game.db);
    assert!(known.is_empty(), "a card that left the hand is no longer known-held");
}

#[test]
fn deck_to_hand_draw_is_never_known() {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE3);
    game.state.player2.main_deck.cards.push(live);
    game.state.player2.main_deck.cards.retain(|c| *c != live);
    game.state.player2.hand.cards.push(live);
    game.state
        .push_movement_event(live, "deck", "hand", None, "p2", true);

    let known = opponent_known_hand_live_numbers(&game.state, 0, &game.db);
    assert!(known.is_empty(), "private draws must not leak into belief");
}

#[test]
fn known_hand_live_depletes_the_mirror_histogram() {
    let mut game = TestGame::new(load_real_database());
    let my_l2 = game.id(LIVE2);
    let my_l3 = game.id(LIVE3);
    game.assert_card_identity(my_l2, LIVE2);
    game.assert_card_identity(my_l3, LIVE3);
    game.state.player1.main_deck.cards.extend([my_l2, my_l3]);

    // Opponent publicly holds a score-2 Live (recovered earlier).
    let opp_live = game.id(LIVE2);
    game.state.player2.hand.cards.push(opp_live);
    game.state
        .push_movement_event(opp_live, "waitroom", "hand", None, "p2", true);

    let (hist, total, removed) = live_score_histogram(&game.state, 0, &game.db);
    assert_eq!(removed, 1, "the known-held Live leaves the mirror pool");
    assert_eq!(total, 1.0);
    assert_eq!(hist[2], 0.0, "score-2 slot emptied by the known hand card");
    assert_eq!(hist[3], 1.0, "score-3 slot untouched");
}
