use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::card::{Condition, ConditionCardType, ConditionCommon, ConditionRoute};
use rabuka_engine::core::types::ArcStr;
use rabuka_engine::game_state::{Phase, TurnPhase};

/// ver.1.09 rule 10.5.1 restricts illegal-card rule processing to "outside the
/// main phase and the live phase". `TestGame::new()` starts in `Phase::Main`, so
/// a test that wants to observe the cleanup must move out of both phases first.
fn outside_main_and_live_phases(game: &mut TestGame) {
    game.state.current_phase = Phase::Draw;
    game.state.current_turn_phase = TurnPhase::FirstAttackerNormal;
}



fn source_dest_condition(source: &str, destination: &str) -> Condition {
    source_dest_condition_with_count(source, destination, 1)
}

fn source_dest_condition_with_count(source: &str, destination: &str, count: u8) -> Condition {
    Condition::Location {
        common: Box::new(ConditionCommon {
            count: Some(count),
            operator: Some(">=".into()),
            card_type: Some(ConditionCardType::MemberCard),
            source: Some(source.into()),
            destination: Some(destination.into()),
            // Parser-stamped route (§2.2): a counted location condition.
            condition_route: Some(ConditionRoute::LocationCardCount),
            ..Default::default()
        }),
        unit: None,
        group_reference: None,
        heart_type: None,
        state: None,
        ability_filter: None,
        sub_checks: None,
    }
}

fn source_dest_condition_targeted(source: &str, destination: &str) -> Condition {
    Condition::Location {
        common: Box::new(ConditionCommon {
            target: Some(ArcStr::from("opponent")),
            count: Some(1),
            operator: Some(">=".into()),
            card_type: Some(ConditionCardType::MemberCard),
            source: Some(source.into()),
            destination: Some(destination.into()),
            // Parser-stamped route (§2.2): a counted location condition.
            condition_route: Some(ConditionRoute::LocationCardCount),
            ..Default::default()
        }),
        unit: None,
        group_reference: None,
        heart_type: None,
        state: None,
        ability_filter: None,
        sub_checks: None,
    }
}

fn push_movement_p1(game: &mut TestGame, card_id: i16, from: &str, to: &str) {
    let pid = game.state.player1.id.clone();
    game.state
        .push_movement_event(card_id, from, to, None, &pid, false);
}

fn push_movement_p2(game: &mut TestGame, card_id: i16, from: &str, to: &str) {
    let pid = game.state.player2.id.clone();
    game.state
        .push_movement_event(card_id, from, to, None, &pid, false);
}

#[test]
fn face_down_non_live_card_survives_live_card_set_check() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let member = game.id("PL!-sd1-010-SD");
    let filler = game.new_id("PL!-sd1-010-SD");

    game.state.player1.live_card_zone.cards.push(member);
    game.state.player1.stage.stage[0] = filler;
    fill_decks(&mut game, filler);

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    assert_eq!(game.state.player1.live_card_zone.cards.as_slice(), &[member]);
    assert!(!game.state.player1.waitroom.cards.contains(&member));
}

#[test]
fn invalid_resolution_card_returns_to_its_owner() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let member = game.new_id("PL!-sd1-010-SD");

    game.state.player1.is_first_attacker = true;
    game.state.player2.is_first_attacker = false;
    game.state.resolution_zone.add_card_for_owner(member, 1);

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    assert!(game.state.resolution_zone.cards.is_empty());
    assert!(!game.state.player1.waitroom.cards.contains(&member));
    assert!(game.state.player2.waitroom.cards.contains(&member));
}

/// Test: check_invalid_live_cards records turn_movements when discarding
/// a member card from the live card zone.
#[test]
fn invalid_live_card_discard_records_turn_movements() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    let filler = member;

    game.state.player1.live_card_zone.cards.push(member);
    game.state.player1.live_card_zone.face_up = true;
    game.state.player1.stage.stage = [filler, -1, -1];
    fill_decks(&mut game, filler);

    assert!(game.state.player1.live_card_zone.cards.contains(&member));
    assert!(game.state.turn_movements.is_empty());

    // ver.1.09 10.5.1: cleanup is rule processing performed OUTSIDE the
    // main/live phases, so put the game in the draw phase before checking timing.
    outside_main_and_live_phases(&mut game);
    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    assert!(!game.state.player1.live_card_zone.cards.contains(&member));
    assert!(game.state.player1.waitroom.cards.contains(&member));

    let movement = game.state.turn_movements.last();
    assert!(movement.is_some());
    let m = movement.unwrap();
    assert_eq!(m.moved_card_id, member);
    assert_eq!(m.source_zone, "live_card_zone");
    assert_eq!(m.dest_zone, "waitroom");
    assert_eq!(m.cause_player_id, game.state.player1.id.as_str());
}

/// Rule 10.5.2: a card in the energy zone that is not an energy card is moved
/// to that player's waitroom. Owner-scoped: only the offending player's copy
/// is touched.
#[test]
fn rule_10_5_2_non_energy_card_in_energy_zone_goes_to_owners_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member_p1 = game.id("PL!-sd1-010-SD");
    let member_p2 = game.new_id("PL!-sd1-010-SD");
    assert_ne!(member_p1, member_p2);
    let energy = game.id("LL-E-001-SD");

    // A legal energy card and an illegal member card share P1's energy zone.
    game.state.player1.energy_zone.cards.push(energy);
    game.state.player1.energy_zone.cards.push(member_p1);
    game.state.player2.energy_zone.cards.push(member_p2);
    fill_decks(&mut game, energy);

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    assert!(
        !game.state.player1.energy_zone.cards.contains(&member_p1),
        "the non-energy card must leave the energy zone"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member_p1),
        "it goes to the OWNER's waitroom"
    );
    assert!(
        !game.state.player2.energy_zone.cards.contains(&member_p2),
        "check timing runs the rule procedure for both players, so P2's copy is cleaned too"
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&member_p2),
        "each player's own illegal card goes to that player's own waitroom"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member_p2),
        "P1's waitroom must not receive P2's card"
    );
    assert!(
        !game.state.player2.waitroom.cards.contains(&member_p1),
        "P2's waitroom must not receive P1's card"
    );
    assert!(
        game.state.player1.energy_zone.cards.contains(&energy),
        "a real energy card stays in the energy zone"
    );
}

/// Test: source+destination condition passes when turn_movements has a
/// matching movement event for the same player (target="self").
#[test]
fn source_dest_condition_matches_turn_movements() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    push_movement_p1(&mut game, member, "live_card_zone", "waitroom");
    game.state.player1.waitroom.cards.push(member);

    let cond = source_dest_condition("live_card_zone", "discard");
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(ctx.evaluate_condition(&cond));
}

/// Test: source+destination condition fails when the movement source zone
/// does not match.
#[test]
fn source_dest_condition_wrong_source_fails() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    push_movement_p1(&mut game, member, "stage", "waitroom");
    game.state.player1.waitroom.cards.push(member);

    let cond = source_dest_condition("live_card_zone", "discard");
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(!ctx.evaluate_condition(&cond));
}

/// Test: source+destination condition fails when the card is not in
/// the destination zone.
#[test]
fn source_dest_condition_card_not_in_dest_fails() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    push_movement_p1(&mut game, member, "live_card_zone", "waitroom");

    let cond = source_dest_condition("live_card_zone", "discard");
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(!ctx.evaluate_condition(&cond));
}

/// Test: source+destination condition with count > 1 fails when
/// only 1 matching movement exists.
#[test]
fn source_dest_condition_needs_multiple_fails() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    push_movement_p1(&mut game, member, "live_card_zone", "waitroom");
    game.state.player1.waitroom.cards.push(member);

    let cond = source_dest_condition_with_count("live_card_zone", "discard", 2);
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(!ctx.evaluate_condition(&cond));
}

/// Test: turn_movements are cleared at turn start.
#[test]
fn turn_movements_cleared_at_turn_start() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    push_movement_p1(&mut game, member, "live_card_zone", "waitroom");
    assert_eq!(game.state.turn_movements.len(), 1);

    game.state.clear_card_movement_tracking();
    assert!(game.state.turn_movements.is_empty());
}

/// Test: energy cards in live_card_zone go to energy_deck, not waitroom.
#[test]
fn invalid_energy_card_in_live_zone_goes_to_energy_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let energy = game.id("LL-E-001-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.live_card_zone.cards.push(energy);
    game.state.player1.live_card_zone.face_up = true;
    game.state.player1.stage.stage = [filler, -1, -1];
    fill_decks(&mut game, filler);
    outside_main_and_live_phases(&mut game);

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    assert!(!game.state.player1.live_card_zone.cards.contains(&energy));
    assert!(game.state.player1.energy_deck.cards.contains(&energy));
}

/// Test: player-level filtering — P1's self condition does NOT count
/// movements caused by P2.
#[test]
fn source_dest_condition_excludes_other_player() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    // Movement caused by P2, not P1
    push_movement_p2(&mut game, member, "live_card_zone", "waitroom");
    // Card ends up in P2's waitroom (simulating P2's invalid live card)
    game.state.player2.waitroom.cards.push(member);

    // "self" resolves to P1 in plain ConditionContext → P2's movement should NOT count
    let cond = source_dest_condition("live_card_zone", "discard");
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(!ctx.evaluate_condition(&cond));
}

/// Test: player-level filtering — "opponent" target counts movements
/// caused by the opponent (P2 is P1's opponent).
#[test]
fn source_dest_condition_opponent_target_includes_other_player() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, member);

    // Movement caused by P2
    push_movement_p2(&mut game, member, "live_card_zone", "waitroom");
    game.state.player2.waitroom.cards.push(member);

    // target="opponent" → should count P2's movements
    let cond = source_dest_condition_targeted("live_card_zone", "discard");
    // A1: a plain ctx has no implicit self seat anymore — declare P1 as
    // the evaluating player (pre-A1 this silently defaulted to P1).
    let ctx = ConditionContext::new_with_self(&game.state, Some(&game.state.player1));
    assert!(ctx.evaluate_condition(&cond));
}

/// Test: check_invalid_live_cards correctly records P2's player ID
/// when discarding from P2's live_card_zone.
#[test]
fn check_invalid_live_cards_distinguishes_players() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member1 = game.id("PL!-sd1-010-SD");
    let member2 = game.new_id("PL!-sd1-010-SD");
    let filler = member1;

    // Put a non-live card in each player's live_card_zone
    game.state.player1.live_card_zone.cards.push(member1);
    game.state.player2.live_card_zone.cards.push(member2);
    game.state.player1.live_card_zone.face_up = true;
    game.state.player2.live_card_zone.face_up = true;
    game.state.player1.stage.stage = [filler, -1, -1];
    game.state.player2.stage.stage = [filler, -1, -1];
    fill_decks(&mut game, filler);
    outside_main_and_live_phases(&mut game);

    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);

    // Both cards should be in their respective waitrooms
    assert!(game.state.player1.waitroom.cards.contains(&member1));
    assert!(game.state.player2.waitroom.cards.contains(&member2));

    // Two movement events recorded
    assert_eq!(game.state.turn_movements.len(), 2);

    // Each with the correct cause_player_id
    let p1_moves: Vec<_> = game
        .state
        .turn_movements
        .iter()
        .filter(|m| m.moved_card_id == member1)
        .collect();
    let p2_moves: Vec<_> = game
        .state
        .turn_movements
        .iter()
        .filter(|m| m.moved_card_id == member2)
        .collect();
    assert_eq!(p1_moves.len(), 1);
    assert_eq!(p2_moves.len(), 1);
    assert_eq!(p1_moves[0].cause_player_id, game.state.player1.id.as_str());
    assert_eq!(p2_moves[0].cause_player_id, game.state.player2.id.as_str());
}

/// ver.1.09 rule 10.5.1: 「メインフェイズ、ライブフェイズ以外の間に」.
///
/// Before 1.09 the illegal-card repair ran on every `check_timing`. It is now
/// explicitly excluded from the main and live phases, where 8.3.4 / Q213's
/// `evict_non_live_from_live_slot` is the authority and an in-flight effect may
/// legitimately have placed the card. Pin both halves: skipped in main/live,
/// performed as soon as the game leaves them.
#[test]
fn rule_10_5_1_cleanup_is_skipped_in_main_and_live_phases() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!-sd1-010-SD");
    let filler = member;
    game.state.player1.live_card_zone.cards.push(member);
    game.state.player1.live_card_zone.face_up = true;
    game.state.player1.stage.stage = [filler, -1, -1];
    fill_decks(&mut game, filler);

    // TestGame::new() is Phase::Main / FirstAttackerNormal.
    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&member),
        "10.5.1 must NOT run during the main phase"
    );

    // TurnPhase::Live is the other excluded phase even when current_phase is
    // not Main.
    game.state.current_phase = Phase::Draw;
    game.state.current_turn_phase = TurnPhase::Live;
    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&member),
        "10.5.1 must NOT run during the live phase"
    );

    // Leaving both phases re-enables the rule procedure.
    outside_main_and_live_phases(&mut game);
    rabuka_engine::turn::TurnEngine::check_timing(&mut game.state);
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&member),
        "10.5.1 must run outside the main/live phases"
    );
    assert!(game.state.player1.waitroom.cards.contains(&member));
}
