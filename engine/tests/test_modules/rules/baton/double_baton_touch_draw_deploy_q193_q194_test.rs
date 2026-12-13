/// Tests for 平安名すみれ (PL!SP-bp4-004-R＋) ab#0 + ab#1 — Q193, Q194
///
/// ab#0 (常時): When playing this card, may baton touch with 2 members.
/// ab#1 (登場, Center): If entered via baton touch with 2 Liella! members:
///   draw 2, then put 1 cost≤4 Liella! member from discard to empty stage area.
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

fn advance_to_turn2(game: &mut TestGame) {
    for _ in 0..7 {
        game.pass();
    }
}

/// Drain the double-baton prompts: the `double_baton_touch` area-pair choice
/// and the later deployment/draw picks. Dispatch on the Choice variant so an
/// unexpected prompt fails instead of being swallowed by a blind `[0]` drain.
fn drain_baton_prompts(game: &mut TestGame) {
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 10, "drain_baton_prompts: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectTarget { .. }
            | rabuka_engine::ability::types::Choice::SelectCard { .. }
            | rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_indices(&[0]);
            }
            other => panic!("unexpected prompt in double-baton test: {other:?}"),
        }
    }
}

/// Q193: Baton touch inserts into a vacated area (player chooses which of two).
/// Q194: Baton touch requires both members from PREVIOUS turns.
/// Basic flow: play with baton touch -> 2 members replaced, draw 2 + deploy.
#[test]
fn sumire_q193_q194_baton_touch_draw_and_deploy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        Some(vec![0, 1].into()),
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("play with double baton via card_indices");

    // After baton touch + debut: draw 2 cards (auto).
    // Deploy target auto-resolves (single matching candidate) → no card selection prompt.
    assert!(
        !game.has_pending_choice(),
        "single-candidate deploy must auto-resolve without a card selection prompt"
    );
    // Deployment position also auto-resolves → no position prompt.
    assert!(
        !game.has_pending_choice(),
        "deployment must not prompt for a position choice here"
    );

    // Q194: Double baton touch replaced 2 members
    assert_eq!(
        game.state.baton_touch_count_p1, 2,
        "Q194: 2 baton touches recorded (double baton)"
    );

    // The ab#1 deploys one Liella member from discard to the other baton-passed position.
    // Stage was [liella1(0/Left), liella2(1/Center), -1(2/Right)]
    // Double baton replaces both Left(0) and Center(1), Sumire goes to Center(1).
    // The deployed card should go to Left(0) — the other vacated position, not the first empty slot.
    let on_stage = game.state.player1.stage.stage;
    let in_waitroom = &game.state.player1.waitroom.cards;
    let liella_ids = [liella1, liella2];
    let liella_on_stage = liella_ids
        .iter()
        .filter(|&&id| on_stage.contains(&id))
        .count();
    let liella_in_waitroom = liella_ids
        .iter()
        .filter(|&&id| in_waitroom.contains(&id))
        .count();
    assert_eq!(liella_on_stage, 1, "Q193: One Liella member deployed");
    assert!(
        liella_in_waitroom >= 1,
        "Q193: Other Liella stays in waitroom"
    );
    assert_eq!(on_stage[1], sumire, "Q193: Sumire occupies Center");
    assert_eq!(on_stage[2], -1, "Q193: Right area stays empty");
    // Deployed card goes to Left (the other baton-passed position, not Sumire's Center)
    assert_ne!(on_stage[0], -1, "Q193: Deployed card at Left");
    assert_eq!(on_stage[1], sumire, "Q193: Sumire occupies Center");
    assert_eq!(on_stage[2], -1, "Q193: Right area stays empty");
    assert!(
        in_waitroom.contains(&liella1) || in_waitroom.contains(&liella2),
        "Q193: At least one Liella member stays in waitroom"
    );
    assert_eq!(on_stage[1], sumire, "Q193: Sumire occupies Center");
    assert_eq!(on_stage[2], -1, "Q193: Right area stays empty");

    // 2 baton touches -> ab#1 condition passes -> draw 2 cards
    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "Q193: Drew 2 cards = hand len 3"
    );

    // Both occupied areas (Left & Center) should have their cards tracked as deployed this turn
    let on_stage_after = game.state.player1.stage.stage;
    assert!(
        game.state
            .player1
            .deployed_this_turn
            .contains(&on_stage_after[0]),
        "LeftSide card should be in deployed_this_turn"
    );
    assert!(
        game.state
            .player1
            .deployed_this_turn
            .contains(&on_stage_after[1]),
        "Center card should be in deployed_this_turn"
    );
}

/// Playing WITHOUT baton touch to an EMPTY area — ab#1 should NOT trigger (no draw).
/// (Targeting an occupied area auto-triggers baton touch per the game rules.)
#[test]
fn sumire_no_baton_touch_no_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    // Empty the center area so targeting it doesn't auto-trigger baton touch
    game.state.player1.stage.stage = [liella1, -1, liella2];
    game.give_energy(25);

    let hand_before = game.state.player1.hand.cards.len();
    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        None,
        Some(MemberArea::Center),
        Some(false),
    )
    .expect("play without baton touch");

    drain_baton_prompts(&mut game);

    // Sumire was removed from hand to play. If draw effect doesn't trigger, hand stays at hand_before - 1.
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "No baton touch -> ab#1 does not trigger, no draw"
    );
}

/// Q194: If the second member debuted this turn (area locked), double baton touch
/// should NOT replace the locked member. Only 1 baton touch occurs → ab#1 does NOT trigger.
#[test]
fn sumire_q194_locked_member_excluded_from_double_baton() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    // Lock LeftSide AFTER advance (which clears deployed_this_turn)
    // Simulate liella1 being deployed this turn by adding its card ID to the tracking set.
    if !game.state.player1.deployed_this_turn.contains(&liella1) {
        game.state.player1.deployed_this_turn.push(liella1);
    }

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        None,
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("play with baton touch");

    drain_baton_prompts(&mut game);

    // Only 1 baton touch (center unlocked). LeftSide was locked → only 1 member replaced.
    // ab#1 should NOT trigger because min_baton_touch_count=2
    let _on_stage = game.state.player1.stage.stage;
    assert_eq!(
        game.state.baton_touch_count_p1, 1,
        "Q194: Only 1 baton touch — LeftSide had a member deployed this turn"
    );
    // Only 1 Liella member in waitroom (the replaced center one)
    let in_waitroom = &game.state.player1.waitroom.cards;
    let liella_in_waitroom = [liella1, liella2]
        .iter()
        .filter(|&&id| in_waitroom.contains(&id))
        .count();
    assert_eq!(
        liella_in_waitroom, 1,
        "Q194: Only center member replaced; left member stays"
    );
    // No draw because ab#1 didn't trigger
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Q194: Only 1 card in hand (filler) — no draw from ab#1"
    );
}

/// Only 1 occupied area plus Sumire's target area = only 1 member is replaced.
/// ab#1 should NOT trigger because min_baton_touch_count=2.
#[test]
fn sumire_only_one_occupied_area_triggers_single_baton_touch() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, -1, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        None,
        Some(MemberArea::LeftSide),
        Some(true),
    )
    .expect("play with baton touch");

    drain_baton_prompts(&mut game);

    assert_eq!(
        game.state.baton_touch_count_p1, 1,
        "Only 1 baton touch (only 1 occupied area)"
    );
    // ab#1 should NOT trigger (only 1 baton touch, needs 2)
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "No draw from ab#1 — only 1 baton touch occurred"
    );
}

/// Double baton to Left (non-Center) should NOT activate ab#1.
/// ab#1 requires Center position.
#[test]
fn sumire_double_baton_to_left_does_not_activate_debut() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        Some(vec![0, 1].into()),
        Some(MemberArea::LeftSide),
        Some(true),
    )
    .expect("play with double baton via card_indices");

    drain_baton_prompts(&mut game);

    // Double baton occurred (2 replacements)
    assert_eq!(game.state.baton_touch_count_p1, 2, "Double baton occurred");

    // Sumire placed at Left (non-Center) — ab#1 should NOT trigger (position check fails)
    // Hand should only have the filler card (1 card), no draw from ab#1
    let hand_len = game.state.player1.hand.cards.len();
    assert_eq!(
        hand_len, 1,
        "No draw: ab#1 requires Center position, Sumire is at Left"
    );

    // Left (where Sumire was placed) should be locked — Sumire was deployed this turn.
    // Center was vacated by double baton but is now empty — no card to lock.
    assert!(
        game.state.player1.deployed_this_turn.contains(&sumire),
        "Sumire should be tracked as deployed this turn"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], -1,
        "Center is empty after double baton"
    );
}

/// Play without Liella! on stage — no baton touch available, just play normally.
#[test]
fn sumire_no_liella_on_stage_plays_normally() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    let filler_copy2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [filler, filler_copy2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);
    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        None,
        Some(MemberArea::Center),
        None,
    )
    .expect("play without baton touch");

    assert!(
        game.state.player1.stage.stage.contains(&sumire),
        "Sumire placed on stage normally"
    );
}

/// Single baton (area button with baton toggle) should NOT auto-promote to double.
/// With 2+ members on stage, only 1 replacement occurs, ab#1 does NOT trigger.
#[test]
fn sumire_single_baton_stays_single_no_auto_promote() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let sumire = game.id("PL!SP-bp4-004-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    let liella1 = game.id("PL!SP-bp1-004-R");
    let liella2 = game.id("PL!SP-bp1-005-R");

    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.push(sumire);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.stage.stage = [liella1, liella2, -1];
    game.give_energy(20);

    advance_to_turn2(&mut game);

    // Use regular area button path (no card_indices) — single baton only
    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::PlayMemberToStage,
        Some(sumire),
        None,
        Some(MemberArea::Center),
        Some(true),
    )
    .expect("play with single baton");

    drain_baton_prompts(&mut game);

    // Only 1 baton touch — no auto-promotion
    assert_eq!(
        game.state.baton_touch_count_p1, 1,
        "Single baton stays single — 1 baton touch, not 2"
    );

    // ab#1 requires min_baton_touch_count=2, so no draw
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Only filler in hand — no draw from ab#1"
    );

    // Only center was replaced
    let in_waitroom = &game.state.player1.waitroom.cards;
    let liella_in_waitroom = [liella1, liella2]
        .iter()
        .filter(|&&id| in_waitroom.contains(&id))
        .count();
    assert_eq!(
        liella_in_waitroom, 1,
        "Only 1 member replaced (center), left stays"
    );

    // Left still occupied
    assert_eq!(
        game.state.player1.stage.stage[0], liella1,
        "Left still has liella1"
    );
}


