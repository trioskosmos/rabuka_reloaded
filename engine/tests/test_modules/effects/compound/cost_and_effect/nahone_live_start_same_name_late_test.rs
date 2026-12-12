//! Tail of `nahone_live_start_same_name_test.rs` (T6 split): sections 10–20
//! (P/P+/SEC variants, hand-position discards, stage positions, mixed hand,
//! different-name no-target, single-buff pin, LiveEnd tracking). Assertions
//! unchanged; head helpers duplicated except unused `get_heart_modifier`.
use crate::helpers::*;
use rabuka_engine::card::HeartColor;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn finish_live_setup(game: &mut TestGame) {
    game.pass();
    game.pass();
}

fn fill_decks(game: &mut TestGame, filler: i16) {
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
}

fn get_heart04(game: &TestGame, card_id: i16) -> i16 {
    game.state
        .mods
        .get_heart_modifier(card_id, HeartColor::Heart04)
}

fn get_blade(game: &TestGame, card_id: i16) -> i16 {
    game.state.mods.get_blade_modifier(card_id)
}

// =========================================================================
// 10. P variant works
// =========================================================================
#[test]
fn p_variant_works() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-P");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 11. P+ variant works
// =========================================================================
#[test]
fn p_plus_variant_works() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-P＋");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 12. SEC variant works
// =========================================================================
#[test]
fn sec_variant_works() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-SEC");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 13. Discard from non-contiguous hand position
// =========================================================================
#[test]
fn discard_from_non_contiguous_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(nahone_hand);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[1]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(game.state.player1.waitroom.cards.contains(&nahone_hand));
    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 14. Only live card in hand → auto-skip
// =========================================================================
#[test]
fn only_live_card_in_hand_skips() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(!game.has_pending_choice());
    assert_eq!(get_heart04(&game, nahone_stage), 0);
    assert_eq!(get_blade(&game, nahone_stage), 0);
}

// =========================================================================
// 15. Nahone at left position works
// =========================================================================
#[test]
fn nahone_at_left_position() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [nahone_stage, -1, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 16. Nahone at right position works
// =========================================================================
#[test]
fn nahone_at_right_position() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, -1, nahone_stage];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}

// =========================================================================
// 17. Mixed hand: discard member, filler stays in hand
// =========================================================================
#[test]
fn hand_mixed_cards_discard_member_only() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let filler = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-020-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[1]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(game.state.player1.waitroom.cards.contains(&nahone_hand));
    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
    assert!(
        game.state.player1.hand.cards.contains(&filler),
        "Non-discarded card should remain in hand"
    );
}

// =========================================================================
// 18. Discard different-name member → condition passes but no same-name target
// =========================================================================
#[test]
fn discard_different_name_member_no_target() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let other_member = game.id("PL!-sd1-010-SD");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(other_member);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(game.state.player1.waitroom.cards.contains(&other_member));
    assert_eq!(
        get_heart04(&game, nahone_stage),
        0,
        "No heart04 when discarded card has different name"
    );
    assert_eq!(
        get_blade(&game, nahone_stage),
        0,
        "No blade when discarded card has different name"
    );
}

// =========================================================================
// 19. Other same-name on stage does NOT get buffed
// =========================================================================
#[test]
fn other_same_name_not_buffed() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone1 = game.id("PL!HS-bp2-007-R+");
    let nahone2 = game.new_id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [nahone1, nahone2, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    let heart1 = get_heart04(&game, nahone1);
    let heart2 = get_heart04(&game, nahone2);
    let blade1 = get_blade(&game, nahone1);
    let blade2 = get_blade(&game, nahone2);

    assert!(
        (heart1 == 1 && heart2 == 0) || (heart1 == 0 && heart2 == 1),
        "Exactly one member should be buffed: heart1={} heart2={}",
        heart1,
        heart2
    );
    assert!(
        (blade1 >= 1 && blade2 == 0) || (blade1 == 0 && blade2 >= 1),
        "Exactly one member should get blade: blade1={} blade2={}",
        blade1,
        blade2
    );

    if heart1 == 1 {
        assert!(blade1 >= 1);
        assert_eq!(blade2, 0);
    } else {
        assert!(blade2 >= 1);
        assert_eq!(blade1, 0);
    }
}

// =========================================================================
// 20. Temporary effect tracked with LiveEnd duration
// =========================================================================
#[test]
fn effect_tracked_as_temporary_live_end() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nahone_stage = game.id("PL!HS-bp2-007-R+");
    game.state.player1.stage.stage = [-1, nahone_stage, -1];

    let nahone_hand = game.new_id("PL!HS-PR-007-PR");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(10);
    advance_to_live_card_set_p1(&mut game);

    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(nahone_hand);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.clear();
    finish_live_setup(&mut game);

    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let has_live_end_effect = game
        .state
        .temporary_effects
        .iter()
        .any(|e| e.duration == rabuka_engine::types::Duration::LiveEnd);
    assert!(
        has_live_end_effect,
        "Effect should be tracked as temporary with LiveEnd duration"
    );

    assert_eq!(get_heart04(&game, nahone_stage), 1);
    assert_eq!(get_blade(&game, nahone_stage), 1);
}
